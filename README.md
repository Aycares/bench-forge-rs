# bench-forge-rs

[![Rust CI](https://github.com/Aycares/bench-forge-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/Aycares/bench-forge-rs/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)

**`bench-forge-rs`** is an automated, hermetic benchmark synthesis pipeline written in Rust. It mines merged GitHub pull requests, audits them for data contamination and quality, verifies deterministic **Fail-to-Pass (F2P)** and **Pass-to-Pass (P2P)** test transitions inside resource-capped Docker containers, and exports ready-to-run **SWE-bench** and **Terminal-Bench / Harbor** evaluation datasets.

---

## Architecture

`bench-forge-rs` executes a 5-stage asynchronous pipeline with bounded concurrency (`tokio::sync::Semaphore` + `JoinSet`):

```text
  GitHub PRs (octocrab) + Bare Git Mirrors (git2)
                         │
                         ▼
       [1. Mine & Split Unified Diffs] ──► code_patch + test_patch
                         │
                         ▼
     [2. Static & Anti-Contamination Audit] ──► Reject noisy / leaked PRs
                         │
                         ▼
     [3. Hermetic Docker Build (bollard)] ──► In-memory .tar.gz context
                         │
                         ▼
  [4. 3-Phase F2P/P2P & Flakiness Verifier] ──► N× fresh ephemeral containers
                         │
                         ▼
           [5. Dual-Format Exporter]
            ├── output/swebench_dataset.jsonl
            └── output/harbor_tasks/<instance_id>/
```

### Workspace Crates

| Crate | Responsibility | Core Stack |
| :--- | :--- | :--- |
| **`forge-core`** | Domain models (`TaskCandidate`, `VerificationReport`, `VerifiedTask`), error taxonomy, and unified diff splitter separating production code from test suites. | `serde`, `thiserror`, `chrono`, `uuid` |
| **`forge-miner`** | Asynchronous GitHub PR mining, local bare Git mirror caching, and automatic language/test-runner fingerprinting (Python, Rust, Go, TypeScript/JavaScript). | `octocrab`, `git2` (vendored `libgit2`) |
| **`forge-audit`** | Static quality and anti-contamination filter rejecting oversized diffs, binary patches, test-deletion-only PRs, and problem statements leaking internal symbols or raw diff hunks. | `regex` |
| **`forge-docker`** | Pinned Dockerfile rendering, zero-disk in-memory `.tar.gz` build context streaming, sandboxed container execution, structured test log parsing, and multi-run flakiness verification. | `bollard`, `minijinja`, `tar`, `flate2` |
| **`forge-export`** | Dual-format serializer emitting SWE-bench JSONL records and self-contained Terminal-Bench / Harbor task directories. | `serde_json`, `serde_yaml` |
| **`forge-cli`** | Bounded-concurrency pipeline orchestrator and CLI entrypoint (`bench-forge`). | `clap`, `tokio`, `tracing`, `anyhow` |

---

## Verification Protocol (F2P / P2P & Determinism)

Every candidate that passes static auditing is verified inside isolated, ephemeral Docker containers (capped at **4 GiB RAM**, **2 vCPUs**, **512 PIDs**, and a **10-minute** execution timeout with guaranteed teardown):

1. **Hermetic Base Build:** Clones the repository at `base_commit` and installs pinned dependencies (including Python PEP 735 `--group tests`, `requirements/*.txt`, Rust `cargo fetch`, Go `go mod download`, and Node lockfiles).
2. **Phase A (`base_commit` + `test_patch`):** Runs the test suite against the unpatched codebase and records per-test outcomes.
3. **Phase B (`base_commit` + `test_patch` + `code_patch`):** Applies the golden fix and verifies a `0` exit code with zero failing tests (ignoring platform-skipped tests).
4. **Flakiness Elimination:** Repeats Phases A and B across *N* fresh containers (`--flakiness-runs`). Any test whose status diverges between runs immediately rejects the candidate as flaky.
5. **F2P Guarantee:** Confirms at least one test transitions from `Failed`/`Error` in Phase A to `Passed` in Phase B.

---

## Prerequisites

* **Rust** `1.85+` (stable toolchain)
* **Docker Engine** / **Docker Desktop** (running locally for full verification; not required for `--dry-run`)
* **GitHub Personal Access Token** (`GITHUB_TOKEN`, optional but recommended to avoid unauthenticated GitHub API rate limits)

---

## Quickstart

### 1. Build & Run Workspace Tests

```bash
cargo test --workspace
cargo build --release --bin bench-forge
```

### 2. Dry Run (Mine & Audit Without Docker)

Extract candidates, split diffs, and run the static/anti-contamination auditor without spinning up containers:

```bash
cargo run --bin bench-forge -- synthesize \
  --repo pallets/click \
  --limit 5 \
  --dry-run
```

Audited candidates are written to `output/audited_candidates.json`.

### 3. Full Containerized Synthesis

Run the complete end-to-end pipeline with Docker verification and 2x flakiness checks:

```bash
export GITHUB_TOKEN=ghp_your_token_here

cargo run --bin bench-forge -- synthesize \
  --repo pallets/click \
  --limit 5 \
  --concurrency 2 \
  --flakiness-runs 2
```

---

## CLI Reference

```text
Usage: bench-forge synthesize [OPTIONS] --repo <REPO>

Options:
      --repo <REPO>                  Target repository in `owner/repo` format (e.g. `pallets/click`)
      --github-token <GITHUB_TOKEN>  GitHub Personal Access Token [env: GITHUB_TOKEN]
      --limit <LIMIT>                Maximum number of candidate PRs to extract [default: 5]
      --concurrency <CONCURRENCY>    Maximum parallel Docker build/verification workers [default: 2]
      --flakiness-runs <RUNS>        Number of repeated verification runs to detect flaky tests [default: 2]
      --cache-dir <CACHE_DIR>        Directory for bare Git mirror caches [default: .forge-cache]
      --output-dir <OUTPUT_DIR>      Output directory for SWE-bench JSONL and Harbor tasks [default: output]
      --dry-run                      Mine and audit PRs without building/running Docker containers
  -h, --help                         Print help
```

---

## Exported Artifacts

### 1. SWE-bench JSONL (`output/swebench_dataset.jsonl`)

Each verified task is appended as a single JSON object containing:
* `instance_id`, `repo`, `base_commit`, `environment_setup_commit`
* `patch` (production `code_patch`) and `test_patch`
* `problem_statement`, `hints_text`, `created_at`
* `FAIL_TO_PASS` and `PASS_TO_PASS` serialized test node lists

### 2. Terminal-Bench / Harbor Directory (`output/harbor_tasks/<instance_id>/`)

Each verified task is materialized as a self-contained evaluation folder:

```text
output/harbor_tasks/pallets__click-3919/
├── Dockerfile        # Pinned environment checked out at base_commit
├── task.yaml         # Prompt instruction, timeouts, and parser metadata
├── solution.sh       # Oracle script applying the golden code_patch
├── run-tests.sh      # Isolated grading script applying tests/test.patch
└── tests/
    └── test.patch    # Held-out verification test diff
```

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE).