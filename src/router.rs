use std::collections::HashMap;

use futures_util::StreamExt;
use simons_codex::{Input, Thread, ThreadEvent, TurnOptions};
use thiserror::Error;

use crate::app::{ChatMessage, MessageDirection, MessageSource, RelayInfo, SourceKind};
use crate::sources::{AdapterError, InboundEnvelope, OutboundEnvelope, SourceAdapter};

#[derive(Debug, Error)]
pub enum RouterError {
    #[error("adapter send failed for {kind:?}: {source}")]
    AdapterSend {
        kind: SourceKind,
        #[source]
        source: AdapterError,
    },
    #[error("codex streaming failed: {0}")]
    Codex(String),
}

pub struct Router {
    thread: Thread,
    adapters: HashMap<SourceKind, Box<dyn SourceAdapter>>,
    timeline: Vec<ChatMessage>,
    next_message_number: u64,
    mirror_to_telegram: bool,
}

impl Router {
    pub fn new(thread: Thread, mirror_to_telegram: bool) -> Self {
        Self {
            thread,
            adapters: HashMap::new(),
            timeline: Vec::new(),
            next_message_number: 0,
            mirror_to_telegram,
        }
    }

    pub fn register_adapter(&mut self, adapter: Box<dyn SourceAdapter>) {
        let kind = adapter.source_kind();
        self.adapters.insert(kind, adapter);
    }

    pub fn timeline(&self) -> &[ChatMessage] {
        &self.timeline
    }

    pub fn timeline_lines(&self) -> Vec<String> {
        self.timeline.iter().map(ChatMessage::render_line).collect()
    }

    pub async fn ingest_message(&mut self, inbound: InboundEnvelope) -> Result<(), RouterError> {
        let response = match self.ask_codex(&inbound.text).await {
            Ok(text) => text,
            Err(error) => {
                self.push_inbound(&inbound);
                self.push_system_message(format!("Codex error: {error}"));
                return Ok(());
            }
        };
        self.push_inbound(&inbound);

        let mut relay = RelayInfo {
            primary_destination: Some(inbound.source.clone()),
            delivered_to: vec![inbound.source.clone()],
        };

        let outbound = OutboundEnvelope {
            origin_message_id: inbound.origin_message_id.clone(),
            text: response.clone(),
        };

        self.send_to_adapter(inbound.source.kind.clone(), outbound.clone())
            .await?;

        if self.mirror_to_telegram && inbound.source.kind != SourceKind::Telegram {
            if self.adapters.contains_key(&SourceKind::Telegram) {
                self.send_to_adapter(SourceKind::Telegram, outbound).await?;
                relay.delivered_to.push(MessageSource {
                    kind: SourceKind::Telegram,
                    sender_id: None,
                    sender_display: "Mirror".to_string(),
                });
            }
        }

        self.push_outbound(response, relay);
        Ok(())
    }

    async fn send_to_adapter(
        &mut self,
        kind: SourceKind,
        outbound: OutboundEnvelope,
    ) -> Result<(), RouterError> {
        if let Some(adapter) = self.adapters.get_mut(&kind) {
            adapter
                .send(outbound)
                .await
                .map_err(|source| RouterError::AdapterSend { kind, source })
        } else {
            Ok(())
        }
    }

    async fn ask_codex(&mut self, prompt: &str) -> Result<String, RouterError> {
        let mut stream = self
            .thread
            .run_streamed(Input::Text(prompt.to_string()), TurnOptions::default())
            .await
            .map_err(|err| RouterError::Codex(err.to_string()))?
            .events;

        let mut final_response: Option<String> = None;

        while let Some(event_result) = stream.next().await {
            let event = event_result.map_err(|err| RouterError::Codex(err.to_string()))?;
            match event {
                ThreadEvent::ItemCompleted { item } => {
                    if let simons_codex::ThreadItem::AgentMessage { text, .. } = item {
                        final_response = Some(text);
                    }
                }
                ThreadEvent::TurnFailed { error } => {
                    return Err(RouterError::Codex(error.message));
                }
                _ => {}
            }
        }

        Ok(final_response.unwrap_or_else(|| "(no response)".to_string()))
    }

    fn push_inbound(&mut self, inbound: &InboundEnvelope) {
        let (id, timestamp) = self.allocate_message_meta();
        self.timeline.push(ChatMessage {
            id,
            timestamp,
            source: inbound.source.clone(),
            direction: MessageDirection::Inbound,
            text: inbound.text.clone(),
            relay: RelayInfo::default(),
        });
    }

    fn push_outbound(&mut self, text: String, relay: RelayInfo) {
        let (id, timestamp) = self.allocate_message_meta();
        self.timeline.push(ChatMessage {
            id,
            timestamp,
            source: MessageSource::codex(),
            direction: MessageDirection::Outbound,
            text,
            relay,
        });
    }

    fn push_system_message(&mut self, text: String) {
        let (id, timestamp) = self.allocate_message_meta();
        self.timeline.push(ChatMessage {
            id,
            timestamp,
            source: MessageSource::system(),
            direction: MessageDirection::System,
            text,
            relay: RelayInfo::default(),
        });
    }

    fn allocate_message_meta(&mut self) -> (String, u64) {
        self.next_message_number += 1;
        (
            format!("msg-{}", self.next_message_number),
            self.next_message_number,
        )
    }
}
