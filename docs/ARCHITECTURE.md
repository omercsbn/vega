# VEGA Architecture

## Overview

VEGA is a planet-scale distributed database that combines:
- **Global ACID transactions** using Hybrid Logical Clocks (HLC)
- **Multi-Version Concurrency Control (MVCC)** for snapshot isolation
- **Multi-Raft consensus** for fault tolerance
- **LSM-tree storage** for write optimization
- **PostgreSQL wire protocol** for compatibility

## System Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                     Client Applications                      │
│                 (PostgreSQL-compatible)                      │
└────────────────────────────┬────────────────────────────────┘
                             │
                             ▼
┌─────────────────────────────────────────────────────────────┐
│                      vega-proxy                              │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐      │
│  │  pgwire       │  │  SQL Parser  │  │  Router      │      │
│  │  Protocol     │  │              │  │              │      │
│  └──────────────┘  └──────────────┘  └──────────────┘      │
└────────────────────────────┬────────────────────────────────┘
                             │
                             ▼
┌─────────────────────────────────────────────────────────────┐
│                      vega-core                               │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐      │
│  │  HLC         │  │  MVCC        │  │  Transaction │      │
│  │  Timestamp   │  │  Keys/Values │  │  Manager     │      │
│  └──────────────┘  └──────────────┘  └──────────────┘      │
└────────────────────────────┬────────────────────────────────┘
                             │
         ┌───────────────────┼───────────────────┐
         ▼                   ▼                   ▼
┌─────────────────┐  ┌─────────────────┐  ┌─────────────────┐
│  vega-storage   │  │   vega-raft     │  │  vega-balancer  │
│  ┌───────────┐  │  │  ┌───────────┐  │  │  ┌───────────┐  │
│  │ WAL       │  │  │  │ Consensus │  │  │  │ Range     │  │
│  │ Memtable  │  │  │  │ Leader    │  │  │  │ Split     │  │
│  │ SSTable   │  │  │  │ Lease     │  │  │  │ Placement │  │
│  └───────────┘  │  │  └───────────┘  │  │  └───────────┘  │
└─────────────────┘  └─────────────────┘  └─────────────────┘
                             │
                             ▼
                     ┌─────────────────┐
                     │   vega-meta     │
                     │  ┌───────────┐  │
                     │  │ Directory │  │
                     │  │ Schema    │  │
                     │  │ Discovery │  │
                     │  └───────────┘  │
                     └─────────────────┘
