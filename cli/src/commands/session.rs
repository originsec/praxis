use anyhow::{Result, anyhow};
use clap::Subcommand;
use serde_json::json;

use crate::client::Client;
use crate::output::{format_short_id, print_success};
use crate::state::CliState;

#[derive(Subcommand)]
pub enum SessionCommand {
    /// Create a new ACP session on a node with a specific agent
    Create {
        /// Node ID prefix
        #[arg(short, long)]
        node: String,

        /// Agent short name (e.g. 'claudecode', 'codex')
        #[arg(short, long)]
        agent: String,

        /// Enable YOLO mode (auto-approve actions)
        #[arg(short, long)]
        yolo: bool,

        /// Project/working directory path
        #[arg(short, long)]
        project: Option<String>,

        /// Prompt timeout in seconds
        #[arg(short = 'T', long)]
        timeout: Option<u64>,
    },

    /// Send a prompt to the session
    Prompt {
        /// Node ID prefix
        #[arg(short, long)]
        node: String,

        /// Prompt text
        text: String,
    },

    /// Cancel an active prompt without closing its session
    Cancel {
        /// Node ID prefix
        #[arg(short, long)]
        node: String,
        /// Explicit session ID (defaults to the saved session for this node)
        #[arg(long)]
        session_id: Option<String>,
    },

    /// Close the current session
    Close {
        /// Node ID prefix
        #[arg(short, long)]
        node: String,
    },

    /// List persisted server-side orchestrator sessions
    #[command(name = "orchestrator-list")]
    OrchestratorList {
        /// Maximum number of sessions to list
        #[arg(short, long, default_value = "25")]
        limit: usize,
    },

    /// Show messages in a persisted server-side orchestrator session
    #[command(name = "orchestrator-show")]
    OrchestratorShow {
        /// Orchestrator session ID (or prefix)
        session_id: String,
    },

    /// Delete a persisted server-side orchestrator session
    #[command(name = "orchestrator-delete")]
    OrchestratorDelete {
        /// Orchestrator session ID (or prefix)
        session_id: String,
    },
}

pub async fn execute(client: &Client, command: SessionCommand) -> Result<()> {
    match command {
        SessionCommand::Create {
            node,
            agent,
            yolo,
            project,
            timeout,
        } => create_session(client, &node, &agent, yolo, project, timeout).await,
        SessionCommand::Prompt { node, text } => send_prompt(client, &node, &text).await,
        SessionCommand::Close { node } => close_session(client, &node).await,
        SessionCommand::Cancel { node, session_id } => {
            cancel_session(client, &node, session_id).await
        }
        SessionCommand::OrchestratorList { limit } => orchestrator_list(client, limit).await,
        SessionCommand::OrchestratorShow { session_id } => {
            orchestrator_show(client, &session_id).await
        }
        SessionCommand::OrchestratorDelete { session_id } => {
            orchestrator_delete(client, &session_id).await
        }
    }
}

async fn create_session(
    client: &Client,
    node_prefix: &str,
    agent: &str,
    yolo: bool,
    project: Option<String>,
    timeout: Option<u64>,
) -> Result<()> {
    let state = client
        .get_state()
        .await
        .ok_or_else(|| anyhow!("No state available"))?;
    let node_id = super::find_node_id(&state, node_prefix)
        .map_err(|e| anyhow!("Node '{}': {}", node_prefix, e))?;

    let prompt_timeout_secs = match timeout {
        Some(t) => Some(t),
        None => client
            .get_config(vec!["prompt_timeout_secs".to_string()])
            .await
            .ok()
            .and_then(|cfg| {
                cfg.get("prompt_timeout_secs")
                    .and_then(|v| v.parse::<u64>().ok())
            }),
    };

    let cwd = project.clone().unwrap_or_else(|| "/".to_string());

    let mut praxis_meta = json!({
        "nodeId": node_id,
        "connector": agent,
        "yolo": yolo,
        "interactive": false,
    });
    if let Some(t) = prompt_timeout_secs {
        praxis_meta["promptTimeoutSecs"] = json!(t);
    }

    let result = client
        .acp_request(
            &node_id,
            "session/new",
            json!({
                "cwd": cwd,
                "mcpServers": [],
                "_meta": { "praxis": praxis_meta }
            }),
        )
        .await?;

    let session_id = result
        .get("sessionId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("session/new response missing sessionId"))?
        .to_string();

    //
    // Persist the session id so subsequent `session prompt` / `session
    // close` invocations can find it.
    //

    let mut cli_state = CliState::load().unwrap_or_default();
    cli_state.set_session(&node_id, &session_id)?;

    let project_info = project
        .as_ref()
        .map(|path| format!(" in {}", path))
        .unwrap_or_default();
    print_success(&format!(
        "Session created: {}{}",
        format_short_id(&session_id),
        project_info
    ));
    if yolo {
        println!("  YOLO mode enabled");
    }
    Ok(())
}

async fn send_prompt(client: &Client, node_prefix: &str, text: &str) -> Result<()> {
    let state = client
        .get_state()
        .await
        .ok_or_else(|| anyhow!("No state available"))?;
    let node_id = super::find_node_id(&state, node_prefix)
        .map_err(|e| anyhow!("Node '{}': {}", node_prefix, e))?;

    let cli_state = CliState::load().unwrap_or_default();
    let session_id = cli_state
        .get_session(&node_id)
        .ok_or_else(|| anyhow!("No active session for node. Run `session create` first."))?;

    let (_result, text) = client
        .acp_request_collecting_text(
            &node_id,
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": text }],
            }),
        )
        .await?;

    println!("{}", text);
    Ok(())
}

