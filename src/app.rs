use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Tui,
    Telegram,
    Codex,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageSource {
    pub kind: SourceKind,
    pub sender_id: Option<String>,
    pub sender_display: String,
}

impl MessageSource {
    pub fn tui_you() -> Self {
        Self {
            kind: SourceKind::Tui,
            sender_id: Some("you".to_string()),
            sender_display: "You".to_string(),
        }
    }

    pub fn telegram(sender_id: impl Into<String>, sender_display: impl Into<String>) -> Self {
        Self {
            kind: SourceKind::Telegram,
            sender_id: Some(sender_id.into()),
            sender_display: sender_display.into(),
        }
    }

    pub fn codex() -> Self {
        Self {
            kind: SourceKind::Codex,
            sender_id: Some("codex".to_string()),
            sender_display: "Codex".to_string(),
        }
    }

    pub fn system() -> Self {
        Self {
            kind: SourceKind::System,
            sender_id: None,
            sender_display: "System".to_string(),
        }
    }

    pub fn label(&self) -> String {
        match self.kind {
            SourceKind::Tui => format!("TUI:{}", self.sender_display),
            SourceKind::Telegram => format!("Telegram:{}", self.sender_display),
            SourceKind::Codex => "Codex".to_string(),
            SourceKind::System => "System".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageDirection {
    Inbound,
    Outbound,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RelayInfo {
    pub primary_destination: Option<MessageSource>,
    pub delivered_to: Vec<MessageSource>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChatMessage {
    pub id: String,
    pub timestamp: u64,
    pub source: MessageSource,
    pub direction: MessageDirection,
    pub text: String,
    pub relay: RelayInfo,
}

impl ChatMessage {
    pub fn render_line(&self) -> String {
        let source_label = self.source.label();
        let relay_suffix = if self.relay.delivered_to.is_empty() {
            String::new()
        } else {
            let destinations = self
                .relay
                .delivered_to
                .iter()
                .map(MessageSource::label)
                .collect::<Vec<String>>()
                .join(", ");
            format!(" [Sent to: {destinations}]")
        };

        format!(
            "[t{}] [{}] {}{}",
            self.timestamp, source_label, self.text, relay_suffix
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct AppState {
    pub input_buffer: String,
    pub scroll: u16,
    pub status: String,
    pub transcript_lines: Vec<String>,
    pub is_processing: bool,
    pub pending_count: usize,
    pub should_quit: bool,
}
