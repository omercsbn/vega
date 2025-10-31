// Copyright 2025 VEGA Project
// Storage abstraction for coordinator

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Storage error types
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("Key not found: {0:?}")]
    KeyNotFound(Vec<u8>),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialization(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, StorageError>;

/// Storage trait for MVCC operations
#[async_trait]
pub trait Storage: Send + Sync {
    /// Get value for key
    async fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>>;

    /// Put key-value pair
    async fn put(&self, key: Vec<u8>, value: Vec<u8>) -> Result<()>;

    /// Delete key
    async fn delete(&self, key: &[u8]) -> Result<()>;

    /// Scan range [start, end)
    async fn scan(&self, start: &[u8], end: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>>;
}

/// In-memory storage implementation for testing
pub struct MemoryStorage {
    data: Arc<RwLock<HashMap<Vec<u8>, Vec<u8>>>>,
}

impl MemoryStorage {
    /// Create a new in-memory storage
    pub fn new() -> Self {
        Self {
            data: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl Default for MemoryStorage {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Storage for MemoryStorage {
    async fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let data = self.data.read().await;
        Ok(data.get(key).cloned())
    }

    async fn put(&self, key: Vec<u8>, value: Vec<u8>) -> Result<()> {
        let mut data = self.data.write().await;
        data.insert(key, value);
        Ok(())
    }

    async fn delete(&self, key: &[u8]) -> Result<()> {
        let mut data = self.data.write().await;
        data.remove(key);
        Ok(())
    }

    async fn scan(&self, start: &[u8], end: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let data = self.data.read().await;
        let mut results = Vec::new();

        for (k, v) in data.iter() {
            if k.as_slice() >= start && k.as_slice() < end {
                results.push((k.clone(), v.clone()));
            }
        }

        results.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_memory_storage_put_get() {
        let storage = MemoryStorage::new();

        storage.put(b"key1".to_vec(), b"value1".to_vec()).await.unwrap();
        let value = storage.get(b"key1").await.unwrap();

        assert_eq!(value, Some(b"value1".to_vec()));
    }

    #[tokio::test]
    async fn test_memory_storage_delete() {
        let storage = MemoryStorage::new();

        storage.put(b"key1".to_vec(), b"value1".to_vec()).await.unwrap();
        storage.delete(b"key1").await.unwrap();

        let value = storage.get(b"key1").await.unwrap();
        assert_eq!(value, None);
    }

    #[tokio::test]
    async fn test_memory_storage_scan() {
        let storage = MemoryStorage::new();

        storage.put(b"key1".to_vec(), b"value1".to_vec()).await.unwrap();
        storage.put(b"key2".to_vec(), b"value2".to_vec()).await.unwrap();
        storage.put(b"key3".to_vec(), b"value3".to_vec()).await.unwrap();

        let results = storage.scan(b"key1", b"key3").await.unwrap();

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, b"key1");
        assert_eq!(results[1].0, b"key2");
    }
}
