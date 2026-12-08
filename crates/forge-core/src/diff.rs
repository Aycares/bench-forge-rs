use crate::error::{ForgeError, ForgeResult};
use regex::Regex;
use std::sync::OnceLock;
use unidiff::PatchSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDiff {
    pub code_patch: String,
    pub test_patch: String,
    pub modified_code_files: Vec<String>,
    pub modified_test_files: Vec<String>,
}

fn test_path_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(^|/)(tests?|__tests__|spec|specs)(/|$)|(_test\.go|_test\.py|^test_[^/]+\.py|\.(test|spec)\.(ts|tsx|js|jsx)|_test\.rs)$",
        )
        .expect("valid test path regex")
    })
}

pub fn normalize_diff_path(raw: &str) -> &str {
    raw.strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw)
}

pub fn is_test_file(path: &str) -> bool {
    let clean = normalize_diff_path(path);
    test_path_regex().is_match(clean)
}

pub fn split_unified_diff(raw_diff: &str) -> ForgeResult<SplitDiff> {
    if raw_diff.contains("GIT binary patch") || raw_diff.contains("Binary files ") {
        return Err(ForgeError::AuditRejected {
            reason: "PR contains binary file modifications".into(),
        });
    }

    let mut patch_set = PatchSet::new();
    patch_set
        .parse(raw_diff)
        .map_err(|e| ForgeError::DiffParse(e.to_string()))?;

    let mut code_chunks = Vec::new();
    let mut test_chunks = Vec::new();
    let mut modified_code_files = Vec::new();
    let mut modified_test_files = Vec::new();

    for file in patch_set.files() {
        let target_path = if file.target_file != "/dev/null" {
            normalize_diff_path(&file.target_file)
        } else {
            normalize_diff_path(&file.source_file)
        };

        let rendered = file.to_string();
        if is_test_file(target_path) {
            modified_test_files.push(target_path.to_string());
            test_chunks.push(rendered);
        } else {
            modified_code_files.push(target_path.to_string());
            code_chunks.push(rendered);
        }
    }

    if code_chunks.is_empty() {
        return Err(ForgeError::AuditRejected {
            reason: "PR modifies no production source files".into(),
        });
    }

    if test_chunks.is_empty() {
        return Err(ForgeError::AuditRejected {
            reason: "PR modifies no test files".into(),
        });
    }

    Ok(SplitDiff {
        code_patch: join_patch_chunks(&code_chunks),
        test_patch: join_patch_chunks(&test_chunks),
        modified_code_files,
        modified_test_files,
    })
}

fn join_patch_chunks(chunks: &[String]) -> String {
    let mut out = String::new();
    for chunk in chunks {
        out.push_str(chunk);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DIFF: &str = "\
diff --git a/src/parser.py b/src/parser.py
index 1111111..2222222 100644
--- a/src/parser.py
+++ b/src/parser.py
@@ -1,2 +1,4 @@
 def parse(x):
-    return int(x)
+    if x is None:
+        return 0
+    return int(x)
diff --git a/tests/test_parser.py b/tests/test_parser.py
index 3333333..4444444 100644
--- a/tests/test_parser.py
+++ b/tests/test_parser.py
@@ -1,2 +1,5 @@
 def test_parse():
     assert parse('1') == 1
+
+def test_parse_none():
+    assert parse(None) == 0
";

    #[test]
    fn splits_code_and_test_patches_cleanly() {
        let split = split_unified_diff(SAMPLE_DIFF).expect("should split valid diff");
        assert_eq!(split.modified_code_files, vec!["src/parser.py"]);
        assert_eq!(split.modified_test_files, vec!["tests/test_parser.py"]);
        assert!(split.code_patch.contains("src/parser.py"));
        assert!(!split.code_patch.contains("test_parser.py"));
        assert!(split.test_patch.contains("test_parser.py"));
        assert!(!split.test_patch.contains("src/parser.py"));
    }

    #[test]
    fn rejects_pr_without_tests() {
        let code_only = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,1 +1,2 @@
 fn a() {}
+fn b() {}
";
        let err = split_unified_diff(code_only).unwrap_err();
        assert!(matches!(err, ForgeError::AuditRejected { .. }));
    }
}
