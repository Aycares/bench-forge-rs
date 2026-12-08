use forge_core::{ForgeResult, VerifiedTask};
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct SweBenchRecord<'a> {
    pub instance_id: &'a str,
    pub repo: String,
    pub base_commit: &'a str,
    pub environment_setup_commit: &'a str,
    pub patch: &'a str,
    pub test_patch: &'a str,
    pub problem_statement: &'a str,
    pub hints_text: &'a str,
    pub created_at: String,
    #[serde(rename = "FAIL_TO_PASS")]
    pub fail_to_pass: String,
    #[serde(rename = "PASS_TO_PASS")]
    pub pass_to_pass: String,
}

/// Appends a VerifiedTask in SWE-bench JSONL format to output_jsonl.
pub fn append_swebench_jsonl(task: &VerifiedTask, output_jsonl: &Path) -> ForgeResult<()> {
    if let Some(parent) = output_jsonl.parent() {
        fs::create_dir_all(parent)?;
    }

    let f2p_list: Vec<&String> = task.verification.fail_to_pass.iter().collect();
    let p2p_list: Vec<&String> = task.verification.pass_to_pass.iter().collect();

    let record = SweBenchRecord {
        instance_id: &task.candidate.instance_id,
        repo: format!("{}/{}", task.candidate.repo_owner, task.candidate.repo_name),
        base_commit: &task.candidate.base_commit,
        environment_setup_commit: &task.candidate.base_commit,
        patch: &task.candidate.code_patch,
        test_patch: &task.candidate.test_patch,
        problem_statement: &task.candidate.problem_statement,
        hints_text: task.candidate.hints_text.as_deref().unwrap_or(""),
        created_at: task.candidate.created_at.to_rfc3339(),
        fail_to_pass: serde_json::to_string(&f2p_list)?,
        pass_to_pass: serde_json::to_string(&p2p_list)?,
    };

    let line = serde_json::to_string(&record)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(output_jsonl)?;
    writeln!(file, "{line}")?;
    Ok(())
}
