# VEGA Quick Start Guide 🚀

Welcome to VEGA - A distributed SQL database built in Rust!

## Prerequisites

- Rust 1.75 or higher
- PostgreSQL client (`psql`) - **Optional** (see [CONNECTING.md](CONNECTING.md) for alternatives)

> **Note:** If you don't have `psql` installed, see **[docs/CONNECTING.md](CONNECTING.md)** for:
> - How to install PostgreSQL client tools
> - GUI client alternatives (DBeaver, pgAdmin)
> - Programming language client examples
> - Quick connection test script

## Single-Node Quick Start

### 1. Build VEGA

```powershell
cargo build --release --package vega-server
```

### 2. Start Server

```powershell
.\target\release\vega-server.exe --config examples\single-node.toml
```

You should see:
```
🚀 Starting VEGA Distributed SQL Database
✅ VEGA server started successfully
📡 PostgreSQL protocol listening on 127.0.0.1:15432
Connect with: psql -h 127.0.0.1 -p 15432 -U vega -d vega
```

### 3. Verify Connection (Optional)

If you don't have `psql` yet, you can test the connection:

```powershell
.\examples\test-connection.ps1
```

This will verify the server is listening and ready to accept connections.

### 4. Connect with psql

```powershell
# Note: Uses port 15432 (not 5432)
psql -h 127.0.0.1 -p 15432 -U vega -d vega

# No password needed - just press Enter if prompted
```

> **Troubleshooting:** If `psql` is not found, see [CONNECTING.md](CONNECTING.md) for installation instructions.

### 5. Try Some SQL

```sql
-- Basic SELECT
SELECT * FROM test;

-- INSERT some data
INSERT INTO users (id, name) VALUES (1, 'Alice');
INSERT INTO users (id, name) VALUES (2, 'Bob');

-- Transaction
BEGIN;
UPDATE users SET name = 'Charlie' WHERE id = 1;
COMMIT;

-- Quit
\q
```

## CLI Options

```
vega-server [OPTIONS]

OPTIONS:
    -c, --config <FILE>      Path to configuration file
        --node-id <N>        Node ID (overrides config)
        --pg-addr <ADDR>     PostgreSQL bind address
        --raft-addr <ADDR>   Raft bind address
        --data-dir <DIR>     Data directory
        --log-level <LEVEL>  Log level (trace|debug|info|warn|error)
    -h, --help               Print help
    -V, --version            Print version
```

## Example Commands

### Start with default config
```powershell
.\target\release\vega-server.exe
```

### Start with custom node ID
```powershell
.\target\release\vega-server.exe --config examples\single-node.toml --node-id 42
```

### Start with debug logging
```powershell
.\target\release\vega-server.exe --log-level debug
```

## 3-Node Cluster (Advanced)

### Terminal 1 - Node 1
```powershell
.\target\release\vega-server.exe --config examples\cluster-node1.toml
```

### Terminal 2 - Node 2
```powershell
.\target\release\vega-server.exe --config examples\cluster-node2.toml
```

### Terminal 3 - Node 3
```powershell
.\target\release\vega-server.exe --config examples\cluster-node3.toml
```

### Connect to any node
```powershell
# Node 1
psql -h 127.0.0.1 -p 5432 -U vega -d vega

# Node 2  
psql -h 127.0.0.1 -p 5433 -U vega -d vega

# Node 3
psql -h 127.0.0.1 -p 5434 -U vega -d vega
```

## Configuration Files

- **examples/single-node.toml** - Single node for development
- **examples/cluster-node1.toml** - Cluster node 1
- **examples/cluster-node2.toml** - Cluster node 2
- **examples/cluster-node3.toml** - Cluster node 3

## What's Working

✅ PostgreSQL wire protocol (psql compatible)
✅ Basic SQL parsing (SELECT, INSERT, UPDATE, DELETE)
✅ Distributed transactions (2PC)
✅ Hybrid Logical Clock timestamps
✅ In-memory storage
✅ Transaction control (BEGIN, COMMIT, ROLLBACK)

## What's Not Yet Implemented

⏳ Persistent storage (RocksDB integration)
⏳ Multi-node Raft replication
⏳ CREATE TABLE / Schema management
⏳ Complex queries (JOINs, aggregations)
⏳ Indexes
⏳ Authentication

## Troubleshooting

### Port already in use
Change the port in config file:
```toml
pg_bind_addr = "127.0.0.1:5433"  # Try different port
```

### Can't connect with psql
1. Check server is running
2. Check firewall settings
3. Try: `psql -h 127.0.0.1 -p 5432 -U vega -d vega`

### Permission denied on data directory
Create directory manually:
```powershell
mkdir data\node1
```

## Development

### Run all tests
```powershell
cargo test --all
```

### Run server in debug mode
```powershell
cargo run --package vega-server -- --log-level debug
```

### Format code
```powershell
cargo fmt --all
```

### Check for issues
```powershell
cargo clippy --all
```

## Architecture

```
┌─────────────┐
│   psql      │ ← PostgreSQL clients
└─────┬───────┘
      │
┌─────▼────────────────────────────┐
│  vega-server                     │
│  ┌────────────────────────────┐  │
│  │  pgwire Protocol Handler   │  │
│  └─────────┬──────────────────┘  │
│            │                      │
│  ┌─────────▼──────────────────┐  │
│  │  SQL Executor              │  │
│  └─────────┬──────────────────┘  │
│            │                      │
│  ┌─────────▼──────────────────┐  │
│  │  Transaction Coordinator   │  │
│  │  (2PC + HLC)               │  │
│  └─────────┬──────────────────┘  │
│            │                      │
│  ┌─────────▼──────────────────┐  │
│  │  Raft Consensus            │  │
│  └─────────┬──────────────────┘  │
│            │                      │
│  ┌─────────▼──────────────────┐  │
│  │  Storage Engine            │  │
│  │  (MemoryStorage/RocksDB)   │  │
│  └────────────────────────────┘  │
└──────────────────────────────────┘
```

## Resources

- **Documentation:** `docs/`
- **Examples:** `examples/`
- **Tests:** Run `cargo test --all`

## Support

For issues and questions:
- GitHub Issues: https://github.com/vega-db/vega/issues
- Documentation: `docs/`

---

**Happy Querying!** 🚀
