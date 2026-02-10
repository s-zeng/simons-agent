use std::collections::VecDeque;
use std::error::Error;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use simons_agent::app::AppState;
use simons_agent::build_thread_options;
use simons_agent::router::Router;
use simons_agent::sources::{InboundEnvelope, MockTelegramAdapter};
use simons_agent::tui::{help_message, parse_user_input, render_pending_line, status_text};
use simons_codex::{Codex, CodexOptions};
use tokio::sync::mpsc;

#[derive(Parser, Debug)]
#[command(author = "Simon Zeng", version, about = "simons-agent TUI")]
struct Args {
    #[arg(long, default_value = "./workspace")]
    workspace_dir: PathBuf,

    #[arg(long)]
    model: Option<String>,

    #[arg(long, default_value_t = false)]
    telegram_mirror: bool,
}

enum WorkerEvent {
    Finished {
        timeline_lines: Vec<String>,
        error: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();

    let thread_options = build_thread_options(args.workspace_dir, args.model)?;
    let codex = Codex::new(CodexOptions::default());
    let thread = codex.start_thread(thread_options);

    let mut router = Router::new(thread, args.telegram_mirror);
    let (telegram_adapter, _) = MockTelegramAdapter::new(32);
    router.register_adapter(Box::new(telegram_adapter));

    let (work_tx, mut work_rx) = mpsc::channel::<InboundEnvelope>(64);
    let (event_tx, mut event_rx) = mpsc::channel::<WorkerEvent>(64);

    tokio::spawn(async move {
        let mut worker_router = router;
        while let Some(envelope) = work_rx.recv().await {
            let result = worker_router.ingest_message(envelope).await;
            let event = match result {
                Ok(()) => WorkerEvent::Finished {
                    timeline_lines: worker_router.timeline_lines(),
                    error: None,
                },
                Err(error) => WorkerEvent::Finished {
                    timeline_lines: worker_router.timeline_lines(),
                    error: Some(error.to_string()),
                },
            };

            if event_tx.send(event).await.is_err() {
                break;
            }
        }
    });

    let mut app_state = AppState {
        status: format!("Ready. {}", help_message()),
        ..AppState::default()
    };
    let mut pending_inputs: VecDeque<InboundEnvelope> = VecDeque::new();
    let mut origin_counter: u64 = 0;

    let mut terminal = init_terminal()?;
    let run_result = run_app(
        &mut terminal,
        &mut app_state,
        &mut pending_inputs,
        &mut origin_counter,
        &work_tx,
        &mut event_rx,
    )
    .await;
    restore_terminal(&mut terminal)?;
    run_result
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app_state: &mut AppState,
    pending_inputs: &mut VecDeque<InboundEnvelope>,
    origin_counter: &mut u64,
    work_tx: &mpsc::Sender<InboundEnvelope>,
    event_rx: &mut mpsc::Receiver<WorkerEvent>,
) -> Result<(), Box<dyn Error>> {
    let mut in_flight: Option<InboundEnvelope> = None;

    while !app_state.should_quit {
        while let Ok(event) = event_rx.try_recv() {
            match event {
                WorkerEvent::Finished {
                    timeline_lines,
                    error,
                } => {
                    app_state.transcript_lines = timeline_lines;
                    app_state.is_processing = false;
                    in_flight = None;
                    if let Some(message) = error {
                        app_state.status = format!("Routing error: {message}");
                    } else {
                        app_state.status = "Message processed.".to_string();
                    }
                }
            }
        }

        app_state.pending_count = pending_inputs.len();

        if !app_state.is_processing
            && let Some(envelope) = pending_inputs.pop_front()
        {
            in_flight = Some(envelope.clone());
            work_tx.send(envelope).await.map_err(|err| {
                io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    format!("failed to send work to router worker: {err}"),
                )
            })?;
            app_state.is_processing = true;
        }

        let effective_status = status_text(app_state.is_processing, app_state.pending_count, &app_state.status);

        terminal.draw(|frame| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Min(1),
                    Constraint::Length(3),
                    Constraint::Length(3),
                ])
                .split(frame.area());

            let mut lines = app_state.transcript_lines.clone();
            if let Some(envelope) = &in_flight {
                lines.push(render_pending_line(envelope));
            }
            for pending in pending_inputs.iter() {
                lines.push(render_pending_line(pending));
            }

            let transcript = if lines.is_empty() {
                "(no messages yet)".to_string()
            } else {
                lines.join("\n")
            };

            let transcript_widget = Paragraph::new(transcript)
                .block(Block::default().title("Transcript").borders(Borders::ALL))
                .scroll((app_state.scroll, 0))
                .wrap(Wrap { trim: false });

            let input_widget = Paragraph::new(app_state.input_buffer.as_str())
                .block(Block::default().title("Input").borders(Borders::ALL));

            let status_widget = Paragraph::new(effective_status)
                .block(Block::default().title("Status").borders(Borders::ALL))
                .style(Style::default().fg(Color::Yellow));

            frame.render_widget(transcript_widget, chunks[0]);
            frame.render_widget(input_widget, chunks[1]);
            frame.render_widget(status_widget, chunks[2]);

            let cursor_x = chunks[1]
                .x
                .saturating_add(1)
                .saturating_add(app_state.input_buffer.chars().count() as u16);
            let cursor_y = chunks[1].y.saturating_add(1);
            frame.set_cursor_position((cursor_x, cursor_y));
        })?;

        if !event::poll(Duration::from_millis(50))? {
            continue;
        }

        let Event::Key(key) = event::read()? else {
            continue;
        };

        if key.kind != KeyEventKind::Press {
            continue;
        }

        handle_key_event(key, app_state, pending_inputs, origin_counter);
    }

    Ok(())
}

fn handle_key_event(
    key: KeyEvent,
    app_state: &mut AppState,
    pending_inputs: &mut VecDeque<InboundEnvelope>,
    origin_counter: &mut u64,
) {
    match key.code {
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app_state.should_quit = true;
        }
        KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app_state.should_quit = true;
        }
        KeyCode::Char(c) => {
            app_state.input_buffer.push(c);
        }
        KeyCode::Backspace => {
            app_state.input_buffer.pop();
        }
        KeyCode::PageUp => {
            app_state.scroll = app_state.scroll.saturating_sub(1);
        }
        KeyCode::PageDown => {
            app_state.scroll = app_state.scroll.saturating_add(1);
        }
        KeyCode::Enter => {
            let raw_input = app_state.input_buffer.trim().to_string();
            app_state.input_buffer.clear();

            if raw_input.is_empty() {
                return;
            }

            if raw_input == "/quit" {
                app_state.should_quit = true;
                return;
            }
            if raw_input == "/help" {
                app_state.status = help_message();
                return;
            }

            *origin_counter = origin_counter.saturating_add(1);
            let origin_id = format!("origin-{origin_counter}");
            let envelope = parse_user_input(origin_id, raw_input);
            pending_inputs.push_back(envelope);
            app_state.status = "Queued message.".to_string();
        }
        _ => {}
    }
}

fn init_terminal() -> Result<Terminal<CrosstermBackend<io::Stdout>>, Box<dyn Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
) -> Result<(), Box<dyn Error>> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}
