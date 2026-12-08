use anyhow::{Context, Result};
use bollard::Docker;
use forge_audit::{audit_candidate, AuditPolicy};
use forge_core::{TaskCandidate, VerifiedTask};
use forge_docker::{verify_candidate, SandboxConfig};
use forge_export::{append_swebench_jsonl, export_harbor_task};
use forge_miner::GitHubMiner;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tracing::{error, info, warn};

#[derive(Debug, Clone)]
pub struct PipelineConfig {
    pub owner: String,
    pub repo: String,
    pub github_token: Option<String>,
    pub max_candidates: usize,
    pub concurrency: usize,
    pub flakiness_runs: u8,
    pub cache_dir: PathBuf,
    pub output_dir: PathBuf,
    pub dry_run_no_docker: bool,
}

pub async fn run_synthesis_pipeline(cfg: PipelineConfig) -> Result<Vec<VerifiedTask>> {
    let miner = GitHubMiner::new(cfg.github_token.clone(), cfg.cache_dir.clone())
        .context("Failed to initialize GitHub miner")?;

    info!(owner = %cfg.owner, repo = %cfg.repo, "Mining candidate PRs");
    let raw_candidates = miner
        .mine_repo(&cfg.owner, &cfg.repo, cfg.max_candidates)
        .await
        .context("Repository mining failed")?;

    let policy = AuditPolicy::default();
    let mut audited: Vec<TaskCandidate> = Vec::new();
    for cand in raw_candidates {
        match audit_candidate(&cand, &policy) {
            Ok(()) => audited.push(cand),
            Err(e) => warn!(instance_id = %cand.instance_id, reason = %e, "Rejected by static audit"),
        }
    }

    info!(
        passed_audit = audited.len(),
        "Candidates passed static & anti-contamination audit"
    );

    if cfg.dry_run_no_docker {
        let preview_path = cfg.output_dir.join("audited_candidates.json");
        std::fs::create_dir_all(&cfg.output_dir)?;
        std::fs::write(&preview_path, serde_json::to_string_pretty(&audited)?)?;
        info!(path = %preview_path.display(), "Dry-run complete; wrote audited candidates");
        return Ok(Vec::new());
    }

    let docker = Arc::new(
        Docker::connect_with_local_defaults()
            .context("Failed to connect to local Docker daemon (is Docker Desktop running?)")?,
    );
    let semaphore = Arc::new(Semaphore::new(cfg.concurrency.max(1)));
    let mut join_set = JoinSet::new();

    for cand in audited {
        let docker_ref = Arc::clone(&docker);
        let permit_pool = Arc::clone(&semaphore);
        let runs = cfg.flakiness_runs;

        join_set.spawn(async move {
            let _permit = permit_pool.acquire_owned().await.expect("semaphore open");
            verify_candidate(&docker_ref, cand, SandboxConfig::default(), runs).await
        });
    }

    let mut verified_tasks = Vec::new();
    let jsonl_path = cfg.output_dir.join("swebench_dataset.jsonl");
    let harbor_root = cfg.output_dir.join("harbor_tasks");

    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok(verified)) => {
                info!(
                    instance_id = %verified.candidate.instance_id,
                    f2p = verified.verification.fail_to_pass.len(),
                    p2p = verified.verification.pass_to_pass.len(),
                    "Verified deterministic benchmark task"
                );
                append_swebench_jsonl(&verified, &jsonl_path)?;
                export_harbor_task(&verified, &harbor_root)?;
                verified_tasks.push(verified);
            }
            Ok(Err(err)) => {
                warn!(error = %err, "Candidate failed container F2P/P2P verification");
            }
            Err(join_err) => {
                error!(error = %join_err, "Verification worker panicked");
            }
        }
    }

    Ok(verified_tasks)
}
