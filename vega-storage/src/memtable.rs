//! In-memory memtable using skiplist structure

use std::collections::BTreeMap;
use std::sync::Arc;
use parking_lot::RwLock;
use vega_core::mvcc::{MvccKey, Value};

/// In-memory sorted table (using BTreeMap as skiplist approximation for MVP)
pub struct MemTable {
    data: Arc<RwLock<BTreeMap<MvccKey, Value>>>,
    size: Arc<RwLock<usize>>,
    capacity: usize,
}

impl MemTable {
    /// Create a new memtable with given capacity (in bytes)
    pub fn new(capacity: usize) -> Self {
        Self {
            data: Arc::new(RwLock::new(BTreeMap::new())),
            size: Arc::new(RwLock::new(0)),
            capacity,
        }
    }

    /// Put a key-value pair into the memtable
    pub fn put(&self, key: MvccKey, value: Value) -> bool {
        let entry_size = self.estimate_size(&key, &value);
        
        let mut data = self.data.write();
        let mut size = self.size.write();
        
        // Check if we have space
        if *size + entry_size > self.capacity && !data.contains_key(&key) {
            return false; // Memtable is full
        }

        // Update size
        if let Some(old_value) = data.get(&key) {
            let old_size = self.estimate_value_size(old_value);
            *size = size.saturating_sub(old_size);
        }
        *size += entry_size;

        data.insert(key, value);
        true
    }

    /// Get a value from the memtable
    pub fn get(&self, key: &MvccKey) -> Option<Value> {
        self.data.read().get(key).cloned()
    }

    /// Get the latest version of a key that is <= the given timestamp
    pub fn get_latest(&self, key: &vega_core::mvcc::Key, timestamp: vega_core::hlc::Timestamp) -> Option<(MvccKey, Value)> {
        let data = self.data.read();
        
        // Iterate in reverse to find the latest version
        for (mvcc_key, value) in data.iter().rev() {
            if mvcc_key.key == *key && mvcc_key.version <= timestamp {
                return Some((mvcc_key.clone(), value.clone()));
            }
        }
        
        None
    }

    /// Check if memtable is full
    pub fn is_full(&self) -> bool {
        *self.size.read() >= self.capacity
    }

    /// Get current size in bytes
    pub fn size(&self) -> usize {
        *self.size.read()
    }

    /// Get number of entries
    pub fn len(&self) -> usize {
        self.data.read().len()
    }

    /// Check if memtable is empty
    pub fn is_empty(&self) -> bool {
        self.data.read().is_empty()
    }

    /// Get all entries (for flushing to SSTable)
    pub fn entries(&self) -> Vec<(MvccKey, Value)> {
        self.data
            .read()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Clear the memtable
    pub fn clear(&self) {
        self.data.write().clear();
        *self.size.write() = 0;
    }

    /// Estimate size of a key-value pair
    fn estimate_size(&self, key: &MvccKey, value: &Value) -> usize {
        key.key.path.len() + 
        std::mem::size_of::<vega_core::hlc::Timestamp>() +
        self.estimate_value_size(value)
    }

    /// Estimate size of a value
    fn estimate_value_size(&self, value: &Value) -> usize {
        value.data.len() + std::mem::size_of::<bool>() + std::mem::size_of::<Option<uuid::Uuid>>()
    }

    /// Scan a range of keys
    pub fn scan(&self, start: &MvccKey, end: &MvccKey) -> Vec<(MvccKey, Value)> {
        self.data
            .read()
            .range(start.clone()..end.clone())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vega_core::hlc::Timestamp;
    use vega_core::mvcc::Key;

    #[test]
    fn test_memtable_put_get() {
        let memtable = MemTable::new(1024 * 1024); // 1MB

        let key = MvccKey::new(
            Key::from_path("/t1/db1/table1/row1/col1"),
            Timestamp::new(100, 0, 1),
        );
        let value = Value::new(b"test_value".to_vec());

        assert!(memtable.put(key.clone(), value.clone()));
        assert_eq!(memtable.get(&key), Some(value));
    }

    #[test]
    fn test_memtable_versioning() {
        let memtable = MemTable::new(1024 * 1024);

        let base_key = Key::from_path("/t1/db1/table1/row1/col1");
        
        let key1 = MvccKey::new(base_key.clone(), Timestamp::new(100, 0, 1));
        let value1 = Value::new(b"version1".to_vec());
        memtable.put(key1, value1.clone());

        let key2 = MvccKey::new(base_key.clone(), Timestamp::new(200, 0, 1));
        let value2 = Value::new(b"version2".to_vec());
        memtable.put(key2, value2.clone());

        // Get latest at different timestamps
        let result150 = memtable.get_latest(&base_key, Timestamp::new(150, 0, 1));
        assert_eq!(result150.unwrap().1, value1);

        let result250 = memtable.get_latest(&base_key, Timestamp::new(250, 0, 1));
        assert_eq!(result250.unwrap().1, value2);
    }

    #[test]
    fn test_memtable_capacity() {
        let memtable = MemTable::new(200); // Very small capacity

        let mut success_count = 0;
        for i in 0..100 {
            let key = MvccKey::new(
                Key::from_path(&format!("/t1/db1/table1/row{}/col1", i)),
                Timestamp::new(100 + i as u64, 0, 1),
            );
            let value = Value::new(b"test_data_with_content".to_vec());
            
            if memtable.put(key, value) {
                success_count += 1;
            } else {
                break;
            }
        }

        // Should fill up at some point before 100
        assert!(success_count < 100, "Expected memtable to fill up, but inserted {} entries", success_count);
        // Give some margin for the capacity check
        if success_count < 100 {
            assert!(memtable.is_full() || memtable.size() > 150);
        }
    }
}
