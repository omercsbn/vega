use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::signal;
use tracing::{info, warn};

mod config;
mod pgwire_server;
mod server;

use config::ServerConfig;
use server::VegaServer;

/// VEGA - Distributed SQL Database
#[derive(Parser, Debug)]
#[clap(name = "vega-server")]
#[clap(version = "0.1.0")]
#[clap(about = "VEGA Distributed SQL Database Server", long_about = None)]
struct Args {
    /// Path to configuration file
    #[clap(short, long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Node ID (overrides config)
    #[clap(long)]
    node_id: Option<u64>,

    /// Bind address for PostgreSQL protocol (overrides config)
    #[clap(long)]
    pg_addr: Option<String>,

    /// Bind address for Raft protocol (overrides config)
    #[clap(long)]
    raft_addr: Option<String>,

    /// Data directory (overrides config)
    #[clap(long)]
    data_dir: Option<PathBuf>,

    /// Log level (trace, debug, info, warn, error)
    #[clap(long, default_value = "info")]
    log_level: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Parse command line arguments
    let args = Args::parse();

    // Initialize logging
    init_logging(&args.log_level)?;

    info!("🚀 Starting VEGA Distributed SQL Database");
    info!("Version: {}", env!("CARGO_PKG_VERSION"));

    // Load configuration
    let mut config = if let Some(config_path) = &args.config {
        info!("Loading configuration from: {}", config_path.display());
        ServerConfig::from_file(config_path)
            .context("Failed to load configuration file")?
    } else {
        info!("Using default configuration");
        ServerConfig::default()
    };

    // Override config with CLI args
    if let Some(node_id) = args.node_id {
        config.node_id = node_id;
    }
    if let Some(pg_addr) = args.pg_addr {
        config.pg_bind_addr = pg_addr;
    }
    if let Some(raft_addr) = args.raft_addr {
        config.raft_bind_addr = raft_addr;
    }
    if let Some(data_dir) = args.data_dir {
        config.data_dir = data_dir;
    }

    // Validate configuration
    config.validate()?;

    info!("Node ID: {}", config.node_id);
    info!("PostgreSQL address: {}", config.pg_bind_addr);
    info!("Raft address: {}", config.raft_bind_addr);
    info!("Data directory: {}", config.data_dir.display());

    // Create and start server
    let mut server = VegaServer::new(config).await?;

    // Start server components
    server.start().await?;

    info!("✅ VEGA server started successfully");
    info!("📡 PostgreSQL protocol listening on {}", server.config().pg_bind_addr);
    info!("📡 Raft protocol listening on {}", server.config().raft_bind_addr);
    info!("");
    info!("Connect with: psql -h {} -p {} -U vega -d vega", 
          server.config().pg_bind_addr.split(':').next().unwrap_or("localhost"),
          server.config().pg_bind_addr.split(':').nth(1).unwrap_or("5432"));
    info!("");
    info!("Press Ctrl+C to shutdown");

    // Wait for shutdown signal
    wait_for_shutdown().await;

    info!("🛑 Shutting down VEGA server...");

    // Graceful shutdown
    server.shutdown().await?;

    info!("✅ VEGA server stopped");

    Ok(())
}

/// Initialize tracing/logging
fn init_logging(log_level: &str) -> Result<()> {
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| {
            tracing_subscriber::EnvFilter::new(log_level)
        });

    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .with_thread_ids(false)
        .with_file(false)
        .with_line_number(false)
        .compact()
        .init();

    Ok(())
}

/// Wait for shutdown signal (Ctrl+C or SIGTERM)
async fn wait_for_shutdown() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            warn!("Received Ctrl+C");
        },
        _ = terminate => {
            warn!("Received SIGTERM");
        },
    }
}
