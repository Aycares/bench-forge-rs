mod pipeline;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use pipeline::{run_synthesis_pipeline, PipelineConfig};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "bench-forge",
    version,
    about = "Automated SWE-bench & Terminal-Bench Task Synthesizer"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Mine, audit, verify in Docker, and export tasks from a GitHub repository
    Synthesize {
        /// Target repository in owner/repo format (e.g. pallets/click)
        #[arg(long)]
        repo: String,

        /// GitHub Personal Access Token (optional, avoids strict unauthenticated rate limits)
        #[arg(long, env = "GITHUB_TOKEN")]
        github_token: Option<String>,

        /// Maximum number of candidate PRs to extract
        #[arg(long, default_value_t = 5)]
        limit: usize,

        /// Maximum parallel Docker build/verification workers
        #[arg(long, default_value_t = 2)]
        concurrency: usize,

        /// Number of repeated verification runs to detect flaky tests
        #[arg(long, default_value_t = 2)]
        flakiness_runs: u8,

        /// Directory for bare Git mirror caches
        #[arg(long, default_value = ".forge-cache")]
        cache_dir: PathBuf,

        /// Output directory for SWE-bench JSONL and Harbor task folders
        #[arg(long, default_value = "output")]
        output_dir: PathBuf,

        /// Mine and audit PRs without building/running Docker containers
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Synthesize {
            repo,
            github_token,
            limit,
            concurrency,
            flakiness_runs,
            cache_dir,
            output_dir,
            dry_run,
        } => {
            let Some((owner, name)) = repo.split_once('/') else {
                bail!("Invalid --repo {repo}: expected owner/name format");
            };

            let cfg = PipelineConfig {
                owner: owner.to_string(),
                repo: name.to_string(),
                github_token,
                max_candidates: limit,
                concurrency,
                flakiness_runs,
                cache_dir,
                output_dir,
                dry_run_no_docker: dry_run,
            };

            let verified = run_synthesis_pipeline(cfg).await?;
            println!(
                "Synthesis complete: {} verified tasks exported.",
                verified.len()
            );
        }
    }

    Ok(())
}
