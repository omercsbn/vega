//! Range Split and Merge Logic
//!
//! This module implements range splitting and merging for load balancing.
//! Ranges are split when they grow too large or have high load,
//! and merged when they become too small.

use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Range metadata
#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    /// Range ID
    pub id: u64,
    /// Start key (inclusive)
    pub start_key: Vec<u8>,
    /// End key (exclusive)
    pub end_key: Vec<u8>,
    /// Approximate size in bytes
    pub size_bytes: u64,
    /// Number of keys
    pub key_count: u64,
    /// QPS (queries per second)
    pub qps: u64,
}

impl Range {
    /// Create a new range
    pub fn new(id: u64, start_key: Vec<u8>, end_key: Vec<u8>) -> Self {
        Self {
            id,
            start_key,
            end_key,
            size_bytes: 0,
            key_count: 0,
            qps: 0,
        }
    }

    /// Check if range should be split
    pub fn should_split(&self, config: &SplitConfig) -> bool {
        self.size_bytes >= config.max_range_size_bytes
            || self.key_count >= config.max_range_keys
            || self.qps >= config.max_range_qps
    }

    /// Check if range can be merged with another
    pub fn can_merge_with(&self, other: &Range, config: &SplitConfig) -> bool {
        // Check if ranges are adjacent
        if self.end_key != other.start_key {
            return false;
        }

        // Check if merged range would be within limits
        let merged_size = self.size_bytes + other.size_bytes;
        let merged_keys = self.key_count + other.key_count;
        let merged_qps = self.qps + other.qps;

        merged_size < config.max_range_size_bytes
            && merged_keys < config.max_range_keys
            && merged_qps < config.max_range_qps
    }

    /// Split range at midpoint
    pub fn split(&self, new_id: u64) -> Result<(Range, Range)> {
        if self.start_key >= self.end_key {
            return Err(anyhow!("Invalid range: start_key >= end_key"));
        }

        // Calculate split key (simplified - use midpoint)
        let split_key = self.calculate_split_key();

        // Create left range (keep original ID)
        let left = Range {
            id: self.id,
            start_key: self.start_key.clone(),
            end_key: split_key.clone(),
            size_bytes: self.size_bytes / 2,
            key_count: self.key_count / 2,
            qps: self.qps / 2,
        };

        // Create right range (new ID)
        let right = Range {
            id: new_id,
            start_key: split_key,
            end_key: self.end_key.clone(),
            size_bytes: self.size_bytes / 2,
            key_count: self.key_count / 2,
            qps: self.qps / 2,
        };

        Ok((left, right))
    }

    /// Calculate split key (midpoint for now)
    fn calculate_split_key(&self) -> Vec<u8> {
        // Simplified: just take byte-wise midpoint
        let mut split = Vec::new();
        let len = self.start_key.len().min(self.end_key.len());

        for i in 0..len {
            let mid = (self.start_key[i] as u16 + self.end_key[i] as u16) / 2;
            split.push(mid as u8);
        }

        // If split equals start, increment
        if split == self.start_key {
            if let Some(last) = split.last_mut() {
                *last = last.wrapping_add(1);
            }
        }

        split
    }
}

/// Configuration for split/merge decisions
#[derive(Debug, Clone)]
pub struct SplitConfig {
    /// Maximum range size in bytes
    pub max_range_size_bytes: u64,
    /// Maximum number of keys per range
    pub max_range_keys: u64,
    /// Maximum QPS per range
    pub max_range_qps: u64,
    /// Minimum range size for merging
    pub min_range_size_bytes: u64,
}

impl Default for SplitConfig {
    fn default() -> Self {
        Self {
            max_range_size_bytes: 64 * 1024 * 1024, // 64 MB
            max_range_keys: 100_000,
            max_range_qps: 10_000,
            min_range_size_bytes: 16 * 1024 * 1024, // 16 MB
        }
    }
}

/// Range balancer that manages splits and merges
pub struct RangeBalancer {
    ranges: Arc<RwLock<HashMap<u64, Range>>>,
    config: SplitConfig,
    next_range_id: Arc<RwLock<u64>>,
}

