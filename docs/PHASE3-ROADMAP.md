# Phase 3 Roadmap: Production-Grade Database Features

**Status**: Planning  
**Goal**: Transform VEGA from working prototype to production-grade distributed database  
**Timeline**: ~4-6 weeks

---

## 🎯 Current Status (Post-Phase 2.5)

### ✅ What Works
- **PostgreSQL Wire Protocol**: Full authentication, connection handling
- **Basic SQL Operations**: SELECT, INSERT, UPDATE, DELETE (969 queries/sec)
- **Transaction Support**: BEGIN, COMMIT, ROLLBACK
- **Performance**: 651 inserts/sec, sub-millisecond queries
- **Test Coverage**: 82/82 tests passing

### ❌ What's Missing
- **DDL Operations**: CREATE TABLE, ALTER TABLE, DROP TABLE
- **Schema Management**: No catalog system, no metadata persistence
- **Query Features**: WHERE clause incomplete, no JOIN/GROUP BY/aggregations
- **Client Compatibility**: DBeaver fails (missing pg_catalog tables)
- **Multi-Node**: Raft implementation exists but not tested/integrated
- **Persistence**: In-memory only, no RocksDB integration

---

## 📋 Phase 3 Milestones

### Milestone 1: DDL Engine (Week 1-2)
**Goal**: Support CREATE TABLE, ALTER TABLE, DROP TABLE

#### 1.1 CREATE TABLE Implementation
**Priority**: CRITICAL (blocks everything else)

**Files to Modify**:
- `vega-sql/src/executor.rs`: Add `Statement::CreateTable` handler
- `vega-storage/src/catalog.rs`: New file - Schema catalog
- `vega-storage/src/table.rs`: Table metadata structures

**Implementation Steps**:
```rust
// 1. Define Table Metadata Structure
pub struct TableMetadata {
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub constraints: Vec<Constraint>,
    pub created_at: u64,  // HLC timestamp
}

pub struct ColumnDef {
    pub name: String,
    pub data_type: DataType,
    pub nullable: bool,
    pub default: Option<Value>,
}

// 2. Schema Catalog (in-memory + persistent)
pub struct SchemaCatalog {
    tables: HashMap<String, TableMetadata>,
    indices: HashMap<String, IndexMetadata>,
}

// 3. Executor Handler
impl Executor {
    async fn execute_create_table(&mut self, stmt: CreateTableStmt) -> Result<QueryResult> {
        // Parse column definitions
        // Validate types
        // Register in catalog
        // Persist metadata
        // Return success
    }
}
```

**Test Cases**:
```sql
-- Basic table creation
CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    name VARCHAR(255) NOT NULL,
    email VARCHAR(255) UNIQUE,
    created_at TIMESTAMP DEFAULT NOW()
);

-- Constraints
CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    user_id INTEGER REFERENCES users(id),
    total DECIMAL(10,2) NOT NULL CHECK (total > 0)
);

-- Error cases
CREATE TABLE users (id INTEGER);  -- Should fail: table exists
CREATE TABLE test ();              -- Should fail: no columns
```

**Success Criteria**:
- ✅ Can create tables with multiple columns
- ✅ Support all PostgreSQL data types (INTEGER, VARCHAR, TIMESTAMP, etc.)
- ✅ Handle constraints (PRIMARY KEY, NOT NULL, UNIQUE, CHECK, FOREIGN KEY)
- ✅ Metadata persisted and survives server restart
- ✅ Proper error messages for duplicates/invalid schemas

---

#### 1.2 ALTER TABLE Implementation
**Priority**: HIGH

