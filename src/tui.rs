use crate::sources::InboundEnvelope;

pub fn help_message() -> String {
    "Slash commands: /help, /quit, /telegram <sender>: <message>".to_string()
}

pub fn parse_user_input(origin_id: String, input: String) -> InboundEnvelope {
    if let Some(rest) = input.strip_prefix("/telegram ") {
        if let Some((sender, text)) = rest.split_once(':') {
            let sender_trimmed = sender.trim();
            let text_trimmed = text.trim();
            if !sender_trimmed.is_empty() && !text_trimmed.is_empty() {
                let sender_id = sender_trimmed.to_lowercase().replace(' ', "_");
                return InboundEnvelope::from_telegram(
                    origin_id,
                    sender_id,
                    sender_trimmed.to_string(),
                    text_trimmed.to_string(),
                );
            }
        }
    }

    InboundEnvelope::from_tui(origin_id, input)
}

pub fn status_text(is_processing: bool, pending_count: usize, last_status: &str) -> String {
    if is_processing {
        return format!("Processing message ({pending_count} queued)");
    }

    if pending_count > 0 {
        return format!("Ready to process ({pending_count} queued)");
    }

    if last_status.is_empty() {
        format!("Ready. {}", help_message())
    } else {
        last_status.to_string()
    }
}

pub fn render_pending_line(envelope: &InboundEnvelope) -> String {
    format!("[pending] [{}] {}", envelope.source.label(), envelope.text)
}
