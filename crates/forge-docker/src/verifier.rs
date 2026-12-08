use crate::builder::build_hermetic_image;
use crate::runner::{EphemeralContainer, SandboxConfig};
use crate::template::{default_test_command, render_dockerfile};
use bollard::Docker;
use chrono::Utc;
use forge_core::{
    ForgeError, ForgeResult, TaskCandidate, TestFramework, TestOutcomeMap, TestStatus,
    VerificationReport, VerifiedTask,
};
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::Instant;
use tracing::info;

fn pytest_line_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^(PASSED|FAILED|ERROR|SKIPPED)\s+(?:\[\d+\]\s+)?([^\s]+)")
            .expect("valid pytest regex")
    })
}

fn cargo_test_line_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^test\s+([^\s]+)\s+\.\.\.\s+(ok|FAILED|ignored)")
            .expect("valid cargo test regex")
    })
}

fn go_test_line_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^---\s+(PASS|FAIL|SKIP):\s+([^\s]+)").expect("valid go test regex")
    })
}

/// Parses raw test runner stdout/stderr into a canonical TestOutcomeMap.
pub fn parse_test_outcomes(framework: TestFramework, output: &str) -> TestOutcomeMap {
    let mut map = TestOutcomeMap::new();

    match framework {
        TestFramework::Pytest => {
            for caps in pytest_line_regex().captures_iter(output) {
                let status = match &caps[1] {
                    "PASSED" => TestStatus::Passed,
                    "FAILED" => TestStatus::Failed,
                    "SKIPPED" => TestStatus::Skipped,
                    _ => TestStatus::Error,
                };
                map.insert(caps[2].to_string(), status);
            }
        }
        TestFramework::CargoTest => {
            for caps in cargo_test_line_regex().captures_iter(output) {
                let status = match &caps[2] {
                    "ok" => TestStatus::Passed,
                    "FAILED" => TestStatus::Failed,
                    _ => TestStatus::Skipped,
                };
                map.insert(caps[1].to_string(), status);
            }
        }
        TestFramework::GoTest => {
            for caps in go_test_line_regex().captures_iter(output) {
                let status = match &caps[1] {
                    "PASS" => TestStatus::Passed,
                    "FAIL" => TestStatus::Failed,
                    _ => TestStatus::Skipped,
                };
                map.insert(caps[2].to_string(), status);
            }
        }
        TestFramework::Vitest | TestFramework::Jest => {
            for line in output.lines() {
                let trimmed = line.trim();
                if let Some(name) = trimmed
                    .strip_prefix("✓ ")
                    .or_else(|| trimmed.strip_prefix("PASS "))
                {
                    map.insert(name.trim().to_string(), TestStatus::Passed);
                } else if let Some(name) = trimmed
                    .strip_prefix("✕ ")
                    .or_else(|| trimmed.strip_prefix("FAIL "))
                {
                    map.insert(name.trim().to_string(), TestStatus::Failed);
                }
            }
        }
    }

    map
}

/// Executes the 3-phase F2P / P2P verification protocol across lakiness_runs fresh containers.
pub async fn verify_candidate(
    docker: &Docker,
    candidate: TaskCandidate,
    sandbox: SandboxConfig,
    flakiness_runs: u8,
) -> ForgeResult<VerifiedTask> {
    let runs = flakiness_runs.max(1);
    let dockerfile = render_dockerfile(&candidate)?;
    let test_command = default_test_command(candidate.test_framework).to_string();
    let image_tag = format!(
        "bench-forge/{}:{}",
        candidate.instance_id.to_lowercase(),
        &candidate.base_commit[..candidate.base_commit.len().min(12)]
    );

    let build_start = Instant::now();
    build_hermetic_image(docker, &image_tag, &dockerfile).await?;
    let build_duration_ms = build_start.elapsed().as_millis() as u64;

    let verify_start = Instant::now();
    let mut reference_run_a: Option<TestOutcomeMap> = None;
    let mut reference_run_b: Option<TestOutcomeMap> = None;

    for run_idx in 1..=runs {
        info!(instance_id = %candidate.instance_id, run = run_idx, "Running F2P/P2P verification pass");
        let (run_a, run_b) =
            execute_single_pair(docker, &image_tag, &candidate, &test_command, &sandbox).await?;

        if let (Some(prev_a), Some(prev_b)) = (&reference_run_a, &reference_run_b) {
            ensure_deterministic("base+test_patch", prev_a, &run_a)?;
            ensure_deterministic("base+test_patch+code_patch", prev_b, &run_b)?;
        } else {
            reference_run_a = Some(run_a);
            reference_run_b = Some(run_b);
        }
    }

    let base_with_test_patch = reference_run_a.unwrap_or_default();
    let base_with_both_patches = reference_run_b.unwrap_or_default();

    let mut fail_to_pass = BTreeSet::new();
    let mut pass_to_pass = BTreeSet::new();

    for (test_id, after_status) in &base_with_both_patches {
        if *after_status == TestStatus::Skipped { continue; }
        if *after_status != TestStatus::Passed {
            return Err(ForgeError::VerificationFailed(format!(
                "Test {test_id} still failing after applying golden code_patch ({after_status:?})"
            )));
        }

        match base_with_test_patch.get(test_id) {
            Some(TestStatus::Failed) | Some(TestStatus::Error) | None => {
                fail_to_pass.insert(test_id.clone());
            }
            Some(TestStatus::Passed) => {
                pass_to_pass.insert(test_id.clone());
            }
            Some(TestStatus::Skipped) => {}
        }
    }

    if fail_to_pass.is_empty() {
        return Err(ForgeError::VerificationFailed(
            "No Fail-to-Pass tests detected; test_patch already passes on base_commit".into(),
        ));
    }

    let verification = VerificationReport {
        runs_completed: runs,
        fail_to_pass,
        pass_to_pass,
        base_with_test_patch,
        base_with_both_patches,
        build_duration_ms,
        verify_duration_ms: verify_start.elapsed().as_millis() as u64,
    };

    Ok(VerifiedTask {
        candidate,
        verification,
        dockerfile,
        test_command,
        verified_at: Utc::now(),
    })
}

