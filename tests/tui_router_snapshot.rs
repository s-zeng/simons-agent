mod support;

use std::path::PathBuf;

use insta::assert_json_snapshot;
use serde_json::json;
use simons_agent::build_thread_options;
use simons_agent::router::Router;
use simons_agent::sources::{InboundEnvelope, MockTelegramAdapter};
use simons_codex::{Codex, CodexOptions};

use support::{FakeCodex, events_happy, events_turn_failed};

#[tokio::test]
async fn tui_router_snapshot() {
    let fake = FakeCodex::new(&events_happy("Hi from Codex"), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(build_thread_options(PathBuf::from("./workspace"), None).expect("thread options"));
    let mut router = Router::new(thread, false);
    let (telegram_adapter, _) = MockTelegramAdapter::new(8);
    router.register_adapter(Box::new(telegram_adapter));

    router
        .ingest_message(InboundEnvelope::from_tui("origin-1", "hello from tui"))
        .await
        .expect("tui ingest");
    router
        .ingest_message(InboundEnvelope::from_telegram(
            "origin-2",
            "alice",
            "Alice",
            "hello from telegram",
        ))
        .await
        .expect("telegram ingest");

    assert_json_snapshot!(json!({
        "timeline": router.timeline(),
        "lines": router.timeline_lines(),
    }));
}

#[tokio::test]
async fn codex_thread_options_snapshot() {
    let options = build_thread_options(PathBuf::from("./workspace"), Some("gpt-test".to_string()))
        .expect("build thread options");

    assert_json_snapshot!(json!({
        "model": options.model,
        "sandbox_mode": options.sandbox_mode,
        "has_working_directory": options.working_directory.is_some(),
        "working_directory_ends_with_workspace": options
            .working_directory
            .as_ref()
            .map(|path| path.ends_with("workspace"))
            .unwrap_or(false),
    }));
}

#[tokio::test]
async fn relay_annotation_snapshot() {
    let fake = FakeCodex::new(&events_happy("Mirrored response"), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(build_thread_options(PathBuf::from("./workspace"), None).expect("thread options"));
    let mut router = Router::new(thread, true);
    let (telegram_adapter, _) = MockTelegramAdapter::new(8);
    router.register_adapter(Box::new(telegram_adapter));

    router
        .ingest_message(InboundEnvelope::from_tui("origin-1", "mirror this"))
        .await
        .expect("ingest");

    assert_json_snapshot!(json!({
        "last": router.timeline().last(),
        "lines": router.timeline_lines(),
    }));
}

#[tokio::test]
async fn telegram_inbound_label_snapshot() {
    let fake = FakeCodex::new(&events_happy("Reply"), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(build_thread_options(PathBuf::from("./workspace"), None).expect("thread options"));
    let mut router = Router::new(thread, false);
    let (telegram_adapter, _) = MockTelegramAdapter::new(8);
    router.register_adapter(Box::new(telegram_adapter));

    router
        .ingest_message(InboundEnvelope::from_telegram(
            "origin-99",
            "jane",
            "Jane",
            "from telegram",
        ))
        .await
        .expect("ingest");

    assert_json_snapshot!(json!({
        "first_line": router.timeline_lines().first(),
        "first_message": router.timeline().first(),
    }));
}

#[tokio::test]
async fn failure_surface_snapshot() {
    let fake = FakeCodex::new(&events_turn_failed("rate limit exceeded"), 0, "");
    let codex = Codex::new(CodexOptions {
        codex_path_override: Some(fake.exe_path.clone()),
        env: Some(fake.base_env()),
        ..Default::default()
    });

    let thread = codex.start_thread(build_thread_options(PathBuf::from("./workspace"), None).expect("thread options"));
    let mut router = Router::new(thread, false);

    router
        .ingest_message(InboundEnvelope::from_tui("origin-1", "hello"))
        .await
        .expect("ingest should gracefully surface error");

    assert_json_snapshot!(json!({
        "timeline": router.timeline(),
        "lines": router.timeline_lines(),
    }));
}