async fn close_session(client: &Client, node_prefix: &str) -> Result<()> {
    let state = client
        .get_state()
        .await
        .ok_or_else(|| anyhow!("No state available"))?;
    let node_id = super::find_node_id(&state, node_prefix)
        .map_err(|e| anyhow!("Node '{}': {}", node_prefix, e))?;

    let mut cli_state = CliState::load().unwrap_or_default();
    let session_id = cli_state
        .get_session(&node_id)
        .ok_or_else(|| anyhow!("No active session for node."))?;

    client
        .acp_request(
            &node_id,
            "session/close",
            json!({
                "sessionId": session_id,
            }),
        )
        .await?;

    cli_state.clear_session(&node_id)?;

    print_success("Session closed");
    Ok(())
}

async fn cancel_session(
    client: &Client,
    node_prefix: &str,
    session_id: Option<String>,
) -> Result<()> {
    let state = client
        .get_state()
        .await
        .ok_or_else(|| anyhow!("No state available"))?;
    let node_id = super::find_node_id(&state, node_prefix)
        .map_err(|e| anyhow!("Node '{}': {}", node_prefix, e))?;
    let saved = CliState::load().unwrap_or_default();
    let session_id = session_id
        .or_else(|| saved.get_session(&node_id))
        .ok_or_else(|| anyhow!("No saved session for node; supply --session-id"))?;
    client
        .acp_notification(&node_id, "session/cancel", json!({"sessionId": session_id}))
        .await?;
    print_success("Session cancellation sent");
    Ok(())
}

async fn resolve_orchestrator_session_id(client: &Client, prefix: &str) -> Result<String> {
    let sessions = client.list_orchestrator_sessions(Some(200)).await?;
    let lower = prefix.to_ascii_lowercase();
    let matches: Vec<_> = sessions
        .into_iter()
        .filter(|s| s.session_id.to_ascii_lowercase().starts_with(&lower))
        .collect();
    match matches.len() {
        0 => Err(anyhow!("No orchestrator session found matching '{}'", prefix)),
        1 => Ok(matches[0].session_id.clone()),
        n => Err(anyhow!(
            "Ambiguous session prefix '{}' ({} matches); provide more characters",
            prefix,
            n
        )),
    }
}

async fn orchestrator_list(client: &Client, limit: usize) -> Result<()> {
    let sessions = client.list_orchestrator_sessions(Some(limit)).await?;
    if sessions.is_empty() {
        println!("No persisted orchestrator sessions.");
        return Ok(());
    }
    println!(
        "{:<14} {:<8} {:<6} {:<8} {:<20} {}",
        "SESSION", "STATUS", "MSGS", "TOKENS", "UPDATED", "TITLE"
    );
    for s in sessions {
        let updated = chrono::DateTime::parse_from_rfc3339(&s.updated_at)
            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or(s.updated_at);
        let title = s.title.unwrap_or_else(|| "(empty)".to_string());
        println!(
            "{:<14} {:<8} {:<6} {:<8} {:<20} {}",
            format_short_id(&s.session_id),
            s.status,
            s.message_count,
            s.total_tokens,
            updated,
            common::truncate_str(&title, 60)
        );
    }
    Ok(())
}

async fn orchestrator_show(client: &Client, session_id_prefix: &str) -> Result<()> {
    let session_id = resolve_orchestrator_session_id(client, session_id_prefix).await?;
    let detail = client
        .get_orchestrator_session(&session_id)
        .await?
        .ok_or_else(|| anyhow!("Orchestrator session '{}' not found", session_id))?;

    println!("Session:  {}", detail.summary.session_id);
    println!("Status:   {}", detail.summary.status);
    println!(
        "Model:    {}/{}",
        detail.summary.provider.as_deref().unwrap_or("unknown"),
        detail.summary.model.as_deref().unwrap_or("unknown")
    );
    println!(
        "Tokens:   {} (prompt {}, completion {})",
        detail.summary.total_tokens,
        detail.summary.prompt_tokens,
        detail.summary.completion_tokens
    );
    println!("Updated:  {}", detail.summary.updated_at);
    println!();

    for msg in detail.messages {
        match msg.role.as_str() {
            "user" => println!("[user] {}", msg.content),
            "assistant" => println!("[assistant] {}", msg.content),
            "tool_call" => println!(
                "[tool_call:{}] {}",
                msg.tool_name.as_deref().unwrap_or("?"),
                common::truncate_str(&msg.content, 200)
            ),
            "tool_result" => println!(
                "[tool_result:{}{}] {}",
                msg.tool_name.as_deref().unwrap_or("?"),
                if msg.is_error { " ERROR" } else { "" },
                common::truncate_str(&msg.content, 200)
            ),
            other => println!("[{}] {}", other, msg.content),
        }
    }
    Ok(())
}

async fn orchestrator_delete(client: &Client, session_id_prefix: &str) -> Result<()> {
    let session_id = resolve_orchestrator_session_id(client, session_id_prefix).await?;
    let deleted = client.delete_orchestrator_session(&session_id).await?;
    if deleted {
        print_success(&format!("Deleted orchestrator session {}", session_id));
    } else {
        println!("Orchestrator session '{}' was not found", session_id);
    }
    Ok(())
}
