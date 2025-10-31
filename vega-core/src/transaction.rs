//! Transaction management and 2PC protocol

use crate::hlc::Timestamp;
use crate::mvcc::{Key, Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Transaction ID type
pub type TransactionId = u64;

/// Write operation in a transaction
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    /// Key to write
    pub key: Vec<u8>,
    /// Value to write (None for delete)
    pub value: Option<Vec<u8>>,
}

/// Transaction state
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransactionState {
    /// Transaction is being prepared
    Pending,
    /// Prewrite phase completed, waiting for commit
    Prewritten,
    /// Transaction committed
    Committed,
    /// Transaction aborted
    Aborted,
}

/// Write intent (temporary lock on a key during 2PC)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteIntent {
    /// Transaction ID that holds this intent
    pub txn_id: Uuid,
    /// Key being locked
    pub key: Key,
    /// Value to be written (if commit succeeds)
    pub value: Value,
    /// Timestamp of the intent
    pub timestamp: Timestamp,
}

impl WriteIntent {
    /// Create a new write intent
    pub fn new(txn_id: Uuid, key: Key, value: Value, timestamp: Timestamp) -> Self {
        Self {
            txn_id,
            key,
            value,
            timestamp,
        }
    }

    /// Check if this intent belongs to a specific transaction
    pub fn belongs_to(&self, txn_id: &Uuid) -> bool {
        self.txn_id == *txn_id
    }
}

/// Transaction
#[derive(Debug, Clone)]
pub struct Transaction {
    /// Unique transaction ID
    pub id: Uuid,
    /// Start timestamp (for snapshot reads)
    pub start_ts: Timestamp,
    /// Commit timestamp (assigned at commit time)
    pub commit_ts: Option<Timestamp>,
    /// Current state
    pub state: TransactionState,
    /// Write set (keys modified in this transaction)
    pub write_set: HashMap<Key, Value>,
    /// Read set (keys read in this transaction, for conflict detection)
    pub read_set: Vec<Key>,
}

impl Transaction {
    /// Create a new transaction
    pub fn new(start_ts: Timestamp) -> Self {
        Self {
            id: Uuid::new_v4(),
            start_ts,
            commit_ts: None,
            state: TransactionState::Pending,
            write_set: HashMap::new(),
            read_set: Vec::new(),
        }
    }

    /// Add a read to the transaction
    pub fn add_read(&mut self, key: Key) {
        self.read_set.push(key);
    }

    /// Add a write to the transaction
    pub fn add_write(&mut self, key: Key, value: Value) {
        self.write_set.insert(key, value);
    }

    /// Check if transaction has written to a key
    pub fn has_written(&self, key: &Key) -> bool {
        self.write_set.contains_key(key)
    }

    /// Get buffered write for a key
    pub fn get_write(&self, key: &Key) -> Option<&Value> {
        self.write_set.get(key)
    }

    /// Transition to prewritten state
    pub fn prewrite(&mut self) {
        assert_eq!(self.state, TransactionState::Pending);
        self.state = TransactionState::Prewritten;
    }

    /// Commit the transaction with a commit timestamp
    pub fn commit(&mut self, commit_ts: Timestamp) {
        assert_eq!(self.state, TransactionState::Prewritten);
        self.commit_ts = Some(commit_ts);
        self.state = TransactionState::Committed;
    }

    /// Abort the transaction
    pub fn abort(&mut self) {
        self.state = TransactionState::Aborted;
    }

    /// Check if transaction is committed
    pub fn is_committed(&self) -> bool {
        self.state == TransactionState::Committed
    }

    /// Check if transaction is aborted
    pub fn is_aborted(&self) -> bool {
        self.state == TransactionState::Aborted
    }

    /// Check if transaction is active
    pub fn is_active(&self) -> bool {
        matches!(self.state, TransactionState::Pending | TransactionState::Prewritten)
    }

