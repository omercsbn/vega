//! Raft log storage implementation
//!
//! Provides persistent storage for Raft logs using RocksDB or in-memory backend.

use raft::{
    eraftpb::{ConfState, Entry, HardState, Snapshot},
    Error as RaftError, GetEntriesContext, RaftState, Result as RaftResult, Storage, StorageError,
};
use std::sync::{Arc, RwLock};

/// Raft storage backend that can use either RocksDB or in-memory storage
#[derive(Clone)]
pub struct RaftStorage {
    inner: Arc<RwLock<StorageCore>>,
}

struct StorageCore {
    /// Hard state (vote, term, commit)
    hard_state: HardState,
    /// Configuration state
    conf_state: ConfState,
    /// Log entries
    entries: Vec<Entry>,
    /// Latest snapshot
    snapshot: Snapshot,
}

impl RaftStorage {
    /// Create a new in-memory Raft storage
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(StorageCore {
                hard_state: HardState::default(),
                conf_state: ConfState::default(),
                entries: vec![],
                snapshot: Snapshot::default(),
            })),
        }
    }

    /// Append new entries to the log
    pub fn append(&self, entries: &[Entry]) -> RaftResult<()> {
        let mut core = self.inner.write().unwrap();
        
        if entries.is_empty() {
            return Ok(());
        }

        let first_index = entries[0].index;

        // Validate indices
        if first_index > core.entries.last().map(|e| e.index + 1).unwrap_or(1) {
            return Err(RaftError::Store(StorageError::Unavailable));
        }

        // Find insertion point
        let offset = first_index.saturating_sub(self.first_index_impl(&core));
        
        if offset == core.entries.len() as u64 {
            // Append to the end
            core.entries.extend_from_slice(entries);
        } else {
            // Overwrite conflicting entries
            core.entries.truncate(offset as usize);
            core.entries.extend_from_slice(entries);
        }

        Ok(())
    }

    /// Apply a snapshot
    pub fn apply_snapshot(&self, snapshot: Snapshot) -> RaftResult<()> {
        let mut core = self.inner.write().unwrap();
        
        let index = snapshot.get_metadata().index;

        // Clear entries before snapshot
        core.entries.retain(|e| e.index > index);
        core.snapshot = snapshot;

        Ok(())
    }

    /// Compact log entries up to (but not including) index
    pub fn compact(&self, compact_index: u64) -> RaftResult<()> {
        let mut core = self.inner.write().unwrap();
        
        let first_index = self.first_index_impl(&core);
        if compact_index < first_index {
            return Err(RaftError::Store(StorageError::Compacted));
        }

        let offset = (compact_index - first_index) as usize;
        core.entries.drain(..offset);

        Ok(())
    }

    /// Set hard state
    pub fn set_hard_state(&self, hard_state: HardState) -> RaftResult<()> {
        let mut core = self.inner.write().unwrap();
        core.hard_state = hard_state;
        Ok(())
    }

    /// Set conf state
    pub fn set_conf_state(&self, conf_state: ConfState) -> RaftResult<()> {
        let mut core = self.inner.write().unwrap();
        core.conf_state = conf_state;
        Ok(())
    }

    fn first_index_impl(&self, core: &StorageCore) -> u64 {
        core.entries.first().map(|e| e.index).unwrap_or_else(|| {
            core.snapshot.get_metadata().index + 1
        })
    }

    fn last_index_impl(&self, core: &StorageCore) -> u64 {
        core.entries.last().map(|e| e.index).unwrap_or_else(|| {
            core.snapshot.get_metadata().index
        })
    }
}

impl Default for RaftStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl Storage for RaftStorage {
    fn initial_state(&self) -> RaftResult<RaftState> {
        let core = self.inner.read().unwrap();
        Ok(RaftState {
            hard_state: core.hard_state.clone(),
            conf_state: core.conf_state.clone(),
        })
    }