impl RangeBalancer {
    /// Create a new range balancer
    pub fn new(config: SplitConfig) -> Self {
        Self {
            ranges: Arc::new(RwLock::new(HashMap::new())),
            config,
            next_range_id: Arc::new(RwLock::new(2)), // Start at 2 (1 is typically first range)
        }
    }

    /// Add a range
    pub async fn add_range(&self, range: Range) {
        let mut ranges = self.ranges.write().await;
        ranges.insert(range.id, range);
    }

    /// Get range by ID
    pub async fn get_range(&self, id: u64) -> Option<Range> {
        let ranges = self.ranges.read().await;
        ranges.get(&id).cloned()
    }

    /// List all ranges
    pub async fn list_ranges(&self) -> Vec<Range> {
        let ranges = self.ranges.read().await;
        ranges.values().cloned().collect()
    }

    /// Split a range if needed
    pub async fn maybe_split(&self, range_id: u64) -> Result<Option<(Range, Range)>> {
        let ranges = self.ranges.read().await;
        let range = ranges
            .get(&range_id)
            .ok_or_else(|| anyhow!("Range {} not found", range_id))?;

        if !range.should_split(&self.config) {
            return Ok(None);
        }

        drop(ranges); // Release read lock

        // Get new range ID
        let new_id = {
            let mut next_id = self.next_range_id.write().await;
            let id = *next_id;
            *next_id += 1;
            id
        };

        // Split the range
        let mut ranges = self.ranges.write().await;
        let range = ranges
            .get(&range_id)
            .ok_or_else(|| anyhow!("Range {} not found", range_id))?;

        let (left, right) = range.split(new_id)?;

        // Update ranges
        ranges.insert(left.id, left.clone());
        ranges.insert(right.id, right.clone());

        Ok(Some((left, right)))
    }

    /// Try to merge two adjacent ranges
    pub async fn maybe_merge(&self, left_id: u64, right_id: u64) -> Result<Option<Range>> {
        let ranges = self.ranges.read().await;

        let left = ranges
            .get(&left_id)
            .ok_or_else(|| anyhow!("Range {} not found", left_id))?;
        let right = ranges
            .get(&right_id)
            .ok_or_else(|| anyhow!("Range {} not found", right_id))?;

        if !left.can_merge_with(right, &self.config) {
            return Ok(None);
        }

        drop(ranges); // Release read lock

        // Merge the ranges
        let mut ranges = self.ranges.write().await;

        let left = ranges
            .get(&left_id)
            .ok_or_else(|| anyhow!("Range {} not found", left_id))?;
        let right = ranges
            .get(&right_id)
            .ok_or_else(|| anyhow!("Range {} not found", right_id))?;

        let merged = Range {
            id: left.id, // Keep left ID
            start_key: left.start_key.clone(),
            end_key: right.end_key.clone(),
            size_bytes: left.size_bytes + right.size_bytes,
            key_count: left.key_count + right.key_count,
            qps: left.qps + right.qps,
        };

        // Update ranges
        ranges.remove(&right_id);
        ranges.insert(merged.id, merged.clone());

        Ok(Some(merged))
    }

    /// Check all ranges and perform splits/merges as needed
    pub async fn rebalance(&self) -> Result<RebalanceStats> {
        let mut stats = RebalanceStats::default();

        // Check for splits
        let range_ids: Vec<u64> = {
            let ranges = self.ranges.read().await;
            ranges.keys().copied().collect()
        };

        for range_id in range_ids {
            if let Some((left, right)) = self.maybe_split(range_id).await? {
                stats.splits += 1;
                println!("Split range {} into {} and {}", range_id, left.id, right.id);
            }
        }

        // Check for merges (simplified - just check adjacent pairs)
        let mut sorted_ranges = self.list_ranges().await;
        sorted_ranges.sort_by(|a, b| a.start_key.cmp(&b.start_key));

        for i in 0..sorted_ranges.len().saturating_sub(1) {
            let left_id = sorted_ranges[i].id;
            let right_id = sorted_ranges[i + 1].id;

            if let Some(_merged) = self.maybe_merge(left_id, right_id).await? {
                stats.merges += 1;
                println!("Merged ranges {} and {}", left_id, right_id);
            }
        }

        Ok(stats)
    }
}

