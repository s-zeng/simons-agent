use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use async_stream::try_stream;
use futures_core::Stream;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::error::CodexError;
use crate::events::{ThreadError, ThreadEvent, Usage};
use crate::exec::{CodexExec, CodexExecArgs};
use crate::items::ThreadItem;
use crate::options::{CodexOptions, Input, ThreadOptions, TurnOptions, UserInput};
use crate::output_schema_file::create_output_schema_file;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub items: Vec<ThreadItem>,
    pub final_response: String,
    pub usage: Option<Usage>,
}

pub type EventStream = Pin<Box<dyn Stream<Item = Result<ThreadEvent, CodexError>> + Send>>;

pub struct RunStreamedResult {
    pub events: EventStream,
}

#[derive(Clone)]
pub struct Thread {
    exec: Arc<CodexExec>,
    options: CodexOptions,
    thread_options: ThreadOptions,
    id: Arc<Mutex<Option<String>>>,
}

impl Thread {
    pub(crate) fn new(
        exec: Arc<CodexExec>,
        options: CodexOptions,
        thread_options: ThreadOptions,
        id: Option<String>,
    ) -> Self {
        Self {
            exec,
            options,
            thread_options,
            id: Arc::new(Mutex::new(id)),
        }
    }

    pub async fn id(&self) -> Option<String> {
        self.id.lock().await.clone()
    }

    pub async fn run_streamed(
        &self,
        input: Input,
        turn_options: TurnOptions,
    ) -> Result<RunStreamedResult, CodexError> {
        let schema_file = create_output_schema_file(turn_options.output_schema.as_ref()).await?;
        let (prompt, images) = normalize_input(input);
        let thread_id = self.id.lock().await.clone();
        let args = CodexExecArgs {
            input: prompt,
            base_url: self.options.base_url.clone(),
            api_key: self.options.api_key.clone(),
            thread_id,
            images,
            model: self.thread_options.model.clone(),
            sandbox_mode: self.thread_options.sandbox_mode.clone(),
            working_directory: self.thread_options.working_directory.clone(),
            additional_directories: self
                .thread_options
                .additional_directories
                .clone()
                .unwrap_or_default(),
            skip_git_repo_check: self.thread_options.skip_git_repo_check.unwrap_or(false),
            output_schema_file: schema_file.schema_path().map(PathBuf::from),
            model_reasoning_effort: self.thread_options.model_reasoning_effort.clone(),
            cancellation: turn_options.cancellation.clone(),
            network_access_enabled: self.thread_options.network_access_enabled,
            web_search_mode: self.thread_options.web_search_mode.clone(),
            web_search_enabled: self.thread_options.web_search_enabled,
            approval_policy: self.thread_options.approval_policy.clone(),
        };

        let mut lines = self.exec.run(args)?;
        let id_store = Arc::clone(&self.id);

        let stream = try_stream! {
            let _schema_guard = schema_file;
            while let Some(line_result) = lines.next().await {
                let line = line_result?;
                let parsed: ThreadEvent = serde_json::from_str(&line).map_err(|source| {
                    CodexError::JsonParse {
                        line: line.clone(),
                        source,
                    }
                })?;
                if let ThreadEvent::ThreadStarted { thread_id } = &parsed {
                    let mut lock = id_store.lock().await;
                    *lock = Some(thread_id.clone());
                }
                yield parsed;
            }
        };

        Ok(RunStreamedResult {
            events: Box::pin(stream),
        })
    }

    pub async fn run(&self, input: Input, turn_options: TurnOptions) -> Result<Turn, CodexError> {
        let mut streamed = self.run_streamed(input, turn_options).await?.events;

        let mut items = Vec::new();
        let mut final_response = String::new();
        let mut usage = None;
        let mut turn_failure: Option<ThreadError> = None;

        while let Some(event_result) = streamed.next().await {
            match event_result? {
                ThreadEvent::ItemCompleted { item } => {
                    if let Some(text) = item.agent_message_text() {
                        final_response = text.to_string();
                    }
                    items.push(item);
                }
                ThreadEvent::TurnCompleted { usage: u } => {
                    usage = Some(u);
                }
                ThreadEvent::TurnFailed { error } => {
                    turn_failure = Some(error);
                    break;
                }
                _ => {}
            }
        }

        if let Some(error) = turn_failure {
            return Err(CodexError::TurnFailed {
                message: error.message,
            });
        }

        Ok(Turn {
            items,
            final_response,
            usage,
        })
    }
}

fn normalize_input(input: Input) -> (String, Vec<PathBuf>) {
    match input {
        Input::Text(text) => (text, Vec::new()),
        Input::Entries(entries) => {
            let mut prompt_parts = Vec::new();
            let mut images = Vec::new();
            for entry in entries {
                match entry {
                    UserInput::Text { text } => prompt_parts.push(text),
                    UserInput::LocalImage { path } => images.push(path),
                }
            }
            (prompt_parts.join("\n\n"), images)
        }
    }
}
