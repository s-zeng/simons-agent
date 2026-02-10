use thiserror::Error;

#[derive(Debug, Error)]
pub enum CodexError {
    #[error("failed to spawn codex: {0}")]
    Spawn(std::io::Error),

    #[error("child process has no stdin")]
    MissingStdin,

    #[error("child process has no stdout")]
    MissingStdout,

    #[error("I/O failure: {0}")]
    Io(std::io::Error),

    #[error("failed to parse JSON event line: {line}")]
    JsonParse {
        line: String,
        #[source]
        source: serde_json::Error,
    },

    #[error("codex exec exited with {detail}: {stderr}")]
    ProcessExit { detail: String, stderr: String },

    #[error("turn failed: {message}")]
    TurnFailed { message: String },

    #[error("output_schema must be a plain JSON object")]
    InvalidOutputSchema,

    #[error("invalid config override at {path}: {reason}")]
    InvalidConfigOverride { path: String, reason: String },

    #[error("execution cancelled")]
    Cancelled,
}

impl From<std::io::Error> for CodexError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
