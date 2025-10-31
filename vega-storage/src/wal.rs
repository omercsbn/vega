//! Write-Ahead Log (WAL) for durability
//!
//! Every write operation is first written to the WAL before being applied to the memtable.
//! This ensures durability in case of crashes.

use anyhow::{Context, Result};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write, BufReader, Read};
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use vega_core::mvcc::{MvccKey, Value};
use crc32fast::Hasher;

/// WAL entry type
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WalEntry {
    /// Put operation
    Put { key: MvccKey, value: Value },
    /// Delete operation
    Delete { key: MvccKey },
}

/// WAL record with checksum
#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalRecord {
    entry: WalEntry,
    checksum: u32,
}

impl WalRecord {
    fn new(entry: WalEntry) -> Self {
        let data = bincode::serialize(&entry).expect("Failed to serialize WAL entry");
        let checksum = Self::compute_checksum(&data);
        Self { entry, checksum }
    }

    fn compute_checksum(data: &[u8]) -> u32 {
        let mut hasher = Hasher::new();
        hasher.update(data);
        hasher.finalize()
    }

    fn verify(&self) -> bool {
        let data = bincode::serialize(&self.entry).expect("Failed to serialize WAL entry");
        Self::compute_checksum(&data) == self.checksum
    }
}

/// Write-Ahead Log
pub struct WriteAheadLog {
    file: BufWriter<File>,
    path: PathBuf,
    synced: bool,
}

impl WriteAheadLog {
    /// Create a new WAL at the given path
    pub fn create<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .context("Failed to create WAL file")?;

        Ok(Self {
            file: BufWriter::new(file),
            path,
            synced: false,
        })
    }

    /// Open an existing WAL
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new()
            .append(true)
            .open(&path)
            .context("Failed to open WAL file")?;

        Ok(Self {
            file: BufWriter::new(file),
            path,
            synced: false,
        })
    }

    /// Append a put operation to the WAL
    pub fn put(&mut self, key: MvccKey, value: Value) -> Result<()> {
        let entry = WalEntry::Put { key, value };
        self.write_entry(entry)
    }

    /// Append a delete operation to the WAL
    pub fn delete(&mut self, key: MvccKey) -> Result<()> {
        let entry = WalEntry::Delete { key };
        self.write_entry(entry)
    }

    /// Write an entry to the WAL
    fn write_entry(&mut self, entry: WalEntry) -> Result<()> {
        let record = WalRecord::new(entry);
        let data = bincode::serialize(&record).context("Failed to serialize WAL record")?;
        
        // Write length prefix
        let len = data.len() as u32;
        self.file.write_all(&len.to_le_bytes())?;
        
        // Write data
        self.file.write_all(&data)?;
        
        self.synced = false;
        Ok(())
    }

    /// Sync WAL to disk (fsync)
    pub fn sync(&mut self) -> Result<()> {
        if !self.synced {
            self.file.flush()?;
            self.file.get_mut().sync_all()?;
            self.synced = true;
        }
        Ok(())
    }

    /// Replay WAL and return all entries
    pub fn replay(&self) -> Result<Vec<WalEntry>> {
        let file = File::open(&self.path).context("Failed to open WAL for replay")?;
        let mut reader = BufReader::new(file);
        let mut entries = Vec::new();

        loop {
            // Read length prefix
            let mut len_buf = [0u8; 4];
            match reader.read_exact(&mut len_buf) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            }
            
            let len = u32::from_le_bytes(len_buf) as usize;
            
            // Read record
            let mut data = vec![0u8; len];
            reader.read_exact(&mut data)?;
            
            let record: WalRecord = bincode::deserialize(&data)
                .context("Failed to deserialize WAL record")?;
            
            // Verify checksum
            if !record.verify() {
                tracing::warn!("WAL record checksum mismatch, stopping replay");
                break;
            }
            
            entries.push(record.entry);
        }

        Ok(entries)
    }

    /// Truncate WAL (after successful flush to SSTable)
    pub fn truncate(&mut self) -> Result<()> {
        drop(std::mem::replace(&mut self.file, BufWriter::new(
            OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&self.path)?
        )));
        self.synced = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vega_core::hlc::Timestamp;
    use vega_core::mvcc::Key;

    #[test]
    fn test_wal_write_and_replay() {
        let dir = tempfile::tempdir().unwrap();
        let wal_path = dir.path().join("test.wal");

        // Write some entries
        {
            let mut wal = WriteAheadLog::create(&wal_path).unwrap();
            
            let key1 = MvccKey::new(
                Key::from_path("/t1/db1/table1/row1/col1"),
                Timestamp::new(100, 0, 1),
            );
            let value1 = Value::new(b"test_value_1".to_vec());
            wal.put(key1, value1).unwrap();

            let key2 = MvccKey::new(
                Key::from_path("/t1/db1/table1/row2/col1"),
                Timestamp::new(101, 0, 1),
            );
            let value2 = Value::new(b"test_value_2".to_vec());
            wal.put(key2, value2).unwrap();

            wal.sync().unwrap();
        }

        // Replay entries
        {
            let wal = WriteAheadLog::open(&wal_path).unwrap();
            let entries = wal.replay().unwrap();
            assert_eq!(entries.len(), 2);
        }
    }

    #[test]
    fn test_wal_truncate() {
        let dir = tempfile::tempdir().unwrap();
        let wal_path = dir.path().join("test_truncate.wal");

        let mut wal = WriteAheadLog::create(&wal_path).unwrap();
        
        let key = MvccKey::new(
            Key::from_path("/t1/db1/table1/row1/col1"),
            Timestamp::new(100, 0, 1),
        );
        let value = Value::new(b"test".to_vec());
        wal.put(key, value).unwrap();
        wal.sync().unwrap();

        wal.truncate().unwrap();

        let entries = wal.replay().unwrap();
        assert_eq!(entries.len(), 0);
    }
}