    /// Get all write intents for this transaction
    pub fn get_intents(&self) -> Vec<WriteIntent> {
        self.write_set
            .iter()
            .map(|(key, value)| {
                WriteIntent::new(
                    self.id,
                    key.clone(),
                    value.clone(),
                    self.start_ts,
                )
            })
            .collect()
    }
}

/// Conflict detection result
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictResult {
    /// No conflict detected
    NoConflict,
    /// Write-write conflict detected
    WriteWriteConflict { conflicting_txn: Uuid },
    /// Read-write conflict detected (for SSI)
    ReadWriteConflict { conflicting_txn: Uuid },
}

/// Transaction manager (simplified for MVP)
pub struct TransactionManager {
    /// Active transactions
    active_txns: HashMap<Uuid, Transaction>,
}

impl TransactionManager {
    /// Create a new transaction manager
    pub fn new() -> Self {
        Self {
            active_txns: HashMap::new(),
        }
    }

    /// Begin a new transaction
    pub fn begin(&mut self, start_ts: Timestamp) -> Transaction {
        let txn = Transaction::new(start_ts);
        self.active_txns.insert(txn.id, txn.clone());
        txn
    }

    /// Get a transaction by ID
    pub fn get(&self, txn_id: &Uuid) -> Option<&Transaction> {
        self.active_txns.get(txn_id)
    }

    /// Update transaction state
    pub fn update(&mut self, txn: Transaction) {
        self.active_txns.insert(txn.id, txn);
    }

    /// Remove completed transaction
    pub fn remove(&mut self, txn_id: &Uuid) -> Option<Transaction> {
        self.active_txns.remove(txn_id)
    }

    /// Check for write-write conflicts
    pub fn check_conflicts(&self, txn: &Transaction, key: &Key) -> ConflictResult {
        for (other_id, other_txn) in &self.active_txns {
            if *other_id == txn.id {
                continue;
            }

            if other_txn.is_active() && other_txn.has_written(key) {
                return ConflictResult::WriteWriteConflict {
                    conflicting_txn: *other_id,
                };
            }
        }

        ConflictResult::NoConflict
    }
}

impl Default for TransactionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlc::Timestamp;

    #[test]
    fn test_transaction_lifecycle() {
        let ts = Timestamp::new(100, 0, 1);
        let mut txn = Transaction::new(ts);

        assert_eq!(txn.state, TransactionState::Pending);
        assert_eq!(txn.start_ts, ts);

        txn.prewrite();
        assert_eq!(txn.state, TransactionState::Prewritten);

        let commit_ts = Timestamp::new(200, 0, 1);
        txn.commit(commit_ts);
        assert_eq!(txn.state, TransactionState::Committed);
        assert_eq!(txn.commit_ts, Some(commit_ts));
    }

    #[test]
    fn test_transaction_write_set() {
        let ts = Timestamp::new(100, 0, 1);
        let mut txn = Transaction::new(ts);

        let key = Key::from_path("/t1/db1/table1/row1/col1");
        let value = Value::new(b"test_value".to_vec());

        txn.add_write(key.clone(), value.clone());

        assert!(txn.has_written(&key));
        assert_eq!(txn.get_write(&key), Some(&value));
    }

    #[test]
    fn test_conflict_detection() {
        let mut mgr = TransactionManager::new();

        let ts1 = Timestamp::new(100, 0, 1);
        let mut txn1 = mgr.begin(ts1);

        let key = Key::from_path("/t1/db1/table1/row1/col1");
        let value = Value::new(b"value1".to_vec());
        txn1.add_write(key.clone(), value);
        mgr.update(txn1.clone());

        // Start another transaction that tries to write to the same key
        let ts2 = Timestamp::new(101, 0, 1);
        let txn2 = mgr.begin(ts2);

        let conflict = mgr.check_conflicts(&txn2, &key);
        assert!(matches!(
            conflict,
            ConflictResult::WriteWriteConflict { .. }
        ));
    }
}
