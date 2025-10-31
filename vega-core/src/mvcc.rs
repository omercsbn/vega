//! Multi-Version Concurrency Control (MVCC) primitives
//!
//! Key encoding: /<tenant>/<db>/<table>/<pk>/<column>
//! Each key can have multiple versions, each with a timestamp

use crate::hlc::Timestamp;
use serde::{Deserialize, Serialize};
use std::fmt;

/// MVCC Key with versioning
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MvccKey {
    /// User-space key
    pub key: Key,
    /// Version timestamp (descending order for storage)
    pub version: Timestamp,
}

impl MvccKey {
    /// Create a new MVCC key
    pub fn new(key: Key, version: Timestamp) -> Self {
        Self { key, version }
    }

    /// Encode to bytes for storage
    pub fn encode(&self) -> Vec<u8> {
        bincode::serialize(self).expect("Failed to encode MVCC key")
    }

    /// Decode from bytes
    pub fn decode(bytes: &[u8]) -> Result<Self, bincode::Error> {
        bincode::deserialize(bytes)
    }
}

/// User-space key
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Key {
    /// Full key path: /<tenant>/<db>/<table>/<pk>/<column>
    pub path: Vec<u8>,
}

impl Key {
    /// Create a new key from bytes
    pub fn new(path: Vec<u8>) -> Self {
        Self { path }
    }

    /// Create from string path
    pub fn from_path(path: &str) -> Self {
        Self {
            path: path.as_bytes().to_vec(),
        }
    }

    /// Get tenant ID from key path
    pub fn tenant_id(&self) -> Option<&[u8]> {
        self.path_component(0)
    }

    /// Get database ID from key path
    pub fn database_id(&self) -> Option<&[u8]> {
        self.path_component(1)
    }

    /// Get table ID from key path
    pub fn table_id(&self) -> Option<&[u8]> {
        self.path_component(2)
    }

    /// Get primary key from key path
    pub fn primary_key(&self) -> Option<&[u8]> {
        self.path_component(3)
    }

    /// Get column name from key path
    pub fn column(&self) -> Option<&[u8]> {
        self.path_component(4)
    }

    /// Extract path component by index
    fn path_component(&self, index: usize) -> Option<&[u8]> {
        let parts: Vec<&[u8]> = self.path.split(|&b| b == b'/').collect();
        parts.get(index + 1).copied() // +1 to skip leading /
    }

    /// Create a key for a specific tenant/db/table/pk/column
    pub fn build(
        tenant: &str,
        database: &str,
        table: &str,
        pk: &str,
        column: &str,
    ) -> Self {
        let path = format!("/{}/{}/{}/{}/{}", tenant, database, table, pk, column);
        Self::from_path(&path)
    }

    /// Get the range prefix (for range queries)
    pub fn prefix(&self, depth: usize) -> Vec<u8> {
        let parts: Vec<&[u8]> = self.path.split(|&b| b == b'/').collect();
        let prefix_parts: Vec<&[u8]> = parts.iter().take(depth + 1).copied().collect();
        prefix_parts.join(&b'/')
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match String::from_utf8(self.path.clone()) {
            Ok(s) => write!(f, "{}", s),
            Err(_) => write!(f, "{:?}", self.path),
        }
    }
}

/// MVCC Value
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Value {
    /// Actual data payload
    pub data: Vec<u8>,
    /// Tombstone marker (for deletions)
    pub tombstone: bool,
    /// Transaction ID that wrote this value
    pub txn_id: Option<uuid::Uuid>,
}

impl Value {
    /// Create a new value
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            tombstone: false,
            txn_id: None,
        }
    }

    /// Create a tombstone (deleted value)
    pub fn tombstone() -> Self {
        Self {
            data: Vec::new(),
            tombstone: true,
            txn_id: None,
        }
    }

    /// Create a value with transaction ID
    pub fn with_txn(data: Vec<u8>, txn_id: uuid::Uuid) -> Self {
        Self {
            data,
            tombstone: false,
            txn_id: Some(txn_id),
        }
    }

    /// Check if this value is deleted
    pub fn is_deleted(&self) -> bool {
        self.tombstone
    }

    /// Encode to bytes
    pub fn encode(&self) -> Vec<u8> {
        bincode::serialize(self).expect("Failed to encode value")
    }

    /// Decode from bytes
    pub fn decode(bytes: &[u8]) -> Result<Self, bincode::Error> {
        bincode::deserialize(bytes)
    }
}

/// Version information
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// Timestamp of this version
    pub timestamp: Timestamp,
    /// Whether this version is visible to a given read timestamp
    pub visible: bool,
}

impl Version {
    /// Create a new version
    pub fn new(timestamp: Timestamp) -> Self {
        Self {
            timestamp,
            visible: true,
        }
    }

    /// Check if this version is visible at a given read timestamp
    pub fn is_visible_at(&self, read_ts: Timestamp) -> bool {
        self.visible && self.timestamp <= read_ts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_build() {
        let key = Key::build("tenant1", "db1", "users", "user123", "name");
        assert_eq!(
            String::from_utf8(key.path.clone()).unwrap(),
            "/tenant1/db1/users/user123/name"
        );
    }

    #[test]
    fn test_key_components() {
        let key = Key::build("tenant1", "db1", "users", "user123", "name");
        assert_eq!(key.tenant_id(), Some(b"tenant1".as_ref()));
        assert_eq!(key.database_id(), Some(b"db1".as_ref()));
        assert_eq!(key.table_id(), Some(b"users".as_ref()));
        assert_eq!(key.primary_key(), Some(b"user123".as_ref()));
        assert_eq!(key.column(), Some(b"name".as_ref()));
    }

    #[test]
    fn test_mvcc_key_ordering() {
        let key = Key::from_path("/tenant1/db1/table1/row1/col1");
        let ts1 = Timestamp::new(100, 0, 1);
        let ts2 = Timestamp::new(200, 0, 1);

        let mvcc1 = MvccKey::new(key.clone(), ts1);
        let mvcc2 = MvccKey::new(key, ts2);

        // Note: We want newer versions first in iteration
        assert!(mvcc1 < mvcc2);
    }

    #[test]
    fn test_value_tombstone() {
        let val = Value::tombstone();
        assert!(val.is_deleted());
        assert!(val.data.is_empty());
    }

    #[test]
    fn test_version_visibility() {
        let ts1 = Timestamp::new(100, 0, 1);
        let ts2 = Timestamp::new(200, 0, 1);
        let ts3 = Timestamp::new(300, 0, 1);

        let version = Version::new(ts2);

        assert!(!version.is_visible_at(ts1)); // Read before write
        assert!(version.is_visible_at(ts2));  // Read at write time
        assert!(version.is_visible_at(ts3));  // Read after write
    }
}
