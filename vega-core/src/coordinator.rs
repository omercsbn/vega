// Copyright 2025 VEGA Project
// Transaction Coordinator for distributed 2PC with Raft consensus

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::clock::HybridClock;
use crate::hlc::Timestamp;
use crate::storage::{Storage, StorageError};
use crate::transaction::{TransactionId, Write};

// Raft integration types (will be replaced with actual vega-raft types)
pub type GroupId = u64;

/// Mock Raft group manager trait for now
#[async_trait::async_trait]
pub trait RaftGroupManager: Send + Sync {
    async fn propose(&self, group_id: GroupId, data: Vec<u8>) -> std::result::Result<(), String>;
}

/// Range router for mapping keys to Raft groups
pub struct RangeRouter {
    /// Range boundaries (key → group_id mapping)
    ranges: Arc<RwLock<Vec<(Vec<u8>, GroupId)>>>,
}

impl RangeRouter {
    /// Create a new range router
    pub fn new() -> Self {
        Self {
            ranges: Arc::new(RwLock::new(vec![
                // Default: single range covering all keys
                (vec![], 1),
            ])),
        }
    }

    /// Get range ID for a given key
    pub async fn range_for_key(&self, key: &[u8]) -> GroupId {
        let ranges = self.ranges.read().await;
        
        // Find the first range whose start key is <= key
        for (start_key, group_id) in ranges.iter().rev() {
            if key >= start_key.as_slice() {
                return *group_id;
            }
        }
        
        // Default to first range
        ranges.first().map(|(_, id)| *id).unwrap_or(1)
    }

    /// Add a new range split
    pub async fn add_range(&self, start_key: Vec<u8>, group_id: GroupId) {
        let mut ranges = self.ranges.write().await;
        ranges.push((start_key, group_id));
        ranges.sort_by(|a, b| a.0.cmp(&b.0));
    }
}

impl Default for RangeRouter {
    fn default() -> Self {
        Self::new()
    }
}

/// Transaction coordinator manages distributed transactions across Raft groups
pub struct TransactionCoordinator {
    /// Active transactions
    active_txns: Arc<RwLock<HashMap<TransactionId, TxnState>>>,

    /// Raft group manager for consensus
    raft_groups: Option<Arc<dyn RaftGroupManager>>,

