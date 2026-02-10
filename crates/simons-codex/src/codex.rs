use std::sync::Arc;

use crate::exec::CodexExec;
use crate::options::{CodexOptions, ThreadOptions};
use crate::thread::Thread;

#[derive(Clone, Debug)]
pub struct Codex {
    exec: Arc<CodexExec>,
    options: CodexOptions,
}

impl Codex {
    pub fn new(options: CodexOptions) -> Self {
        let exec = CodexExec::new(
            options.codex_path_override.clone(),
            options.env.clone(),
            options.config.clone(),
        );
        Self {
            exec: Arc::new(exec),
            options,
        }
    }

    pub fn start_thread(&self, options: ThreadOptions) -> Thread {
        Thread::new(self.exec.clone(), self.options.clone(), options, None)
    }

    pub fn resume_thread(&self, id: impl Into<String>, options: ThreadOptions) -> Thread {
        Thread::new(
            self.exec.clone(),
            self.options.clone(),
            options,
            Some(id.into()),
        )
    }
}
