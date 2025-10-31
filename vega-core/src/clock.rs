// Copyright 2025 VEGA Project
// Hybrid Clock wrapper for coordinator

use crate::hlc::{HybridLogicalClock, Timestamp};
use std::sync::Arc;

/// Wrapper around HybridLogicalClock for coordinator use
pub struct HybridClock {
    inner: Arc<HybridLogicalClock>,
}

impl HybridClock {
    /// Create a new HybridClock with node ID
    pub fn new(node_id: u64) -> Self {
        Self {
            inner: HybridLogicalClock::new(node_id),
        }
    }

    /// Get current timestamp
    pub fn now(&self) -> Timestamp {
        self.inner.now()
    }

    /// Update with external timestamp
    pub fn update(&self, external: Timestamp) -> Timestamp {
        self.inner.update(external)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clock_now() {
        let clock = HybridClock::new(1);
        let ts1 = clock.now();
        let ts2 = clock.now();
        assert!(ts2.physical >= ts1.physical);
    }

    #[test]
    fn test_clock_update() {
        let clock = HybridClock::new(1);
        let external = Timestamp {
            physical: 1000,
            logical: 5,
            node_id: 2,
        };
        let updated = clock.update(external);
        assert!(updated.physical >= external.physical);
    }
}