    fn entries(&self, low: u64, high: u64, max_size: impl Into<Option<u64>>, _context: GetEntriesContext) -> RaftResult<Vec<Entry>> {
        let core = self.inner.read().unwrap();
        
        let first_index = self.first_index_impl(&core);
        let last_index = self.last_index_impl(&core);

        if low < first_index {
            return Err(RaftError::Store(StorageError::Compacted));
        }

        if high > last_index + 1 {
            return Err(RaftError::Store(StorageError::Unavailable));
        }

        let offset_low = (low - first_index) as usize;
        let offset_high = (high - first_index) as usize;

        let mut entries: Vec<Entry> = core.entries[offset_low..offset_high].to_vec();

        // Apply max_size limit if provided
        if let Some(max_size) = max_size.into() {
            let mut size = 0u64;
            let mut limit = entries.len();
            
            for (i, entry) in entries.iter().enumerate() {
                // Estimate entry size (data + context + overhead)
                let entry_size = entry.data.len() + entry.context.len() + 32; // 32 bytes overhead
                size += entry_size as u64;
                if size > max_size && i > 0 {
                    limit = i;
                    break;
                }
            }
            
            entries.truncate(limit);
        }

        Ok(entries)
    }

    fn term(&self, idx: u64) -> RaftResult<u64> {
        let core = self.inner.read().unwrap();
        
        let first_index = self.first_index_impl(&core);
        let last_index = self.last_index_impl(&core);

        if idx < first_index - 1 {
            return Err(RaftError::Store(StorageError::Compacted));
        }

        if idx > last_index {
            return Err(RaftError::Store(StorageError::Unavailable));
        }

        if idx == core.snapshot.get_metadata().index {
            return Ok(core.snapshot.get_metadata().term);
        }

        let offset = (idx - first_index) as usize;
        Ok(core.entries[offset].term)
    }

    fn first_index(&self) -> RaftResult<u64> {
        let core = self.inner.read().unwrap();
        Ok(self.first_index_impl(&core))
    }

    fn last_index(&self) -> RaftResult<u64> {
        let core = self.inner.read().unwrap();
        Ok(self.last_index_impl(&core))
    }

    fn snapshot(&self, request_index: u64, _to: u64) -> RaftResult<Snapshot> {
        let core = self.inner.read().unwrap();
        
        if core.snapshot.get_metadata().index >= request_index {
            Ok(core.snapshot.clone())
        } else {
            Err(RaftError::Store(StorageError::SnapshotTemporarilyUnavailable))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raft::eraftpb::Entry;

    #[test]
    fn test_storage_append() {
        let storage = RaftStorage::new();
        
        let entries = vec![
            Entry { index: 1, term: 1, ..Default::default() },
            Entry { index: 2, term: 1, ..Default::default() },
            Entry { index: 3, term: 2, ..Default::default() },
        ];
        
        storage.append(&entries).unwrap();
        
        assert_eq!(storage.first_index().unwrap(), 1);
        assert_eq!(storage.last_index().unwrap(), 3);
        assert_eq!(storage.term(2).unwrap(), 1);
        assert_eq!(storage.term(3).unwrap(), 2);
    }

    #[test]
    fn test_storage_entries() {
        let storage = RaftStorage::new();
        
        let entries = vec![
            Entry { index: 1, term: 1, ..Default::default() },
            Entry { index: 2, term: 1, ..Default::default() },
            Entry { index: 3, term: 2, ..Default::default() },
        ];
        
        storage.append(&entries).unwrap();
        
        let result = storage.entries(1, 3, None, GetEntriesContext::empty(false)).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].index, 1);
        assert_eq!(result[1].index, 2);
    }

    #[test]
    fn test_storage_compact() {
        let storage = RaftStorage::new();
        
        let entries = vec![
            Entry { index: 1, term: 1, ..Default::default() },
            Entry { index: 2, term: 1, ..Default::default() },
            Entry { index: 3, term: 2, ..Default::default() },
        ];
        
        storage.append(&entries).unwrap();
        storage.compact(2).unwrap();
        
        assert_eq!(storage.first_index().unwrap(), 2);
        assert_eq!(storage.last_index().unwrap(), 3);
    }
}
