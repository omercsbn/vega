# Phase 1: Raft Implementation Guide

**Status**: ✅ Storage & Multi-Raft Complete | 🔄 Transport Layer In Progress  
**Date**: October 31, 2025

## Overview

This document describes the Raft consensus implementation in VEGA, which provides the foundation for distributed coordination.

## Architecture

### Multi-Raft Design

VEGA uses **Multi-Raft**, where each range has its own independent Raft group:

```
┌─────────────────────────────────────────────┐
│          VEGA Node (Server)                  │
├─────────────────────────────────────────────┤
│  RaftGroupManager (node_id: 1)               │
│  ┌───────────────────────────────────────┐   │
│  │ Group 100 (Range 100)                 │   │
│  │  - RaftNode (Leader)                  │   │
│  │  - RaftStorage (Log + Snapshot)       │   │
│  │  - Peers: [1, 2, 3]                   │   │
│  └───────────────────────────────────────┘   │
│  ┌───────────────────────────────────────┐   │
│  │ Group 200 (Range 200)                 │   │
│  │  - RaftNode (Follower)                │   │
│  │  - RaftStorage (Log + Snapshot)       │   │
│  │  - Peers: [1, 2, 3]                   │   │
│  └───────────────────────────────────────┘   │
│  ┌───────────────────────────────────────┐   │
│  │ Group 300 (Range 300)                 │   │
│  │  - RaftNode (Follower)                │   │
│  │  - RaftStorage (Log + Snapshot)       │   │
│  │  - Peers: [1, 2, 3]                   │   │
│  └───────────────────────────────────────┘   │
└─────────────────────────────────────────────┘
```