**Supported Operations**:
```sql
-- Add column
ALTER TABLE users ADD COLUMN phone VARCHAR(20);

-- Drop column
ALTER TABLE users DROP COLUMN phone;

-- Modify column type
ALTER TABLE users ALTER COLUMN name TYPE TEXT;

-- Add constraint
ALTER TABLE users ADD CONSTRAINT email_unique UNIQUE (email);

-- Drop constraint
ALTER TABLE users DROP CONSTRAINT email_unique;

-- Rename table
ALTER TABLE users RENAME TO customers;

-- Rename column
ALTER TABLE users RENAME COLUMN name TO full_name;
```

**Implementation**:
- Extend `SchemaCatalog` with mutation methods
- Validate constraints before applying
- Handle data migration for type changes
- Update all dependent objects (foreign keys, indices)

**Success Criteria**:
- ✅ All ALTER operations work correctly
- ✅ Data integrity maintained during schema changes
- ✅ Proper rollback on errors

---

#### 1.3 DROP TABLE Implementation
**Priority**: HIGH

**Operations**:
```sql
-- Simple drop
DROP TABLE users;

-- Cascade drop (drop dependent objects)
DROP TABLE users CASCADE;

-- Conditional drop
DROP TABLE IF EXISTS users;
```

**Implementation**:
- Check for dependent foreign keys
- Cascade or block based on option
- Clean up indices and constraints
- Remove from catalog

**Success Criteria**:
- ✅ Table and metadata removed
- ✅ CASCADE correctly drops dependents
- ✅ IF EXISTS works without error

---

### Milestone 2: Schema Catalog & pg_catalog (Week 2-3)
**Goal**: Full schema management + DBeaver compatibility

#### 2.1 In-Memory Catalog
```rust
pub struct SchemaCatalog {
    // Core metadata
    tables: HashMap<String, TableMetadata>,
    columns: HashMap<String, Vec<ColumnMetadata>>,
    indices: HashMap<String, IndexMetadata>,
    constraints: HashMap<String, ConstraintMetadata>,
    
    // Statistics for optimizer
    table_stats: HashMap<String, TableStats>,
    column_stats: HashMap<(String, String), ColumnStats>,
}

pub struct TableStats {
    pub row_count: u64,
    pub size_bytes: u64,
    pub last_analyzed: u64,
}

pub struct ColumnStats {
    pub distinct_values: u64,
    pub null_count: u64,
    pub min_value: Option<Value>,
    pub max_value: Option<Value>,
    pub histogram: Vec<HistogramBucket>,
}
```

#### 2.2 pg_catalog System Tables
**Why**: DBeaver and other clients query these on connection

**Required Tables**:
```sql
-- Database catalog
CREATE TABLE pg_catalog.pg_database (
    oid INTEGER PRIMARY KEY,
    datname VARCHAR(255),
    datdba INTEGER,
    encoding INTEGER,
    datcollate VARCHAR(255),
    datctype VARCHAR(255)
);

-- Table catalog
CREATE TABLE pg_catalog.pg_class (
    oid INTEGER PRIMARY KEY,
    relname VARCHAR(255),
    relnamespace INTEGER,
    relkind CHAR(1),  -- 'r' = table, 'i' = index
    relnatts INTEGER,
    relhasindex BOOLEAN
);

-- Column catalog
CREATE TABLE pg_catalog.pg_attribute (
    attrelid INTEGER,  -- references pg_class.oid
    attname VARCHAR(255),
    atttypid INTEGER,
    attnum INTEGER,
    attnotnull BOOLEAN,
    atthasdef BOOLEAN
);

-- Type catalog
CREATE TABLE pg_catalog.pg_type (
    oid INTEGER PRIMARY KEY,
    typname VARCHAR(255),
    typlen INTEGER,
    typtype CHAR(1)
);

-- Namespace catalog
CREATE TABLE pg_catalog.pg_namespace (
    oid INTEGER PRIMARY KEY,
    nspname VARCHAR(255)
);
```

**Implementation**:
- Virtual tables (no actual storage, generated from catalog)
- Populate on query from `SchemaCatalog`
- Support SELECT on pg_catalog tables

