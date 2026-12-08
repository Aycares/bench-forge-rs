use forge_core::{ForgeError, ForgeResult, TaskCandidate};
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

fn added_symbol_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\+\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:fn|def|func|class|struct|enum)\s+([A-Za-z_][A-Za-z0-9_]{3,})")
            .expect("valid symbol regex")
    })
}

/// Checks whether the problem description leaks exact solution diffs or newly introduced private symbols.
pub fn check_contamination(candidate: &TaskCandidate, reject_symbol_leakage: bool) -> ForgeResult<()> {
    let prompt = &candidate.problem_statement;

    // 1. Reject if the issue/PR body embeds raw unified diff hunks
    if prompt.contains("@@ -") && prompt.contains("+++ b/") {
        return Err(ForgeError::AuditRejected {
            reason: "Problem statement leaks raw unified diff hunks".into(),
        });
    }

    if !reject_symbol_leakage {
        return Ok(());
    }

    // 2. Extract newly added symbols that did not exist in removed lines
    let mut added_symbols = HashSet::new();
    let mut removed_symbols = HashSet::new();

    for line in candidate.code_patch.lines() {
        if let Some(caps) = added_symbol_regex().captures(line) {
            if let Some(sym) = caps.get(1) {
                added_symbols.insert(sym.as_str().to_string());
            }
        } else if let Some(stripped) = line.strip_prefix('-') {
            let synthetic_plus = format!("+{stripped}");
            if let Some(caps) = added_symbol_regex().captures(&synthetic_plus) {
                if let Some(sym) = caps.get(1) {
                    removed_symbols.insert(sym.as_str().to_string());
                }
            }
        }
    }

    for sym in added_symbols.difference(&removed_symbols) {
        // Ignore generic test or standard trait names
        if sym.starts_with("test_") || sym == "new" || sym == "default" || sym == "from" {
            continue;
        }
        if prompt.contains(sym.as_str()) {
            return Err(ForgeError::AuditRejected {
                reason: format!("Problem statement leaks newly introduced symbol {sym}"),
            });
        }
    }

    Ok(())
}
