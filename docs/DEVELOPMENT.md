# VEGA Development Guide

## Getting Started

### Prerequisites

1. **Rust Toolchain**
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   rustup update stable
   ```

2. **Protocol Buffers Compiler** (for gRPC)
   - **macOS**: `brew install protobuf`
   - **Ubuntu/Debian**: `sudo apt install protobuf-compiler`
   - **Windows**: Download from [GitHub releases](https://github.com/protocolbuffers/protobuf/releases)

3. **Optional: RocksDB dependencies** (if using RocksDB backend)
   - **macOS**: `brew install rocksdb`
   - **Ubuntu/Debian**: `sudo apt install librocksdb-dev`

### Clone and Build

```bash
# Clone repository
git clone https://github.com/vega-db/vega.git
cd vega

# Build all modules
cargo build --release

# Run tests
cargo test --all

# Run with logging
RUST_LOG=info cargo test
```

## Project Structure

```
vega/
├── vega-core/          # Transaction, MVCC, HLC
│   ├── src/
│   │   ├── hlc.rs      # Hybrid Logical Clock
│   │   ├── mvcc.rs     # Multi-Version Concurrency Control
│   │   ├── transaction.rs  # Transaction protocol
│   │   └── types.rs    # Common types
│   └── Cargo.toml
│
├── vega-storage/       # LSM storage engine
│   ├── src/
│   │   ├── wal.rs      # Write-Ahead Log
│   │   ├── memtable.rs # In-memory table
│   │   ├── sstable.rs  # Sorted String Table
│   │   ├── compaction.rs   # Compaction strategies
│   │   └── engine.rs   # Storage engine
│   └── Cargo.toml
│
├── vega-raft/          # Consensus (Phase 1)
├── vega-proxy/         # pgwire protocol (Phase 1)
├── vega-balancer/      # Range placement (Phase 2)
├── vega-meta/          # Metadata service (Phase 2)
├── vega-sql/           # Query planner (Phase 2)
└── vega-tools/         # Admin and bench tools
```

## Development Workflow

### Building

```bash
# Build all modules
cargo build --all

# Build specific module
cargo build -p vega-core

# Build with optimizations
cargo build --release

# Build documentation
cargo doc --all --no-deps --open
```

### Testing

```bash
# Run all tests
cargo test --all

# Run tests for specific module
cargo test -p vega-core

# Run specific test
cargo test -p vega-core test_hlc_monotonicity

# Run with verbose output
cargo test -- --nocapture

# Run tests with logging
RUST_LOG=debug cargo test

# Run ignored tests
cargo test -- --ignored
```

### Formatting and Linting

```bash
# Format code
cargo fmt --all

# Check formatting without modifying
cargo fmt --all -- --check

# Run Clippy (linter)
cargo clippy --all-targets --all-features

# Clippy with strict warnings
cargo clippy --all-targets --all-features -- -D warnings
```

### Benchmarking

```bash
# Run benchmarks
cargo bench

# Benchmark specific module
cargo bench -p vega-storage

# Profile with flamegraph (requires perf on Linux)
cargo flamegraph --bench bench_name
```

## Module Development

### vega-core: Adding a New Feature

1. **Write the implementation**
   ```rust
   // vega-core/src/new_feature.rs
   pub struct NewFeature {
       // ...
   }
   
   impl NewFeature {
       pub fn new() -> Self {
           // ...
       }
   }
   ```

2. **Add tests**
   ```rust
   #[cfg(test)]
   mod tests {
       use super::*;
       
       #[test]
       fn test_new_feature() {
           let feature = NewFeature::new();
           // assertions
       }
   }
   ```

3. **Export from lib.rs**
   ```rust
   // vega-core/src/lib.rs
   pub mod new_feature;
   pub use new_feature::NewFeature;
   ```

### vega-storage: Modifying LSM Engine

1. **Understand the write path**
   ```
   Put → WAL (fsync) → Memtable → (flush) → SSTable
   ```

2. **Key files**
   - `wal.rs`: Durability layer
   - `memtable.rs`: In-memory buffer
   - `sstable.rs`: On-disk format
   - `engine.rs`: Orchestration

3. **Testing storage changes**
   ```bash
   cargo test -p vega-storage
   
   # Test with temporary directories
   # (automatically cleaned up by tempfile crate)
   ```

## Debugging

### Enable Logging

```bash
# Set log level
export RUST_LOG=debug
cargo run

