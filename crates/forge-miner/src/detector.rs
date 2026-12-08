use forge_core::{ForgeError, ForgeResult, Language, TestFramework};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepoFingerprint {
    pub language: Language,
    pub test_framework: TestFramework,
}

/// Detects primary language and test runner from root-level repository filenames at ase_commit.
pub fn detect_repo_fingerprint(root_files: &HashSet<String>) -> ForgeResult<RepoFingerprint> {
    if root_files.contains("Cargo.toml") {
        return Ok(RepoFingerprint {
            language: Language::Rust,
            test_framework: TestFramework::CargoTest,
        });
    }

    if root_files.contains("pyproject.toml")
        || root_files.contains("setup.py")
        || root_files.contains("pytest.ini")
        || root_files.contains("requirements.txt")
    {
        return Ok(RepoFingerprint {
            language: Language::Python,
            test_framework: TestFramework::Pytest,
        });
    }

    if root_files.contains("go.mod") {
        return Ok(RepoFingerprint {
            language: Language::Go,
            test_framework: TestFramework::GoTest,
        });
    }

    if root_files.contains("package.json") {
        let language = if root_files.contains("tsconfig.json") {
            Language::TypeScript
        } else {
            Language::JavaScript
        };

        let test_framework = if root_files.iter().any(|f| f.starts_with("vitest.config.")) {
            TestFramework::Vitest
        } else {
            TestFramework::Jest
        };

        return Ok(RepoFingerprint {
            language,
            test_framework,
        });
    }

    Err(ForgeError::AuditRejected {
        reason: "Unsupported repository stack: no Cargo.toml, pyproject.toml, go.mod, or package.json found".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_rust_cargo_repo() {
        let files = HashSet::from(["Cargo.toml".into(), "Cargo.lock".into()]);
        let fp = detect_repo_fingerprint(&files).unwrap();
        assert_eq!(fp.language, Language::Rust);
        assert_eq!(fp.test_framework, TestFramework::CargoTest);
    }

    #[test]
    fn detects_python_pytest_repo() {
        let files = HashSet::from(["pyproject.toml".into(), "uv.lock".into()]);
        let fp = detect_repo_fingerprint(&files).unwrap();
        assert_eq!(fp.language, Language::Python);
        assert_eq!(fp.test_framework, TestFramework::Pytest);
    }
}
