mod acp;
mod app;
mod client;
mod clipboard;
mod commands;
mod config;
mod event;
mod editor;
mod intercept_live;
mod keymap;
mod markdown;
mod output;
mod session_store;
mod state;
mod text_selection;
mod ui;

use anyhow::Result;
use app::App;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use event::EventHandler;
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io;
use std::sync::Arc;

#[derive(Parser)]
#[command(about = "Praxis CLI - terminal interface for the Praxis C2 framework")]
#[command(version)]
struct Cli {
    /// Connection and command timeout in seconds
    #[arg(short = 't', long = "timeout", default_value = "600")]
    timeout: u64,

    /// Run a single command string and exit
    #[arg(short = 'C', long = "command")]
    command_string: Option<String>,

    /// Clear local state (client ID)
    #[arg(long = "clear")]
    clear: bool,

    /// Check service connection status
    #[arg(long = "status")]
    status: bool,

    /// Run as ACP stdio proxy (forward JSON-RPC over stdin/stdout to service via RabbitMQ)
    #[arg(long = "acp")]
    acp: bool,

    /// Resume a saved orchestrator session — pick from a list of local sessions.
    #[arg(long = "resume")]
    resume: bool,

    /// Continue the most recent local orchestrator session.
    #[arg(long = "continue")]
    continue_last: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Durable service-side missions
    Mission(commands::mission::MissionArgs),
    /// Node management commands
    Node {
        #[command(subcommand)]
        command: commands::node::NodeCommand,
    },

    /// Agent management commands
    Agent {
        #[command(subcommand)]
        command: commands::agent::AgentCommand,
    },

    /// LLM-assisted connector generation, repair and validation
    Connector {
        #[command(subcommand)]
        command: commands::connector::ConnectorCommand,
    },

    /// Traffic interception commands
    Intercept {
        #[command(subcommand)]
        command: commands::intercept::InterceptCommand,
    },

    /// Session management commands
    Session {
        #[command(subcommand)]
        command: commands::session::SessionCommand,
    },

    /// Orchestrator playbook commands (Agent Skills SKILL.md documents)
    Playbook {
        #[command(subcommand)]
        command: commands::playbook::PlaybookCommand,
    },

    /// Agent exposure analysis (lethal trifecta, attack paths, graph export)
    Exposure {
        #[command(subcommand)]
        command: commands::exposure::ExposureCommand,
    },

    /// Chain trigger commands
    Trigger {
        #[command(subcommand)]
        command: commands::trigger::TriggerCommand,
    },

    /// Persist the RabbitMQ URL to ~/.config/praxis/config
    #[command(name = "set-rabbitmqurl")]
    SetRabbitmqUrl {
        /// e.g. amqp://user:pass@host:5672
        url: String,
    },

    /// Print resolved CLI config (RabbitMQ URL + source).
    #[command(name = "config")]
    Config,
}

impl Commands {
    async fn execute(self, client: &client::Client) -> Result<()> {
        match self {
            Commands::Mission(args) => commands::mission::execute(client, args).await,
            Commands::Node { command } => commands::node::execute(client, command).await,
            Commands::Agent { command } => commands::agent::execute(client, command).await,
            Commands::Connector { command } => commands::connector::execute(client, command).await,
            Commands::Intercept { command } => commands::intercept::execute(client, command).await,
            Commands::Session { command } => commands::session::execute(client, command).await,
            Commands::Playbook { command } => commands::playbook::execute(client, command).await,
            Commands::Exposure { command } => commands::exposure::execute(client, command).await,
            Commands::Trigger { command } => commands::trigger::execute(client, command).await,
            Commands::SetRabbitmqUrl { .. } | Commands::Config => {
                unreachable!("config subcommands handled before connecting to a client")
            }
        }
    }
}

#[derive(Parser)]
#[command(name = "praxis_cli", no_binary_name = true)]
struct CommandStringCli {
    #[command(subcommand)]
    command: Commands,
}

#[tokio::main]
async fn main() -> Result<()> {
    if let Err(error) = run().await {
        output::print_error(&error.to_string());
        std::process::exit(1);
    }
    Ok(())
}

