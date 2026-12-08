use thiserror::Error;

pub type ForgeResult<T> = Result<T, ForgeError>;

#[derive(Debug, Error)]
pub enum ForgeError {
    #[error("Git repository error: {0}")]
    Git(String),

    #[error("GitHub API error: {0}")]
    GitHub(String),

    #[error("Diff parsing failed: {0}")]
    DiffParse(String),

    #[error("Task rejected during static audit: {reason}")]
    AuditRejected { reason: String },

    #[error("Docker engine error: {0}")]
    Docker(String),

    #[error("Container execution timed out after {seconds}s")]
    ExecutionTimeout { seconds: u64 },

    #[error("Verification failed: {0}")]
    VerificationFailed(String),

    #[error("Flaky test detected across verification runs: {test_id}")]
    FlakyTest { test_id: String },

    #[error("Template rendering error: {0}")]
    Template(String),

    #[error("Serialization or I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
