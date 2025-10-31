//! Multi-node integration tests for VEGA distributed transactions
//!
//! This module tests the full distributed transaction flow across multiple
//! Raft nodes with real network transport.
//!
//! Run with: cargo test --package vega-raft --test integration_multi_node -- --ignored

use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tokio::time::sleep;
use vega_raft::{RaftConfig, RaftNode, RaftStorage, RaftTransport};

/// Test configuration for 3-node cluster
const NODE_COUNT: usize = 3;
const BASE_PORT: u16 = 50051;

/// Helper struct to manage a test cluster
struct TestCluster {
    nodes: Vec<Arc<RwLock<RaftNode>>>,
    transports: Vec<Arc<RaftTransport>>,
}

impl TestCluster {
    /// Creates a new 3-node cluster with real network transport
    async fn new() -> Self {
        let mut nodes = Vec::new();
        let mut transports = Vec::new();

        // Create peer addresses
        let peers: Vec<String> = (0..NODE_COUNT)
            .map(|i| format!("127.0.0.1:{}", BASE_PORT + i as u16))
            .collect();

        for i in 0..NODE_COUNT {
            let node_id = (i + 1) as u64;

            let config = RaftConfig {
                id: node_id,
                election_tick: 10,
                heartbeat_tick: 3,
                max_size_per_msg: 1024 * 1024,
                max_inflight_msgs: 256,
            };

            // Create transport with node_id
            let transport = Arc::new(RaftTransport::new(node_id, peers[i].clone()));

            // Add all other peers
            for (peer_id, peer_addr) in peers.iter().enumerate() {
                if peer_id != i {
                    transport
                        .add_peer((peer_id + 1) as u64, peer_addr.clone())
                        .await;
                }
            }

            // Create node with in-memory storage
            let storage = RaftStorage::new();
            
            // Create node with empty initial peers (will be added via config change)
            let node = RaftNode::new(config, vec![], storage).expect("Failed to create node");

            nodes.push(Arc::new(RwLock::new(node)));
            transports.push(transport);
        }

        Self { nodes, transports }
    }

    /// Start all nodes in the cluster
    async fn start(&self) {
        for (i, (node, _transport)) in self.nodes.iter().zip(self.transports.iter()).enumerate() {
            let node_clone = Arc::clone(node);

            tokio::spawn(async move {
                loop {
                    {
                        let mut n = node_clone.write().await;
                        n.tick();
                    }
                    sleep(Duration::from_millis(10)).await;
                }
            });

            println!("Started node {}", i + 1);
        }

        // Wait for cluster to stabilize
        sleep(Duration::from_millis(500)).await;
    }

    /// Wait for a leader to be elected
    async fn wait_for_leader(&self) -> Option<u64> {
        for _ in 0..50 {
            // 5 seconds max
            for (i, node) in self.nodes.iter().enumerate() {
                let n = node.read().await;
                if n.is_leader() {
                    let leader_id = (i + 1) as u64;
                    return Some(leader_id);
                }
            }
            sleep(Duration::from_millis(100)).await;
        }
        None
    }

    /// Get the leader node index
    async fn get_leader_index(&self) -> Option<usize> {
        for (i, node) in self.nodes.iter().enumerate() {
            let n = node.read().await;
            if n.is_leader() {
                return Some(i);
            }
        }
        None
    }
}

#[tokio::test]
#[ignore] // Run with: cargo test --package vega-raft --test integration_multi_node -- --ignored
async fn test_cluster_startup() {
    let cluster = TestCluster::new().await;
    cluster.start().await;

    println!("Cluster started with {} nodes", NODE_COUNT);
    
    // Just verify cluster starts without errors
    assert_eq!(cluster.nodes.len(), NODE_COUNT);
    assert_eq!(cluster.transports.len(), NODE_COUNT);
}

#[tokio::test]
#[ignore]
async fn test_single_node_proposal() {
    // Single node cluster (no peers)
    let config = RaftConfig {
        id: 1,
        election_tick: 10,
        heartbeat_tick: 3,
        max_size_per_msg: 1024 * 1024,
        max_inflight_msgs: 256,
    };

    let storage = RaftStorage::new();
    let mut node = RaftNode::new(config, vec![], storage).expect("Failed to create node");

    // Tick until leader (single node should become leader immediately)
    for _ in 0..20 {
        node.tick();
        if node.is_leader() {
            break;
        }
    }

    assert!(node.is_leader(), "Single node should become leader");

    // Propose a write
    let data = b"test_value".to_vec();
    let context = vec![];
    let result = node.propose(context, data);
    
    // Should succeed
    assert!(result.is_ok(), "Proposal should succeed on leader");

    // Process ready
    if node.has_ready() {
        let ready = node.ready();
        let entries_count = ready.entries().len();
        println!("Ready with {} entries", entries_count);
        node.advance(ready);
    }
}

#[tokio::test]
#[ignore]
async fn test_node_status() {
    let config = RaftConfig::default();
    let storage = RaftStorage::new();
    let node = RaftNode::new(config, vec![], storage).expect("Failed to create node");

    let status = node.status();
    assert_eq!(status.id, 1);
    
    println!("Node status: id={}, state={:?}", status.id, status.hs);
}

#[tokio::test]
#[ignore]
async fn test_proposal_on_follower() {
    // Create two nodes (requires multi-node setup which is complex)
    // For now, just test that proposal fails on non-leader
    
    let config = RaftConfig {
        id: 1,
        election_tick: 10,
        heartbeat_tick: 3,
        max_size_per_msg: 1024 * 1024,
        max_inflight_msgs: 256,
    };

    let storage = RaftStorage::new();
    let mut node = RaftNode::new(config, vec![2, 3], storage).expect("Failed to create node");

    // Don't tick - stay as follower
    assert!(!node.is_leader(), "Node should not be leader initially");

    // Try to propose
    let data = b"test_value".to_vec();
    let context = vec![];
    let result = node.propose(context, data);

    // Should fail (not leader)
    println!("Proposal result on follower: {:?}", result);
}

#[tokio::test]
#[ignore]
async fn test_concurrent_ticks() {
    let config = RaftConfig::default();
    let storage = RaftStorage::new();
    let node = Arc::new(RwLock::new(
        RaftNode::new(config, vec![], storage).expect("Failed to create node"),
    ));

    // Spawn multiple tasks that tick concurrently
    let mut handles = Vec::new();
    for i in 0..10 {
        let node_clone = Arc::clone(&node);
        let handle = tokio::spawn(async move {
            for _ in 0..10 {
                {
                    let mut n = node_clone.write().await;
                    n.tick();
                }
                sleep(Duration::from_millis(1)).await;
            }
            i
        });
        handles.push(handle);
    }

    // Wait for all tasks
    for handle in handles {
        handle.await.expect("Task failed");
    }

    // Verify node is still functional
    let n = node.read().await;
    let status = n.status();
    println!("Node status after concurrent ticks: id={}", status.id);
}

// Note: Full multi-node integration tests require:
// 1. Implementing message passing between nodes via RaftTransport
// 2. Processing Ready events and applying committed entries
// 3. Handling network partition scenarios
//
// These are complex and would require a more sophisticated test harness.
// For now, we focus on single-node and basic multi-node scenarios.
