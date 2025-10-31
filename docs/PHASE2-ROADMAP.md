# Phase 2 - Distributed Transaction Coordination 🔬

## Overview

**Goal:** Implement distributed transactional semantics by integrating Raft consensus with 2PC coordinator.  
**Status:** 🔜 PLANNED  
**Dependencies:** ✅ Phase 1 (Raft Consensus Layer)  
**Duration:** 4-6 weeks  

---

## 🎯 Core Objectives

### Primary Goals
1. **Transaction Coordinator** - Raft-aware 2PC implementation
2. **Cross-Range Transactions** - Distributed commit protocol
3. **Conflict Resolution** - Write-write conflict detection
4. **Crash Recovery** - Transaction state recovery from Raft log

### Secondary Goals
5. **pgwire Protocol** - PostgreSQL wire protocol support
6. **SQL Executor** - Basic query execution
7. **Range Balancer** - Dynamic range rebalancing
8. **Integration Tests** - Multi-node failure scenarios

---

## 📊 Development Layers

### Layer 1: Transaction Coordinator (Week 1-2)
**Priority:** 🔴 CRITICAL  
**Risk:** Cross-range commit consistency

#### Architecture
```
┌─────────────────────────────────────────────────┐
│         Transaction Coordinator                 │
│  ┌──────────────────────────────────────┐      │
│  │  Prewrite Phase                      │      │
│  │  - Lock acquisition                  │      │
│  │  - Write intents to Raft groups      │      │
│  │  - Conflict detection                │      │
│  └──────────────────────────────────────┘      │
│  ┌──────────────────────────────────────┐      │
│  │  Commit Phase                        │      │
│  │  - HLC timestamp assignment          │      │
│  │  - Raft log commit                   │      │
│  │  - Intent cleanup                    │      │
│  └──────────────────────────────────────┘      │
└─────────────────────────────────────────────────┘
         │                    │
         ▼                    ▼
   Raft Group 1         Raft Group 2
   [Range A]            [Range B]
```

#### Implementation Plan

**1.1 TransactionCoordinator Struct**
```rust
// vega-core/src/coordinator.rs
pub struct TransactionCoordinator {
    /// Active transactions
    active_txns: Arc<RwLock<HashMap<TransactionId, TxnState>>>,
    
    /// Raft group manager for consensus
    raft_groups: Arc<RaftGroupManager>,
    
    /// HLC for timestamp assignment
    clock: Arc<HybridClock>,
    
    /// MVCC storage for reading
    storage: Arc<dyn Storage>,
}

pub enum TxnState {
    Prewriting {
        intents: Vec<WriteIntent>,
        start_ts: Timestamp,
    },
    Committing {
        commit_ts: Timestamp,
        ranges: Vec<GroupId>,
    },
    Committed {
        commit_ts: Timestamp,
    },
    Aborted {
        reason: String,
    },
}
```

**1.2 Prewrite Phase**
```rust
impl TransactionCoordinator {
    /// Prewrite phase: write intents and acquire locks
    pub async fn prewrite(
        &self,
        txn_id: TransactionId,
        writes: Vec<Write>,
    ) -> Result<()> {
        let start_ts = self.clock.now();
        
        // Group writes by range
        let by_range = self.partition_writes_by_range(writes)?;
        
        // Write intents to each Raft group
        for (group_id, range_writes) in by_range {
            let intent = WriteIntent {
                txn_id,
                start_ts,
                writes: range_writes,
                lock_type: LockType::Write,
            };
            
            // Propose to Raft (consensus required)
            self.raft_groups.propose(
                group_id,
                RaftEntry::Prewrite(intent),
            ).await?;
        }
        
        // Update transaction state
        self.active_txns.write().await.insert(
            txn_id,
            TxnState::Prewriting { intents, start_ts },
        );
        
        Ok(())
    }
}
```

