//! Main storage engine combining WAL, memtable, and SSTables

use crate::{memtable::MemTable, sstable::SSTable, wal::WriteAheadLog, compaction::CompactionManager};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use parking_lot::RwLock;
use vega_core::mvcc::{MvccKey, Value, Key};
use vega_core::hlc::Timestamp;

/// Storage engine configuration
#[derive(Debug, Clone)]
pub struct StorageConfig {
    /// Data directory
    pub data_dir: PathBuf,
    /// Memtable capacity in bytes
    pub memtable_capacity: usize,
    /// WAL sync on every write
    pub wal_sync: bool,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("./data"),
            memtable_capacity: 64 * 1024 * 1024, // 64MB
            wal_sync: true,
        }
    }
}

/// Main storage engine
pub struct StorageEngine {
    config: StorageConfig,
    memtable: Arc<MemTable>,
    wal: Arc<RwLock<WriteAheadLog>>,
    sstables: Arc<RwLock<Vec<Arc<SSTable>>>>,
    compaction: Arc<CompactionManager>,
}

impl StorageEngine {
    /// Create a new storage engine
    pub fn new(config: StorageConfig) -> Result<Self> {
        // Create data directory
        std::fs::create_dir_all(&config.data_dir)
            .context("Failed to create data directory")?;

        // Create WAL
        let wal_path = config.data_dir.join("wal.log");
        let wal = WriteAheadLog::create(wal_path)?;

        // Create memtable
        let memtable = MemTable::new(config.memtable_capacity);

        // Load existing SSTables
        let sstables = Self::load_sstables(&config.data_dir)?;

        Ok(Self {
            config,
            memtable: Arc::new(memtable),
            wal: Arc::new(RwLock::new(wal)),
            sstables: Arc::new(RwLock::new(sstables)),
            compaction: Arc::new(CompactionManager::default()),
        })
    }

    /// Open an existing storage engine
    pub fn open(config: StorageConfig) -> Result<Self> {
        let wal_path = config.data_dir.join("wal.log");
        let mut wal = if wal_path.exists() {
            WriteAheadLog::open(&wal_path)?
        } else {
            WriteAheadLog::create(&wal_path)?
        };

        let memtable = MemTable::new(config.memtable_capacity);

        // Replay WAL into memtable
        let entries = wal.replay()?;
        for entry in entries {
            match entry {
                crate::wal::WalEntry::Put { key, value } => {
                    memtable.put(key, value);
                }
                crate::wal::WalEntry::Delete { key } => {
                    memtable.put(key, Value::tombstone());
                }
            }
        }

        // Load SSTables
        let sstables = Self::load_sstables(&config.data_dir)?;

        Ok(Self {
            config,
            memtable: Arc::new(memtable),
            wal: Arc::new(RwLock::new(wal)),
            sstables: Arc::new(RwLock::new(sstables)),
            compaction: Arc::new(CompactionManager::default()),
        })
    }

    /// Put a key-value pair
    pub fn put(&self, key: MvccKey, value: Value) -> Result<()> {
        // Write to WAL first
        {
            let mut wal = self.wal.write();
            wal.put(key.clone(), value.clone())?;
            if self.config.wal_sync {
                wal.sync()?;
            }
        }

        // Write to memtable
        if !self.memtable.put(key, value) {
            // Memtable is full, flush to SSTable
            self.flush()?;
        }

        Ok(())
    }

    /// Get a value by exact key
    pub fn get(&self, key: &MvccKey) -> Result<Option<Value>> {
        // Check memtable first
        if let Some(value) = self.memtable.get(key) {
            return Ok(Some(value));
        }

        // Check SSTables (newest first)
        let sstables = self.sstables.read();
        for sstable in sstables.iter().rev() {
            for i in 0..sstable.len() {
                if let Some((sst_key, value)) = sstable.get_by_index(i)? {
                    if sst_key == *key {
                        return Ok(Some(value));
                    }
                }
            }
        }

        Ok(None)
    }