async fn execute_single_pair(
    docker: &Docker,
    image_tag: &str,
    candidate: &TaskCandidate,
    test_command: &str,
    sandbox: &SandboxConfig,
) -> ForgeResult<(TestOutcomeMap, TestOutcomeMap)> {
    // Phase A: Base + test_patch only (F2P tests must fail)
    let container_a = EphemeralContainer::start(docker, image_tag, sandbox.clone()).await?;
    let res_a = async {
        container_a.apply_patch("test", &candidate.test_patch).await?;
        let out = container_a.exec_sh(test_command).await?;
        let combined = format!("{}\n{}", out.stdout, out.stderr);
        Ok::<TestOutcomeMap, ForgeError>(parse_test_outcomes(candidate.test_framework, &combined))
    }
    .await;
    container_a.cleanup().await;
    let map_a = res_a?;

    // Phase B: Base + test_patch + code_patch (100% of tests must pass)
    let container_b = EphemeralContainer::start(docker, image_tag, sandbox.clone()).await?;
    let res_b = async {
        container_b.apply_patch("test", &candidate.test_patch).await?;
        container_b.apply_patch("code", &candidate.code_patch).await?;
        let out = container_b.exec_sh(test_command).await?;
        let combined = format!("{}\n{}", out.stdout, out.stderr);
        if out.exit_code != 0 {
            let tail: Vec<&str> = combined
                .lines()
                .rev()
                .take(25)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            return Err(ForgeError::VerificationFailed(format!(
                "Test suite exited with non-zero code {} after applying code_patch:\n{}",
                out.exit_code,
                tail.join("\n")
            )));
        }
        Ok::<TestOutcomeMap, ForgeError>(parse_test_outcomes(candidate.test_framework, &combined))
    }
    .await;
    container_b.cleanup().await;
    let map_b = res_b?;

    Ok((map_a, map_b))
}

fn ensure_deterministic(
    phase: &str,
    baseline: &TestOutcomeMap,
    current: &TestOutcomeMap,
) -> ForgeResult<()> {
    for (test_id, status) in baseline {
        if current.get(test_id) != Some(status) {
            return Err(ForgeError::FlakyTest {
                test_id: format!("{test_id} (diverged during {phase})"),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pytest_summary_outcomes() {
        let sample = "\
=========================== short test summary info ============================
PASSED tests/test_math.py::test_add
FAILED tests/test_math.py::test_divide_by_zero - ZeroDivisionError
SKIPPED [1] tests/test_math.py:42: platform specific
";
        let outcomes = parse_test_outcomes(TestFramework::Pytest, sample);
        assert_eq!(outcomes.get("tests/test_math.py::test_add"), Some(&TestStatus::Passed));
        assert_eq!(outcomes.get("tests/test_math.py::test_divide_by_zero"), Some(&TestStatus::Failed));
        assert_eq!(outcomes.get("tests/test_math.py:42:"), Some(&TestStatus::Skipped));
    }

    #[test]
    fn parses_cargo_test_outcomes() {
        let sample = "\
running 2 tests
test parser::tests::handles_empty ... ok
test parser::tests::rejects_null ... FAILED
";
        let outcomes = parse_test_outcomes(TestFramework::CargoTest, sample);
        assert_eq!(outcomes.get("parser::tests::handles_empty"), Some(&TestStatus::Passed));
        assert_eq!(outcomes.get("parser::tests::rejects_null"), Some(&TestStatus::Failed));
    }
}