**1.3 Commit Phase**
```rust
impl TransactionCoordinator {
    /// Commit phase: assign timestamp and cleanup
    pub async fn commit(
        &self,
        txn_id: TransactionId,
    ) -> Result<Timestamp> {
        let commit_ts = self.clock.now();
        
        let state = self.active_txns.read().await
            .get(&txn_id)
            .ok_or(Error::TxnNotFound)?
            .clone();
        
        match state {
            TxnState::Prewriting { intents, .. } => {
                // Extract all affected ranges
                let ranges: Vec<GroupId> = intents
                    .iter()
                    .map(|i| self.range_for_key(&i.key))
                    .collect();
                
                // Commit to each Raft group
                for group_id in &ranges {
                    self.raft_groups.propose(
                        *group_id,
                        RaftEntry::Commit {
                            txn_id,
                            commit_ts,
                        },
                    ).await?;
                }
                
                // Update state
                self.active_txns.write().await.insert(
                    txn_id,
                    TxnState::Committed { commit_ts },
                );
                
                Ok(commit_ts)
            }
            _ => Err(Error::InvalidState),
        }
    }
}
```

**1.4 Conflict Detection**
```rust
impl TransactionCoordinator {
    /// Check for write-write conflicts
    async fn check_conflicts(
        &self,
        txn_id: TransactionId,
        writes: &[Write],
        start_ts: Timestamp,
    ) -> Result<()> {
        for write in writes {
            // Read latest version
            let existing = self.storage.get_mvcc(
                &write.key,
                Timestamp::MAX,
            ).await?;
            
            if let Some(version) = existing {
                // Check if written after our start_ts
                if version.timestamp > start_ts {
                    return Err(Error::WriteConflict {
                        key: write.key.clone(),
                        our_ts: start_ts,
                        their_ts: version.timestamp,
                    });
                }
                
                // Check for uncommitted intents
                if version.is_intent() {
                    let intent_txn = version.intent_txn_id();
                    if intent_txn != txn_id {
                        return Err(Error::LockConflict {
                            key: write.key.clone(),
                            locked_by: intent_txn,
                        });
                    }
                }
            }
        }
        
        Ok(())
    }
}
```

**Critical Risks:**
- ❌ **Race condition**: Two transactions writing same key in different ranges
- ❌ **Partial commit**: Some ranges commit, others fail
- ✅ **Mitigation**: Use Raft log for atomic decision, implement rollback

---

### Layer 2: SQL Executor & pgwire (Week 3-4)
**Priority:** 🟡 HIGH  
**Risk:** Wire protocol latency

#### pgwire Protocol Implementation

**2.1 Protocol State Machine**
```rust
// vega-proxy/src/pgwire.rs
pub struct PgwireConnection {
    /// TCP connection
    stream: TcpStream,
    
    /// Current session state
    session: Session,
    
    /// Transaction coordinator
    coordinator: Arc<TransactionCoordinator>,
    
    /// Prepared statements
    prepared: HashMap<String, PreparedStatement>,
}

pub enum PgwireState {
    Startup,
    Authenticating,
    Ready,
    InQuery,
    InTransaction,
    InCopy,
    Failed,
}
```

**2.2 Message Handling**
```rust
impl PgwireConnection {
    pub async fn handle_message(&mut self, msg: FrontendMessage) -> Result<()> {
        match msg {
            FrontendMessage::Query(sql) => {
                self.execute_simple_query(sql).await?;
            }
            FrontendMessage::Parse { name, query, param_types } => {
                self.prepare_statement(name, query, param_types).await?;
            }
            FrontendMessage::Bind { portal, statement, params } => {
                self.bind_portal(portal, statement, params).await?;
            }
            FrontendMessage::Execute { portal, max_rows } => {
                self.execute_portal(portal, max_rows).await?;
            }
            FrontendMessage::Sync => {
                self.send_ready_for_query().await?;
            }
            _ => { /* handle other messages */ }
        }
        Ok(())
    }
}
```

**2.3 Query Execution Pipeline**
```rust
// vega-sql/src/executor.rs
pub struct QueryExecutor {
    /// SQL parser
    parser: Parser,
    
    /// Query planner
    planner: Planner,
    
    /// Transaction coordinator
    coordinator: Arc<TransactionCoordinator>,
    
    /// Range router
    router: Arc<RangeRouter>,
}

impl QueryExecutor {
    pub async fn execute(&self, sql: &str) -> Result<ResultSet> {
        // 1. Parse SQL
        let ast = self.parser.parse(sql)?;
        
        // 2. Plan query
        let plan = self.planner.plan(ast)?;
        
        // 3. Route to ranges
        let ranges = self.router.route(&plan)?;
        
        // 4. Execute on each range
        let results = self.execute_distributed(plan, ranges).await?;
        
        // 5. Merge results
        Ok(self.merge_results(results)?)
    }
}
```

