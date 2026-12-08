use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Python,
    Rust,
    TypeScript,
    JavaScript,
    Go,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestFramework {
    Pytest,
    CargoTest,
    Vitest,
    Jest,
    GoTest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TestStatus {
    Passed,
    Failed,
    Skipped,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskCandidate {
    pub id: Uuid,
    pub instance_id: String,
    pub repo_owner: String,
    pub repo_name: String,
    pub pr_number: u64,
    pub base_commit: String,
    pub merge_commit: String,
    pub problem_statement: String,
    pub hints_text: Option<String>,
    pub language: Language,
    pub test_framework: TestFramework,
    pub code_patch: String,
    pub test_patch: String,
    pub created_at: DateTime<Utc>,
}

pub type TestOutcomeMap = BTreeMap<String, TestStatus>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationReport {
    pub runs_completed: u8,
    pub fail_to_pass: BTreeSet<String>,
    pub pass_to_pass: BTreeSet<String>,
    pub base_with_test_patch: TestOutcomeMap,
    pub base_with_both_patches: TestOutcomeMap,
    pub build_duration_ms: u64,
    pub verify_duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedTask {
    pub candidate: TaskCandidate,
    pub verification: VerificationReport,
    pub dockerfile: String,
    pub test_command: String,
    pub verified_at: DateTime<Utc>,
}
