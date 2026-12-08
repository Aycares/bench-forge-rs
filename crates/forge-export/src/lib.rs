pub mod harbor;
pub mod swebench;

pub use harbor::export_harbor_task;
pub use swebench::append_swebench_jsonl;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use forge_core::{
        Language, TaskCandidate, TestFramework, TestOutcomeMap, VerificationReport, VerifiedTask,
    };
    use std::collections::BTreeSet;
    use std::env::temp_dir;

    #[test]
    fn exports_both_swebench_jsonl_and_harbor_directory() {
        let task = VerifiedTask {
            candidate: TaskCandidate {
                id: Default::default(),
                instance_id: "demo__repo-101".into(),
                repo_owner: "demo".into(),
                repo_name: "repo".into(),
                pr_number: 101,
                base_commit: "abcdef123456".into(),
                merge_commit: "987654fedcba".into(),
                problem_statement: "Fix division edge case".into(),
                hints_text: None,
                language: Language::Python,
                test_framework: TestFramework::Pytest,
                code_patch: "--- a/app.py\n+++ b/app.py\n@@ -1 +1 @@\n-1/0\n+0\n".into(),
                test_patch: "--- a/test_app.py\n+++ b/test_app.py\n@@ -1 +1 @@\n+assert True\n".into(),
                created_at: Utc::now(),
            },
            verification: VerificationReport {
                runs_completed: 2,
                fail_to_pass: BTreeSet::from(["test_app.py::test_zero".into()]),
                pass_to_pass: BTreeSet::new(),
                base_with_test_patch: TestOutcomeMap::new(),
                base_with_both_patches: TestOutcomeMap::new(),
                build_duration_ms: 1200,
                verify_duration_ms: 800,
            },
            dockerfile: "FROM python:3.11-slim\n".into(),
            test_command: "pytest -rA".into(),
            verified_at: Utc::now(),
        };

        let out_root = temp_dir().join("bench_forge_export_test");
        let _ = std::fs::remove_dir_all(&out_root);

        let jsonl_path = out_root.join("dataset.jsonl");
        append_swebench_jsonl(&task, &jsonl_path).unwrap();
        assert!(jsonl_path.exists());

        let harbor_dir = export_harbor_task(&task, &out_root.join("harbor")).unwrap();
        assert!(harbor_dir.join("task.yaml").exists());
        assert!(harbor_dir.join("solution.sh").exists());
        assert!(harbor_dir.join("run-tests.sh").exists());
        assert!(harbor_dir.join("tests/test.patch").exists());

        let _ = std::fs::remove_dir_all(&out_root);
    }
}
