//! Raft group management for multi-Raft
//!
//! Each range has its own Raft group with independent leader election and log replication.

use crate::node::{RaftNode, RaftConfig};
use crate::storage::RaftStorage;
use raft::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// A Raft group ID (typically corresponds to a range ID)
pub type GroupId = u64;

/// Manages multiple Raft groups (Multi-Raft)
pub struct RaftGroupManager {
    /// Map of group ID to Raft node
    groups: Arc<RwLock<HashMap<GroupId, RaftNode>>>,
    /// Node ID for this server
    node_id: u64,
}

impl RaftGroupManager {
    /// Create a new multi-Raft manager
    pub fn new(node_id: u64) -> Self {
        Self {
            groups: Arc::new(RwLock::new(HashMap::new())),
            node_id,
        }
    }

    /// Create a new Raft group
    pub fn create_group(
        &self,
        group_id: GroupId,
        peers: Vec<u64>,
    ) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        if groups.contains_key(&group_id) {
            return Err(format!("Group {} already exists", group_id));
        }

        let storage = RaftStorage::new();
        let config = RaftConfig {
            id: self.node_id,
            ..Default::default()
        };

        let node = RaftNode::new(config, peers, storage)
            .map_err(|e| format!("Failed to create Raft node: {:?}", e))?;

        groups.insert(group_id, node);
        Ok(())
    }

    /// Remove a Raft group
    pub fn remove_group(&self, group_id: GroupId) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        if groups.remove(&group_id).is_none() {
            return Err(format!("Group {} not found", group_id));
        }

        Ok(())
    }

    /// Check if a group exists
    pub fn has_group(&self, group_id: GroupId) -> bool {
        let groups = self.groups.read().unwrap();
        groups.contains_key(&group_id)
    }

    /// Get the number of groups
    pub fn group_count(&self) -> usize {
        let groups = self.groups.read().unwrap();
        groups.len()
    }

    /// Tick all Raft groups
    pub fn tick_all(&self) {
        let mut groups = self.groups.write().unwrap();
        for (_, node) in groups.iter_mut() {
            node.tick();
        }
    }

    /// Propose to a specific group
    pub fn propose(
        &self,
        group_id: GroupId,
        context: Vec<u8>,
        data: Vec<u8>,
    ) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        let node = groups.get_mut(&group_id)
            .ok_or_else(|| format!("Group {} not found", group_id))?;

        node.propose(context, data)
            .map_err(|e| format!("Propose failed: {:?}", e))
    }

    /// Step a message to a specific group
    pub fn step(
        &self,
        group_id: GroupId,
        msg: Message,
    ) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        let node = groups.get_mut(&group_id)
            .ok_or_else(|| format!("Group {} not found", group_id))?;

        node.step(msg)
            .map_err(|e| format!("Step failed: {:?}", e))
    }

    /// Check if a group has ready events
    pub fn has_ready(&self, group_id: GroupId) -> bool {
        let groups = self.groups.read().unwrap();
        
        groups.get(&group_id)
            .map(|node| node.has_ready())
            .unwrap_or(false)
    }

    /// Get ready events from a group
    pub fn ready(&self, group_id: GroupId) -> Result<Ready, String> {
        let mut groups = self.groups.write().unwrap();
        
        let node = groups.get_mut(&group_id)
            .ok_or_else(|| format!("Group {} not found", group_id))?;

        Ok(node.ready())
    }

    /// Advance a group after processing ready
    pub fn advance(&self, group_id: GroupId, ready: Ready) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        let node = groups.get_mut(&group_id)
            .ok_or_else(|| format!("Group {} not found", group_id))?;

        node.advance(ready);
        Ok(())
    }

    /// Check if a group's node is the leader
    pub fn is_leader(&self, group_id: GroupId) -> bool {
        let groups = self.groups.read().unwrap();
        
        groups.get(&group_id)
            .map(|node| node.is_leader())
            .unwrap_or(false)
    }

    /// Get the leader ID for a group
    pub fn leader_id(&self, group_id: GroupId) -> Option<u64> {
        let groups = self.groups.read().unwrap();
        
        groups.get(&group_id)
            .and_then(|node| node.leader_id())
    }

    /// List all group IDs
    pub fn list_groups(&self) -> Vec<GroupId> {
        let groups = self.groups.read().unwrap();
        groups.keys().copied().collect()
    }

    /// Add a peer to a group
    pub fn add_peer(&self, group_id: GroupId, peer_id: u64) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        let node = groups.get_mut(&group_id)
            .ok_or_else(|| format!("Group {} not found", group_id))?;

        node.add_node(peer_id)
            .map_err(|e| format!("Add peer failed: {:?}", e))
    }

    /// Remove a peer from a group
    pub fn remove_peer(&self, group_id: GroupId, peer_id: u64) -> Result<(), String> {
        let mut groups = self.groups.write().unwrap();
        
        let node = groups.get_mut(&group_id)
            .ok_or_else(|| format!("Group {} not found", group_id))?;

        node.remove_node(peer_id)
            .map_err(|e| format!("Remove peer failed: {:?}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_group() {
        let manager = RaftGroupManager::new(1);
        
        let result = manager.create_group(100, vec![]);
        assert!(result.is_ok());
        assert!(manager.has_group(100));
        assert_eq!(manager.group_count(), 1);
    }

    #[test]
    fn test_remove_group() {
        let manager = RaftGroupManager::new(1);
        
        manager.create_group(100, vec![]).unwrap();
        assert!(manager.has_group(100));
        
        manager.remove_group(100).unwrap();
        assert!(!manager.has_group(100));
        assert_eq!(manager.group_count(), 0);
    }

    #[test]
    fn test_list_groups() {
        let manager = RaftGroupManager::new(1);
        
        manager.create_group(100, vec![]).unwrap();
        manager.create_group(200, vec![]).unwrap();
        manager.create_group(300, vec![]).unwrap();
        
        let mut groups = manager.list_groups();
        groups.sort();
        
        assert_eq!(groups, vec![100, 200, 300]);
    }

    #[test]
    fn test_tick_all() {
        let manager = RaftGroupManager::new(1);
        
        manager.create_group(100, vec![]).unwrap();
        manager.create_group(200, vec![]).unwrap();
        
        // Should not panic
        manager.tick_all();
    }

    #[test]
    fn test_duplicate_group() {
        let manager = RaftGroupManager::new(1);
        
        manager.create_group(100, vec![]).unwrap();
        let result = manager.create_group(100, vec![]);
        
        assert!(result.is_err());
    }
}