fn argv0_basename() -> String {
    std::env::args_os()
        .next()
        .and_then(|raw| {
            std::path::PathBuf::from(raw)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "praxis".to_string())
}

fn parse_cli() -> Result<Cli> {
    //
    // clap's name/bin_name require `'static` strings. The binary name
    // is determined once at startup and lives for the rest of the
    // process, so we leak it to satisfy the lifetime.
    //

    let bin: &'static str = Box::leak(argv0_basename().into_boxed_str());
    let after_help: &'static str = Box::leak(
        format!(
            "Without an action flag or subcommand, {bin} starts the interactive terminal UI.\n\n\
             The RabbitMQ URL is read from ~/.config/praxis/config (key PRAXIS_RABBITMQ_URL).\n\
             Use `{bin} set-rabbitmqurl <url>` to set it.\n\n\
             Examples:\n  \
             {bin}\n  \
             {bin} set-rabbitmqurl amqp://praxis:praxis@localhost:5672\n  \
             {bin} --status\n  \
             {bin} -C \"node list\"\n  \
             {bin} session create --node abc123 --yolo",
        )
        .into_boxed_str(),
    );

    let cmd = <Cli as CommandFactory>::command()
        .name(bin)
        .bin_name(bin)
        .after_help(after_help);
    let matches = cmd.get_matches();
    Ok(Cli::from_arg_matches(&matches)?)
}

async fn run() -> Result<()> {
    let cli = parse_cli()?;

    if cli.clear {
        state::CliState::clear()?;
        output::print_success("Local state cleared");
        return Ok(());
    }

    //
    // Config-only subcommands run before we resolve a URL or connect
    // to anything, so they work even with no service available.
    //

    if let Some(Commands::SetRabbitmqUrl { url }) = &cli.command {
        let path = config::set("PRAXIS_RABBITMQ_URL", url)?;
        output::print_success(&format!("Wrote PRAXIS_RABBITMQ_URL to {}", path.display()));
        return Ok(());
    }

    if let Some(Commands::Config) = &cli.command {
        let url = config::resolve_rabbitmq_url();
        let source = if config::get("PRAXIS_RABBITMQ_URL").is_some() {
            "config file"
        } else {
            "default"
        };
        let path = config::config_path()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        println!("Config file: {}", path);
        println!("RabbitMQ URL: {} ({})", url, source);
        return Ok(());
    }

    let rabbitmq_url = config::resolve_rabbitmq_url();

    if cli.status {
        return run_status(&rabbitmq_url, cli.timeout).await;
    }

    if let Some(command_string) = cli.command_string.as_deref() {
        return run_command_string(&rabbitmq_url, cli.timeout, command_string).await;
    }

    if let Some(command) = cli.command {
        return run_command(&rabbitmq_url, cli.timeout, command).await;
    }

    if cli.acp {
        return run_acp_proxy(&rabbitmq_url, cli.timeout).await;
    }

    let resume = if cli.continue_last {
        load_most_recent_session(&rabbitmq_url, cli.timeout).await?
    } else if cli.resume {
        select_session_interactive(&rabbitmq_url, cli.timeout).await?
    } else {
        None
    };

    run_tui(&rabbitmq_url, cli.timeout, resume).await
}

fn detail_to_stored_session(
    detail: common::OrchestratorSessionDetail,
) -> session_store::StoredSession {
    let parse_ms = |ts: &str| -> u128 {
        chrono::DateTime::parse_from_rfc3339(ts)
            .map(|dt| dt.timestamp_millis().max(0) as u128)
            .unwrap_or(0)
    };
    let messages = detail
        .messages
        .into_iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| session_store::StoredMessage {
            role: m.role,
            text: m.content,
        })
        .collect();
    session_store::StoredSession {
        session_id: detail.summary.session_id,
        created_at_ms: parse_ms(&detail.summary.created_at),
        updated_at_ms: parse_ms(&detail.summary.updated_at),
        provider: detail.summary.provider,
        model: detail.summary.model,
        messages,
        engagement: None,
    }
}

async fn load_most_recent_session(
    rabbitmq_url: &str,
    timeout: u64,
) -> Result<Option<session_store::StoredSession>> {
    let client_id = ephemeral_client_id("resume");
    if let Ok(client) = client::Client::connect(rabbitmq_url, timeout, client_id).await {
        let server_session = match client.list_orchestrator_sessions(Some(1)).await {
            Ok(list) => match list.into_iter().next() {
                Some(summary) => client
                    .get_orchestrator_session(&summary.session_id)
                    .await
                    .ok()
                    .flatten()
                    .map(detail_to_stored_session),
                None => None,
            },
            Err(_) => None,
        };
        client.disconnect().await;
        if server_session.is_some() {
            return Ok(server_session);
        }
    }
    session_store::most_recent()
}

