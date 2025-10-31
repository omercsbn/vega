//! VEGA Core - Transaction and Concurrency Control
//!
//! This module provides:
//! - Hybrid Logical Clock (HLC) for distributed timestamps
//! - MVCC (Multi-Version Concurrency Control) primitives
//! - Transaction state management
//! - 2PC (Two-Phase Commit) protocol
//! - Intent-based locking
//! - Distributed transaction coordinator

pub mod clock;
pub mod coordinator;
pub mod hlc;
pub mod mvcc;
pub mod storage;
pub mod transaction;
pub mod types;

pub use clock::HybridClock;
pub use coordinator::{TransactionCoordinator, TxnState, WriteIntent as CoordinatorWriteIntent};
pub use hlc::{HybridLogicalClock, Timestamp};
pub use mvcc::{Key, MvccKey, Value, Version};
pub use storage::{Storage, StorageError, MemoryStorage};
pub use transaction::{Transaction, TransactionState, WriteIntent, TransactionId, Write};
pub use types::{TenantId, DatabaseId, TableId};
