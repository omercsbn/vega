use anyhow::{Context, Result};
use std::sync::Arc;
use tracing::info;

use vega_core::{HybridClock, MemoryStorage, TransactionCoordinator};
use vega_sql::executor::QueryExecutor;
use vega_meta::schema::SchemaRegistry;

use crate::config::ServerConfig;
use crate::pgwire_server::PgWireServer;

/// Main VEGA server
pub struct VegaServer {
    config: ServerConfig,
    coordinator: Arc<TransactionCoordinator>,
    executor: Arc<QueryExecutor>,
    pgwire_server: Option<PgWireServer>,
    shutdown_tx: Option<tokio::sync::broadcast::Sender<()>>,
}

impl VegaServer {
    /// Create a new VEGA server
    pub async fn new(config: ServerConfig) -> Result<Self> {
        info!("Initializing VEGA server components...");

        // Create data directory
        tokio::fs::create_dir_all(&config.data_dir)
            .await
            .context("Failed to create data directory")?;

        // Initialize Hybrid Logical Clock
        let clock = Arc::new(HybridClock::new(config.node_id));
        info!("✓ Hybrid Logical Clock initialized (node_id: {})", config.node_id);

        // Initialize storage
        let storage = Arc::new(MemoryStorage::new());
        info!("✓ Storage initialized (in-memory mode)");

        // Initialize transaction coordinator
        let coordinator = Arc::new(TransactionCoordinator::new(
            Arc::clone(&clock),
            storage as Arc<dyn vega_core::Storage>,
        ));
        info!("✓ Transaction coordinator initialized");

        // Initialize schema registry
        let schema_registry = Arc::new(SchemaRegistry::new());
        info!("✓ Schema registry initialized");

        // Initialize SQL executor
        let executor = Arc::new(QueryExecutor::new(
            Arc::clone(&coordinator),
            Arc::clone(&schema_registry),
        ));
        info!("✓ SQL executor initialized");

        // Create shutdown channel
        let (shutdown_tx, _) = tokio::sync::broadcast::channel(1);

        Ok(Self {
            config,
            coordinator,
            executor,
            pgwire_server: None,
            shutdown_tx: Some(shutdown_tx),
        })
    }

    /// Start all server components
    pub async fn start(&mut self) -> Result<()> {
        info!("Starting server components...");

        // Start pgwire server
        let pgwire_server = PgWireServer::new(
            self.config.pg_bind_addr.clone(),
            Arc::clone(&self.executor),
            self.shutdown_tx.as_ref().unwrap().subscribe(),
        );

        pgwire_server.start().await?;
        self.pgwire_server = Some(pgwire_server);

        info!("✓ All components started");

        Ok(())
    }

    /// Shutdown server gracefully
    pub async fn shutdown(&self) -> Result<()> {
        info!("Shutting down server components...");

        // Send shutdown signal
        if let Some(shutdown_tx) = &self.shutdown_tx {
            let _ = shutdown_tx.send(());
        }

        // Wait a bit for graceful shutdown
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

        info!("✓ Server shutdown complete");

        Ok(())
    }

    /// Get server configuration
    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    /// Get transaction coordinator
    pub fn coordinator(&self) -> &Arc<TransactionCoordinator> {
        &self.coordinator
    }

    /// Get SQL executor
    pub fn executor(&self) -> &Arc<QueryExecutor> {
        &self.executor
    }
}
