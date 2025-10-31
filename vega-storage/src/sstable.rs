//! SSTable (Sorted String Table) implementation

use anyhow::{Context, Result};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use vega_core::mvcc::{MvccKey, Value};
use crc32fast::Hasher;

/// SSTable format:
/// [Entry1][Entry2]...[EntryN][Index][Footer]
///
/// Entry: [KeyLen(4)][Key][ValueLen(4)][Value][Checksum(4)]
/// Index: [Offset1(8)][Offset2(8)]...[OffsetN(8)]
/// Footer: [IndexOffset(8)][NumEntries(8)][MagicNumber(8)]

const MAGIC_NUMBER: u64 = 0x5645474153535441; // "VEGASSTA" in hex

/// SSTable reader
pub struct SSTable {
    path: PathBuf,
    num_entries: usize,
    index: Vec<u64>, // Offsets of each entry
}

impl SSTable {
    /// Write a new SSTable from entries
    pub fn write<P: AsRef<Path>>(path: P, entries: Vec<(MvccKey, Value)>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::create(&path).context("Failed to create SSTable file")?;
        let mut writer = BufWriter::new(file);
        
        let mut offsets = Vec::new();
        let mut current_offset = 0u64;

        // Write entries
        for (key, value) in &entries {
            offsets.push(current_offset);
            
            let key_bytes = key.encode();
            let value_bytes = value.encode();
            
            // Compute checksum
            let mut hasher = Hasher::new();
            hasher.update(&key_bytes);
            hasher.update(&value_bytes);
            let checksum = hasher.finalize();
            
            // Write entry
            writer.write_all(&(key_bytes.len() as u32).to_le_bytes())?;
            writer.write_all(&key_bytes)?;
            writer.write_all(&(value_bytes.len() as u32).to_le_bytes())?;
            writer.write_all(&value_bytes)?;
            writer.write_all(&checksum.to_le_bytes())?;
            
            current_offset += 4 + key_bytes.len() as u64 + 4 + value_bytes.len() as u64 + 4;
        }

        let index_offset = current_offset;

        // Write index (offsets)
        for offset in &offsets {
            writer.write_all(&offset.to_le_bytes())?;
        }

        // Write footer
        writer.write_all(&index_offset.to_le_bytes())?;
        writer.write_all(&(entries.len() as u64).to_le_bytes())?;
        writer.write_all(&MAGIC_NUMBER.to_le_bytes())?;

        writer.flush()?;

        Ok(Self {
            path,
            num_entries: entries.len(),
            index: offsets,
        })
    }