```

## Core Components

### 1. Transaction Layer (vega-core)

#### Hybrid Logical Clock (HLC)
- **Purpose**: Global ordering without TrueTime
- **Format**: `(physical_millis, logical_counter, node_id)`
- **Properties**:
  - Monotonically increasing
  - Captures causality
  - No tight clock synchronization required

#### MVCC (Multi-Version Concurrency Control)
- **Key encoding**: `/<tenant>/<db>/<table>/<pk>/<column>`
- **Versioning**: Each key can have multiple versions, each with a timestamp
- **Visibility rule**: Version is visible if `version_ts ≤ read_ts` and not tombstone
- **Garbage collection**: Old versions can be cleaned up after snapshot window

#### Transaction Protocol (2PC)
1. **Begin**: Assign `start_ts` from TSO (Timestamp Oracle)
2. **Read**: Snapshot reads at `start_ts`
3. **Write**: Buffer writes in transaction
4. **Prewrite**: 
   - Check for conflicts
   - Write intents (locks) with `start_ts`
   - Participants respond OK/Abort
5. **Commit**:
   - Coordinator gets `commit_ts` from TSO
   - Participants apply writes at `commit_ts`
   - Remove intents
   - Transaction visible

### 2. Storage Layer (vega-storage)

#### Write Path
```
Write → WAL (fsync) → Memtable → (when full) → Flush to SSTable
```

#### Read Path
```
Read → Memtable (latest) → SSTable-N → ... → SSTable-0 (oldest)
```

#### LSM Tree Components

**Write-Ahead Log (WAL)**
- Every write goes to WAL first
- fsync for durability
- Replay on crash recovery
- Truncated after successful flush

**Memtable**
- In-memory sorted structure (BTreeMap in MVP, skiplist in production)
- Fixed capacity (e.g., 64MB)
- Flushes to SSTable when full

**SSTable (Sorted String Table)**
- Immutable on-disk structure
- Format: `[Entries] [Index] [Footer]`
- Checksum verification
- Supports point lookup and range scan

**Compaction**
- Merges multiple SSTables
- Removes tombstones and old versions
- Strategies: Size-tiered, Leveled, Hybrid
- Triggered by: number of files, total size, or manual

### 3. Consensus Layer (vega-raft)

#### Multi-Raft Architecture
- **One Raft group per range**: Each data range has its own Raft group
- **Leader-per-range**: Different ranges can have different leaders
- **Replication factor**: Typically 3 (quorum of 2)

#### Raft Operations
- **Leader election**: Bully algorithm with randomized timeout
- **Log replication**: Leader → Followers
- **Commit**: Once majority acks, commit and apply
- **Lease**: Leader holds lease for linearizable reads

#### Lease-Based Reads
- Leader acquires time-bounded lease
- Linearizable reads go to leader (no Raft round-trip)
- Follower reads are stale but fast

### 4. Proxy Layer (vega-proxy)

#### pgwire Protocol
- PostgreSQL wire protocol v3.0
- Supports:
  - Simple query protocol
  - Extended query protocol (prepared statements)
  - COPY protocol (Phase 2+)

#### SQL Subset (MVP)
- `SELECT * FROM table WHERE pk = ?`
- `INSERT INTO table VALUES (...)`
- `UPDATE table SET ... WHERE pk = ?`
- `DELETE FROM table WHERE pk = ?`

#### Query Routing
- Parse SQL to extract key ranges
- Map key ranges to Raft groups/leaders
- Execute on appropriate nodes
- Aggregate results

### 5. Placement Layer (vega-balancer)

#### Range Sharding
- **Range**: `[start_key, end_key)` continuous key space
- **Split trigger**: Size > threshold, QPS > threshold
- **Merge trigger**: Size < threshold, QPS < threshold

#### Lease Management
- **Leaseholder**: Node with exclusive write lease
- **Lease transfer**: Migrate lease to reduce latency
- **Lease renewal**: Periodic heartbeat

#### Replica Placement
- **Constraints**:
  - Rack diversity
  - Availability zone diversity
  - Region diversity (multi-region)
- **Rebalancing**: Move replicas based on load, latency

### 6. Metadata Layer (vega-meta)

#### Cluster Directory
- Tenants → Databases → Tables → Ranges → Replicas
- Stored in Raft-backed meta service
- Versioned with schema changes

#### Schema Registry
- DDL as meta-transactions
- Schema versioning
- Online schema changes (Phase 4)

#### Service Discovery
- Gossip-based node discovery
- Health checking
- Membership changes

## Data Model

### Key Space
```
/<tenant>/<database>/<table>/<primary_key>/<column>
```

Example:
```
/tenant1/mydb/users/user_12345/name
/tenant1/mydb/users/user_12345/email
/tenant1/mydb/orders/order_67890/total
```

### Multi-Tenancy
- Tenant ID in key prefix
- Isolation at key-space level
- Resource quotas per tenant

### Range Layout
```
Range 1: [/tenant1/mydb/users/a, /tenant1/mydb/users/m)
Range 2: [/tenant1/mydb/users/m, /tenant1/mydb/users/z)
Range 3: [/tenant1/mydb/orders/0, /tenant1/mydb/orders/9999)
```

## Consistency Guarantees

### Transaction Isolation
- **Snapshot Isolation (SI)**: MVP, Phase 1-2
- **Serializable Snapshot Isolation (SSI)**: Phase 3+

### Read Policies
- **Linearizable read**: Read from leaseholder (strong consistency)
- **Follower read**: Read from follower at `safe_ts` (eventual consistency, lower latency)

### Write Policies
- **Synchronous replication**: Wait for quorum (default)
- **Asynchronous replication**: Background replication to distant regions (Phase 3+)

## Failure Handling

### Node Failure
- Raft detects via heartbeat timeout
- Election triggered in affected groups
- Reads/writes continue with majority

### Network Partition
- Minority partition: Cannot commit (no quorum)
- Majority partition: Continues operation
- Lease prevents split-brain

### Data Corruption
- WAL checksum
- SSTable checksum
- Background verifier (Phase 4)

## Performance Characteristics

### Latency Targets

| Operation | Single-Region | Multi-Region |
|-----------|---------------|--------------|
| Point read (p50) | < 3ms | < 5ms (local) |
| Point write (p95) | < 15ms | < 60-120ms |
| Range scan (1000 rows) | < 50ms | < 100ms |

### Throughput Targets

| Workload | Target |
|----------|--------|
| Point reads | 50-100k ops/s/node |
| Point writes | 30-60k ops/s/node |
| Mixed (50/50) | 40-80k ops/s/node |

### Scalability
- **Horizontal**: Add nodes to increase capacity
- **Vertical**: Larger nodes for hot ranges
- **Geo-distribution**: Deploy across regions

## Trade-offs

### Consistency vs Latency
- Strong consistency: Higher latency (wait for quorum)
- Eventual consistency: Lower latency (read from local follower)
- Tunable per-query via read policy

### Write Amplification
- LSM tree: Multiple writes per compaction
- Mitigation: Tune compaction parameters, use leveled strategy

### Storage vs Performance
- More SSTables: More reads required
- Fewer SSTables: More compaction overhead
- Tunable via compaction trigger

## Future Work (Phase 4+)

- Online schema changes (DDL)
- Change data capture (CDC)
- Secondary indexes (global and local)
- JOIN support
- Aggregation and GROUP BY
- Full-text search
- Geo-partitioning policies
- Multi-version garbage collection
- Automatic range rebalancing
- Cost-based query optimizer
- Query result caching
