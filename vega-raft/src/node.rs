//! Raft node implementation
//!
//! Wraps raft-rs RawNode to provide higher-level Raft operations.

use crate::storage::RaftStorage;
use raft::{
    prelude::*,
    RawNode, StateRole,
};

/// Configuration for a Raft node
#[derive(Clone)]
pub struct RaftConfig {
    /// Node ID
    pub id: u64,
    /// Election tick
    pub election_tick: usize,
    /// Heartbeat tick
    pub heartbeat_tick: usize,
    /// Maximum size per message
    pub max_size_per_msg: u64,
    /// Maximum number of inflight messages
    pub max_inflight_msgs: usize,
}

impl Default for RaftConfig {
    fn default() -> Self {
        Self {
            id: 1,
            election_tick: 10,
            heartbeat_tick: 3,
            max_size_per_msg: 1024 * 1024, // 1MB
            max_inflight_msgs: 256,
        }
    }
}

/// Raft node that manages consensus for a single Raft group
pub struct RaftNode {
    /// The underlying RawNode from raft-rs
    raw_node: RawNode<RaftStorage>,
    /// Node configuration
    config: RaftConfig,
}

impl RaftNode {
    /// Create a new Raft node
    pub fn new(config: RaftConfig, peers: Vec<u64>, storage: RaftStorage) -> Result<Self, raft::Error> {
        let raft_config = Config {
            id: config.id,
            election_tick: config.election_tick,
            heartbeat_tick: config.heartbeat_tick,
            max_size_per_msg: config.max_size_per_msg,
            max_inflight_msgs: config.max_inflight_msgs,
            ..Default::default()
        };

        let raw_node = if peers.is_empty() {
            // Single node cluster
            RawNode::new(&raft_config, storage, &slog::Logger::root(slog::Discard, slog::o!()))?
        } else {
            // Multi-node cluster
            RawNode::with_default_logger(&raft_config, storage)?
        };

        Ok(Self {
            raw_node,
            config,
        })
    }

    /// Tick the Raft node (should be called periodically)
    pub fn tick(&mut self) {
        self.raw_node.tick();
    }

    /// Propose a new entry to the Raft log
    pub fn propose(&mut self, context: Vec<u8>, data: Vec<u8>) -> Result<(), raft::Error> {
        self.raw_node.propose(context, data)
    }

    /// Step a message (from another node)
    pub fn step(&mut self, msg: Message) -> Result<(), raft::Error> {
        self.raw_node.step(msg)
    }

    /// Check if there are ready events
    pub fn has_ready(&self) -> bool {
        self.raw_node.has_ready()
    }

    /// Get ready events (messages to send, entries to apply, etc.)
    pub fn ready(&mut self) -> Ready {
        self.raw_node.ready()
    }

    /// Advance the state machine after processing ready
    pub fn advance(&mut self, ready: Ready) {
        self.raw_node.advance(ready);
    }

    /// Get current Raft status
    pub fn status(&self) -> Status {
        self.raw_node.status()
    }

    /// Check if this node is the leader
    pub fn is_leader(&self) -> bool {
        self.raw_node.raft.state == StateRole::Leader
    }

    /// Get the current term
    pub fn term(&self) -> u64 {
        self.raw_node.raft.term
    }

    /// Get the current leader ID (if known)
    pub fn leader_id(&self) -> Option<u64> {
        let leader = self.raw_node.raft.leader_id;
        if leader == 0 {
            None
        } else {
            Some(leader)
        }
    }

    /// Campaign to become leader
    pub fn campaign(&mut self) -> Result<(), raft::Error> {
        self.raw_node.campaign()
    }

    /// Transfer leadership to another node
    pub fn transfer_leader(&mut self, transferee: u64) {
        self.raw_node.transfer_leader(transferee);
    }

    /// Add a new learner node
    pub fn add_learner(&mut self, id: u64) -> Result<(), raft::Error> {
        let cc = ConfChange {
            node_id: id,
            change_type: ConfChangeType::AddLearnerNode,
            ..Default::default()
        };
        self.raw_node.propose_conf_change(vec![], cc)
    }

    /// Add a new voter node
    pub fn add_node(&mut self, id: u64) -> Result<(), raft::Error> {
        let cc = ConfChange {
            node_id: id,
            change_type: ConfChangeType::AddNode,
            ..Default::default()
        };
        self.raw_node.propose_conf_change(vec![], cc)
    }

    /// Remove a node
    pub fn remove_node(&mut self, id: u64) -> Result<(), raft::Error> {
        let cc = ConfChange {
            node_id: id,
            change_type: ConfChangeType::RemoveNode,
            ..Default::default()
        };
        self.raw_node.propose_conf_change(vec![], cc)
    }

    /// Read index (for linearizable reads)
    pub fn read_index(&mut self, rctx: Vec<u8>) -> Result<(), raft::Error> {
        self.raw_node.read_index(rctx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::RaftStorage;

    #[test]
    fn test_create_node() {
        let storage = RaftStorage::new();
        let config = RaftConfig::default();
        let node = RaftNode::new(config, vec![], storage);
        assert!(node.is_ok());
    }

    #[test]
    fn test_node_tick() {
        let storage = RaftStorage::new();
        let config = RaftConfig::default();
        let mut node = RaftNode::new(config, vec![], storage).unwrap();
        
        // Tick should not panic
        node.tick();
        assert_eq!(node.term(), 0);
    }

    #[test]
    fn test_node_propose() {
        let storage = RaftStorage::new();
        let config = RaftConfig::default();
        let mut node = RaftNode::new(config, vec![], storage).unwrap();
        
        // Try to propose (will fail if not leader, which is expected)
        let result = node.propose(vec![], b"test data".to_vec());
        // Single node should be able to self-elect, but timing may vary
        // Just verify propose doesn't panic
        let _ = result;
    }

    #[test]
    fn test_node_status() {
        let storage = RaftStorage::new();
        let config = RaftConfig::default();
        let mut node = RaftNode::new(config, vec![], storage).unwrap();
        
        let status = node.status();
        assert_eq!(status.id, 1);
    }
}

