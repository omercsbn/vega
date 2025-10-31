//! Hybrid Logical Clock (HLC) Implementation
//!
//! HLC provides a globally ordered timestamp without requiring tight clock synchronization.
//! It combines physical time (wall clock) with logical counters to create a total order.
//!
//! Format: (physical_millis, logical_counter, node_id)

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};

/// A globally ordered timestamp combining physical and logical components
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Timestamp {
    /// Physical time in milliseconds since UNIX epoch
    pub physical: u64,
    /// Logical counter for ordering events at the same physical time
    pub logical: u64,
    /// Node identifier to break ties
    pub node_id: u64,
}

impl Timestamp {
    /// Create a new timestamp
    pub fn new(physical: u64, logical: u64, node_id: u64) -> Self {
        Self {
            physical,
            logical,
            node_id,
        }
    }

    /// Create a zero timestamp (minimum value)
    pub fn zero() -> Self {
        Self {
            physical: 0,
            logical: 0,
            node_id: 0,
        }
    }

    /// Create a maximum timestamp
    pub fn max() -> Self {
        Self {
            physical: u64::MAX,
            logical: u64::MAX,
            node_id: u64::MAX,
        }
    }

    /// Check if this timestamp is after another
    pub fn is_after(&self, other: &Timestamp) -> bool {
        self > other
    }

    /// Check if this timestamp is before another
    pub fn is_before(&self, other: &Timestamp) -> bool {
        self < other
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.physical, self.logical, self.node_id)
    }
}

/// Hybrid Logical Clock for a node
pub struct HybridLogicalClock {
    node_id: u64,
    last_physical: AtomicU64,
    last_logical: AtomicU64,
}

impl HybridLogicalClock {
    /// Create a new HLC for a given node
    pub fn new(node_id: u64) -> Arc<Self> {
        Arc::new(Self {
            node_id,
            last_physical: AtomicU64::new(0),
            last_logical: AtomicU64::new(0),
        })
    }

    /// Get current wall time in milliseconds
    fn wall_time_millis() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("Time went backwards")
            .as_millis() as u64
    }

    /// Generate a new timestamp (monotonically increasing)
    pub fn now(&self) -> Timestamp {
        let wall_time = Self::wall_time_millis();
        let last_physical = self.last_physical.load(Ordering::Acquire);
        let last_logical = self.last_logical.load(Ordering::Acquire);

        let (physical, logical) = if wall_time > last_physical {
            // Physical time advanced, reset logical counter
            (wall_time, 0)
        } else {
            // Same or earlier physical time, increment logical counter
            (last_physical, last_logical + 1)
        };

        // Update stored values
        self.last_physical.store(physical, Ordering::Release);
        self.last_logical.store(logical, Ordering::Release);

        Timestamp::new(physical, logical, self.node_id)
    }

    /// Update clock based on received timestamp (for clock synchronization)
    pub fn update(&self, received: Timestamp) -> Timestamp {
        let wall_time = Self::wall_time_millis();
        let last_physical = self.last_physical.load(Ordering::Acquire);
        let last_logical = self.last_logical.load(Ordering::Acquire);

        let max_physical = wall_time.max(last_physical).max(received.physical);

        let logical = if max_physical == last_physical && max_physical == received.physical {
            // All three are equal, take max logical + 1
            last_logical.max(received.logical) + 1
        } else if max_physical == last_physical {
            last_logical + 1
        } else if max_physical == received.physical {
            received.logical + 1
        } else {
            // wall_time is max, reset logical
            0
        };

        // Update stored values
        self.last_physical.store(max_physical, Ordering::Release);
        self.last_logical.store(logical, Ordering::Release);

        Timestamp::new(max_physical, logical, self.node_id)
    }

    /// Get node ID
    pub fn node_id(&self) -> u64 {
        self.node_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timestamp_ordering() {
        let t1 = Timestamp::new(100, 0, 1);
        let t2 = Timestamp::new(100, 1, 1);
        let t3 = Timestamp::new(101, 0, 1);

        assert!(t1 < t2);
        assert!(t2 < t3);
        assert!(t1 < t3);
    }

    #[test]
    fn test_hlc_monotonicity() {
        let hlc = HybridLogicalClock::new(1);
        let t1 = hlc.now();
        std::thread::sleep(std::time::Duration::from_millis(1));
        let t2 = hlc.now();
        let t3 = hlc.now();

        assert!(t1 < t2);
        assert!(t2 < t3);
    }

    #[test]
    fn test_hlc_update() {
        let hlc = HybridLogicalClock::new(1);
        let t1 = hlc.now();
        
        // Simulate receiving a timestamp from the future
        let future_ts = Timestamp::new(t1.physical + 1000, 5, 2);
        let t2 = hlc.update(future_ts);

        // Our clock should advance
        assert!(t2.physical >= future_ts.physical);
        assert!(t2.is_after(&t1));
    }

    #[test]
    fn test_timestamp_zero_max() {
        let zero = Timestamp::zero();
        let max = Timestamp::max();
        let normal = Timestamp::new(100, 50, 1);

        assert!(zero < normal);
        assert!(normal < max);
        assert!(zero < max);
    }
}