/// Statistics from rebalancing operation
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RebalanceStats {
    pub splits: usize,
    pub merges: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_range_should_split() {
        let config = SplitConfig::default();
        
        let mut range = Range::new(1, vec![0], vec![100]);
        assert!(!range.should_split(&config));

        // Exceed size limit
        range.size_bytes = 100 * 1024 * 1024;
        assert!(range.should_split(&config));
    }

    #[test]
    fn test_range_split() {
        let range = Range {
            id: 1,
            start_key: vec![0, 0],
            end_key: vec![100, 100],
            size_bytes: 1000,
            key_count: 100,
            qps: 50,
        };

        let (left, right) = range.split(2).unwrap();

        assert_eq!(left.id, 1);
        assert_eq!(right.id, 2);
        assert_eq!(left.start_key, vec![0, 0]);
        assert_eq!(right.end_key, vec![100, 100]);
        assert!(left.end_key == right.start_key);
        assert_eq!(left.size_bytes + right.size_bytes, 1000);
    }

    #[test]
    fn test_range_can_merge() {
        let config = SplitConfig::default();

        let left = Range {
            id: 1,
            start_key: vec![0],
            end_key: vec![50],
            size_bytes: 10 * 1024 * 1024,
            key_count: 1000,
            qps: 100,
        };

        let right = Range {
            id: 2,
            start_key: vec![50],
            end_key: vec![100],
            size_bytes: 10 * 1024 * 1024,
            key_count: 1000,
            qps: 100,
        };

        assert!(left.can_merge_with(&right, &config));
    }

    #[tokio::test]
    async fn test_balancer_add_range() {
        let config = SplitConfig::default();
        let balancer = RangeBalancer::new(config);

        let range = Range::new(1, vec![0], vec![100]);
        balancer.add_range(range.clone()).await;

        let retrieved = balancer.get_range(1).await;
        assert_eq!(retrieved, Some(range));
    }

    #[tokio::test]
    async fn test_balancer_split() {
        let config = SplitConfig {
            max_range_size_bytes: 1000,
            ..Default::default()
        };
        let balancer = RangeBalancer::new(config);

        let range = Range {
            id: 1,
            start_key: vec![0],
            end_key: vec![100],
            size_bytes: 2000, // Exceeds limit
            key_count: 100,
            qps: 50,
        };

        balancer.add_range(range).await;

        let result = balancer.maybe_split(1).await.unwrap();
        assert!(result.is_some());

        let (left, right) = result.unwrap();
        assert_eq!(left.id, 1);
        assert!(right.id > 1);
    }

    #[tokio::test]
    async fn test_balancer_merge() {
        let config = SplitConfig::default();
        let balancer = RangeBalancer::new(config);

        let left = Range {
            id: 1,
            start_key: vec![0],
            end_key: vec![50],
            size_bytes: 1000,
            key_count: 10,
            qps: 5,
        };

        let right = Range {
            id: 2,
            start_key: vec![50],
            end_key: vec![100],
            size_bytes: 1000,
            key_count: 10,
            qps: 5,
        };

        balancer.add_range(left).await;
        balancer.add_range(right).await;

        let result = balancer.maybe_merge(1, 2).await.unwrap();
        assert!(result.is_some());

        let merged = result.unwrap();
        assert_eq!(merged.start_key, vec![0]);
        assert_eq!(merged.end_key, vec![100]);
        assert_eq!(merged.size_bytes, 2000);
    }

    #[tokio::test]
    async fn test_balancer_rebalance() {
        let config = SplitConfig {
            max_range_size_bytes: 1000,
            ..Default::default()
        };
        let balancer = RangeBalancer::new(config);

        // Add range that needs splitting
        let range = Range {
            id: 1,
            start_key: vec![0],
            end_key: vec![100],
            size_bytes: 2000,
            key_count: 100,
            qps: 50,
        };

        balancer.add_range(range).await;

        let stats = balancer.rebalance().await.unwrap();
        assert!(stats.splits > 0);
    }
}
