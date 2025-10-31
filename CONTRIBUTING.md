# Contributing to VEGA

Thank you for your interest in contributing to VEGA! This document provides guidelines for contributing.

## Code of Conduct

- Be respectful and inclusive
- Constructive criticism only
- Help others learn and grow

## How to Contribute

### Reporting Bugs
1. Check if the bug is already reported in [Issues](https://github.com/vega-db/vega/issues)
2. If not, create a new issue with:
   - Clear title and description
   - Steps to reproduce
   - Expected vs actual behavior
   - VEGA version and environment details

### Suggesting Features
1. Open an issue with the `enhancement` label
2. Describe the feature and use case
3. Discuss design before implementing

### Submitting Pull Requests

1. **Fork and Clone**
   ```bash
   git clone https://github.com/YOUR_USERNAME/vega.git
   cd vega
   ```

2. **Create a Branch**
   ```bash
   git checkout -b feature/your-feature-name
   ```

3. **Make Changes**
   - Follow Rust conventions (use `cargo fmt`)
   - Add tests for new functionality
   - Update documentation

4. **Test**
   ```bash
   cargo test --all
   cargo clippy --all-targets --all-features
   ```

5. **Commit**
   ```bash
   git commit -m "feat: add your feature"
   ```
   
   Follow [Conventional Commits](https://www.conventionalcommits.org/):
   - `feat:` New feature
   - `fix:` Bug fix
   - `docs:` Documentation
   - `test:` Tests
   - `refactor:` Code refactoring
   - `perf:` Performance improvement

6. **Push and Create PR**
   ```bash
   git push origin feature/your-feature-name
   ```
   
   Then create a Pull Request on GitHub.

## Development Setup

### Prerequisites
- Rust 1.75+ (`rustup update`)
- `protoc` (Protocol Buffers compiler)

### Build
```bash
cargo build --all
```

### Run Tests
```bash
# All tests
cargo test --all

# Specific module
cargo test -p vega-core

# With logging
RUST_LOG=debug cargo test
```

### Run Benchmarks
```bash
cargo bench
```

### Format and Lint
```bash
# Format
cargo fmt --all

# Lint
cargo clippy --all-targets --all-features -- -D warnings
```

## Project Structure

```
vega/
├── vega-core/       # Transaction, MVCC, HLC
├── vega-storage/    # WAL, Memtable, SSTable
├── vega-raft/       # Consensus layer
├── vega-proxy/      # pgwire protocol
├── vega-balancer/   # Range placement
├── vega-meta/       # Metadata service
├── vega-sql/        # Query planner
├── vega-tools/      # Admin and bench tools
└── docs/            # Documentation
```

## Coding Guidelines

### Rust Style
- Use `cargo fmt` (rustfmt)
- Follow [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- Prefer explicit over implicit
- Document public APIs

### Testing
- Unit tests in same file as code (`#[cfg(test)] mod tests`)
- Integration tests in `tests/` directory
- Use property-based testing (proptest) for complex logic

### Documentation
- Document all public APIs with `///` comments
- Include examples in doc comments
- Update `docs/` for architectural changes

### Error Handling
- Use `anyhow::Result` for application errors
- Use `thiserror` for library errors
- Provide context with `.context()`

### Performance
- Benchmark changes with `cargo bench`
- Profile with `perf` or `flamegraph`
- Avoid allocations in hot paths

## Architecture Decisions

Major design decisions are documented in [ADRs](docs/adr/):
- ADR-001: Hybrid Logical Clocks
- ADR-002: LSM Tree Storage
- ADR-003: Multi-Raft
- ADR-004: Rust Language Choice

When making architectural changes, create a new ADR.

## Questions?

- Open a [Discussion](https://github.com/vega-db/vega/discussions)
- Join our community (coming soon)
- Ask in pull request comments

Thank you for contributing to VEGA! 🚀