**Critical Risks:**
- ❌ **Latency**: Wire protocol overhead
- ❌ **Compatibility**: PostgreSQL client expectations
- ✅ **Mitigation**: Connection pooling, prepared statement caching

---

### Layer 3: Range Balancer (Week 5)
**Priority:** 🟢 MEDIUM  
**Risk:** Leader migration race

#### Hotspot Detection & Rebalancing

**3.1 Hotspot Detector**
```rust
// vega-balancer/src/hotspot.rs
pub struct HotspotDetector {
    /// Range metrics (read/write QPS, CPU, memory)
    metrics: Arc<RwLock<HashMap<GroupId, RangeMetrics>>>,
    
    /// Threshold configuration
    config: HotspotConfig,
}

#[derive(Debug)]
pub struct RangeMetrics {
    pub read_qps: f64,
    pub write_qps: f64,
    pub cpu_usage: f64,
    pub memory_mb: f64,
    pub leader_node: NodeId,
    pub last_updated: Timestamp,
}

impl HotspotDetector {
    /// Detect hot ranges based on metrics
    pub async fn detect_hotspots(&self) -> Vec<GroupId> {
        let metrics = self.metrics.read().await;
        
        metrics.iter()
            .filter(|(_, m)| {
                m.write_qps > self.config.write_qps_threshold ||
                m.read_qps > self.config.read_qps_threshold ||
                m.cpu_usage > self.config.cpu_threshold
            })
            .map(|(id, _)| *id)
            .collect()
    }
}
```

**3.2 Range Splitter**
```rust
// vega-balancer/src/split.rs
pub struct RangeSplitter {
    /// Raft group manager
    raft: Arc<RaftGroupManager>,
    
    /// Metadata service
    meta: Arc<MetadataService>,
}

impl RangeSplitter {
    /// Split hot range into two
    pub async fn split_range(
        &self,
        group_id: GroupId,
        split_key: Vec<u8>,
    ) -> Result<(GroupId, GroupId)> {
        // 1. Create new Raft group for right half
        let new_group_id = self.meta.allocate_group_id().await?;
        
        // 2. Create split proposal
        let split_proposal = SplitProposal {
            old_group: group_id,
            new_group: new_group_id,
            split_key: split_key.clone(),
        };
        
        // 3. Propose to Raft (needs consensus)
        self.raft.propose(
            group_id,
            RaftEntry::Split(split_proposal),
        ).await?;
        
        // 4. Wait for split to complete
        self.wait_for_split(group_id, new_group_id).await?;
        
        // 5. Update metadata
        self.meta.update_range_mapping(
            group_id,
            new_group_id,
            split_key,
        ).await?;
        
        Ok((group_id, new_group_id))
    }
}
```

**3.3 Leader Transfer**
```rust
impl RangeSplitter {
    /// Transfer Raft leader to less loaded node
    pub async fn transfer_leader(
        &self,
        group_id: GroupId,
        target_node: NodeId,
    ) -> Result<()> {
        // 1. Check target node is follower
        let node = self.raft.get_node(group_id, target_node).await?;
        if !node.is_follower() {
            return Err(Error::NotFollower);
        }
        
        // 2. Initiate leader transfer
        self.raft.transfer_leader(group_id, target_node).await?;
        
        // 3. Wait for transfer to complete
        self.wait_for_leader_transfer(group_id, target_node).await?;
        
        Ok(())
    }
}
```

**Critical Risks:**
- ❌ **Split race**: Writes during split operation
- ❌ **Leader migration**: Requests fail during transfer
- ✅ **Mitigation**: Read-only window, redirect requests

---

### Layer 4: Integration Tests (Week 6)
**Priority:** 🔴 CRITICAL  
**Risk:** Network partition simulation

#### Multi-Node Test Scenarios

