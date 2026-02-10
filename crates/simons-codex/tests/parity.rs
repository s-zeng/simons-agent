mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use insta::assert_json_snapshot;
use serde_json::json;
use simons_codex::{
    Codex, CodexConfigObject, CodexConfigValue, CodexError, CodexOptions, Input, ThreadEvent,
    ThreadOptions, TurnOptions, UserInput,
};
use tokio_util::sync::CancellationToken;

use support::{FakeCodex, events_happy};

#[tokio::test]
async fn run_happy_path_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let result = thread
        .run(Input::Text("Hello".to_string()), TurnOptions::default())
        .await
        .expect("run should succeed");

    assert_json_snapshot!(json!({
        "thread_id": thread.id().await,
        "result": result,
        "stdin": fake.read_stdin(),
    }));
}

#[tokio::test]
async fn run_streamed_sequence_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let mut streamed = thread
        .run_streamed(Input::Text("Stream".to_string()), TurnOptions::default())
        .await
        .expect("run_streamed should succeed")
        .events;

    let mut events = Vec::new();
    while let Some(next) = futures_util::StreamExt::next(&mut streamed).await {
        events.push(next.expect("stream event should parse"));
    }

    assert_json_snapshot!(json!({
        "events": events,
        "thread_id": thread.id().await,
    }));
}

#[tokio::test]
async fn cli_args_and_overrides_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let mut config = CodexConfigObject::new();
    config.insert(
        "approval_policy".to_string(),
        CodexConfigValue::String("never".to_string()),
    );
    config.insert(
        "sandbox_workspace_write".to_string(),
        CodexConfigValue::Object({
            let mut inner = BTreeMap::new();
            inner.insert("network_access".to_string(), CodexConfigValue::Bool(true));
            inner
        }),
    );

    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        config: Some(config),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions {
        model: Some("gpt-test".to_string()),
        sandbox_mode: Some(simons_codex::SandboxMode::WorkspaceWrite),
        working_directory: Some(PathBuf::from("/tmp/work")),
        additional_directories: Some(vec![PathBuf::from("/tmp/one"), PathBuf::from("/tmp/two")]),
        skip_git_repo_check: Some(true),
        model_reasoning_effort: Some(simons_codex::ModelReasoningEffort::High),
        web_search_enabled: Some(false),
        approval_policy: Some(simons_codex::ApprovalMode::OnRequest),
        ..Default::default()
    });

    let _ = thread
        .run(Input::Text("flags".to_string()), TurnOptions::default())
        .await
        .expect("run should succeed");

    assert_json_snapshot!(json!({"args": fake.read_args()}));
}

#[tokio::test]
async fn resume_before_images_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.resume_thread("thread_abc", ThreadOptions::default());
    let _ = thread
        .run(
            Input::Entries(vec![
                UserInput::Text {
                    text: "describe images".to_string(),
                },
                UserInput::LocalImage {
                    path: PathBuf::from("a.png"),
                },
                UserInput::LocalImage {
                    path: PathBuf::from("b.jpg"),
                },
            ]),
            TurnOptions::default(),
        )
        .await
        .expect("run should succeed");

    let args = fake.read_args();
    let resume_index = args.iter().position(|x| x == "resume");
    let image_index = args.iter().position(|x| x == "--image");

    assert_json_snapshot!(json!({
        "args": args,
        "resume_before_image": match (resume_index, image_index) {
            (Some(r), Some(i)) => r < i,
            _ => false,
        },
    }));
}

#[tokio::test]
async fn env_override_and_injection_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let mut env = fake.base_env();
    env.insert("CUSTOM_ENV".to_string(), "custom".to_string());

    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        base_url: Some("http://example.test".to_string()),
        api_key: Some("test-key".to_string()),
        env: Some(env),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let _ = thread
        .run(Input::Text("env".to_string()), TurnOptions::default())
        .await
        .expect("run should succeed");

    let map = fake.read_env_map();

    assert_json_snapshot!(json!({
        "CUSTOM_ENV": map.get("CUSTOM_ENV"),
        "OPENAI_BASE_URL": map.get("OPENAI_BASE_URL"),
        "CODEX_API_KEY": map.get("CODEX_API_KEY"),
        "CODEX_INTERNAL_ORIGINATOR_OVERRIDE": map.get("CODEX_INTERNAL_ORIGINATOR_OVERRIDE"),
    }));
}

