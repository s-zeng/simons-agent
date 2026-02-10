use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::TempDir;

pub struct FakeCodex {
    _temp_dir: TempDir,
    pub exe_path: PathBuf,
    pub capture_dir: PathBuf,
    events_path: PathBuf,
}

impl FakeCodex {
    pub fn new(events: &[Value], exit_code: i32, stderr: &str) -> Self {
        let temp_dir = tempfile::Builder::new()
            .prefix("simons-codex-tests-")
            .tempdir()
            .expect("create temp dir");
        let exe_path = temp_dir.path().join("fake-codex.sh");
        let capture_dir = temp_dir.path().join("capture");
        let events_path = temp_dir.path().join("events.jsonl");

        fs::create_dir_all(&capture_dir).expect("create capture dir");
        fs::write(&events_path, jsonl(events)).expect("write event fixture");

        let script = r#"#!/bin/sh
set -eu
capture_dir="${SIMONS_CODEX_CAPTURE_DIR}"
mkdir -p "$capture_dir"

: > "$capture_dir/args.txt"
for arg in "$@"; do
  printf '%s\n' "$arg" >> "$capture_dir/args.txt"
done

env | sort > "$capture_dir/env.txt"
cat > "$capture_dir/stdin.txt"

if [ "${SIMONS_CODEX_INFINITE:-0}" = "1" ]; then
  while true; do
    printf '%s\n' '{"type":"turn.started"}'
    sleep 0.02
  done
fi

if [ -n "${SIMONS_CODEX_EVENTS_FILE:-}" ]; then
  cat "${SIMONS_CODEX_EVENTS_FILE}"
fi

if [ -n "${SIMONS_CODEX_STDERR:-}" ]; then
  printf '%s' "${SIMONS_CODEX_STDERR}" >&2
fi

exit "${SIMONS_CODEX_EXIT_CODE:-0}"
"#;

        fs::write(&exe_path, script).expect("write fake codex script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&exe_path).expect("metadata").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&exe_path, perms).expect("chmod +x fake codex script");
        }

        let fake = Self {
            _temp_dir: temp_dir,
            exe_path,
            capture_dir,
            events_path,
        };
        fake.write_runtime_env(exit_code, stderr, false);
        fake
    }

    pub fn enable_infinite(&self) {
        self.write_runtime_env(0, "", true);
    }

    pub fn base_env(&self) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        if let Ok(path) = std::env::var("PATH") {
            env.insert("PATH".to_string(), path);
        }
        env.insert(
            "SIMONS_CODEX_CAPTURE_DIR".to_string(),
            self.capture_dir.display().to_string(),
        );
        env.insert(
            "SIMONS_CODEX_EVENTS_FILE".to_string(),
            self.events_path.display().to_string(),
        );
        let exit_code = read_file(self.capture_dir.join("exit_code.txt"))
            .trim()
            .to_string();
        env.insert("SIMONS_CODEX_EXIT_CODE".to_string(), exit_code);
        let stderr = read_file(self.capture_dir.join("stderr.txt"));
        env.insert("SIMONS_CODEX_STDERR".to_string(), stderr);
        let infinite = read_file(self.capture_dir.join("infinite.txt"))
            .trim()
            .to_string();
        env.insert("SIMONS_CODEX_INFINITE".to_string(), infinite);
        env
    }

    pub fn read_args(&self) -> Vec<String> {
        read_file(self.capture_dir.join("args.txt"))
            .lines()
            .map(std::string::ToString::to_string)
            .collect()
    }

    pub fn read_stdin(&self) -> String {
        read_file(self.capture_dir.join("stdin.txt"))
    }

    pub fn read_env_map(&self) -> BTreeMap<String, String> {
        read_file(self.capture_dir.join("env.txt"))
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once('=')?;
                Some((key.to_string(), value.to_string()))
            })
            .collect()
    }

    fn write_runtime_env(&self, exit_code: i32, stderr: &str, infinite: bool) {
        fs::write(
            self.capture_dir.join("exit_code.txt"),
            format!("{exit_code}"),
        )
        .expect("write exit code");
        fs::write(self.capture_dir.join("stderr.txt"), stderr).expect("write stderr config");
        fs::write(
            self.capture_dir.join("infinite.txt"),
            if infinite { "1" } else { "0" },
        )
        .expect("write infinite config");
    }
}

pub fn events_happy() -> Vec<Value> {
    vec![
        serde_json::json!({"type":"thread.started","thread_id":"thread_1"}),
        serde_json::json!({"type":"turn.started"}),
        serde_json::json!({"type":"item.completed","item":{"type":"agent_message","id":"item_1","text":"Hi!"}}),
        serde_json::json!({"type":"turn.completed","usage":{"input_tokens":42,"cached_input_tokens":12,"output_tokens":5}}),
    ]
}

fn jsonl(events: &[Value]) -> String {
    let mut output = String::new();
    for event in events {
        output.push_str(&serde_json::to_string(event).expect("serialize event"));
        output.push('\n');
    }
    output
}

fn read_file(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default()
}
