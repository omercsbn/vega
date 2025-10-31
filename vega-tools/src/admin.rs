//! Admin CLI tool

use clap::Parser;
use anyhow::Result;

#[derive(Parser)]
#[command(name = "vega-admin")]
#[command(about = "VEGA administration tool", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Parser)]
enum Commands {
    /// Show cluster status
    Status,
    /// Manage ranges
    Range {
        #[command(subcommand)]
        action: RangeAction,
    },
}

#[derive(Parser)]
enum RangeAction {
    /// List all ranges
    List,
    /// Split a range
    Split { range_id: u64 },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    
    let cli = Cli::parse();

    match cli.command {
        Commands::Status => {
            println!("VEGA Cluster Status");
            println!("-------------------");
            println!("Status: Coming in Phase 1");
        }
        Commands::Range { action } => match action {
            RangeAction::List => {
                println!("Listing ranges...");
                println!("Coming in Phase 2");
            }
            RangeAction::Split { range_id } => {
                println!("Splitting range {}...", range_id);
                println!("Coming in Phase 2");
            }
        },
    }

    Ok(())
}