#[tokio::test]
async fn output_schema_tempfile_lifecycle_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let _ = thread
        .run(
            Input::Text("structured".to_string()),
            TurnOptions {
                output_schema: Some(json!({
                    "type": "object",
                    "properties": { "answer": { "type": "string" } },
                    "required": ["answer"],
                    "additionalProperties": false
                })),
                ..Default::default()
            },
        )
        .await
        .expect("run should succeed");

    let mut args = fake.read_args();
    let schema_path = args
        .iter()
        .position(|arg| arg == "--output-schema")
        .and_then(|index| args.get(index + 1))
        .cloned();

    if let Some(index) = args.iter().position(|arg| arg == "--output-schema")
        && index + 1 < args.len()
    {
        args[index + 1] = "<SCHEMA_PATH>".to_string();
    }

    let exists_after = schema_path
        .as_ref()
        .map(|path| std::path::Path::new(path).exists())
        .unwrap_or(false);

    assert_json_snapshot!(json!({
        "args": args,
        "schema_path_exists_after_run": exists_after,
    }));
}

#[tokio::test]
async fn process_exit_error_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 7, "boom");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let error = thread
        .run(Input::Text("fail".to_string()), TurnOptions::default())
        .await
        .expect_err("run should fail");

    assert_json_snapshot!(json!({"error": error.to_string()}));
}

#[tokio::test]
async fn malformed_json_parse_error_snapshot() {
    let fake = FakeCodex::new(&[json!("not-an-object")], 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let error = thread
        .run(Input::Text("bad-json".to_string()), TurnOptions::default())
        .await
        .expect_err("run should fail parse");

    assert_json_snapshot!(json!({"error": error.to_string()}));
}

#[tokio::test]
async fn turn_failed_error_snapshot() {
    let fake = FakeCodex::new(
        &[
            json!({"type":"thread.started","thread_id":"thread_1"}),
            json!({"type":"turn.failed","error":{"message":"rate limit exceeded"}}),
        ],
        0,
        "",
    );
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let error = thread
        .run(Input::Text("fail-turn".to_string()), TurnOptions::default())
        .await
        .expect_err("run should fail turn");

    assert_json_snapshot!(json!({"error": error.to_string()}));
}

#[tokio::test]
async fn cancellation_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    fake.enable_infinite();

    let cancellation = CancellationToken::new();
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let mut streamed = thread
        .run_streamed(
            Input::Text("cancel".to_string()),
            TurnOptions {
                cancellation: Some(cancellation.clone()),
                ..Default::default()
            },
        )
        .await
        .expect("run_streamed should start")
        .events;

    let first_event = futures_util::StreamExt::next(&mut streamed)
        .await
        .expect("event should exist")
        .expect("first event should parse");
    cancellation.cancel();
    let second = futures_util::StreamExt::next(&mut streamed).await;

    let error_text = match second {
        Some(Err(error)) => error.to_string(),
        Some(Ok(ThreadEvent::Error { message })) => message,
        Some(Ok(other)) => format!("unexpected event: {other:?}"),
        None => "stream ended".to_string(),
    };

    assert_json_snapshot!(json!({
        "first_event": first_event,
        "second": error_text,
    }));
}

#[tokio::test]
async fn invalid_output_schema_snapshot() {
    let fake = FakeCodex::new(&events_happy(), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(ThreadOptions::default());
    let error = thread
        .run(
            Input::Text("invalid-schema".to_string()),
            TurnOptions {
                output_schema: Some(json!("not-an-object")),
                ..Default::default()
            },
        )
        .await
        .expect_err("schema validation should fail");

    assert_json_snapshot!(json!({"error": format_error_variant(error)}));
}

fn format_error_variant(error: CodexError) -> String {
    match error {
        CodexError::InvalidOutputSchema => "InvalidOutputSchema".to_string(),
        other => other.to_string(),
    }
}
