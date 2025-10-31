// Copyright 2025 VEGA Project
// Transaction Coordinator for distributed 2PC with Raft consensus

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::clock::HybridClock;
use crate::hlc::Timestamp;
use crate::storage::{Storage, StorageError};
use crate::transaction::{TransactionId, Write};

/// Transaction coordinator manages distributed transactions across Raft groups
pub struct TransactionCoordinator {
    /// Active transactions
    active_txns: Arc<RwLock<HashMap<TransactionId, TxnState>>>,

    /// Raft group manager for consensus
    /// Note: Will be added when vega-raft integration is complete
    // raft_groups: Arc<RaftGroupManager>,

    /// HLC for timestamp assignment
    clock: Arc<HybridClock>,

    /// MVCC storage for reading
    storage: Arc<dyn Storage>,

    /// Next transaction ID
    next_txn_id: Arc<RwLock<u64>>,
}

/// Transaction state in the coordinator
#[derive(Debug, Clone, PartialEq)]
pub enum TxnState {
    /// Prewrite phase: acquiring locks
    Prewriting {
        intents: Vec<WriteIntent>,
        start_ts: Timestamp,
    },

    /// Commit phase: waiting for consensus
    Committing {
        commit_ts: Timestamp,
        ranges: Vec<u64>, // GroupId placeholders
    },

    /// Successfully committed
    Committed {
        commit_ts: Timestamp,
    },

    /// Aborted/Rolled back
    Aborted {
        reason: String,
    },
}

/// Write intent during prewrite phase
#[derive(Debug, Clone, PartialEq)]
pub struct WriteIntent {
    /// Transaction ID
    pub txn_id: TransactionId,

    /// Transaction start timestamp
    pub start_ts: Timestamp,

    /// Writes in this intent
    pub writes: Vec<Write>,

    /// Lock type
    pub lock_type: LockType,
}

/// Lock type for write intents
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LockType {
    /// Exclusive write lock
    Write,

    /// Shared read lock (for read-only transactions)
    Read,
}

/// Coordinator errors
#[derive(Debug, thiserror::Error)]
pub enum CoordinatorError {
    #[error("Transaction not found: {0}")]
    TxnNotFound(TransactionId),

    #[error("Invalid transaction state: expected {expected:?}, got {actual:?}")]
    InvalidState {
        expected: String,
        actual: String,
    },

    #[error("Write conflict on key {key:?}: our_ts={our_ts:?}, their_ts={their_ts:?}")]
    WriteConflict {
        key: Vec<u8>,
        our_ts: Timestamp,
        their_ts: Timestamp,
    },

    #[error("Lock conflict on key {key:?}: locked by transaction {locked_by}")]
    LockConflict {
        key: Vec<u8>,
        locked_by: TransactionId,
    },

    #[error("Storage error: {0}")]
    Storage(#[from] StorageError),

    #[error("Raft error: {0}")]
    Raft(String),

    #[error("Timeout waiting for transaction {0}")]
    Timeout(TransactionId),
}

pub type Result<T> = std::result::Result<T, CoordinatorError>;

impl TransactionCoordinator {
    /// Create a new transaction coordinator
    pub fn new(
        clock: Arc<HybridClock>,
        storage: Arc<dyn Storage>,
    ) -> Self {
        Self {
            active_txns: Arc::new(RwLock::new(HashMap::new())),
            clock,
            storage,
            next_txn_id: Arc::new(RwLock::new(1)),
        }
    }

    /// Begin a new transaction
    pub async fn begin(&self) -> Result<TransactionId> {
        let mut next_id = self.next_txn_id.write().await;
        let txn_id = *next_id;
        *next_id += 1;

        // Initialize transaction state
        let start_ts = self.clock.now();
        self.active_txns.write().await.insert(
            txn_id,
            TxnState::Prewriting {
                intents: Vec::new(),
                start_ts,
            },
        );

        Ok(txn_id)
    }

    /// Prewrite phase: write intents and acquire locks
    pub async fn prewrite(
        &self,
        txn_id: TransactionId,
        writes: Vec<Write>,
    ) -> Result<()> {
        // Get transaction state
        let state = self.active_txns.read().await
            .get(&txn_id)
            .ok_or(CoordinatorError::TxnNotFound(txn_id))?
            .clone();

        let start_ts = match state {
            TxnState::Prewriting { start_ts, .. } => start_ts,
            _ => {
                return Err(CoordinatorError::InvalidState {
                    expected: "Prewriting".to_string(),
                    actual: format!("{:?}", state),
                });
            }
        };

        // Check for conflicts
        self.check_conflicts(txn_id, &writes, start_ts).await?;

        // TODO: Group writes by range
        // let by_range = self.partition_writes_by_range(writes)?;

        // TODO: Write intents to each Raft group
        // for (group_id, range_writes) in by_range {
        //     let intent = WriteIntent {
        //         txn_id,
        //         start_ts,
        //         writes: range_writes,
        //         lock_type: LockType::Write,
        //     };
        //
        //     self.raft_groups.propose(
        //         group_id,
        //         RaftEntry::Prewrite(intent),
        //     ).await?;
        // }

        // Update transaction state
        let intent = WriteIntent {
            txn_id,
            start_ts,
            writes,
            lock_type: LockType::Write,
        };

        self.active_txns.write().await.insert(
            txn_id,
            TxnState::Prewriting {
                intents: vec![intent],
                start_ts,
            },
        );

        Ok(())
    }

