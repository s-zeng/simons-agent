use insta::assert_json_snapshot;
use serde_json::json;
use simons_agent::app::SourceKind;
use simons_agent::tui::{parse_user_input, render_pending_line, status_text};

#[test]
fn parse_user_input_snapshot() {
    let telegram = parse_user_input("origin-1".to_string(), "/telegram Alice Smith: hello".to_string());
    let tui = parse_user_input("origin-2".to_string(), "normal message".to_string());

    assert_json_snapshot!(json!({
        "telegram": {
            "origin_message_id": telegram.origin_message_id,
            "source_kind": match telegram.source.kind {
                SourceKind::Telegram => "telegram",
                SourceKind::Tui => "tui",
                SourceKind::Codex => "codex",
                SourceKind::System => "system",
            },
            "sender_display": telegram.source.sender_display,
            "sender_id": telegram.source.sender_id,
            "text": telegram.text,
        },
        "tui": {
            "origin_message_id": tui.origin_message_id,
            "source_kind": match tui.source.kind {
                SourceKind::Telegram => "telegram",
                SourceKind::Tui => "tui",
                SourceKind::Codex => "codex",
                SourceKind::System => "system",
            },
            "sender_display": tui.source.sender_display,
            "sender_id": tui.source.sender_id,
            "text": tui.text,
        }
    }));
}

#[test]
fn queue_status_snapshot() {
    assert_json_snapshot!(json!({
        "busy": status_text(true, 2, ""),
        "queued": status_text(false, 3, ""),
        "idle_default": status_text(false, 0, ""),
        "idle_last": status_text(false, 0, "Message processed."),
    }));
}

#[test]
fn pending_line_snapshot() {
    let telegram = parse_user_input(
        "origin-3".to_string(),
        "/telegram Jane Doe: ping from mobile".to_string(),
    );

    assert_json_snapshot!(json!({
        "pending_line": render_pending_line(&telegram),
    }));
}