    /// Get the latest version of a key at a given timestamp
    pub fn get_latest(&self, key: &Key, timestamp: Timestamp) -> Result<Option<Value>> {
        // Check memtable first
        if let Some((_mvcc_key, value)) = self.memtable.get_latest(key, timestamp) {
            if !value.is_deleted() {
                return Ok(Some(value));
            }
        }

        // Check SSTables
        let sstables = self.sstables.read();
        for sstable in sstables.iter().rev() {
            for i in 0..sstable.len() {
                if let Some((sst_key, value)) = sstable.get_by_index(i)? {
                    if sst_key.key == *key && sst_key.version <= timestamp {
                        if !value.is_deleted() {
                            return Ok(Some(value));
                        }
                    }
                }
            }
        }

        Ok(None)
    }

    /// Flush memtable to SSTable
    pub fn flush(&self) -> Result<()> {
        let entries = self.memtable.entries();
        if entries.is_empty() {
            return Ok(());
        }

        // Generate SSTable filename
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let sstable_path = self.config.data_dir.join(format!("sst_{}.sst", timestamp));

        // Write SSTable
        let sstable = SSTable::write(&sstable_path, entries)?;

        // Add to SSTables list
        self.sstables.write().push(Arc::new(sstable));

        // Clear memtable and truncate WAL
        self.memtable.clear();
        self.wal.write().truncate()?;

        tracing::info!("Flushed memtable to SSTable: {:?}", sstable_path);

        Ok(())
    }

    /// Load existing SSTables from directory
    fn load_sstables(data_dir: &Path) -> Result<Vec<Arc<SSTable>>> {
        let mut sstables = Vec::new();

        if !data_dir.exists() {
            return Ok(sstables);
        }

        for entry in std::fs::read_dir(data_dir)? {
            let entry = entry?;
            let path = entry.path();
            
            if path.extension().and_then(|s| s.to_str()) == Some("sst") {
                let sstable = SSTable::open(&path)?;
                sstables.push(Arc::new(sstable));
            }
        }

        // Sort by filename (timestamp)
        sstables.sort_by_key(|sst| sst.path().to_path_buf());

        Ok(sstables)
    }

    /// Get statistics
    pub fn stats(&self) -> EngineStats {
        let sstables = self.sstables.read();
        EngineStats {
            memtable_size: self.memtable.size(),
            memtable_entries: self.memtable.len(),
            num_sstables: sstables.len(),
            total_entries: self.memtable.len() + sstables.iter().map(|s| s.len()).sum::<usize>(),
        }
    }
}

/// Engine statistics
#[derive(Debug, Clone)]
pub struct EngineStats {
    pub memtable_size: usize,
    pub memtable_entries: usize,
    pub num_sstables: usize,
    pub total_entries: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use vega_core::hlc::Timestamp;

    #[test]
    fn test_storage_engine_put_get() {
        let dir = tempfile::tempdir().unwrap();
        let config = StorageConfig {
            data_dir: dir.path().to_path_buf(),
            ..Default::default()
        };

        let engine = StorageEngine::new(config).unwrap();

        let key = MvccKey::new(
            Key::from_path("/t1/db1/table1/row1/col1"),
            Timestamp::new(100, 0, 1),
        );
        let value = Value::new(b"test_value".to_vec());

        engine.put(key.clone(), value.clone()).unwrap();

        let retrieved = engine.get(&key).unwrap();
        assert_eq!(retrieved, Some(value));
    }

    #[test]
    fn test_storage_engine_flush() {
        let dir = tempfile::tempdir().unwrap();
        let config = StorageConfig {
            data_dir: dir.path().to_path_buf(),
            memtable_capacity: 1024, // Small capacity to trigger flush
            ..Default::default()
        };

        let engine = StorageEngine::new(config).unwrap();

        // Write many entries to trigger flush
        for i in 0..100 {
            let key = MvccKey::new(
                Key::from_path(&format!("/t1/db1/table1/row{}/col1", i)),
                Timestamp::new(100 + i as u64, 0, 1),
            );
            let value = Value::new(b"test_value_with_some_data".to_vec());
            engine.put(key, value).unwrap();
        }

        let stats = engine.stats();
        assert!(stats.num_sstables > 0);
    }
}
