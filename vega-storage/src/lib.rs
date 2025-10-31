//! VEGA Storage - LSM-based Storage Engine
//!
//! This module provides:
//! - WAL (Write-Ahead Log) for durability
//! - Memtable (in-memory skiplist) for fast writes
//! - SSTable (Sorted String Table) for disk storage
//! - Compaction strategies
//! - Snapshot and restore

pub mod memtable;
pub mod sstable;
pub mod wal;
pub mod compaction;
pub mod engine;

pub use engine::StorageEngine;
pub use memtable::MemTable;
pub use sstable::SSTable;
pub use wal::WriteAheadLog;
