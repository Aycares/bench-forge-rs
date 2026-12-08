use forge_core::{ForgeError, ForgeResult, VerifiedTask};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
struct HarborTaskYaml<'a> {
    instruction: &'a str,
    author_name: &'static str,
    difficulty: &'static str,
    category: &'static str,
    tags: Vec<&'static str>,
    parser_name: &'static str,
    max_agent_timeout_sec: u64,
    max_test_timeout_sec: u64,
}

/// Exports a VerifiedTask as a self-contained Terminal-Bench / Harbor task directory.
pub fn export_harbor_task(task: &VerifiedTask, tasks_root: &Path) -> ForgeResult<PathBuf> {
    let task_dir = tasks_root.join(&task.candidate.instance_id);
    let tests_dir = task_dir.join("tests");
    fs::create_dir_all(&tests_dir)?;

    // 1. task.yaml
    let yaml_doc = HarborTaskYaml {
        instruction: &task.candidate.problem_statement,
        author_name: "bench-forge-rs",
        difficulty: "medium",
        category: "software-engineering",
        tags: vec!["swe-bench", "terminal-bench", "synthesized"],
        parser_name: "pytest",
        max_agent_timeout_sec: 900,
        max_test_timeout_sec: 300,
    };
    let yaml_str =
        serde_yaml::to_string(&yaml_doc).map_err(|e| ForgeError::Template(e.to_string()))?;
    fs::write(task_dir.join("task.yaml"), yaml_str)?;

    // 2. Dockerfile
    fs::write(task_dir.join("Dockerfile"), &task.dockerfile)?;

    // 3. Oracle solution.sh
    let solution_script = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\ncat <<'EOF_CODE_PATCH' > /tmp/oracle_code.patch\n{}\nEOF_CODE_PATCH\ngit apply --whitespace=nowarn /tmp/oracle_code.patch\n",
        task.candidate.code_patch
    );
    fs::write(task_dir.join("solution.sh"), solution_script)?;

    // 4. Grading script & test patch
    fs::write(tests_dir.join("test.patch"), &task.candidate.test_patch)?;
    let run_tests_script = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\ngit checkout -- .\ngit apply --whitespace=nowarn /tests/test.patch\n{}\n",
        task.test_command
    );
    fs::write(task_dir.join("run-tests.sh"), run_tests_script)?;

    Ok(task_dir)
}
