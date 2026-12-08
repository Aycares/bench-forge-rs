pub mod contamination;
pub mod heuristics;

use contamination::check_contamination;
use forge_core::{ForgeResult, TaskCandidate};
pub use heuristics::{check_patch_heuristics, AuditPolicy};

/// Runs all static quality and anti-contamination checks against a TaskCandidate.
pub fn audit_candidate(candidate: &TaskCandidate, policy: &AuditPolicy) -> ForgeResult<()> {
    check_patch_heuristics(candidate, policy)?;
    check_contamination(candidate, policy.reject_symbol_leakage)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use forge_core::{ForgeError, Language, TestFramework};
    use uuid::Uuid;

    fn sample_candidate(problem_statement: &str, code_patch: &str) -> TaskCandidate {
        TaskCandidate {
            id: Uuid::new_v4(),
            instance_id: "org__repo-42".into(),
            repo_owner: "org".into(),
            repo_name: "repo".into(),
            pr_number: 42,
            base_commit: "1111111".into(),
            merge_commit: "2222222".into(),
            problem_statement: problem_statement.into(),
            hints_text: None,
            language: Language::Rust,
            test_framework: TestFramework::CargoTest,
            code_patch: code_patch.into(),
            test_patch: "--- a/tests/lib_test.rs\n+++ b/tests/lib_test.rs\n@@ -1,1 +1,3 @@\n+#[test]\n+fn works() {}\n".into(),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn accepts_clean_bugfix_candidate() {
        let candidate = sample_candidate(
            "When parsing empty configuration headers, the parser panics instead of returning a default empty map.",
            "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,5 @@\n pub fn parse_header(s: &str) {\n+    if s.is_empty() {\n+        return;\n+    }\n }\n",
        );
        assert!(audit_candidate(&candidate, &AuditPolicy::default()).is_ok());
    }

    #[test]
    fn rejects_leaked_new_helper_symbol() {
        let candidate = sample_candidate(
            "Fix header parsing by adding a helper named sanitize_header_payload to strip null bytes before parsing.",
            "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,1 +1,4 @@\n+fn sanitize_header_payload(s: &str) -> &str {\n+    s.trim()\n+}\n",
        );
        let err = audit_candidate(&candidate, &AuditPolicy::default()).unwrap_err();
        assert!(matches!(err, ForgeError::AuditRejected { .. }));
    }
}