**4.1 Three-Node Cluster Test**
```rust
// vega-raft/tests/integration_multi_node.rs
#[tokio::test]
async fn test_three_node_leader_election() {
    // Setup 3-node cluster
    let nodes = vec![
        start_node(1, vec![2, 3]).await,
        start_node(2, vec![1, 3]).await,
        start_node(3, vec![1, 2]).await,
    ];
    
    // Wait for leader election
    tokio::time::sleep(Duration::from_secs(2)).await;
    
    // Verify exactly one leader
    let leaders: Vec<_> = nodes.iter()
        .filter(|n| n.is_leader())
        .collect();
    assert_eq!(leaders.len(), 1);
    
    // Kill leader
    let leader_id = leaders[0].id();
    nodes[leader_id - 1].shutdown().await;
    
    // Wait for re-election
    tokio::time::sleep(Duration::from_secs(3)).await;
    
    // Verify new leader elected
    let new_leaders: Vec<_> = nodes.iter()
        .filter(|n| n.id() != leader_id && n.is_leader())
        .collect();
    assert_eq!(new_leaders.len(), 1);
}
```

**4.2 Cross-Range Transaction Test**
```rust
#[tokio::test]
async fn test_cross_range_transaction() {
    // Setup cluster with 2 ranges
    let cluster = setup_cluster(3, 2).await;
    
    let coordinator = cluster.coordinator();
    
    // Start transaction
    let txn_id = coordinator.begin().await.unwrap();
    
    // Write to range 1
    coordinator.put(txn_id, b"key1", b"value1").await.unwrap();
    
    // Write to range 2
    coordinator.put(txn_id, b"key2", b"value2").await.unwrap();
    
    // Commit (should succeed atomically)
    let commit_ts = coordinator.commit(txn_id).await.unwrap();
    
    // Verify both writes visible
    let v1 = coordinator.get(b"key1", commit_ts).await.unwrap();
    let v2 = coordinator.get(b"key2", commit_ts).await.unwrap();
    
    assert_eq!(v1, b"value1");
    assert_eq!(v2, b"value2");
}
```

**4.3 Network Partition Test**
```rust
#[tokio::test]
async fn test_network_partition_recovery() {
    let cluster = setup_cluster(5, 1).await;
    
    // Partition network: [1,2] vs [3,4,5]
    cluster.partition_nodes(vec![1, 2], vec![3, 4, 5]).await;
    
    // Minority partition should not make progress
    let result = cluster.nodes[0].propose(b"data").await;
    assert!(result.is_err());
    
    // Majority partition should work
    let result = cluster.nodes[2].propose(b"data").await;
    assert!(result.is_ok());
    
    // Heal partition
    cluster.heal_partition().await;
    
    // Wait for log replication
    tokio::time::sleep(Duration::from_secs(5)).await;
    
    // Verify all nodes have same log
    let logs: Vec<_> = cluster.nodes.iter()
        .map(|n| n.get_log())
        .collect();
    
    for log in &logs[1..] {
        assert_eq!(&logs[0], log);
    }
}
```

**4.4 Crash Recovery Test**
```rust
#[tokio::test]
async fn test_transaction_recovery_after_crash() {
    let cluster = setup_cluster(3, 1).await;
    let coordinator = cluster.coordinator();
    
    // Start transaction
    let txn_id = coordinator.begin().await.unwrap();
    coordinator.put(txn_id, b"key", b"value").await.unwrap();
    
    // Crash coordinator before commit
    cluster.crash_node(1).await;
    
    // Restart node
    cluster.restart_node(1).await;
    
    // Transaction should be in recovery
    let state = cluster.nodes[0].get_txn_state(txn_id).await.unwrap();
    assert_eq!(state, TxnState::Aborted);
    
    // Key should not be visible
    let result = coordinator.get(b"key", Timestamp::MAX).await;
    assert!(result.is_err());
}
```

---

## 📈 Success Criteria

### Functional Requirements
- [ ] Cross-range transactions commit atomically
- [ ] Write-write conflicts detected correctly
- [ ] Transaction recovery after node crash
- [ ] pgwire protocol supports basic queries
- [ ] Range splits complete without data loss
- [ ] Leader transfers complete without downtime

### Performance Requirements
- [ ] Transaction commit latency < 100ms (p99)
- [ ] pgwire overhead < 10ms per query
- [ ] Range split completes in < 30 seconds
- [ ] Leader transfer completes in < 5 seconds
- [ ] Throughput: 10,000 TPS per node

### Reliability Requirements
- [ ] Zero data loss during network partitions
- [ ] Graceful degradation under node failures
- [ ] No split-brain scenarios
- [ ] Consistent reads across all nodes

