use std::path::{Path, PathBuf};

use tempfile::TempDir;
use tokio::fs;

use crate::error::CodexError;

pub(crate) struct OutputSchemaFile {
    schema_path: Option<PathBuf>,
    _temp_dir: Option<TempDir>,
}

impl OutputSchemaFile {
    pub(crate) fn schema_path(&self) -> Option<&Path> {
        self.schema_path.as_deref()
    }
}

pub(crate) async fn create_output_schema_file(
    schema: Option<&serde_json::Value>,
) -> Result<OutputSchemaFile, CodexError> {
    let Some(schema) = schema else {
        return Ok(OutputSchemaFile {
            schema_path: None,
            _temp_dir: None,
        });
    };

    if !schema.is_object() {
        return Err(CodexError::InvalidOutputSchema);
    }

    let temp_dir = tempfile::Builder::new()
        .prefix("codex-output-schema-")
        .tempdir()
        .map_err(CodexError::Io)?;
    let schema_path = temp_dir.path().join("schema.json");
    let content = serde_json::to_vec(schema).map_err(|err| CodexError::InvalidConfigOverride {
        path: "output_schema".to_string(),
        reason: err.to_string(),
    })?;
    fs::write(&schema_path, content)
        .await
        .map_err(CodexError::Io)?;

    Ok(OutputSchemaFile {
        schema_path: Some(schema_path),
        _temp_dir: Some(temp_dir),
    })
}
