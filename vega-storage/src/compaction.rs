//! Compaction strategies for LSM tree

/// Compaction strategy
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionStrategy {
    /// Size-tiered: merge SSTables of similar size
    SizeTiered,
    /// Leveled: organize SSTables into levels
    Leveled,
    /// Hybrid: combine size-tiered and leveled
    Hybrid,
}

/// Compaction trigger
#[derive(Debug, Clone, Copy)]
pub struct CompactionTrigger {
    /// Number of SSTables to trigger compaction
    pub num_sstables: usize,
    /// Total size threshold in bytes
    pub size_threshold: usize,
}

impl Default for CompactionTrigger {
    fn default() -> Self {
        Self {
            num_sstables: 4,
            size_threshold: 64 * 1024 * 1024, // 64MB
        }
    }
}

/// Compaction manager (placeholder for MVP)
pub struct CompactionManager {
    strategy: CompactionStrategy,
    trigger: CompactionTrigger,
}

impl CompactionManager {
    /// Create a new compaction manager
    pub fn new(strategy: CompactionStrategy, trigger: CompactionTrigger) -> Self {
        Self { strategy, trigger }
    }

    /// Check if compaction should be triggered
    pub fn should_compact(&self, num_sstables: usize, total_size: usize) -> bool {
        num_sstables >= self.trigger.num_sstables 
            || total_size >= self.trigger.size_threshold
    }

    /// Get compaction strategy
    pub fn strategy(&self) -> CompactionStrategy {
        self.strategy
    }
}

impl Default for CompactionManager {
    fn default() -> Self {
        Self::new(CompactionStrategy::Hybrid, CompactionTrigger::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compaction_trigger() {
        let manager = CompactionManager::default();
        
        assert!(!manager.should_compact(2, 1024));
        assert!(manager.should_compact(5, 1024));
        assert!(manager.should_compact(2, 100 * 1024 * 1024));
    }
}
