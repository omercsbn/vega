//! VEGA Raft - Consensus Layer
//!
//! This module provides:
//! - Multi-Raft support (one group per range)
//! - Leader election and log replication
//! - Quorum-based commit
//! - Lease management for linearizable reads
//! - Transaction log entries (Prewrite, Commit, Abort)
//!
//! ## Architecture
//!
//! VEGA uses Multi-Raft, where each range has its own independent Raft group.
//! This provides:
//! - Horizontal scalability (more ranges = more leaders)
//! - Fault isolation (failure in one range doesn't affect others)
//! - Better load distribution
//!
//! ## Example
//!
//! ```no_run
//! use vega_raft::{RaftGroupManager, RaftNode, RaftConfig, storage::RaftStorage};
//!
//! // Create a multi-Raft manager
//! let manager = RaftGroupManager::new(1); // node_id = 1
//!
//! // Create a Raft group for range 100
//! manager.create_group(100, vec![1, 2, 3]).unwrap();
//!
//! // Propose a write
//! manager.propose(100, vec![], b"data".to_vec()).unwrap();
//! ```

pub mod entry;
pub mod node;
pub mod group;
pub mod storage;
pub mod transport;

// Generated protobuf code
pub mod proto {
    pub mod raft {
        include!(concat!(env!("OUT_DIR"), "/vega.raft.rs"));
    }
}

pub use entry::RaftEntry;
pub use node::{RaftNode, RaftConfig};
pub use group::{RaftGroupManager, GroupId};
pub use storage::RaftStorage;
pub use transport::RaftTransport;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_integration() {
        // Create a manager
        let manager = RaftGroupManager::new(1);
        
        // Create multiple groups
        manager.create_group(100, vec![]).unwrap();
        manager.create_group(200, vec![]).unwrap();
        
        assert_eq!(manager.group_count(), 2);
        
        // Tick all groups
        manager.tick_all();
        
        // Clean up
        manager.remove_group(100).unwrap();
        manager.remove_group(200).unwrap();
        
        assert_eq!(manager.group_count(), 0);
    }
}

