use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;

use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

use crate::config_serialize::serialize_config_overrides;
use crate::error::CodexError;
use crate::options::{
    ApprovalMode, CodexConfigObject, ModelReasoningEffort, SandboxMode, WebSearchMode,
};

const INTERNAL_ORIGINATOR_ENV: &str = "CODEX_INTERNAL_ORIGINATOR_OVERRIDE";
const RUST_SDK_ORIGINATOR: &str = "codex_sdk_rs";

#[derive(Clone, Debug)]
pub(crate) struct CodexExec {
    executable_path: PathBuf,
    env_override: Option<BTreeMap<String, String>>,
    config_overrides: Option<CodexConfigObject>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CodexExecArgs {
    pub(crate) input: String,
    pub(crate) base_url: Option<String>,
    pub(crate) api_key: Option<String>,
    pub(crate) thread_id: Option<String>,
    pub(crate) images: Vec<PathBuf>,
    pub(crate) model: Option<String>,
    pub(crate) sandbox_mode: Option<SandboxMode>,
    pub(crate) working_directory: Option<PathBuf>,
    pub(crate) additional_directories: Vec<PathBuf>,
    pub(crate) skip_git_repo_check: bool,
    pub(crate) output_schema_file: Option<PathBuf>,
    pub(crate) model_reasoning_effort: Option<ModelReasoningEffort>,
    pub(crate) cancellation: Option<CancellationToken>,
    pub(crate) network_access_enabled: Option<bool>,
    pub(crate) web_search_mode: Option<WebSearchMode>,
    pub(crate) web_search_enabled: Option<bool>,
    pub(crate) approval_policy: Option<ApprovalMode>,
}

impl CodexExec {
    pub(crate) fn new(
        executable_path: Option<PathBuf>,
        env_override: Option<BTreeMap<String, String>>,
        config_overrides: Option<CodexConfigObject>,
    ) -> Self {
        Self {
            executable_path: executable_path.unwrap_or_else(|| PathBuf::from("codex")),
            env_override,
            config_overrides,
        }
    }

    pub(crate) fn run(
        &self,
        args: CodexExecArgs,
    ) -> Result<BoxStream<'static, Result<String, CodexError>>, CodexError> {
        let command_args = self.build_command_args(&args)?;
        let env = self.build_env(&args);

        let mut command = Command::new(&self.executable_path);
        command.args(command_args);
        command.stdin(Stdio::piped());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());
        command.env_clear();
        command.envs(env);

        let mut child = command.spawn().map_err(CodexError::Spawn)?;

        let mut stdin = child.stdin.take().ok_or(CodexError::MissingStdin)?;
        let stdout = child.stdout.take().ok_or(CodexError::MissingStdout)?;
        let stderr = child.stderr.take();

        let input = args.input;
        let cancellation = args.cancellation;

        let (tx, rx) = mpsc::channel::<Result<String, CodexError>>(64);

        tokio::spawn(async move {
            if let Err(err) = stdin.write_all(input.as_bytes()).await {
                let _ = tx.send(Err(CodexError::Io(err))).await;
                return;
            }
            if let Err(err) = stdin.shutdown().await {
                let _ = tx.send(Err(CodexError::Io(err))).await;
                return;
            }
            drop(stdin);

            let stderr_task = tokio::spawn(async move {
                let mut bytes = Vec::new();
                if let Some(mut stderr_stream) = stderr {
                    let _ = stderr_stream.read_to_end(&mut bytes).await;
                }
                bytes
            });

            let mut lines = BufReader::new(stdout).lines();

            loop {
                let next_line = match &cancellation {
                    Some(token) => {
                        tokio::select! {
                            _ = token.cancelled() => {
                                let _ = child.kill().await;
                                let _ = tx.send(Err(CodexError::Cancelled)).await;
                                let _ = stderr_task.await;
                                return;
                            }
                            line = lines.next_line() => line,
                        }
                    }
                    None => lines.next_line().await,
                };

                match next_line {
                    Ok(Some(line)) => {
                        if tx.send(Ok(line)).await.is_err() {
                            let _ = child.kill().await;
                            let _ = stderr_task.await;
                            return;
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = tx.send(Err(CodexError::Io(err))).await;
                        let _ = child.kill().await;
                        let _ = stderr_task.await;
                        return;
                    }
                }
            }

            let exit = child.wait().await;
            let stderr_bytes = stderr_task.await.unwrap_or_default();
            let stderr_text = String::from_utf8_lossy(&stderr_bytes).to_string();

            match exit {
                Ok(status) if status.success() => {}
                Ok(status) => {
                    let detail = exit_detail(status);
                    let _ = tx
                        .send(Err(CodexError::ProcessExit {
                            detail,
                            stderr: stderr_text,
                        }))
                        .await;
                }
                Err(err) => {
                    let _ = tx.send(Err(CodexError::Io(err))).await;
                }
            }
        });

        Ok(ReceiverStream::new(rx).boxed())
    }