**Success Criteria**:
- ✅ DBeaver connects without errors
- ✅ Shows all user tables in GUI
- ✅ Column information displays correctly
- ✅ pgAdmin/psql \dt works

---

#### 2.3 Information Schema
**Standard SQL schema introspection**

```sql
-- Tables view
CREATE VIEW information_schema.tables AS
SELECT table_catalog, table_schema, table_name, table_type
FROM ...;

-- Columns view
CREATE VIEW information_schema.columns AS
SELECT table_catalog, table_schema, table_name, column_name,
       ordinal_position, data_type, is_nullable
FROM ...;

-- Constraints view
CREATE VIEW information_schema.table_constraints AS
SELECT constraint_catalog, constraint_schema, constraint_name,
       table_name, constraint_type
FROM ...;
```

---

### Milestone 3: Query Execution Enhancements (Week 3-4)
**Goal**: Complete WHERE clause, JOIN, GROUP BY, aggregations

#### 3.1 WHERE Clause Execution
**Current**: Parsed but not executed  
**Target**: Full predicate evaluation

```rust
pub enum Predicate {
    Comparison { left: Expr, op: CompOp, right: Expr },
    BoolOp { op: BoolOp, operands: Vec<Predicate> },
    In { expr: Expr, values: Vec<Value> },
    Between { expr: Expr, low: Value, high: Value },
    Like { expr: Expr, pattern: String },
    IsNull { expr: Expr },
}

impl Executor {
    fn evaluate_predicate(&self, pred: &Predicate, row: &Row) -> Result<bool> {
        match pred {
            Predicate::Comparison { left, op, right } => {
                let lval = self.evaluate_expr(left, row)?;
                let rval = self.evaluate_expr(right, row)?;
                Ok(self.compare(lval, op, rval))
            }
            Predicate::BoolOp { op: BoolOp::And, operands } => {
                Ok(operands.iter().all(|p| self.evaluate_predicate(p, row).unwrap()))
            }
            // ... other cases
        }
    }
}
```

**Test Cases**:
```sql
SELECT * FROM users WHERE age > 18;
SELECT * FROM users WHERE age BETWEEN 18 AND 65;
SELECT * FROM users WHERE name LIKE 'John%';
SELECT * FROM users WHERE email IS NOT NULL;
SELECT * FROM users WHERE age > 18 AND status = 'active';
SELECT * FROM users WHERE age < 18 OR age > 65;
```

---

#### 3.2 JOIN Implementation
**Types to Support**:
- INNER JOIN
- LEFT JOIN
- RIGHT JOIN
- FULL OUTER JOIN
- CROSS JOIN

```rust
pub enum JoinType {
    Inner,
    Left,
    Right,
    Full,
    Cross,
}

pub struct JoinNode {
    pub join_type: JoinType,
    pub left: Box<PlanNode>,
    pub right: Box<PlanNode>,
    pub condition: Option<Predicate>,
}

impl Executor {
    async fn execute_join(&mut self, node: &JoinNode) -> Result<Vec<Row>> {
        let left_rows = self.execute_node(&node.left).await?;
        let right_rows = self.execute_node(&node.right).await?;
        
        match node.join_type {
            JoinType::Inner => self.nested_loop_join(&left_rows, &right_rows, &node.condition),
            // ... other join types
        }
    }
}
```

**Test Cases**:
```sql
-- INNER JOIN
SELECT u.name, o.total 
FROM users u 
INNER JOIN orders o ON u.id = o.user_id;

-- LEFT JOIN
SELECT u.name, COUNT(o.id) 
FROM users u 
LEFT JOIN orders o ON u.id = o.user_id 
GROUP BY u.name;
```

---

#### 3.3 Aggregation Functions
**Functions**: COUNT, SUM, AVG, MIN, MAX, COUNT(DISTINCT)

