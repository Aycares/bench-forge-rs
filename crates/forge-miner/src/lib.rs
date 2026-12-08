pub mod detector;
pub mod git_repo;
pub mod github;

pub use detector::{detect_repo_fingerprint, RepoFingerprint};
pub use git_repo::BareRepoMirror;
pub use github::GitHubMiner;
