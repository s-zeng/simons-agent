use std::fmt;
use std::future::Future;
use std::pin::Pin;

use tokio::sync::mpsc;

use crate::app::{MessageSource, SourceKind};

#[derive(Clone, Debug)]
pub struct InboundEnvelope {
    pub origin_message_id: String,
    pub source: MessageSource,
    pub text: String,
}

impl InboundEnvelope {
    pub fn from_tui(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            origin_message_id: id.into(),
            source: MessageSource::tui_you(),
            text: text.into(),
        }
    }

    pub fn from_telegram(
        id: impl Into<String>,
        sender_id: impl Into<String>,
        sender_display: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            origin_message_id: id.into(),
            source: MessageSource::telegram(sender_id, sender_display),
            text: text.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct OutboundEnvelope {
    pub origin_message_id: String,
    pub text: String,
}

#[derive(Debug)]
pub struct AdapterError {
    pub message: String,
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AdapterError {}

pub trait SourceAdapter: Send {
    fn recv<'a>(&'a mut self) -> Pin<Box<dyn Future<Output = Option<InboundEnvelope>> + Send + 'a>>;
    fn send<'a>(
        &'a mut self,
        outbound: OutboundEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AdapterError>> + Send + 'a>>;
    fn source_kind(&self) -> SourceKind;
}

pub struct TuiAdapter {
    inbound_rx: mpsc::Receiver<InboundEnvelope>,
    outbound_tx: mpsc::Sender<OutboundEnvelope>,
}

pub struct TuiHandle {
    inbound_tx: mpsc::Sender<InboundEnvelope>,
    outbound_rx: mpsc::Receiver<OutboundEnvelope>,
}

impl TuiAdapter {
    pub fn new(buffer: usize) -> (Self, TuiHandle) {
        let (inbound_tx, inbound_rx) = mpsc::channel(buffer);
        let (outbound_tx, outbound_rx) = mpsc::channel(buffer);

        (
            Self {
                inbound_rx,
                outbound_tx,
            },
            TuiHandle {
                inbound_tx,
                outbound_rx,
            },
        )
    }
}

impl TuiHandle {
    pub async fn push_inbound(&self, envelope: InboundEnvelope) -> Result<(), AdapterError> {
        self.inbound_tx
            .send(envelope)
            .await
            .map_err(|_| AdapterError {
                message: "failed to queue TUI inbound message".to_string(),
            })
    }

    pub async fn next_outbound(&mut self) -> Option<OutboundEnvelope> {
        self.outbound_rx.recv().await
    }
}

impl SourceAdapter for TuiAdapter {
    fn recv<'a>(&'a mut self) -> Pin<Box<dyn Future<Output = Option<InboundEnvelope>> + Send + 'a>> {
        Box::pin(async move { self.inbound_rx.recv().await })
    }

    fn send<'a>(
        &'a mut self,
        outbound: OutboundEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AdapterError>> + Send + 'a>> {
        Box::pin(async move {
            let _ = self.outbound_tx.send(outbound).await;
            Ok(())
        })
    }

    fn source_kind(&self) -> SourceKind {
        SourceKind::Tui
    }
}

pub struct MockTelegramAdapter {
    inbound_rx: mpsc::Receiver<InboundEnvelope>,
    outbound_tx: mpsc::Sender<OutboundEnvelope>,
}

pub struct MockTelegramHandle {
    inbound_tx: mpsc::Sender<InboundEnvelope>,
    outbound_rx: mpsc::Receiver<OutboundEnvelope>,
}

impl MockTelegramAdapter {
    pub fn new(buffer: usize) -> (Self, MockTelegramHandle) {
        let (inbound_tx, inbound_rx) = mpsc::channel(buffer);
        let (outbound_tx, outbound_rx) = mpsc::channel(buffer);

        (
            Self {
                inbound_rx,
                outbound_tx,
            },
            MockTelegramHandle {
                inbound_tx,
                outbound_rx,
            },
        )
    }
}

impl MockTelegramHandle {
    pub async fn push_inbound(&self, envelope: InboundEnvelope) -> Result<(), AdapterError> {
        self.inbound_tx
            .send(envelope)
            .await
            .map_err(|_| AdapterError {
                message: "failed to queue Telegram inbound message".to_string(),
            })
    }

    pub async fn next_outbound(&mut self) -> Option<OutboundEnvelope> {
        self.outbound_rx.recv().await
    }
}

impl SourceAdapter for MockTelegramAdapter {
    fn recv<'a>(&'a mut self) -> Pin<Box<dyn Future<Output = Option<InboundEnvelope>> + Send + 'a>> {
        Box::pin(async move { self.inbound_rx.recv().await })
    }

    fn send<'a>(
        &'a mut self,
        outbound: OutboundEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AdapterError>> + Send + 'a>> {
        Box::pin(async move {
            let _ = self.outbound_tx.send(outbound).await;
            Ok(())
        })
    }

    fn source_kind(&self) -> SourceKind {
        SourceKind::Telegram
    }
}