---

## 🗓 Timeline

### Week 1-2: Transaction Coordinator
- Day 1-2: TransactionCoordinator struct + prewrite
- Day 3-4: Commit phase + conflict detection
- Day 5-6: Raft log integration
- Day 7-10: Unit tests + debugging

### Week 3-4: pgwire & SQL Executor
- Day 11-13: pgwire protocol state machine
- Day 14-16: SQL parser integration
- Day 17-18: Query executor + range routing
- Day 19-20: Integration tests

### Week 5: Range Balancer
- Day 21-22: Hotspot detector
- Day 23-24: Range splitter
- Day 25-26: Leader transfer
- Day 27-28: Rebalancing policy

### Week 6: Integration & Hardening
- Day 29-30: Multi-node tests
- Day 31-32: Network partition tests
- Day 33-34: Crash recovery tests
- Day 35-36: Performance benchmarks

---

## 🎯 Critical Path

```mermaid
graph TD
    A[Transaction Coordinator] --> B[2PC with Raft]
    B --> C[Cross-Range Transactions]
    C --> D[Integration Tests]
    
    E[pgwire Protocol] --> F[SQL Executor]
    F --> C
    
    G[Range Balancer] --> H[Hotspot Detection]
    H --> I[Dynamic Splits]
    I --> C
```

**Blocking Dependencies:**
1. Transaction Coordinator must be complete before SQL Executor
2. Raft log integration must be done before crash recovery tests
3. Range router must exist before cross-range transactions

---

## 🔧 Implementation Priorities

### Priority 1 (Critical Path)
1. **TransactionCoordinator** - Enables distributed transactions
2. **Raft Log Integration** - Enables consensus on commits
3. **Multi-Node Integration Tests** - Validates correctness

### Priority 2 (High Impact)
4. **pgwire Protocol** - Enables PostgreSQL compatibility
5. **SQL Executor** - Enables query processing
6. **Conflict Detection** - Ensures isolation

### Priority 3 (Nice to Have)
7. **Range Balancer** - Improves performance
8. **Hotspot Detection** - Prevents bottlenecks
9. **Leader Transfer** - Enables load balancing

---

## 🚨 Risk Mitigation

### Technical Risks

| Risk | Impact | Probability | Mitigation |
|------|--------|-------------|------------|
| Cross-range commit inconsistency | HIGH | MEDIUM | Use Raft log for atomic decision |
| Network partition split-brain | HIGH | LOW | Quorum-based consensus |
| Transaction deadlock | MEDIUM | MEDIUM | Timeout + abort |
| pgwire compatibility issues | MEDIUM | HIGH | Extensive testing with pg clients |
| Range split data loss | HIGH | LOW | Read-only window during split |

### Schedule Risks

| Risk | Impact | Probability | Mitigation |
|------|--------|-------------|------------|
| Coordinator complexity underestimated | HIGH | MEDIUM | Iterative development, MVP first |
| pgwire protocol debugging takes long | MEDIUM | HIGH | Use existing libraries (tokio-postgres) |
| Integration test flakiness | LOW | HIGH | Deterministic test framework |

---

## 📚 References

### Papers
- [Spanner: Google's Globally Distributed Database](https://research.google/pubs/pub39966/)
- [Calvin: Fast Distributed Transactions](http://cs.yale.edu/homes/thomson/publications/calvin-sigmod12.pdf)
- [Percolator: Large-scale Incremental Processing](https://research.google/pubs/pub36726/)

### Implementations
- [TiDB Transaction Model](https://docs.pingcap.com/tidb/stable/transaction-overview)
- [CockroachDB Distributed Transactions](https://www.cockroachlabs.com/docs/stable/architecture/transaction-layer.html)
- [PostgreSQL Wire Protocol](https://www.postgresql.org/docs/current/protocol.html)

### Libraries
- [tokio-postgres](https://docs.rs/tokio-postgres/) - PostgreSQL client
- [sqlparser-rs](https://docs.rs/sqlparser/) - SQL parser
- [pgwire](https://docs.rs/pgwire/) - PostgreSQL wire protocol

---

**Status:** 📋 PLANNED  
**Start Date:** TBD  
**Target Completion:** 6 weeks from start  
**Dependencies:** Phase 1 complete ✅

_"From consensus to transactions!"_ 🚀