```rust
pub enum AggFunc {
    Count { distinct: bool, expr: Option<Expr> },
    Sum(Expr),
    Avg(Expr),
    Min(Expr),
    Max(Expr),
}

pub struct AggregateNode {
    pub input: Box<PlanNode>,
    pub group_by: Vec<Expr>,
    pub aggregates: Vec<(String, AggFunc)>,
}
```

**Test Cases**:
```sql
SELECT COUNT(*) FROM users;
SELECT COUNT(DISTINCT email) FROM users;
SELECT AVG(age), MIN(age), MAX(age) FROM users;
SELECT status, COUNT(*) FROM users GROUP BY status;
SELECT status, AVG(age) FROM users GROUP BY status HAVING AVG(age) > 30;
```

---

### Milestone 4: Query Optimizer (Week 4-5)
**Goal**: AST → Logical Plan → Physical Plan → Cost-based optimization

#### 4.1 Query Plan Structure
```rust
// Logical plan (what to do)
pub enum LogicalPlan {
    Scan { table: String, filter: Option<Predicate> },
    Project { input: Box<LogicalPlan>, columns: Vec<Expr> },
    Filter { input: Box<LogicalPlan>, predicate: Predicate },
    Join { left: Box<LogicalPlan>, right: Box<LogicalPlan>, on: Predicate },
    Aggregate { input: Box<LogicalPlan>, group_by: Vec<Expr>, aggs: Vec<AggFunc> },
    Sort { input: Box<LogicalPlan>, order: Vec<(Expr, SortOrder)> },
    Limit { input: Box<LogicalPlan>, count: usize },
}

// Physical plan (how to do it)
pub enum PhysicalPlan {
    SeqScan { table: String, filter: Option<Predicate> },
    IndexScan { table: String, index: String, range: Range<Value> },
    NestedLoopJoin { left: Box<PhysicalPlan>, right: Box<PhysicalPlan> },
    HashJoin { left: Box<PhysicalPlan>, right: Box<PhysicalPlan>, key: Expr },
    SortMergeJoin { left: Box<PhysicalPlan>, right: Box<PhysicalPlan> },
    HashAggregate { input: Box<PhysicalPlan>, groups: Vec<Expr>, aggs: Vec<AggFunc> },
}
```

#### 4.2 Optimization Rules
```rust
pub trait OptimizationRule {
    fn apply(&self, plan: LogicalPlan) -> LogicalPlan;
}

// Predicate pushdown: move filters closer to scans
pub struct PredicatePushdown;

// Join reordering: rearrange joins for efficiency
pub struct JoinReorder;

// Projection pushdown: only select needed columns
pub struct ProjectionPushdown;

// Constant folding: evaluate constants at compile time
pub struct ConstantFolding;

pub struct Optimizer {
    rules: Vec<Box<dyn OptimizationRule>>,
    catalog: Arc<SchemaCatalog>,
}

impl Optimizer {
    pub fn optimize(&self, plan: LogicalPlan) -> LogicalPlan {
        let mut optimized = plan;
        for rule in &self.rules {
            optimized = rule.apply(optimized);
        }
        optimized
    }
}
```

#### 4.3 Cost Model
```rust
pub struct CostEstimator {
    catalog: Arc<SchemaCatalog>,
}

impl CostEstimator {
    pub fn estimate_cost(&self, plan: &PhysicalPlan) -> f64 {
        match plan {
            PhysicalPlan::SeqScan { table, .. } => {
                let stats = self.catalog.get_table_stats(table);
                stats.row_count as f64 * 1.0  // Cost per row
            }
            PhysicalPlan::IndexScan { table, .. } => {
                let stats = self.catalog.get_table_stats(table);
                (stats.row_count as f64 * 0.01).max(1.0)  // Log(N) for index
            }
            PhysicalPlan::HashJoin { left, right, .. } => {
                let left_cost = self.estimate_cost(left);
                let right_cost = self.estimate_cost(right);
                left_cost + right_cost + (left_cost * right_cost * 0.01)
            }
            // ... other cases
        }
    }
}
```

