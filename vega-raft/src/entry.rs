// Copyright 2025 VEGA Project
// Raft log entry types for transaction coordination

use crate::proto::raft::{TxnAbortEntry, TxnCommitEntry, TxnPrewriteEntry};
use prost::Message;

/// Raft log entry types
#[derive(Debug, Clone)]
pub enum RaftEntry {
    /// Regular data write
    Data(Vec<u8>),

    /// Transaction prewrite phase
    Prewrite(TxnPrewriteEntry),

    /// Transaction commit phase
    Commit(TxnCommitEntry),

    /// Transaction abort
    Abort(TxnAbortEntry),

    /// Configuration change
    ConfigChange(Vec<u8>),
}

impl RaftEntry {
    /// Serialize entry to bytes
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        match self {
            RaftEntry::Data(data) => {
                let mut buf = vec![0u8]; // Type tag
                buf.extend_from_slice(data);
                Ok(buf)
            }
            RaftEntry::Prewrite(entry) => {
                let mut buf = vec![1u8]; // Type tag
                let bytes = entry.encode_to_vec();
                buf.extend_from_slice(&bytes);
                Ok(buf)
            }
            RaftEntry::Commit(entry) => {
                let mut buf = vec![2u8]; // Type tag
                let bytes = entry.encode_to_vec();
                buf.extend_from_slice(&bytes);
                Ok(buf)
            }
            RaftEntry::Abort(entry) => {
                let mut buf = vec![3u8]; // Type tag
                let bytes = entry.encode_to_vec();
                buf.extend_from_slice(&bytes);
                Ok(buf)
            }
            RaftEntry::ConfigChange(data) => {
                let mut buf = vec![4u8]; // Type tag
                buf.extend_from_slice(data);
                Ok(buf)
            }
        }
    }

    /// Deserialize entry from bytes
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.is_empty() {
            return Err("Empty data".to_string());
        }

        let type_tag = data[0];
        let payload = &data[1..];

        match type_tag {
            0 => Ok(RaftEntry::Data(payload.to_vec())),
            1 => {
                let entry = TxnPrewriteEntry::decode(payload)
                    .map_err(|e| format!("Failed to parse prewrite: {}", e))?;
                Ok(RaftEntry::Prewrite(entry))
            }
            2 => {
                let entry = TxnCommitEntry::decode(payload)
                    .map_err(|e| format!("Failed to parse commit: {}", e))?;
                Ok(RaftEntry::Commit(entry))
            }
            3 => {
                let entry = TxnAbortEntry::decode(payload)
                    .map_err(|e| format!("Failed to parse abort: {}", e))?;
                Ok(RaftEntry::Abort(entry))
            }
            4 => Ok(RaftEntry::ConfigChange(payload.to_vec())),
            _ => Err(format!("Unknown entry type: {}", type_tag)),
        }
    }

    /// Check if this is a transaction-related entry
    pub fn is_transaction(&self) -> bool {
        matches!(
            self,
            RaftEntry::Prewrite(_) | RaftEntry::Commit(_) | RaftEntry::Abort(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_data_entry_serialization() {
        let entry = RaftEntry::Data(b"hello".to_vec());
        let bytes = entry.to_bytes().unwrap();
        let decoded = RaftEntry::from_bytes(&bytes).unwrap();

        match decoded {
            RaftEntry::Data(data) => assert_eq!(data, b"hello"),
            _ => panic!("Expected Data entry"),
        }
    }

    #[test]
    fn test_prewrite_entry_serialization() {
        let prewrite = TxnPrewriteEntry {
            txn_id: 123,
            start_ts_physical: 1000,
            start_ts_logical: 5,
            start_ts_node_id: 1,
            lock_type: 0,
            intents: vec![],
        };

        let entry = RaftEntry::Prewrite(prewrite.clone());
        let bytes = entry.to_bytes().unwrap();
        let decoded = RaftEntry::from_bytes(&bytes).unwrap();

        match decoded {
            RaftEntry::Prewrite(decoded_prewrite) => {
                assert_eq!(decoded_prewrite.txn_id, 123);
                assert_eq!(decoded_prewrite.start_ts_physical, 1000);
            }
            _ => panic!("Expected Prewrite entry"),
        }
    }

    #[test]
    fn test_commit_entry_serialization() {
        let commit = TxnCommitEntry {
            txn_id: 456,
            commit_ts_physical: 2000,
            commit_ts_logical: 10,
            commit_ts_node_id: 2,
        };

        let entry = RaftEntry::Commit(commit.clone());
        let bytes = entry.to_bytes().unwrap();
        let decoded = RaftEntry::from_bytes(&bytes).unwrap();

        match decoded {
            RaftEntry::Commit(decoded_commit) => {
                assert_eq!(decoded_commit.txn_id, 456);
                assert_eq!(decoded_commit.commit_ts_physical, 2000);
            }
            _ => panic!("Expected Commit entry"),
        }
    }

    #[test]
    fn test_is_transaction() {
        let prewrite = RaftEntry::Prewrite(TxnPrewriteEntry::default());
        let commit = RaftEntry::Commit(TxnCommitEntry::default());
        let abort = RaftEntry::Abort(TxnAbortEntry::default());
        let data = RaftEntry::Data(vec![]);

        assert!(prewrite.is_transaction());
        assert!(commit.is_transaction());
        assert!(abort.is_transaction());
        assert!(!data.is_transaction());
    }
}
