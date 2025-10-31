use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Server configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Unique node ID in the cluster
    pub node_id: u64,

    /// PostgreSQL protocol bind address
    pub pg_bind_addr: String,

    /// Raft protocol bind address
    pub raft_bind_addr: String,

    /// Data directory for storage
    pub data_dir: PathBuf,

    /// Raft peers in the cluster
    pub raft_peers: Vec<RaftPeer>,

    /// Authentication configuration
    #[serde(default)]
    pub auth: AuthConfig,

    /// Storage configuration
    #[serde(default)]
    pub storage: StorageConfig,

    /// Transaction configuration
    #[serde(default)]
    pub transaction: TransactionConfig,

    /// Metrics configuration
    #[serde(default)]
    pub metrics: MetricsConfig,
}

/// Authentication configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Authentication mode: "trust" (no password) or "password" (password required)
    #[serde(default = "default_auth_mode")]
    pub mode: String,

    /// Default username
    #[serde(default = "default_username")]
    pub username: String,

    /// Default password (empty for trust mode)
    #[serde(default)]
    pub password: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            mode: "trust".to_string(),
            username: "vega".to_string(),
            password: String::new(),
        }
    }
}

/// Raft peer configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaftPeer {
    /// Peer node ID
    pub node_id: u64,

    /// Peer Raft address
    pub raft_addr: String,
}

/// Storage configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    /// Maximum memtable size before flush (bytes)
    #[serde(default = "default_memtable_size")]
    pub memtable_size: usize,

    /// SSTable block size (bytes)
    #[serde(default = "default_block_size")]
    pub block_size: usize,

    /// Enable compression
    #[serde(default = "default_true")]
    pub compression: bool,
}

/// Transaction configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransactionConfig {
    /// Transaction timeout (seconds)
    #[serde(default = "default_txn_timeout")]
    pub timeout_secs: u64,

    /// Maximum concurrent transactions
    #[serde(default = "default_max_txns")]
    pub max_concurrent: usize,
}

/// Metrics configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsConfig {
    /// Enable Prometheus metrics
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Metrics HTTP endpoint address
    #[serde(default = "default_metrics_addr")]
    pub bind_addr: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            node_id: 1,
            pg_bind_addr: "127.0.0.1:5432".to_string(),
            raft_bind_addr: "127.0.0.1:7001".to_string(),
            data_dir: PathBuf::from("./data"),
            raft_peers: vec![],
            auth: AuthConfig::default(),
            storage: StorageConfig::default(),
            transaction: TransactionConfig::default(),
            metrics: MetricsConfig::default(),
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            memtable_size: default_memtable_size(),
            block_size: default_block_size(),
            compression: default_true(),
        }
    }
}

impl Default for TransactionConfig {
    fn default() -> Self {
        Self {
            timeout_secs: default_txn_timeout(),
            max_concurrent: default_max_txns(),
        }
    }
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            enabled: default_true(),
            bind_addr: default_metrics_addr(),
        }
    }
}

// Default value functions
fn default_memtable_size() -> usize {
    64 * 1024 * 1024 // 64 MB
}

fn default_block_size() -> usize {
    4 * 1024 // 4 KB
}

fn default_txn_timeout() -> u64 {
    30 // 30 seconds
}

fn default_max_txns() -> usize {
    1000
}

fn default_metrics_addr() -> String {
    "127.0.0.1:9090".to_string()
}

fn default_true() -> bool {
    true
}

fn default_auth_mode() -> String {
    "trust".to_string()
}

fn default_username() -> String {
    "vega".to_string()
}

impl ServerConfig {
    /// Load configuration from TOML file
    pub fn from_file(path: &Path) -> Result<Self> {
        let contents = fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file: {}", path.display()))?;

        let config: ServerConfig = toml::from_str(&contents)
            .with_context(|| format!("Failed to parse config file: {}", path.display()))?;

        Ok(config)
    }

    /// Save configuration to TOML file
    pub fn to_file(&self, path: &Path) -> Result<()> {
        let contents = toml::to_string_pretty(self)
            .context("Failed to serialize config")?;

        fs::write(path, contents)
            .with_context(|| format!("Failed to write config file: {}", path.display()))?;

        Ok(())
    }

    /// Validate configuration
    pub fn validate(&self) -> Result<()> {
        // Validate node ID
        if self.node_id == 0 {
            bail!("node_id must be greater than 0");
        }

        // Validate bind addresses
        if self.pg_bind_addr.is_empty() {
            bail!("pg_bind_addr cannot be empty");
        }
        if self.raft_bind_addr.is_empty() {
            bail!("raft_bind_addr cannot be empty");
        }

        // Validate pg_bind_addr format
        if !self.pg_bind_addr.contains(':') {
            bail!("pg_bind_addr must be in format 'host:port'");
        }
        if !self.raft_bind_addr.contains(':') {
            bail!("raft_bind_addr must be in format 'host:port'");
        }

        // Validate storage config
        if self.storage.memtable_size == 0 {
            bail!("storage.memtable_size must be greater than 0");
        }
        if self.storage.block_size == 0 {
            bail!("storage.block_size must be greater than 0");
        }

        // Validate transaction config
        if self.transaction.timeout_secs == 0 {
            bail!("transaction.timeout_secs must be greater than 0");
        }
        if self.transaction.max_concurrent == 0 {
            bail!("transaction.max_concurrent must be greater than 0");
        }

        // Validate auth config
        if self.auth.mode != "trust" && self.auth.mode != "password" {
            bail!("auth.mode must be 'trust' or 'password'");
        }
        if self.auth.mode == "password" && self.auth.password.is_empty() {
            bail!("auth.password cannot be empty when auth.mode is 'password'");
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = ServerConfig::default();
        assert_eq!(config.node_id, 1);
        assert_eq!(config.pg_bind_addr, "127.0.0.1:5432");
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_config_validation() {
        let mut config = ServerConfig::default();
        
        // Invalid node_id
        config.node_id = 0;
        assert!(config.validate().is_err());
        
        config.node_id = 1;
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_config_serialization() {
        let config = ServerConfig::default();
        let toml_str = toml::to_string(&config).unwrap();
        assert!(toml_str.contains("node_id"));
        assert!(toml_str.contains("pg_bind_addr"));
    }
}
