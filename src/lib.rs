pub mod app;
pub mod router;
pub mod sources;
pub mod tui;

use std::fs;
use std::path::PathBuf;

use simons_codex::{SandboxMode, ThreadOptions};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("workspace path does not exist: {path}")]
    MissingWorkspace { path: String },
    #[error("failed to canonicalize workspace path {path}: {source}")]
    CanonicalizeWorkspace {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

pub fn build_thread_options(
    workspace_dir: PathBuf,
    model: Option<String>,
) -> Result<ThreadOptions, AppError> {
    if !workspace_dir.exists() {
        return Err(AppError::MissingWorkspace {
            path: workspace_dir.display().to_string(),
        });
    }

    let canonical_workspace = fs::canonicalize(&workspace_dir).map_err(|source| {
        AppError::CanonicalizeWorkspace {
            path: workspace_dir.display().to_string(),
            source,
        }
    })?;

    Ok(ThreadOptions {
        model,
        sandbox_mode: Some(SandboxMode::WorkspaceWrite),
        working_directory: Some(canonical_workspace),
        ..ThreadOptions::default()
    })
}