**Success Criteria**:
- ✅ Complex queries have execution plans
- ✅ EXPLAIN shows plan tree
- ✅ Optimizer chooses index scans when beneficial
- ✅ Join order optimized for multi-table queries

---

### Milestone 5: Persistent Storage (Week 5-6)
**Goal**: RocksDB integration + crash recovery

#### 5.1 RocksDB Integration
```toml
# Cargo.toml
[dependencies]
rocksdb = "0.21"
```

```rust
pub struct RocksDBStorage {
    db: Arc<rocksdb::DB>,
    catalog_cf: ColumnFamily,
    data_cf: ColumnFamily,
    raft_log_cf: ColumnFamily,
}

impl RocksDBStorage {
    pub fn new(path: &str) -> Result<Self> {
        let mut opts = rocksdb::Options::default();
        opts.create_if_missing(true);
        opts.create_missing_column_families(true);
        
        let db = rocksdb::DB::open_cf(
            &opts,
            path,
            vec!["catalog", "data", "raft_log"]
        )?;
        
        Ok(Self { db, ... })
    }
    
    pub async fn write_row(&self, table: &str, key: &[u8], value: &[u8]) -> Result<()> {
        let cf = self.data_cf;
        self.db.put_cf(&cf, key, value)?;
        Ok(())
    }
    
    pub async fn read_row(&self, table: &str, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let cf = self.data_cf;
        Ok(self.db.get_cf(&cf, key)?)
    }
}
```

#### 5.2 Data Encoding
```rust
// Row format: [version:1][column_count:2][bitmap:N][data]
pub fn encode_row(row: &Row, schema: &TableSchema) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.push(1);  // Version
    buf.extend_from_slice(&(row.values.len() as u16).to_be_bytes());
    
    // Null bitmap
    let bitmap = create_null_bitmap(&row.values);
    buf.extend_from_slice(&bitmap);
    
    // Encode values
    for (value, col_type) in row.values.iter().zip(&schema.columns) {
        encode_value(&mut buf, value, col_type);
    }
    
    buf
}
```

#### 5.3 Crash Recovery
```rust
pub struct WAL {
    log: Arc<RocksDB>,
    current_lsn: AtomicU64,
}

impl WAL {
    pub async fn append(&self, entry: LogEntry) -> Result<u64> {
        let lsn = self.current_lsn.fetch_add(1, Ordering::SeqCst);
        let key = lsn.to_be_bytes();
        let value = bincode::serialize(&entry)?;
        self.log.put(&key, &value)?;
        Ok(lsn)
    }
    
    pub async fn recover(&self) -> Result<Vec<LogEntry>> {
        let mut entries = Vec::new();
        let iter = self.log.iterator(rocksdb::IteratorMode::Start);
        for (_, value) in iter {
            let entry: LogEntry = bincode::deserialize(&value)?;
            entries.push(entry);
        }
        Ok(entries)
    }
}
```

---

### Milestone 6: Multi-Node Raft Cluster (Week 6)
**Goal**: Test 3-node cluster with real replication

#### 6.1 Cluster Setup Test
```bash
# Terminal 1
cargo run --package vega-server -- --config examples/cluster-node1.toml

# Terminal 2
cargo run --package vega-server -- --config examples/cluster-node2.toml

# Terminal 3
cargo run --package vega-server -- --config examples/cluster-node3.toml

# Test client
psql -h 127.0.0.1 -p 15432 -U vega -d vega
```

#### 6.2 Replication Test Cases
```sql
-- Connect to leader
CREATE TABLE test (id INTEGER PRIMARY KEY, value TEXT);

-- Verify on follower 1
SELECT * FROM test;  -- Should see table

-- Insert on leader
INSERT INTO test VALUES (1, 'hello');

-- Verify on follower 2
SELECT * FROM test WHERE id = 1;  -- Should return 'hello'

-- Leader failure: kill node1
-- Node2 or Node3 should become leader

-- Write to new leader
INSERT INTO test VALUES (2, 'world');

-- Restart node1: should catch up via log replay
```