    fn build_command_args(&self, args: &CodexExecArgs) -> Result<Vec<OsString>, CodexError> {
        let mut command_args = vec![
            OsString::from("exec"),
            OsString::from("--experimental-json"),
        ];

        if let Some(config) = &self.config_overrides {
            for override_value in serialize_config_overrides(config)? {
                command_args.push(OsString::from("--config"));
                command_args.push(OsString::from(override_value));
            }
        }

        if let Some(model) = &args.model {
            command_args.push(OsString::from("--model"));
            command_args.push(OsString::from(model));
        }

        if let Some(sandbox_mode) = &args.sandbox_mode {
            command_args.push(OsString::from("--sandbox"));
            command_args.push(OsString::from(sandbox_mode.as_str()));
        }

        if let Some(working_directory) = &args.working_directory {
            command_args.push(OsString::from("--cd"));
            command_args.push(working_directory.as_os_str().to_owned());
        }

        for directory in &args.additional_directories {
            command_args.push(OsString::from("--add-dir"));
            command_args.push(directory.as_os_str().to_owned());
        }

        if args.skip_git_repo_check {
            command_args.push(OsString::from("--skip-git-repo-check"));
        }

        if let Some(schema_file) = &args.output_schema_file {
            command_args.push(OsString::from("--output-schema"));
            command_args.push(schema_file.as_os_str().to_owned());
        }

        if let Some(reasoning_effort) = &args.model_reasoning_effort {
            command_args.push(OsString::from("--config"));
            command_args.push(OsString::from(format!(
                "model_reasoning_effort=\"{}\"",
                reasoning_effort.as_str()
            )));
        }

        if let Some(enabled) = args.network_access_enabled {
            command_args.push(OsString::from("--config"));
            command_args.push(OsString::from(format!(
                "sandbox_workspace_write.network_access={enabled}"
            )));
        }

        if let Some(mode) = &args.web_search_mode {
            command_args.push(OsString::from("--config"));
            command_args.push(OsString::from(format!("web_search=\"{}\"", mode.as_str())));
        } else if let Some(enabled) = args.web_search_enabled {
            command_args.push(OsString::from("--config"));
            let value = if enabled { "live" } else { "disabled" };
            command_args.push(OsString::from(format!("web_search=\"{value}\"")));
        }

        if let Some(approval_policy) = &args.approval_policy {
            command_args.push(OsString::from("--config"));
            command_args.push(OsString::from(format!(
                "approval_policy=\"{}\"",
                approval_policy.as_str()
            )));
        }

        if let Some(thread_id) = &args.thread_id {
            command_args.push(OsString::from("resume"));
            command_args.push(OsString::from(thread_id));
        }

        for image in &args.images {
            command_args.push(OsString::from("--image"));
            command_args.push(image.as_os_str().to_owned());
        }

        Ok(command_args)
    }

    fn build_env(&self, args: &CodexExecArgs) -> BTreeMap<String, String> {
        let mut env = if let Some(override_env) = &self.env_override {
            override_env.clone()
        } else {
            std::env::vars().collect()
        };

        env.entry(INTERNAL_ORIGINATOR_ENV.to_string())
            .or_insert_with(|| RUST_SDK_ORIGINATOR.to_string());

        if let Some(base_url) = &args.base_url {
            env.insert("OPENAI_BASE_URL".to_string(), base_url.clone());
        }

        if let Some(api_key) = &args.api_key {
            env.insert("CODEX_API_KEY".to_string(), api_key.clone());
        }

        env
    }
}

fn exit_detail(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("signal {signal}");
        }
    }

    if let Some(code) = status.code() {
        format!("code {code}")
    } else {
        "code 1".to_string()
    }
}