async fn select_session_interactive(
    rabbitmq_url: &str,
    timeout: u64,
) -> Result<Option<session_store::StoredSession>> {
    //
    // Prefer persistent server-side orchestrator sessions so users can resume
    // across machines; fall back to local ~/.praxis/sessions/ files if the
    // service has none or is unreachable.
    //
    let client_id = ephemeral_client_id("resume");
    if let Ok(client) = client::Client::connect(rabbitmq_url, timeout, client_id).await {
        if let Ok(server_sessions) = client.list_orchestrator_sessions(Some(30)).await {
            if !server_sessions.is_empty() {
                println!("Saved orchestrator sessions (service):");
                for (i, s) in server_sessions.iter().enumerate() {
                    let preview = s
                        .title
                        .as_deref()
                        .map(|t| {
                            let t = t.replace('\n', " ");
                            if t.len() > 60 {
                                format!("{}…", common::truncate_str(&t, 60))
                            } else {
                                t
                            }
                        })
                        .unwrap_or_else(|| "(empty)".to_string());
                    let when = chrono::DateTime::parse_from_rfc3339(&s.updated_at)
                        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|_| s.updated_at.clone());
                    println!(
                        "  [{}] {}  [{}] ({} msgs)  {}",
                        i + 1,
                        when,
                        common::short_id(&s.session_id),
                        s.message_count,
                        preview
                    );
                }
                print!(
                    "Select session (1-{}, or empty to cancel): ",
                    server_sessions.len()
                );
                use std::io::Write;
                std::io::stdout().flush().ok();

                let mut input = String::new();
                std::io::stdin().read_line(&mut input)?;
                let input = input.trim();
                if input.is_empty() {
                    client.disconnect().await;
                    return Ok(None);
                }
                let idx: usize = match input.parse::<usize>() {
                    Ok(n) if n >= 1 && n <= server_sessions.len() => n - 1,
                    _ => {
                        eprintln!("Invalid selection");
                        client.disconnect().await;
                        return Ok(None);
                    }
                };
                let chosen_id = server_sessions[idx].session_id.clone();
                let detail = client.get_orchestrator_session(&chosen_id).await?;
                client.disconnect().await;
                return Ok(detail.map(detail_to_stored_session));
            }
        }
        client.disconnect().await;
    }

    let sessions = session_store::list()?;
    if sessions.is_empty() {
        eprintln!("No saved orchestrator sessions found on service or in ~/.praxis/sessions/");
        return Ok(None);
    }

    println!("Saved orchestrator sessions (local):");
    for (i, s) in sessions.iter().enumerate() {
        let preview = s
            .first_user_text()
            .map(|t| {
                let t = t.replace('\n', " ");
                if t.len() > 60 {
                    format!("{}…", common::truncate_str(&t, 60))
                } else {
                    t
                }
            })
            .unwrap_or_else(|| "(empty)".to_string());
        let when = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(s.updated_at_ms as i64)
            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        println!("  [{}] {}  {}", i + 1, when, preview);
    }
    print!(
        "Select session (1-{}, or empty to cancel): ",
        sessions.len()
    );
    use std::io::Write;
    std::io::stdout().flush().ok();

    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let idx: usize = match input.parse::<usize>() {
        Ok(n) if n >= 1 && n <= sessions.len() => n - 1,
        _ => {
            eprintln!("Invalid selection");
            return Ok(None);
        }
    };
    Ok(Some(sessions.into_iter().nth(idx).unwrap()))
}

async fn run_status(rabbitmq_url: &str, timeout: u64) -> Result<()> {
    //
    // Ephemeral client id so --status never joins the TUI's RabbitMQ
    // consumer group (shared ids load-balance ACP responses and hang
    // session creation).
    //
    let client_id = ephemeral_client_id("status");
    let short_id = output::format_short_id(&client_id);

    let client = client::Client::connect(rabbitmq_url, timeout, client_id).await?;
    let system_state = client.get_state().await;
    client.disconnect().await;

    output::print_success(&format!("Connected to service (client: {})", short_id));
    if let Some(state) = system_state {
        println!("  Nodes: {}", state.nodes.len());
    }
    Ok(())
}

