use forge_core::{ForgeError, ForgeResult, TaskCandidate};

#[derive(Debug, Clone)]
pub struct AuditPolicy {
    pub min_code_changed_lines: usize,
    pub max_code_changed_lines: usize,
    pub max_touched_files: usize,
    pub min_problem_chars: usize,
    pub reject_symbol_leakage: bool,
}

impl Default for AuditPolicy {
    fn default() -> Self {
        Self {
            min_code_changed_lines: 2,
            max_code_changed_lines: 600,
            max_touched_files: 15,
            min_problem_chars: 50,
            reject_symbol_leakage: true,
        }
    }
}

/// Validates diff size bounds, file count limits, and ensures 	est_patch adds assertions/tests.
pub fn check_patch_heuristics(candidate: &TaskCandidate, policy: &AuditPolicy) -> ForgeResult<()> {
    if candidate.problem_statement.trim().len() < policy.min_problem_chars {
        return Err(ForgeError::AuditRejected {
            reason: format!(
                "Problem statement shorter than {} characters",
                policy.min_problem_chars
            ),
        });
    }

    let (code_added, code_removed, code_files) = count_diff_stats(&candidate.code_patch);
    let (test_added, _test_removed, test_files) = count_diff_stats(&candidate.test_patch);
    let total_code_changed = code_added + code_removed;

    if total_code_changed < policy.min_code_changed_lines {
        return Err(ForgeError::AuditRejected {
            reason: format!(
                "Code patch too small ({total_code_changed} changed lines < {})",
                policy.min_code_changed_lines
            ),
        });
    }

    if total_code_changed > policy.max_code_changed_lines {
        return Err(ForgeError::AuditRejected {
            reason: format!(
                "Code patch too large ({total_code_changed} changed lines > {})",
                policy.max_code_changed_lines
            ),
        });
    }

    let total_files = code_files + test_files;
    if total_files > policy.max_touched_files {
        return Err(ForgeError::AuditRejected {
            reason: format!(
                "PR modifies too many files ({total_files} > {})",
                policy.max_touched_files
            ),
        });
    }

    if test_added == 0 {
        return Err(ForgeError::AuditRejected {
            reason: "Test patch only deletes lines and adds no new test assertions".into(),
        });
    }

    Ok(())
}

fn count_diff_stats(patch: &str) -> (usize, usize, usize) {
    let mut added = 0;
    let mut removed = 0;
    let mut files = 0;

    for line in patch.lines() {
        if line.starts_with("+++ ") {
            files += 1;
        } else if line.starts_with('+') && !line.starts_with("+++") {
            if !line[1..].trim().is_empty() {
                added += 1;
            }
        } else if line.starts_with('-') && !line.starts_with("---") {
            if !line[1..].trim().is_empty() {
                removed += 1;
            }
        }
    }

    (added, removed, files)
}