#### 6.3 Consistency Verification
```rust
#[tokio::test]
async fn test_linearizability() {
    let cluster = start_test_cluster(3).await;
    
    // Write to leader
    let leader = cluster.get_leader();
    leader.execute("INSERT INTO test VALUES (1, 'a')").await?;
    
    // Read from all nodes
    for node in cluster.nodes() {
        let result = node.execute("SELECT * FROM test WHERE id = 1").await?;
        assert_eq!(result, vec![Row { values: vec![1.into(), "a".into()] }]);
    }
}
```

---

## 🎯 Success Criteria (Phase 3 Complete)

### Functional Requirements
- ✅ Full DDL support: CREATE/ALTER/DROP TABLE
- ✅ Schema catalog with pg_catalog tables
- ✅ WHERE clause with all operators
- ✅ JOIN operations (INNER, LEFT, RIGHT, FULL, CROSS)
- ✅ Aggregation functions (COUNT, SUM, AVG, MIN, MAX)
- ✅ GROUP BY / HAVING clauses
- ✅ Query optimizer with cost-based decisions
- ✅ Persistent storage with RocksDB
- ✅ Multi-node Raft cluster working
- ✅ Crash recovery and log replay

### Client Compatibility
- ✅ DBeaver connects and shows schema
- ✅ pgAdmin works
- ✅ psql \dt, \d, \dt+ commands work
- ✅ All PostgreSQL client libraries connect

### Performance Benchmarks
- ✅ CREATE TABLE: < 10ms
- ✅ INSERT: > 500 inserts/sec
- ✅ SELECT (simple): < 1ms
- ✅ SELECT (complex with JOIN): < 50ms for 1000 rows
- ✅ Aggregation: < 100ms for 10,000 rows
- ✅ Replication lag: < 10ms in 3-node cluster

### Test Coverage
- ✅ All DDL operations tested
- ✅ All query types tested
- ✅ Optimizer rules verified
- ✅ Cluster failure scenarios tested
- ✅ Crash recovery tested

---

## 📊 Implementation Order

**Week 1**: DDL Engine
- Day 1-2: CREATE TABLE implementation
- Day 3-4: Table metadata + catalog
- Day 5-6: ALTER TABLE + DROP TABLE
- Day 7: Integration tests

**Week 2**: Schema Catalog
- Day 1-2: In-memory catalog structure
- Day 3-4: pg_catalog system tables
- Day 5-6: Information schema
- Day 7: DBeaver testing

**Week 3**: Query Features
- Day 1-2: WHERE clause execution
- Day 3-4: JOIN implementation
- Day 5-6: Aggregation functions
- Day 7: GROUP BY / HAVING

**Week 4**: Query Optimizer
- Day 1-2: Logical plan structure
- Day 3-4: Physical plan + cost model
- Day 5-6: Optimization rules
- Day 7: EXPLAIN command

**Week 5**: Persistence
- Day 1-2: RocksDB integration
- Day 3-4: Data encoding/decoding
- Day 5-6: WAL + crash recovery
- Day 7: Performance testing

**Week 6**: Multi-Node Cluster
- Day 1-2: Cluster setup testing
- Day 3-4: Replication verification
- Day 5-6: Failure scenarios
- Day 7: Final integration tests

---

## 🚀 Next Steps

1. **Start with DDL Engine** - Most critical, blocks everything
2. **Build incrementally** - Test each component thoroughly
3. **Maintain test suite** - Every new feature needs tests
4. **Document as you go** - Update ARCHITECTURE.md
5. **Performance tracking** - Benchmark each milestone

**Ready to start?** Let's begin with CREATE TABLE implementation! 🔥
