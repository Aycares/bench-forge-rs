use forge_core::{ForgeError, ForgeResult, Language, TaskCandidate, TestFramework};
use minijinja::{context, Environment};

const PYTHON_DOCKERFILE: &str = r#"FROM python:3.11-slim-bookworm
ENV DEBIAN_FRONTEND=noninteractive PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1
RUN apt-get update && apt-get install -y --no-install-recommends git build-essential curl ca-certificates less && rm -rf /var/lib/apt/lists/*
RUN pip install --no-cache-dir uv pytest
WORKDIR /workspace
RUN git clone https://github.com/{{ owner }}/{{ repo }}.git . && git checkout {{ base_commit }}
RUN if [ -f pyproject.toml ]; then \
        uv pip install --system --group tests -e . || \
        uv pip install --system --group dev -e . || \
        uv pip install --system -e ".[dev,test]" || \
        uv pip install --system -e . || true; \
    fi && \
    if [ -f requirements.txt ]; then uv pip install --system -r requirements.txt || true; fi && \
    if [ -f requirements-dev.txt ]; then uv pip install --system -r requirements-dev.txt || true; fi && \
    if [ -d requirements ]; then for f in requirements/*.txt; do [ -f "" ] && uv pip install --system -r "" || true; done; fi
"#;

const RUST_DOCKERFILE: &str = r#"FROM rust:1.85-bookworm
ENV DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never
RUN apt-get update && apt-get install -y --no-install-recommends git pkg-config libssl-dev cmake && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace
RUN git clone https://github.com/{{ owner }}/{{ repo }}.git . && git checkout {{ base_commit }}
RUN cargo fetch
"#;

const GO_DOCKERFILE: &str = r#"FROM golang:1.23-bookworm
ENV DEBIAN_FRONTEND=noninteractive CGO_ENABLED=0
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace
RUN git clone https://github.com/{{ owner }}/{{ repo }}.git . && git checkout {{ base_commit }}
RUN go mod download
"#;

const NODE_DOCKERFILE: &str = r#"FROM node:20-bookworm-slim
ENV DEBIAN_FRONTEND=noninteractive CI=true
RUN apt-get update && apt-get install -y --no-install-recommends git python3 make g++ && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace
RUN git clone https://github.com/{{ owner }}/{{ repo }}.git . && git checkout {{ base_commit }}
RUN if [ -f pnpm-lock.yaml ]; then corepack enable && pnpm install --frozen-lockfile || pnpm install; \
    elif [ -f yarn.lock ]; then corepack enable && yarn install --frozen-lockfile || yarn install; \
    elif [ -f package-lock.json ]; then npm ci || npm install; \
    else npm install; fi
"#;

/// Renders a hermetic Dockerfile pinned to the candidate's ase_commit.
pub fn render_dockerfile(candidate: &TaskCandidate) -> ForgeResult<String> {
    let raw_template = match candidate.language {
        Language::Python => PYTHON_DOCKERFILE,
        Language::Rust => RUST_DOCKERFILE,
        Language::Go => GO_DOCKERFILE,
        Language::TypeScript | Language::JavaScript => NODE_DOCKERFILE,
    };

    let mut env = Environment::new();
    env.add_template("dockerfile", raw_template)
        .map_err(|e| ForgeError::Template(e.to_string()))?;

    let tmpl = env
        .get_template("dockerfile")
        .map_err(|e| ForgeError::Template(e.to_string()))?;

    tmpl.render(context! {
        owner => candidate.repo_owner,
        repo => candidate.repo_name,
        base_commit => candidate.base_commit,
    })
    .map_err(|e| ForgeError::Template(e.to_string()))
}

/// Returns the structured test command for the candidate's test framework.
pub fn default_test_command(framework: TestFramework) -> &'static str {
    match framework {
        TestFramework::Pytest => "pytest -rA --tb=short",
        TestFramework::CargoTest => "cargo test --no-fail-fast",
        TestFramework::GoTest => "go test -v ./...",
        TestFramework::Vitest => "npx vitest run --reporter=verbose",
        TestFramework::Jest => "npx jest --verbose --runInBand",
    }
}