# Per-module logging
export RUST_LOG=vega_core=trace,vega_storage=debug
cargo run

# Log to file
RUST_LOG=debug cargo run 2> vega.log
```

### Using LLDB/GDB

```bash
# Build with debug symbols
cargo build

# Debug with lldb (macOS)
lldb target/debug/vega-server

# Debug with gdb (Linux)
gdb target/debug/vega-server
```

### Memory Debugging (Linux)

```bash
# Valgrind
valgrind --leak-check=full cargo test

# AddressSanitizer
RUSTFLAGS="-Z sanitizer=address" cargo test
```

## Performance Profiling

### CPU Profiling

```bash
# Install perf (Linux)
sudo apt install linux-tools-generic

# Record profile
cargo build --release
perf record --call-graph dwarf ./target/release/vega-bench

# View report
perf report

# Generate flamegraph
cargo install flamegraph
cargo flamegraph --bench your_bench
```

### Memory Profiling

```bash
# Heap profiling with heaptrack (Linux)
heaptrack ./target/release/vega-bench

# Memory usage with time
/usr/bin/time -v cargo test
```

## Common Tasks

### Adding a New Dependency

1. Add to workspace `Cargo.toml`:
   ```toml
   [workspace.dependencies]
   new-crate = "1.0"
   ```

2. Use in module `Cargo.toml`:
   ```toml
   [dependencies]
   new-crate = { workspace = true }
   ```

### Running Admin Tool

```bash
# Build tools
cargo build --release

# Run admin
./target/release/vega-admin status

# Run benchmark
./target/release/vega-bench -w A -o 10000
```

### Property-Based Testing

```rust
use proptest::prelude::*;

proptest! {
    #[test]
    fn test_hlc_ordering(
        ts1 in 0u64..1000000,
        ts2 in 0u64..1000000
    ) {
        let t1 = Timestamp::new(ts1, 0, 1);
        let t2 = Timestamp::new(ts2, 0, 1);
        
        if ts1 < ts2 {
            assert!(t1 < t2);
        }
    }
}
```

## CI/CD (Future)

### GitHub Actions Workflow

```yaml
name: CI
on: [push, pull_request]
jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v2
      - uses: actions-rs/toolchain@v1
        with:
          toolchain: stable
      - run: cargo test --all
      - run: cargo clippy -- -D warnings
```

## Troubleshooting

### Build Errors

**Problem**: `error: linking with 'cc' failed`
- **Solution**: Install build essentials
  ```bash
  # Ubuntu/Debian
  sudo apt install build-essential
  
  # macOS
  xcode-select --install
  ```

**Problem**: `protobuf` not found
- **Solution**: Install protoc (see Prerequisites)

### Test Failures

**Problem**: Tests fail with "Address already in use"
- **Solution**: Each test should use a unique port or temp directory

**Problem**: Flaky timing-dependent tests
- **Solution**: Use `tokio::time::pause()` in tests

### Performance Issues

**Problem**: Debug builds are slow
- **Solution**: Use `--release` for benchmarks

**Problem**: High memory usage during tests
- **Solution**: Run tests sequentially: `cargo test -- --test-threads=1`

## Best Practices

1. **Write tests first**: TDD approach for new features
2. **Document public APIs**: Use `///` doc comments
3. **Error handling**: Use `anyhow::Result` with context
4. **Async code**: Use `tokio::spawn` for background tasks
5. **Unsafe code**: Avoid unless necessary, document why
6. **Dependencies**: Minimize external dependencies
7. **Benchmarks**: Benchmark before optimizing

## Resources

- [Rust Book](https://doc.rust-lang.org/book/)
- [Async Book](https://rust-lang.github.io/async-book/)
- [Tokio Tutorial](https://tokio.rs/tokio/tutorial)
- [Database Internals](https://www.databass.dev/)
- [Designing Data-Intensive Applications](https://dataintensive.net/)

## Getting Help

- Open an [Issue](https://github.com/vega-db/vega/issues)
- Start a [Discussion](https://github.com/vega-db/vega/discussions)
- Read the [Architecture Guide](docs/ARCHITECTURE.md)
- Check [ADRs](docs/adr/)