    /// Commit phase: assign timestamp and cleanup
    pub async fn commit(
        &self,
        txn_id: TransactionId,
    ) -> Result<Timestamp> {
        let commit_ts = self.clock.now();

        let state = self.active_txns.read().await
            .get(&txn_id)
            .ok_or(CoordinatorError::TxnNotFound(txn_id))?
            .clone();

        match state {
            TxnState::Prewriting { intents, .. } => {
                // TODO: Extract all affected ranges
                // let ranges: Vec<u64> = intents
                //     .iter()
                //     .flat_map(|i| i.writes.iter())
                //     .map(|w| self.range_for_key(&w.key))
                //     .collect();

                // TODO: Commit to each Raft group
                // for group_id in &ranges {
                //     self.raft_groups.propose(
                //         *group_id,
                //         RaftEntry::Commit {
                //             txn_id,
                //             commit_ts,
                //         },
                //     ).await?;
                // }

                // Update state
                self.active_txns.write().await.insert(
                    txn_id,
                    TxnState::Committed { commit_ts },
                );

                Ok(commit_ts)
            }
            _ => {
                Err(CoordinatorError::InvalidState {
                    expected: "Prewriting".to_string(),
                    actual: format!("{:?}", state),
                })
            }
        }
    }

    /// Abort a transaction
    pub async fn abort(
        &self,
        txn_id: TransactionId,
        reason: String,
    ) -> Result<()> {
        // TODO: Cleanup intents from Raft groups
        // TODO: Release locks

        self.active_txns.write().await.insert(
            txn_id,
            TxnState::Aborted { reason },
        );

        Ok(())
    }

    /// Get transaction state
    pub async fn get_state(&self, txn_id: TransactionId) -> Result<TxnState> {
        self.active_txns.read().await
            .get(&txn_id)
            .cloned()
            .ok_or(CoordinatorError::TxnNotFound(txn_id))
    }

    /// Check for write-write conflicts
    async fn check_conflicts(
        &self,
        txn_id: TransactionId,
        writes: &[Write],
        start_ts: Timestamp,
    ) -> Result<()> {
        for write in writes {
            // Read latest version from storage
            match self.storage.get(&write.key).await {
                Ok(Some(existing)) => {
                    // Parse MVCC key to get timestamp
                    // Format: user_key + timestamp
                    // For now, assume we can extract timestamp
                    // TODO: Implement proper MVCC key parsing

                    // Check if written after our start_ts
                    // if version.timestamp > start_ts {
                    //     return Err(CoordinatorError::WriteConflict {
                    //         key: write.key.clone(),
                    //         our_ts: start_ts,
                    //         their_ts: version.timestamp,
                    //     });
                    // }

                    // TODO: Check for uncommitted intents
                }
                Ok(None) => {
                    // Key doesn't exist, no conflict
                }
                Err(e) => {
                    return Err(CoordinatorError::Storage(e));
                }
            }
        }

        Ok(())
    }

    /// Get range ID for a given key
    /// TODO: Implement range routing logic
    #[allow(dead_code)]
    fn range_for_key(&self, _key: &[u8]) -> u64 {
        // Placeholder: single range for now
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemoryStorage;

    #[tokio::test]
    async fn test_begin_transaction() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();
        assert_eq!(txn_id, 1);

        let state = coordinator.get_state(txn_id).await.unwrap();
        assert!(matches!(state, TxnState::Prewriting { .. }));
    }

    #[tokio::test]
    async fn test_multiple_transactions() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn1 = coordinator.begin().await.unwrap();
        let txn2 = coordinator.begin().await.unwrap();

        assert_eq!(txn1, 1);
        assert_eq!(txn2, 2);
    }

    #[tokio::test]
    async fn test_prewrite_single_write() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        let writes = vec![Write {
            key: b"key1".to_vec(),
            value: Some(b"value1".to_vec()),
        }];

        coordinator.prewrite(txn_id, writes).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        match state {
            TxnState::Prewriting { intents, .. } => {
                assert_eq!(intents.len(), 1);
                assert_eq!(intents[0].txn_id, txn_id);
            }
            _ => panic!("Expected Prewriting state"),
        }
    }

    #[tokio::test]
    async fn test_commit_transaction() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        let writes = vec![Write {
            key: b"key1".to_vec(),
            value: Some(b"value1".to_vec()),
        }];

        coordinator.prewrite(txn_id, writes).await.unwrap();
        let commit_ts = coordinator.commit(txn_id).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        assert_eq!(state, TxnState::Committed { commit_ts });
    }

    #[tokio::test]
    async fn test_abort_transaction() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        coordinator.abort(txn_id, "User requested".to_string()).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        match state {
            TxnState::Aborted { reason } => {
                assert_eq!(reason, "User requested");
            }
            _ => panic!("Expected Aborted state"),
        }
    }

    #[tokio::test]
    async fn test_commit_without_prewrite() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        // Commit should succeed since begin() puts txn in Prewriting state
        // (though without any actual writes)
        let result = coordinator.commit(txn_id).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_transaction_not_found() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let result = coordinator.get_state(999).await;
        assert!(matches!(result, Err(CoordinatorError::TxnNotFound(999))));
    }
}
