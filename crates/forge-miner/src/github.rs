use crate::git_repo::BareRepoMirror;
use chrono::Utc;
use forge_core::{split_unified_diff, ForgeError, ForgeResult, TaskCandidate};
use octocrab::models::pulls::PullRequest;
use octocrab::params::State;
use octocrab::Octocrab;
use std::path::PathBuf;
use tracing::{debug, info, warn};
use uuid::Uuid;

pub struct GitHubMiner {
    client: Octocrab,
    cache_dir: PathBuf,
}

impl GitHubMiner {
    pub fn new(github_token: Option<String>, cache_dir: PathBuf) -> ForgeResult<Self> {
        let mut builder = Octocrab::builder();
        if let Some(token) = github_token.filter(|t| !t.trim().is_empty()) {
            builder = builder.personal_token(token);
        }
        let client = builder
            .build()
            .map_err(|e| ForgeError::GitHub(format!("Failed to initialize GitHub client: {e}")))?;

        Ok(Self { client, cache_dir })
    }

    /// Mines up to max_candidates verified TaskCandidates from merged PRs in owner/repo.
    pub async fn mine_repo(
        &self,
        owner: &str,
        repo: &str,
        max_candidates: usize,
    ) -> ForgeResult<Vec<TaskCandidate>> {
        let owner_owned = owner.to_string();
        let repo_owned = repo.to_string();
        let cache_dir = self.cache_dir.clone();

        // Run blocking libgit2 clone/fetch on Tokio's blocking thread pool
        let mirror = tokio::task::spawn_blocking(move || -> ForgeResult<BareRepoMirror> {
            let m = BareRepoMirror::open_or_clone(&cache_dir, &owner_owned, &repo_owned)?;
            if let Err(e) = m.fetch_updates() { warn!(error = %e, "Fetch failed; continuing with cached bare mirror"); }
            Ok(m)
        })
        .await
        .map_err(|e| ForgeError::Git(format!("Blocking task join failed: {e}")))??;

        let mut candidates = Vec::new();
        let mut page: u32 = 1;

        while candidates.len() < max_candidates {
            let pr_page = self
                .client
                .pulls(owner, repo)
                .list()
                .state(State::Closed)
                .per_page(50)
                .page(page)
                .send()
                .await
                .map_err(|e| ForgeError::GitHub(format!("PR pagination failed: {e}")))?;

            if pr_page.items.is_empty() {
                break;
            }

            for pr in pr_page.items {
                if candidates.len() >= max_candidates {
                    break;
                }

                if pr.merged_at.is_none() {
                    continue;
                }

                match self.extract_candidate(&mirror, owner, repo, &pr) {
                    Ok(candidate) => {
                        info!(instance_id = %candidate.instance_id, "Extracted TaskCandidate");
                        candidates.push(candidate);
                    }
                    Err(ForgeError::AuditRejected { reason }) => {
                        debug!(pr = pr.number, %reason, "Skipped PR candidate");
                    }
                    Err(err) => {
                        warn!(pr = pr.number, error = %err, "Failed processing PR");
                    }
                }
            }

            page += 1;
        }

        Ok(candidates)
    }

    fn extract_candidate(
        &self,
        mirror: &BareRepoMirror,
        owner: &str,
        repo: &str,
        pr: &PullRequest,
    ) -> ForgeResult<TaskCandidate> {
        let title = pr.title.as_deref().unwrap_or("").trim();
        let body = pr.body.as_deref().unwrap_or("").trim();

        if title.is_empty() || body.len() < 40 {
            return Err(ForgeError::AuditRejected {
                reason: "PR description too short to form a clear problem statement".into(),
            });
        }

        let base_sha = pr.base.sha.clone();
        let head_sha = pr.head.sha.clone();
        let merge_commit = pr
            .merge_commit_sha
            .clone()
            .unwrap_or_else(|| head_sha.clone());

        let fingerprint = mirror.fingerprint_at_commit(&base_sha)?;
        let raw_diff = mirror.unified_diff(&base_sha, &head_sha)?;
        let split = split_unified_diff(&raw_diff)?;

        let problem_statement = format!("# {title}\n\n{body}");
        let instance_id = format!("{owner}__{repo}-{}", pr.number);

        Ok(TaskCandidate {
            id: Uuid::new_v4(),
            instance_id,
            repo_owner: owner.to_string(),
            repo_name: repo.to_string(),
            pr_number: pr.number,
            base_commit: base_sha,
            merge_commit,
            problem_statement,
            hints_text: None,
            language: fingerprint.language,
            test_framework: fingerprint.test_framework,
            code_patch: split.code_patch,
            test_patch: split.test_patch,
            created_at: Utc::now(),
        })
    }
}