    /// Range router for key → group mapping
    router: Arc<RangeRouter>,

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
            raft_groups: None,
            router: Arc::new(RangeRouter::new()),
            clock,
            storage,
            next_txn_id: Arc::new(RwLock::new(1)),
        }
    }

    /// Create a new transaction coordinator with Raft integration
    pub fn with_raft(
        clock: Arc<HybridClock>,
        storage: Arc<dyn Storage>,
        raft_groups: Arc<dyn RaftGroupManager>,
    ) -> Self {
        Self {
            active_txns: Arc::new(RwLock::new(HashMap::new())),
            raft_groups: Some(raft_groups),
            router: Arc::new(RangeRouter::new()),
            clock,
            storage,
            next_txn_id: Arc::new(RwLock::new(1)),
        }
    }

    /// Get the range router
    pub fn router(&self) -> Arc<RangeRouter> {
        Arc::clone(&self.router)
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

        // Group writes by range
        let by_range = self.partition_writes_by_range(writes).await?;

        // Write intents to each Raft group
        if let Some(ref raft_groups) = self.raft_groups {
            for (group_id, range_writes) in &by_range {
                let intent = WriteIntent {
                    txn_id,
                    start_ts,
                    writes: range_writes.clone(),
                    lock_type: LockType::Write,
                };

                // Serialize intent for Raft log
                // TODO: Use proper RaftEntry::Prewrite serialization
                let data = format!("prewrite:{}:{:?}", txn_id, intent).into_bytes();
                
                raft_groups.propose(*group_id, data).await
                    .map_err(CoordinatorError::Raft)?;
            }
        }

        // Update transaction state with all intents
        let all_intents: Vec<WriteIntent> = by_range.into_iter()
            .map(|(_, writes)| WriteIntent {
                txn_id,
                start_ts,
                writes,
                lock_type: LockType::Write,
            })
            .collect();

        self.active_txns.write().await.insert(
            txn_id,
            TxnState::Prewriting {
                intents: all_intents,
                start_ts,
            },
        );

        Ok(())
    }

    /// Partition writes by range
    async fn partition_writes_by_range(
        &self,
        writes: Vec<Write>,
    ) -> Result<HashMap<GroupId, Vec<Write>>> {
        let mut by_range: HashMap<GroupId, Vec<Write>> = HashMap::new();

        for write in writes {
            let group_id = self.router.range_for_key(&write.key).await;
            by_range.entry(group_id).or_insert_with(Vec::new).push(write);
        }

        Ok(by_range)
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
            TxnState::Prewriting { ref intents, .. } => {
                // Extract all affected ranges
                let mut ranges = Vec::new();
                for intent in intents {
                    for write in &intent.writes {
                        let group_id = self.router.range_for_key(&write.key).await;
                        if !ranges.contains(&group_id) {
                            ranges.push(group_id);
                        }
                    }
                }

                // Commit to each Raft group
                if let Some(ref raft_groups) = self.raft_groups {
                    for group_id in &ranges {
                        // TODO: Use proper RaftEntry::Commit serialization
                        let data = format!("commit:{}:{:?}", txn_id, commit_ts).into_bytes();
                        
                        raft_groups.propose(*group_id, data).await
                            .map_err(CoordinatorError::Raft)?;
                    }
                }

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
        _txn_id: TransactionId,
        writes: &[Write],
        _start_ts: Timestamp,
    ) -> Result<()> {
        for write in writes {
            // Read latest version from storage
            match self.storage.get(&write.key).await {
                Ok(Some(_existing)) => {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemoryStorage;

    /// Mock Raft group manager for testing
    struct MockRaftGroupManager {
        proposals: Arc<RwLock<Vec<(GroupId, Vec<u8>)>>>,
    }

    impl MockRaftGroupManager {
        fn new() -> Self {
            Self {
                proposals: Arc::new(RwLock::new(Vec::new())),
            }
        }

        async fn get_proposals(&self) -> Vec<(GroupId, Vec<u8>)> {
            self.proposals.read().await.clone()
        }
    }

    #[async_trait::async_trait]
    impl RaftGroupManager for MockRaftGroupManager {
        async fn propose(&self, group_id: GroupId, data: Vec<u8>) -> std::result::Result<(), String> {
            self.proposals.write().await.push((group_id, data));
            Ok(())
        }
    }

    #[tokio::test]
    async fn test_range_router_single_range() {
        let router = RangeRouter::new();
        
        let group1 = router.range_for_key(b"aaa").await;
        let group2 = router.range_for_key(b"zzz").await;
        
        assert_eq!(group1, group2); // All keys in same range
        assert_eq!(group1, 1);
    }

    #[tokio::test]
    async fn test_range_router_multiple_ranges() {
        let router = RangeRouter::new();
        
        // Add range splits: [, "m") -> 1, ["m", ) -> 2
        router.add_range(b"m".to_vec(), 2).await;
        
        let group1 = router.range_for_key(b"aaa").await;
        let group2 = router.range_for_key(b"zzz").await;
        
        assert_eq!(group1, 1); // "aaa" < "m"
        assert_eq!(group2, 2); // "zzz" >= "m"
    }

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
    async fn test_prewrite_with_raft() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let mock_raft = Arc::new(MockRaftGroupManager::new());
        
        let coordinator = TransactionCoordinator::with_raft(
            clock,
            storage,
            mock_raft.clone(),
        );

        let txn_id = coordinator.begin().await.unwrap();

        let writes = vec![Write {
            key: b"key1".to_vec(),
            value: Some(b"value1".to_vec()),
        }];

        coordinator.prewrite(txn_id, writes).await.unwrap();

        // Verify Raft proposal was made
        let proposals = mock_raft.get_proposals().await;
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].0, 1); // Group ID 1
    }

    #[tokio::test]
    async fn test_commit_with_raft() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let mock_raft = Arc::new(MockRaftGroupManager::new());
        
        let coordinator = TransactionCoordinator::with_raft(
            clock,
            storage,
            mock_raft.clone(),
        );

        let txn_id = coordinator.begin().await.unwrap();

        let writes = vec![Write {
            key: b"key1".to_vec(),
            value: Some(b"value1".to_vec()),
        }];

        coordinator.prewrite(txn_id, writes).await.unwrap();
        coordinator.commit(txn_id).await.unwrap();

        // Verify Raft proposals: 1 prewrite + 1 commit
        let proposals = mock_raft.get_proposals().await;
        assert_eq!(proposals.len(), 2);
    }

    #[tokio::test]
    async fn test_cross_range_transaction() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let mock_raft = Arc::new(MockRaftGroupManager::new());
        
        let coordinator = TransactionCoordinator::with_raft(
            clock,
            storage,
            mock_raft.clone(),
        );

        // Setup multi-range: [, "m") -> 1, ["m", ) -> 2
        coordinator.router().add_range(b"m".to_vec(), 2).await;

        let txn_id = coordinator.begin().await.unwrap();

        // Writes to different ranges
        let writes = vec![
            Write {
                key: b"aaa".to_vec(), // Range 1
                value: Some(b"value1".to_vec()),
            },
            Write {
                key: b"zzz".to_vec(), // Range 2
                value: Some(b"value2".to_vec()),
            },
        ];

        coordinator.prewrite(txn_id, writes).await.unwrap();
        coordinator.commit(txn_id).await.unwrap();

        // Verify proposals to both ranges
        let proposals = mock_raft.get_proposals().await;
        assert_eq!(proposals.len(), 4); // 2 prewrite + 2 commit
        
        // Check both ranges received proposals
        let group_ids: Vec<_> = proposals.iter().map(|(id, _)| *id).collect();
        assert!(group_ids.contains(&1));
        assert!(group_ids.contains(&2));
    }

    #[tokio::test]
    async fn test_concurrent_transactions_no_conflict() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = Arc::new(TransactionCoordinator::new(clock, storage));

        // Two transactions on different keys (no conflict)
        let coord1 = Arc::clone(&coordinator);
        let coord2 = Arc::clone(&coordinator);

        let handle1 = tokio::spawn(async move {
            let txn_id = coord1.begin().await.unwrap();
            let writes = vec![Write {
                key: b"key1".to_vec(),
                value: Some(b"value1".to_vec()),
            }];
            coord1.prewrite(txn_id, writes).await.unwrap();
            coord1.commit(txn_id).await.unwrap();
            txn_id
        });

        let handle2 = tokio::spawn(async move {
            let txn_id = coord2.begin().await.unwrap();
            let writes = vec![Write {
                key: b"key2".to_vec(),
                value: Some(b"value2".to_vec()),
            }];
            coord2.prewrite(txn_id, writes).await.unwrap();
            coord2.commit(txn_id).await.unwrap();
            txn_id
        });

        let txn1 = handle1.await.unwrap();
        let txn2 = handle2.await.unwrap();

        // Both transactions should succeed
        let state1 = coordinator.get_state(txn1).await.unwrap();
        let state2 = coordinator.get_state(txn2).await.unwrap();

        assert!(matches!(state1, TxnState::Committed { .. }));
        assert!(matches!(state2, TxnState::Committed { .. }));
    }

    #[tokio::test]
    async fn test_abort_clears_state() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        let writes = vec![Write {
            key: b"key1".to_vec(),
            value: Some(b"value1".to_vec()),
        }];

        coordinator.prewrite(txn_id, writes).await.unwrap();
        
        // Abort should work even after prewrite
        coordinator.abort(txn_id, "Test abort".to_string()).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        assert!(matches!(state, TxnState::Aborted { .. }));
    }

    #[tokio::test]
    async fn test_transaction_id_increment() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn1 = coordinator.begin().await.unwrap();
        let txn2 = coordinator.begin().await.unwrap();
        let txn3 = coordinator.begin().await.unwrap();

        assert_eq!(txn1, 1);
        assert_eq!(txn2, 2);
        assert_eq!(txn3, 3);
    }

    #[tokio::test]
    async fn test_multiple_writes_same_transaction() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let mock_raft = Arc::new(MockRaftGroupManager::new());
        
        let coordinator = TransactionCoordinator::with_raft(
            clock,
            storage,
            mock_raft.clone(),
        );

        let txn_id = coordinator.begin().await.unwrap();

        // Multiple writes in one transaction
        let writes = vec![
            Write {
                key: b"key1".to_vec(),
                value: Some(b"value1".to_vec()),
            },
            Write {
                key: b"key2".to_vec(),
                value: Some(b"value2".to_vec()),
            },
            Write {
                key: b"key3".to_vec(),
                value: Some(b"value3".to_vec()),
            },
        ];

        coordinator.prewrite(txn_id, writes).await.unwrap();
        coordinator.commit(txn_id).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        assert!(matches!(state, TxnState::Committed { .. }));
    }

    #[tokio::test]
    async fn test_empty_write_set() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        // Empty write set should succeed
        let writes = vec![];
        coordinator.prewrite(txn_id, writes).await.unwrap();
        coordinator.commit(txn_id).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        assert!(matches!(state, TxnState::Committed { .. }));
    }

    #[tokio::test]
    async fn test_delete_operation() {
        let clock = Arc::new(HybridClock::new(1));
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let coordinator = TransactionCoordinator::new(clock, storage);

        let txn_id = coordinator.begin().await.unwrap();

        // Delete is represented as None value
        let writes = vec![Write {
            key: b"key1".to_vec(),
            value: None, // Delete
        }];

        coordinator.prewrite(txn_id, writes).await.unwrap();
        coordinator.commit(txn_id).await.unwrap();

        let state = coordinator.get_state(txn_id).await.unwrap();
        assert!(matches!(state, TxnState::Committed { .. }));
    }
}
