use crate::error::CodexError;
use crate::options::{CodexConfigObject, CodexConfigValue};

pub(crate) fn serialize_config_overrides(
    config: &CodexConfigObject,
) -> Result<Vec<String>, CodexError> {
    let mut overrides = Vec::new();
    flatten_object(config, "", &mut overrides)?;
    Ok(overrides)
}

fn flatten_object(
    obj: &CodexConfigObject,
    prefix: &str,
    overrides: &mut Vec<String>,
) -> Result<(), CodexError> {
    if prefix.is_empty() && obj.is_empty() {
        return Ok(());
    }
    if !prefix.is_empty() && obj.is_empty() {
        overrides.push(format!("{prefix}={{}}"));
        return Ok(());
    }

    for (key, value) in obj {
        if key.is_empty() {
            return Err(CodexError::InvalidConfigOverride {
                path: prefix.to_string(),
                reason: "keys must be non-empty strings".to_string(),
            });
        }
        let path = if prefix.is_empty() {
            key.to_string()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            CodexConfigValue::Object(child) => flatten_object(child, &path, overrides)?,
            _ => overrides.push(format!("{path}={}", to_toml_value(value, &path)?)),
        }
    }

    Ok(())
}

fn to_toml_value(value: &CodexConfigValue, path: &str) -> Result<String, CodexError> {
    match value {
        CodexConfigValue::String(v) => {
            Ok(
                serde_json::to_string(v).map_err(|err| CodexError::InvalidConfigOverride {
                    path: path.to_string(),
                    reason: err.to_string(),
                })?,
            )
        }
        CodexConfigValue::Number(v) => {
            if !v.is_finite() {
                return Err(CodexError::InvalidConfigOverride {
                    path: path.to_string(),
                    reason: "number must be finite".to_string(),
                });
            }
            Ok(format!("{v}"))
        }
        CodexConfigValue::Bool(v) => Ok(if *v { "true" } else { "false" }.to_string()),
        CodexConfigValue::Array(values) => {
            let mut rendered = Vec::with_capacity(values.len());
            for (index, entry) in values.iter().enumerate() {
                rendered.push(to_toml_value(entry, &format!("{path}[{index}]"))?);
            }
            Ok(format!("[{}]", rendered.join(", ")))
        }
        CodexConfigValue::Object(obj) => {
            let mut parts = Vec::new();
            for (key, entry) in obj {
                if key.is_empty() {
                    return Err(CodexError::InvalidConfigOverride {
                        path: path.to_string(),
                        reason: "keys must be non-empty strings".to_string(),
                    });
                }
                let key_text = format_toml_key(key);
                let value_text = to_toml_value(entry, &format!("{path}.{key}"))?;
                parts.push(format!("{key_text} = {value_text}"));
            }
            Ok(format!("{{{}}}", parts.join(", ")))
        }
    }
}

fn format_toml_key(key: &str) -> String {
    if key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        key.to_string()
    } else {
        serde_json::to_string(key).unwrap_or_else(|_| "\"invalid-key\"".to_string())
    }
}