async fn run_command_string(rabbitmq_url: &str, timeout: u64, command_string: &str) -> Result<()> {
    let tokens = shell_split(command_string);
    let parsed = CommandStringCli::try_parse_from(&tokens)?;
    run_command(rabbitmq_url, timeout, parsed.command).await
}

async fn run_command(rabbitmq_url: &str, timeout: u64, command: Commands) -> Result<()> {
    //
    // Non-interactive commands use a one-shot client id. Reusing the
    // persistent TUI id attaches a second consumer to Client_<id>, and
    // RabbitMQ round-robins replies — session/new responses land on the
    // wrong process and the other side sits on "connecting…".
    //
    let client_id = ephemeral_client_id("cmd");
    let client = client::Client::connect(rabbitmq_url, timeout, client_id).await?;
    let result = command.execute(&client).await;
    client.disconnect().await;
    result
}

fn ephemeral_client_id(prefix: &str) -> String {
    let uid = uuid::Uuid::new_v4().to_string();
    format!("cli_{}_{}", prefix, &uid[..8])
}

async fn run_acp_proxy(rabbitmq_url: &str, timeout: u64) -> Result<()> {
    let uid = uuid::Uuid::new_v4().to_string();
    let client_id = format!("acp_{}", &uid[..8]);
    let client = Arc::new(client::Client::connect(rabbitmq_url, timeout, client_id).await?);

    let mut acp_rx = client.subscribe_acp_events();

    //
    // Track request IDs originated from stdin so we only forward
    // responses that belong to this proxy session.
    //

    let pending_ids: Arc<std::sync::Mutex<std::collections::HashSet<serde_json::Value>>> =
        Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));

    //
    // ACP responses from service written to stdout as NDJSON.
    // Only forward notifications (no id) and responses to our requests.
    //

    let pending_ids_rx = pending_ids.clone();
    let stdout_task = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(json_rpc) = acp_rx.recv().await {
            //
            // Parse to check if this is a response we should forward.
            //

            let should_forward =
                if let Ok(msg) = serde_json::from_str::<serde_json::Value>(&json_rpc) {
                    if let Some(id) = msg.get("id") {
                        if msg.get("method").is_some() {
                            true // server-initiated request — forward
                        } else {
                            pending_ids_rx.lock().unwrap().remove(id) // response — only if we sent the request
                        }
                    } else {
                        true // notification (no id) — always forward
                    }
                } else {
                    true // parse error — forward anyway
                };

            if !should_forward {
                continue;
            }

            use tokio::io::AsyncWriteExt;
            if stdout.write_all(json_rpc.as_bytes()).await.is_err() {
                break;
            }
            if stdout.write_all(b"\n").await.is_err() {
                break;
            }
            if stdout.flush().await.is_err() {
                break;
            }
        }
    });

    //
    // NDJSON lines from stdin forwarded as ACP requests to service.
    // Track request IDs so we can filter responses.
    //

    let client_clone = client.clone();
    let pending_ids_tx = pending_ids.clone();
    let stdin_task = tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let reader = BufReader::new(tokio::io::stdin());
        let mut lines = reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim().to_string();
            if line.is_empty() {
                continue;
            }

            //
            // Track the request ID if present.
            //

            if let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) {
                if let Some(id) = msg.get("id") {
                    pending_ids_tx.lock().unwrap().insert(id.clone());
                }
            }

            if let Err(e) = client_clone.send_acp_message(line).await {
                eprintln!("Failed to send ACP message: {}", e);
                break;
            }
        }
    });

    //
    // Wait for stdin to close (client disconnected).
    //
    let _ = stdin_task.await;
    stdout_task.abort();

    if let Ok(client) = Arc::try_unwrap(client) {
        client.disconnect().await;
    }
    Ok(())
}

