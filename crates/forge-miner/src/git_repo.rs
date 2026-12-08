use crate::detector::{detect_repo_fingerprint, RepoFingerprint};
use forge_core::{ForgeError, ForgeResult};
use git2::{DiffFormat, DiffOptions, Oid, Repository};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tracing::info;

pub struct BareRepoMirror {
    repo: Repository,
    pub path: PathBuf,
}

impl BareRepoMirror {
    /// Opens an existing bare mirror or clones a fresh bare repository from GitHub.
    pub fn open_or_clone(cache_dir: &Path, owner: &str, name: &str) -> ForgeResult<Self> {
        let repo_dir = cache_dir.join(format!("{owner}__{name}.git"));
        if repo_dir.exists() {
            let repo = Repository::open_bare(&repo_dir)
                .map_err(|e| ForgeError::Git(format!("Failed to open bare mirror: {e}")))?;
            return Ok(Self {
                repo,
                path: repo_dir,
            });
        }

        std::fs::create_dir_all(cache_dir)?;
        let url = format!("https://github.com/{owner}/{name}.git");
        info!(%url, path = %repo_dir.display(), "Cloning bare repository mirror");

        let repo = git2::build::RepoBuilder::new()
            .bare(true)
            .clone(&url, &repo_dir)
            .map_err(|e| ForgeError::Git(format!("Clone failed for {url}: {e}")))?;

        Ok(Self {
            repo,
            path: repo_dir,
        })
    }

    /// Fetches updated refs and pull request heads from origin.
    pub fn fetch_updates(&self) -> ForgeResult<()> {
        let mut remote = self
            .repo
            .find_remote("origin")
            .map_err(|e| ForgeError::Git(e.to_string()))?;

        remote
            .fetch(
                &[
                    "+refs/heads/*:refs/remotes/origin/*",
                    "+refs/pull/*/head:refs/remotes/origin/pr/*",
                ],
                None,
                None,
            )
            .map_err(|e| ForgeError::Git(format!("Fetch failed: {e}")))?;

        Ok(())
    }

    /// Inspects root tree entries at ase_sha to determine language and test framework.
    pub fn fingerprint_at_commit(&self, base_sha: &str) -> ForgeResult<RepoFingerprint> {
        let oid = Oid::from_str(base_sha)
            .map_err(|e| ForgeError::Git(format!("Invalid base SHA {base_sha}: {e}")))?;
        let commit = self
            .repo
            .find_commit(oid)
            .map_err(|e| ForgeError::Git(format!("Commit {base_sha} not found: {e}")))?;
        let tree = commit
            .tree()
            .map_err(|e| ForgeError::Git(format!("Tree lookup failed: {e}")))?;

        let mut root_files = HashSet::new();
        for entry in tree.iter() {
            if let Some(name) = entry.name() {
                root_files.insert(name.to_string());
            }
        }

        detect_repo_fingerprint(&root_files)
    }

    /// Computes a full git-formatted unified diff between ase_sha and head_sha.
    pub fn unified_diff(&self, base_sha: &str, head_sha: &str) -> ForgeResult<String> {
        let base_oid = Oid::from_str(base_sha)
            .map_err(|e| ForgeError::Git(format!("Invalid base SHA {base_sha}: {e}")))?;
        let head_oid = Oid::from_str(head_sha)
            .map_err(|e| ForgeError::Git(format!("Invalid head SHA {head_sha}: {e}")))?;

        let base_tree = self
            .repo
            .find_commit(base_oid)
            .and_then(|c| c.tree())
            .map_err(|e| ForgeError::Git(e.to_string()))?;
        let head_tree = self
            .repo
            .find_commit(head_oid)
            .and_then(|c| c.tree())
            .map_err(|e| ForgeError::Git(e.to_string()))?;

        let mut opts = DiffOptions::new();
        opts.context_lines(3).show_binary(true);

        let diff = self
            .repo
            .diff_tree_to_tree(Some(&base_tree), Some(&head_tree), Some(&mut opts))
            .map_err(|e| ForgeError::Git(format!("Tree diff failed: {e}")))?;

        let mut rendered = String::new();
        diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
            match line.origin() {
                '+' | '-' | ' ' => rendered.push(line.origin()),
                _ => {}
            }
            if let Ok(text) = std::str::from_utf8(line.content()) {
                rendered.push_str(text);
            }
            true
        })
        .map_err(|e| ForgeError::Git(format!("Diff rendering failed: {e}")))?;

        Ok(rendered)
    }
}
