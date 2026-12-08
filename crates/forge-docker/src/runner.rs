use bollard::container::{
    Config, CreateContainerOptions, RemoveContainerOptions, StartContainerOptions,
};
use bollard::exec::{CreateExecOptions, StartExecResults};
use bollard::models::HostConfig;
use bollard::Docker;
use forge_core::{ForgeError, ForgeResult};
use futures_util::StreamExt;
use std::time::Duration;
use tokio::time::timeout;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ExecOutput {
    pub exit_code: i64,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub memory_limit_bytes: i64,
    pub nano_cpus: i64,
    pub command_timeout: Duration,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            memory_limit_bytes: 4 * 1024 * 1024 * 1024, // 4 GiB
            nano_cpus: 2_000_000_000,                   // 2 vCPUs
            command_timeout: Duration::from_secs(600),  // 10 min
        }
    }
}

pub struct EphemeralContainer<'a> {
    docker: &'a Docker,
    pub id: String,
    sandbox: SandboxConfig,
}

impl<'a> EphemeralContainer<'a> {
    /// Starts an isolated container kept alive via sleep infinity for multi-step commands.
    pub async fn start(
        docker: &'a Docker,
        image_tag: &str,
        sandbox: SandboxConfig,
    ) -> ForgeResult<Self> {
        let container_name = format!("bench-forge-{}", Uuid::new_v4());
        let host_config = HostConfig {
            memory: Some(sandbox.memory_limit_bytes),
            nano_cpus: Some(sandbox.nano_cpus),
            pids_limit: Some(512),
            ..Default::default()
        };

        let config = Config {
            image: Some(image_tag.to_string()),
            cmd: Some(vec!["sleep".to_string(), "infinity".to_string()]),
            working_dir: Some("/workspace".to_string()),
            host_config: Some(host_config),
            ..Default::default()
        };

        let created = docker
            .create_container(
                Some(CreateContainerOptions {
                    name: container_name.as_str(),
                    platform: None,
                }),
                config,
            )
            .await
            .map_err(|e| ForgeError::Docker(format!("Create container failed: {e}")))?;

        docker
            .start_container(&created.id, None::<StartContainerOptions<String>>)
            .await
            .map_err(|e| ForgeError::Docker(format!("Start container failed: {e}")))?;

        Ok(Self {
            docker,
            id: created.id,
            sandbox,
        })
    }

    /// Executes a shell command inside /workspace with a strict wall-clock timeout.
    pub async fn exec_sh(&self, script: &str) -> ForgeResult<ExecOutput> {
        let timeout_secs = self.sandbox.command_timeout.as_secs();
        timeout(self.sandbox.command_timeout, self.exec_inner(script))
            .await
            .map_err(|_| ForgeError::ExecutionTimeout {
                seconds: timeout_secs,
            })?
    }

    async fn exec_inner(&self, script: &str) -> ForgeResult<ExecOutput> {
        let exec = self
            .docker
            .create_exec(
                &self.id,
                CreateExecOptions {
                    attach_stdout: Some(true),
                    attach_stderr: Some(true),
                    working_dir: Some("/workspace"),
                    cmd: Some(vec!["/bin/sh", "-c", script]),
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| ForgeError::Docker(format!("Create exec failed: {e}")))?;

        let started = self
            .docker
            .start_exec(&exec.id, None)
            .await
            .map_err(|e| ForgeError::Docker(format!("Start exec failed: {e}")))?;

        let mut stdout = String::new();
        let mut stderr = String::new();

        if let StartExecResults::Attached { mut output, .. } = started {
            while let Some(msg) = output.next().await {
                match msg {
                    Ok(bollard::container::LogOutput::StdOut { message }) => {
                        stdout.push_str(&String::from_utf8_lossy(&message));
                    }
                    Ok(bollard::container::LogOutput::StdErr { message }) => {
                        stderr.push_str(&String::from_utf8_lossy(&message));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        return Err(ForgeError::Docker(format!("Exec stream error: {e}")));
                    }
                }
            }
        }

        let inspect = self
            .docker
            .inspect_exec(&exec.id)
            .await
            .map_err(|e| ForgeError::Docker(format!("Inspect exec failed: {e}")))?;

        Ok(ExecOutput {
            exit_code: inspect.exit_code.unwrap_or(-1),
            stdout,
            stderr,
        })
    }

    /// Applies a unified diff patch cleanly inside /workspace.
    pub async fn apply_patch(&self, patch_name: &str, diff_text: &str) -> ForgeResult<()> {
        let marker = format!("EOF_FORGE_{}", Uuid::new_v4().simple());
        let cmd = format!(
            "cat <<'{marker}' > /tmp/{patch_name}.patch && git apply --whitespace=nowarn /tmp/{patch_name}.patch",
        );
        let full_cmd = format!(
            "cat <<'{marker}' > /tmp/{patch_name}.patch\n{diff_text}\n{marker}\ngit apply --whitespace=nowarn /tmp/{patch_name}.patch"
        );
        let _ = cmd;

        let out = self.exec_sh(&full_cmd).await?;
        if out.exit_code != 0 {
            return Err(ForgeError::VerificationFailed(format!(
                "Failed to apply {patch_name} patch (exit {}): {}",
                out.exit_code, out.stderr
            )));
        }
        Ok(())
    }

    /// Force-removes the container after execution.
    pub async fn cleanup(&self) {
        let _ = self
            .docker
            .remove_container(
                &self.id,
                Some(RemoveContainerOptions {
                    force: true,
                    v: true,
                    ..Default::default()
                }),
            )
            .await;
    }
}