**Benefits**:
- Horizontal scalability (more ranges = more leaders across cluster)
- Fault isolation (one range failure doesn't affect others)
- Load distribution (each node can be leader for different ranges)

### Components

#### 1. RaftStorage (`vega-raft/src/storage.rs`)

Implements the `raft::Storage` trait for log persistence:

```rust
pub struct RaftStorage {
    inner: Arc<RwLock<StorageCore>>,
}

struct StorageCore {
    hard_state: HardState,    // Vote, term, commit
    conf_state: ConfState,     // Cluster configuration
    entries: Vec<Entry>,       // Log entries
    snapshot: Snapshot,        // Latest snapshot
}
```

**Key Operations**:
- `append()`: Add entries to log
- `compact()`: Remove old entries
- `apply_snapshot()`: Install snapshot
- `entries()`: Retrieve log entries
- `term()`: Get term for an index

**Implementation Details**:
- In-memory storage (Phase 1)
- Ready for RocksDB backend (Phase 2)
- Thread-safe with `Arc<RwLock>`
- Supports log compaction

#### 2. RaftNode (`vega-raft/src/node.rs`)

Wraps `raft::RawNode` for easier interaction:

```rust
pub struct RaftNode {
    raw_node: RawNode<RaftStorage>,
    config: RaftConfig,
}
```

**Configuration**:
```rust
pub struct RaftConfig {
    pub id: u64,                    // Node ID
    pub election_tick: usize,       // 10 ticks to trigger election
    pub heartbeat_tick: usize,      // 3 ticks between heartbeats
    pub max_size_per_msg: u64,      // 1MB max message size
    pub max_inflight_msgs: usize,   // 256 inflight messages
}
```

**Key Methods**:
- `tick()`: Advance logical clock (called periodically)
- `propose()`: Propose new entry
- `step()`: Process Raft message from peer
- `ready()`: Get ready events (messages to send, entries to apply)
- `advance()`: Mark ready events as processed
- `campaign()`: Start election
- `is_leader()`: Check leadership status

#### 3. RaftGroupManager (`vega-raft/src/group.rs`)

Manages multiple Raft groups (Multi-Raft):

```rust
pub struct RaftGroupManager {
    groups: Arc<RwLock<HashMap<GroupId, RaftNode>>>,
    node_id: u64,
}
```

**Key Methods**:
- `create_group(group_id, peers)`: Create new Raft group
- `remove_group(group_id)`: Remove Raft group
- `tick_all()`: Tick all groups
- `propose(group_id, data)`: Propose to specific group
- `step(group_id, msg)`: Step message to specific group
- `is_leader(group_id)`: Check if local node is leader
- `leader_id(group_id)`: Get leader ID for group

## Raft Message Flow

### Leader Election

```
1. Follower timeout → Candidate
   ┌──────────┐
   │ Follower │ --timeout--> │ Candidate │
   └──────────┘               └───────────┘
                                    │
                              campaign()
                                    │
                                    v
                          Request votes from peers
                                    │
                  ┌─────────────────┴─────────────────┐
                  v                                   v
            Vote granted                        Vote denied
                  │                                   │
                  v                                   v
            Become Leader                      Back to Follower

2. Leader heartbeat prevents timeout
   Leader → (heartbeat) → Followers
```

### Log Replication

```
1. Client → Propose(data) → Leader
2. Leader → Append entries to local log
3. Leader → Send AppendEntries RPC to Followers
4. Followers → Append entries + Send response
5. Leader → Commit entry (when majority confirms)
6. Leader → Apply to state machine
7. Leader → Send new commit index to Followers
8. Followers → Apply committed entries
```

### Ready Event Processing

```rust
// Main event loop
loop {
    if node.has_ready() {
        let ready = node.ready();
        
        // 1. Save hard state and entries to stable storage
        if let Some(hs) = ready.hs() {
            storage.set_hard_state(hs);
        }
        storage.append(ready.entries());
        
        // 2. Send messages to peers
        for msg in ready.messages {
            transport.send(msg.to, msg);
        }
        
        // 3. Apply snapshot if present
        if let Some(snapshot) = ready.snapshot() {
            storage.apply_snapshot(snapshot);
        }
        
        // 4. Apply committed entries to state machine
        for entry in ready.committed_entries {
            apply_to_state_machine(entry);
        }
        
        // 5. Advance Raft
        node.advance(ready);
    }
    
    // Tick periodically (e.g., every 100ms)
    sleep(100ms);
    node.tick();
}
```

## Test Coverage

### Storage Tests (3 tests)
- ✅ `test_storage_append`: Log append operations
- ✅ `test_storage_entries`: Entry retrieval
- ✅ `test_storage_compact`: Log compaction

### Node Tests (4 tests)
- ✅ `test_create_node`: Node creation
- ✅ `test_node_tick`: Periodic ticking
- ✅ `test_node_propose`: Proposal submission
- ✅ `test_node_status`: Status retrieval

### Group Manager Tests (5 tests)
- ✅ `test_create_group`: Group creation
- ✅ `test_remove_group`: Group removal
- ✅ `test_list_groups`: Group listing
- ✅ `test_tick_all`: Batch ticking
- ✅ `test_duplicate_group`: Duplicate prevention

### Integration Test (1 test)
- ✅ `test_integration`: End-to-end multi-group workflow

**Total**: 13 tests passing

## Usage Example

```rust
use vega_raft::{RaftGroupManager, RaftConfig};

// 1. Create manager
let manager = RaftGroupManager::new(1); // node_id = 1

// 2. Create Raft groups for ranges
manager.create_group(100, vec![1, 2, 3]).unwrap(); // Range 100
manager.create_group(200, vec![1, 2, 3]).unwrap(); // Range 200

// 3. Main event loop
loop {
    // Tick all groups
    manager.tick_all();
    
    // Process ready events for each group
    for group_id in manager.list_groups() {
        if manager.has_ready(group_id) {
            let ready = manager.ready(group_id).unwrap();
            
            // Handle ready events...
            // (persist entries, send messages, apply commits)
            
            manager.advance(group_id, ready).unwrap();
        }
    }
    
    // Handle incoming messages
    // manager.step(group_id, msg).unwrap();
    
    sleep(Duration::from_millis(100));
}

// 4. Propose write to a range
if manager.is_leader(100) {
    manager.propose(100, vec![], b"data".to_vec()).unwrap();
}
```

## Next Steps

### Transport Layer (In Progress)
- [ ] gRPC/Tonic transport
- [ ] Message routing between nodes
- [ ] Connection pooling
- [ ] Retry and timeout handling

### Integration with Storage
- [ ] Link Raft log to vega-storage
- [ ] Apply committed entries to LSM engine
- [ ] Snapshot generation from storage state

### Advanced Features
- [ ] Joint consensus (for config changes)
- [ ] Learner nodes
- [ ] Pre-vote optimization
- [ ] Leadership transfer

## Performance Considerations

### Election Timeout
- Default: 10 ticks (1 second at 100ms tick)
- Trade-off: Fast election vs. false positives

### Heartbeat Interval
- Default: 3 ticks (300ms at 100ms tick)
- Must be << election timeout

### Message Batching
- `max_inflight_msgs = 256`: Pipeline up to 256 messages
- Improves throughput for log replication

### Log Compaction
- Triggered manually via `compact()`
- Future: Automatic based on log size

## Comparison with Other Systems

| Feature              | VEGA Raft    | CockroachDB  | TiKV         |
|---------------------|--------------|--------------|--------------|
| Multi-Raft          | ✅ Yes       | ✅ Yes       | ✅ Yes       |
| Library             | raft-rs 0.7  | etcd/raft    | raft-rs      |
| Storage Backend     | In-memory    | RocksDB      | RocksDB      |
| Joint Consensus     | 🔜 Planned   | ✅ Yes       | ✅ Yes       |
| Learner Support     | ✅ Yes       | ✅ Yes       | ✅ Yes       |

## References

- [Raft Paper](https://raft.github.io/raft.pdf)
- [raft-rs Documentation](https://docs.rs/raft/)
- [ADR-003: Multi-Raft Strategy](./adr/ADR-003-multi-raft.md)