async fn run_tui(
    rabbitmq_url: &str,
    timeout: u64,
    resume: Option<session_store::StoredSession>,
) -> Result<()> {
    let mut cli_state = state::CliState::load()?;
    let client_id = cli_state.get_or_create_client_id()?;

    eprintln!("Connecting to {}...", rabbitmq_url);
    let client = client::Client::connect(rabbitmq_url, timeout, client_id.clone()).await?;
    let client = Arc::new(client);

    //
    // The Kitty keyboard protocol enhancement is unsupported on the legacy
    // Windows console API, where crossterm returns an error rather than
    // silently ignoring the request. Probe support up front and only push
    // (and later pop) the flags when the terminal actually supports them, so
    // launch does not fail on legacy Windows consoles.
    //
    let keyboard_enhancement =
        crossterm::terminal::supports_keyboard_enhancement().unwrap_or(false);

    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if keyboard_enhancement {
            let _ = execute!(io::stdout(), crossterm::event::PopKeyboardEnhancementFlags);
        }
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        let _ = disable_raw_mode();
        original_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    if keyboard_enhancement {
        //
        // DISAMBIGUATE lets Shift/Alt+Enter report as Enter+modifiers
        // (needed for multi-line prompts). REPORT_EVENT_TYPES pairs with
        // our KeyEventKind::Press filter so release events are ignored.
        //
        execute!(
            stdout,
            crossterm::event::PushKeyboardEnhancementFlags(
                crossterm::event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | crossterm::event::KeyboardEnhancementFlags::REPORT_EVENT_TYPES,
            ),
        )?;
    }
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut events = EventHandler::new(client.clone());
    let mut app = App::new(
        client.clone(),
        rabbitmq_url.to_string(),
        client_id,
        events.sender(),
    );
    app.terminal_input = Some(events.terminal_input.clone());
    if let Some(stored) = resume {
        app.seed_orchestrator_resume(stored);
    }
    app.init().await;
    let mut should_draw = true;

    loop {
        if app.needs_full_redraw {
            app.needs_full_redraw = false;
            terminal.clear()?;
            should_draw = true;
        }

        if should_draw {
            //
            // Pre-render housekeeping: rebuild the intercept display
            // rows when filters or buffer changed, and expire stale
            // error banners. Done here so render() can stay
            // &App-pure.
            //
            app.intercept.rebuild_display();
            app.intercept.clear_stale_error();

            terminal.draw(|f| {
                app.terminal_width = f.area().width;
                ui::render(f, &app);
            })?;
            should_draw = false;
        }

        if let Some(event) = events.next().await {
            should_draw |= app.handle_event(event).await;
        } else {
            break;
        }

        if app.should_quit {
            break;
        }
    }

    let keyboard_restore = if keyboard_enhancement {
        execute!(
            terminal.backend_mut(),
            crossterm::event::PopKeyboardEnhancementFlags,
        )
    } else {
        Ok(())
    };
    let screen_restore = execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture,
    );
    let input_restore = disable_raw_mode();
    keyboard_restore?;
    screen_restore?;
    input_restore?;

    if let Ok(client) = Arc::try_unwrap(client) {
        client.disconnect().await;
    }

    Ok(())
}

fn shell_split(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escape_next = false;

    for ch in input.chars() {
        if escape_next {
            current.push(ch);
            escape_next = false;
            continue;
        }

        if ch == '\\' && !in_single_quote {
            escape_next = true;
            continue;
        }

        if ch == '\'' && !in_double_quote {
            in_single_quote = !in_single_quote;
            continue;
        }

        if ch == '"' && !in_single_quote {
            in_double_quote = !in_double_quote;
            continue;
        }

        if ch.is_whitespace() && !in_single_quote && !in_double_quote {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }

        current.push(ch);
    }

    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exposure_subcommands() {
        let cli = CommandStringCli::try_parse_from([
            "exposure", "export", "--format", "json", "-o", "out.json", "--llm",
        ])
        .expect("export parses");
        assert!(matches!(
            cli.command,
            Commands::Exposure {
                command: commands::exposure::ExposureCommand::Export { .. }
            }
        ));

        for args in [
            vec!["exposure", "summary", "--probe", "--json"],
            vec!["exposure", "agent", "abc", "claudecode"],
            vec!["exposure", "paths", "--min-risk", "critical"],
            vec!["exposure", "rules", "set", "rules.toml"],
            vec!["exposure", "rules", "reset"],
        ] {
            assert!(
                CommandStringCli::try_parse_from(&args).is_ok(),
                "{:?}",
                args
            );
        }
        assert!(
            CommandStringCli::try_parse_from(["exposure", "paths", "--min-risk", "bogus"]).is_err()
        );
    }
}