    /// Open an existing SSTable
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path).context("Failed to open SSTable")?;
        let mut reader = BufReader::new(file);
        
        // Read footer (last 24 bytes)
        let file_size = std::fs::metadata(&path)?.len();
        let mut footer = [0u8; 24];
        
        let mut file = File::open(&path)?;
        use std::io::Seek;
        file.seek(std::io::SeekFrom::End(-24))?;
        file.read_exact(&mut footer)?;
        
        let index_offset = u64::from_le_bytes(footer[0..8].try_into().unwrap());
        let num_entries = u64::from_le_bytes(footer[8..16].try_into().unwrap()) as usize;
        let magic = u64::from_le_bytes(footer[16..24].try_into().unwrap());
        
        if magic != MAGIC_NUMBER {
            anyhow::bail!("Invalid SSTable magic number");
        }

        // Read index
        file.seek(std::io::SeekFrom::Start(index_offset))?;
        let mut index = Vec::with_capacity(num_entries);
        for _ in 0..num_entries {
            let mut offset_bytes = [0u8; 8];
            file.read_exact(&mut offset_bytes)?;
            index.push(u64::from_le_bytes(offset_bytes));
        }

        Ok(Self {
            path,
            num_entries,
            index,
        })
    }

    /// Get an entry by index
    pub fn get_by_index(&self, index: usize) -> Result<Option<(MvccKey, Value)>> {
        if index >= self.num_entries {
            return Ok(None);
        }

        let offset = self.index[index];
        let mut file = File::open(&self.path)?;
        
        use std::io::Seek;
        file.seek(std::io::SeekFrom::Start(offset))?;
        
        // Read key length
        let mut key_len_bytes = [0u8; 4];
        file.read_exact(&mut key_len_bytes)?;
        let key_len = u32::from_le_bytes(key_len_bytes) as usize;
        
        // Read key
        let mut key_bytes = vec![0u8; key_len];
        file.read_exact(&mut key_bytes)?;
        
        // Read value length
        let mut value_len_bytes = [0u8; 4];
        file.read_exact(&mut value_len_bytes)?;
        let value_len = u32::from_le_bytes(value_len_bytes) as usize;
        
        // Read value
        let mut value_bytes = vec![0u8; value_len];
        file.read_exact(&mut value_bytes)?;
        
        // Read and verify checksum
        let mut checksum_bytes = [0u8; 4];
        file.read_exact(&mut checksum_bytes)?;
        let stored_checksum = u32::from_le_bytes(checksum_bytes);
        
        let mut hasher = Hasher::new();
        hasher.update(&key_bytes);
        hasher.update(&value_bytes);
        let computed_checksum = hasher.finalize();
        
        if stored_checksum != computed_checksum {
            anyhow::bail!("Checksum mismatch in SSTable entry");
        }
        
        let key = MvccKey::decode(&key_bytes)?;
        let value = Value::decode(&value_bytes)?;
        
        Ok(Some((key, value)))
    }

    /// Scan all entries
    pub fn scan(&self) -> Result<Vec<(MvccKey, Value)>> {
        let mut entries = Vec::with_capacity(self.num_entries);
        for i in 0..self.num_entries {
            if let Some(entry) = self.get_by_index(i)? {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    /// Get number of entries
    pub fn len(&self) -> usize {
        self.num_entries
    }

    /// Check if SSTable is empty
    pub fn is_empty(&self) -> bool {
        self.num_entries == 0
    }

    /// Get file path
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Delete the SSTable file
    pub fn delete(self) -> Result<()> {
        std::fs::remove_file(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vega_core::hlc::Timestamp;
    use vega_core::mvcc::Key;

    #[test]
    fn test_sstable_write_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let sstable_path = dir.path().join("test.sst");

        let entries = vec![
            (
                MvccKey::new(
                    Key::from_path("/t1/db1/table1/row1/col1"),
                    Timestamp::new(100, 0, 1),
                ),
                Value::new(b"value1".to_vec()),
            ),
            (
                MvccKey::new(
                    Key::from_path("/t1/db1/table1/row2/col1"),
                    Timestamp::new(101, 0, 1),
                ),
                Value::new(b"value2".to_vec()),
            ),
        ];

        // Write SSTable
        SSTable::write(&sstable_path, entries.clone()).unwrap();

        // Read SSTable
        let sstable = SSTable::open(&sstable_path).unwrap();
        assert_eq!(sstable.len(), 2);

        // Verify entries
        for (i, expected) in entries.iter().enumerate() {
            let actual = sstable.get_by_index(i).unwrap().unwrap();
            assert_eq!(actual.0, expected.0);
            assert_eq!(actual.1, expected.1);
        }
    }

    #[test]
    fn test_sstable_scan() {
        let dir = tempfile::tempdir().unwrap();
        let sstable_path = dir.path().join("test_scan.sst");

        let entries = vec![
            (
                MvccKey::new(
                    Key::from_path("/t1/db1/table1/row1/col1"),
                    Timestamp::new(100, 0, 1),
                ),
                Value::new(b"value1".to_vec()),
            ),
            (
                MvccKey::new(
                    Key::from_path("/t1/db1/table1/row2/col1"),
                    Timestamp::new(101, 0, 1),
                ),
                Value::new(b"value2".to_vec()),
            ),
        ];

        SSTable::write(&sstable_path, entries.clone()).unwrap();

        let sstable = SSTable::open(&sstable_path).unwrap();
        let scanned = sstable.scan().unwrap();

        assert_eq!(scanned.len(), entries.len());
    }
}
