//
// Praxis Web UI bridge.
//
// A browser cannot speak AMQP, so this process holds a single Praxis
// service client (the exact RabbitMQ protocol the TUI uses, reused from
// the cli crate) and re-exposes it to the browser as a REST + WebSocket
// API, plus static hosting for the built React frontend.
//
// It also reuses the TUI's ACP bridge (praxis_cli::acp) to drive the
// orchestrator agent chat, and the client's terminal + recon channels, so
// every streaming capability of the TUI is available over WebSockets.
//

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::{
    PermissionOptionId, RequestPermissionOutcome, SelectedPermissionOutcome,
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post, put},
    Json, Router,
};
use base64::Engine;
use common::{
    ChainDefinitionInput, InterceptMethod, RuleScope, TargetDirection, TargetSpec,
    TrafficLogFilters, TrafficSearchFilters, TriggerConfig,
};
use praxis_cli::acp::{AcpBridgeHandle, AcpNotification, PermissionOption};
use praxis_cli::client::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

#[derive(Clone)]
struct AppState {
    client: Arc<Client>,
    acp: AcpBridgeHandle,
    acp_tx: broadcast::Sender<String>,
    term_tx: broadcast::Sender<String>,
}

type ApiError = (StatusCode, Json<Value>);

fn err(e: impl std::fmt::Display) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": e.to_string() })),
    )
}

type ApiResult = Result<Json<Value>, ApiError>;

//
// Serialize an ACP notification for the browser. Done by hand so acp.rs
// stays free of serde derives on foreign (agent-client-protocol) types.
//

fn perm_kind_str(k: &agent_client_protocol::schema::PermissionOptionKind) -> &'static str {
    use agent_client_protocol::schema::PermissionOptionKind as K;
    match k {
        K::AllowOnce => "allow_once",
        K::AllowAlways => "allow_always",
        K::RejectOnce => "reject_once",
        K::RejectAlways => "reject_always",
        _ => "other",
    }
}

fn acp_to_json(n: &AcpNotification) -> Value {
    match n {
        AcpNotification::InitializeResult => json!({ "type": "initialized" }),
        AcpNotification::SessionCreated { session_id, provider, model } =>
            json!({ "type": "session_created", "session_id": session_id, "provider": provider, "model": model }),
        AcpNotification::SessionClosed { session_id } =>
            json!({ "type": "session_closed", "session_id": session_id }),
        AcpNotification::UserPrompt { session_id, text } =>
            json!({ "type": "user_prompt", "session_id": session_id, "text": text }),
        AcpNotification::TextContent { session_id, text } =>
            json!({ "type": "text", "session_id": session_id, "text": text }),
        AcpNotification::ToolCall { session_id, tool_id, name, raw_input } =>
            json!({ "type": "tool_call", "session_id": session_id, "tool_id": tool_id, "name": name, "input": raw_input }),
        AcpNotification::ToolResult { session_id, tool_id, success, result } =>
            json!({ "type": "tool_result", "session_id": session_id, "tool_id": tool_id, "success": success, "result": result }),
        AcpNotification::PlanUpdate { session_id, plan } =>
            json!({ "type": "plan", "session_id": session_id, "plan": serde_json::to_value(plan).unwrap_or(Value::Null) }),
        AcpNotification::TokenUsage { session_id, prompt_tokens, completion_tokens, total_tokens } =>
            json!({ "type": "tokens", "session_id": session_id, "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens, "total_tokens": total_tokens }),
        AcpNotification::PromptComplete => json!({ "type": "prompt_complete" }),
        AcpNotification::SessionLost { session_id, prompt } =>
            json!({ "type": "session_lost", "session_id": session_id, "prompt": prompt }),
        AcpNotification::PermissionRequest { session_id, permission_id, tool_name, tool_input, options } =>
            json!({ "type": "permission_request", "session_id": session_id, "permission_id": permission_id,
                    "tool_name": tool_name, "tool_input": tool_input,
                    "options": options.iter().map(|o: &PermissionOption| json!({ "option_id": o.option_id, "kind": perm_kind_str(&o.kind) })).collect::<Vec<_>>() }),
        AcpNotification::Error { message } => json!({ "type": "error", "message": message }),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use tracing_subscriber::EnvFilter;
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let rabbitmq_url = common::rabbitmq_url();
    let bind: SocketAddr = std::env::var("PRAXIS_WEBUI_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8599".to_string())
        .parse()?;
    let static_dir = std::env::var("PRAXIS_WEBUI_STATIC")
        .unwrap_or_else(|_| "webui/frontend/dist".to_string());

    let client_id = format!("webui-{}", uuid::Uuid::new_v4());
    tracing::info!("Connecting to Praxis service at {rabbitmq_url} as {client_id}");
    let client = Arc::new(Client::connect(rabbitmq_url, 600, client_id).await?);
    tracing::info!("Connected. Serving web UI on http://{bind}");

    //
    // ACP orchestrator bridge: start it on an AcpNotification channel and
    // fan every notification out to a broadcast so any number of browser
    // sockets can follow the same conversation.
    //
    let (acp_notif_tx, mut acp_notif_rx) = tokio::sync::mpsc::unbounded_channel::<AcpNotification>();
    let acp = AcpBridgeHandle::start(client.clone(), acp_notif_tx);
    let (acp_tx, _) = broadcast::channel::<String>(1024);
    {
        let acp_tx = acp_tx.clone();
        tokio::spawn(async move {
            while let Some(n) = acp_notif_rx.recv().await {
                let _ = acp_tx.send(acp_to_json(&n).to_string());
            }
        });
    }

    //
    // Terminal output: a single subscription on the client, fanned out to a
    // broadcast keyed (client-side) by node id.
    //
    let (term_tx, _) = broadcast::channel::<String>(1024);
    {
        let mut rx = client.subscribe_terminal_output();
        let term_tx = term_tx.clone();
        tokio::spawn(async move {
            while let Some(out) = rx.recv().await {
                let msg = json!({
                    "node_id": out.node_id,
                    "terminal_id": out.terminal_id,
                    "data": base64::engine::general_purpose::STANDARD.encode(&out.data),
                });
                let _ = term_tx.send(msg.to_string());
            }
        });
    }

    let state = AppState { client, acp, acp_tx, term_tx };

    let api = Router::new()
        .route("/state", get(get_state))
        .route("/nodes", get(get_nodes))
        .route("/nodes/{id}/reset", post(reset_node))
        .route("/nodes/{id}", delete(remove_node))
        .route("/nodes/remote", post(add_remote_node))
        .route("/nodes/{id}/recon/{agent}", post(request_recon).get(get_recon))
        .route("/nodes/{id}/terminal", post(create_terminal))
        .route("/config", get(get_config).post(set_config))
        // Operations
        .route("/operations", get(get_operations))
        .route("/operations/run", post(run_operation))
        .route("/operations/{id}/cancel", post(cancel_operation))
        .route("/operations/{id}", delete(remove_operation))
        .route("/operations/clear", post(clear_operations))
        .route("/operation-defs", get(get_operation_defs).post(add_operation_def))
        .route("/operation-defs/{name}", delete(delete_operation_def))
        // Chains
        .route("/chains", get(get_chains).post(add_chain))
        .route("/chains/run", post(run_chain))
        .route("/chains/clear", post(clear_chains))
        .route("/chains/{id}", put(update_chain).delete(delete_chain))
        .route("/chains/{id}/full", get(get_chain_full))
        .route("/chains/{id}/cancel", post(cancel_chain))
        .route("/chain-executions", get(get_chain_executions))
        .route("/chain-executions/{id}", delete(remove_chain_execution))
        .route("/chain-triggers", get(get_chain_triggers).post(create_chain_trigger))
        .route("/chain-triggers/{id}", put(update_chain_trigger).delete(delete_chain_trigger))
        // Lua agent scripts
        .route("/scripts", get(get_scripts).post(add_script))
        .route("/scripts/reset", post(reset_scripts))
        .route("/scripts/{id}", put(update_script).delete(delete_script))
        .route("/scripts/{id}/toggle", post(toggle_script))
        // Intercept targets + rules
        .route("/intercept/targets", get(get_targets).put(set_targets))
        .route("/intercept/targets/reset", post(reset_targets))
        .route("/intercept/rules", get(get_rules).post(create_rule))
        .route("/intercept/rules/{id}", put(update_rule).delete(delete_rule))
        .route("/intercept/{node}/enable", post(enable_intercept))
        .route("/intercept/{node}/disable", post(disable_intercept))
        // Traffic
        .route("/traffic/log", post(traffic_log))
        .route("/traffic/search", post(traffic_search))
        .route("/traffic/matches", post(traffic_matches))
        .route("/traffic/{id}", get(traffic_entry))
        .route("/traffic", delete(clear_traffic))
        // Log query
        .route("/log-query", post(log_query))
        // Orchestrator (ACP agent chat)
        .route("/orchestrator/session", post(orch_create_session))
        .route("/orchestrator/prompt", post(orch_prompt))
        .route("/orchestrator/cancel", post(orch_cancel))
        .route("/orchestrator/close", post(orch_close))
        .route("/orchestrator/permission", post(orch_permission))
        .with_state(state.clone());

    let mut app = Router::new()
        .nest("/api", api)
        .route("/ws", get(ws_state))
        .route("/ws/orchestrator", get(ws_orchestrator))
        .route("/ws/terminal/{node}", get(ws_terminal))
        .route("/ws/traffic", get(ws_traffic))
        .with_state(state)
        .layer(CorsLayer::permissive());

    if std::path::Path::new(&static_dir).exists() {
        app = app.fallback_service(
            ServeDir::new(&static_dir)
                .append_index_html_on_directories(true)
                .fallback(tower_http::services::ServeFile::new(format!("{static_dir}/index.html"))),
        );
    }

    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

// ---- WebSocket: system state snapshots ----

async fn ws_state(ws: WebSocketUpgrade, State(st): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| async move {
        let mut socket = socket;
        let mut ticker = tokio::time::interval(Duration::from_millis(1000));
        loop {
            ticker.tick().await;
            let state = st.client.get_state().await;
            let payload = json!({ "type": "state", "data": state });
            if socket.send(Message::Text(payload.to_string().into())).await.is_err() {
                break;
            }
        }
    })
}

// ---- WebSocket: orchestrator ACP stream ----

async fn ws_orchestrator(ws: WebSocketUpgrade, State(st): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| async move {
        let mut socket = socket;
        let mut rx = st.acp_tx.subscribe();
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    if socket.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    })
}

// ---- WebSocket: terminal I/O for a node ----

async fn ws_terminal(ws: WebSocketUpgrade, Path(node): Path<String>, State(st): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| terminal_loop(socket, node, st))
}

async fn terminal_loop(socket: WebSocket, node: String, st: AppState) {
    use futures_util::{SinkExt, StreamExt};
    let (mut sink, mut stream) = socket.split();
    let mut rx = st.term_tx.subscribe();

    // Outbound: terminal output for this node -> browser.
    let node_out = node.clone();
    let out_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    let keep = serde_json::from_str::<Value>(&msg)
                        .ok()
                        .and_then(|v| v.get("node_id").and_then(|n| n.as_str()).map(|s| s == node_out))
                        .unwrap_or(false);
                    if keep && sink.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });

    // Inbound: browser messages -> terminal input / resize.
    while let Some(Ok(m)) = stream.next().await {
        match m {
            Message::Text(t) => {
                if let Ok(v) = serde_json::from_str::<Value>(&t) {
                    match v.get("kind").and_then(|k| k.as_str()) {
                        Some("input") => {
                            if let Some(data) = v.get("data").and_then(|d| d.as_str()) {
                                let _ = st.client.send_terminal_input(&node, data.as_bytes().to_vec()).await;
                            }
                        }
                        Some("resize") => {
                            let rows = v.get("rows").and_then(|r| r.as_u64()).unwrap_or(24) as u16;
                            let cols = v.get("cols").and_then(|c| c.as_u64()).unwrap_or(80) as u16;
                            let _ = st.client.send_terminal_resize(&node, rows, cols).await;
                        }
                        _ => {}
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    let _ = st.client.send_terminal_close(&node).await;
    out_task.abort();
}

// ---- WebSocket: live intercept traffic (polling bridge) ----

async fn ws_traffic(ws: WebSocketUpgrade, State(st): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| async move {
        let mut socket = socket;
        let mut seen: Option<i64> = None;
        let mut ticker = tokio::time::interval(Duration::from_millis(1500));
        loop {
            ticker.tick().await;
            let filters = TrafficLogFilters {
                node_id: None, agent_short_name: None, start_time: None, end_time: None,
                url_pattern: None, direction: None, limit: 50, offset: 0,
            };
            if let Ok((entries, _total)) = st.client.request_traffic_log(filters).await {
                let fresh: Vec<_> = entries.into_iter()
                    .filter(|e| seen.map(|s| e.id.unwrap_or(0) > s).unwrap_or(true))
                    .collect();
                if let Some(max) = fresh.iter().filter_map(|e| e.id).max() {
                    seen = Some(seen.map(|s| s.max(max)).unwrap_or(max));
                }
                if !fresh.is_empty() {
                    let payload = json!({ "type": "traffic", "entries": fresh });
                    if socket.send(Message::Text(payload.to_string().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    })
}

// ---- Orchestrator REST ----

#[derive(Deserialize)]
struct CreateSessionReq {
    #[serde(default)]
    cwd: String,
    model: Option<String>,
    #[serde(default)]
    history: Vec<(String, String)>,
}

async fn orch_create_session(State(st): State<AppState>, Json(b): Json<CreateSessionReq>) -> ApiResult {
    let cwd = if b.cwd.is_empty() { ".".to_string() } else { b.cwd };
    st.acp.create_session(&cwd, b.model.as_deref(), b.history).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PromptReq {
    session_id: String,
    text: String,
}

async fn orch_prompt(State(st): State<AppState>, Json(b): Json<PromptReq>) -> ApiResult {
    st.acp.send_prompt(&b.session_id, &b.text).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct SessionRef {
    session_id: String,
}

async fn orch_cancel(State(st): State<AppState>, Json(b): Json<SessionRef>) -> ApiResult {
    st.acp.cancel_prompt(&b.session_id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn orch_close(State(st): State<AppState>, Json(b): Json<SessionRef>) -> ApiResult {
    st.acp.close_session(&b.session_id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PermissionReq {
    permission_id: String,
    option_id: Option<String>,
}

async fn orch_permission(State(st): State<AppState>, Json(b): Json<PermissionReq>) -> ApiResult {
    let outcome = match b.option_id {
        Some(id) => RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(PermissionOptionId::new(id))),
        None => RequestPermissionOutcome::Cancelled,
    };
    st.acp.resolve_permission(&b.permission_id, outcome);
    Ok(Json(json!({ "ok": true })))
}

// ---- Nodes ----

async fn get_state(State(st): State<AppState>) -> ApiResult {
    Ok(Json(json!(st.client.get_state().await)))
}

async fn get_nodes(State(st): State<AppState>) -> ApiResult {
    let nodes = st.client.get_state().await.map(|s| s.nodes).unwrap_or_default();
    Ok(Json(json!(nodes)))
}

async fn reset_node(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.reset_node(&id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove_node(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.remove_node(&id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct RemoteNodeReq { kind: String, url: String, token: Option<String> }

async fn add_remote_node(State(st): State<AppState>, Json(b): Json<RemoteNodeReq>) -> ApiResult {
    st.client.add_remote_node(b.kind, b.url, b.token).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn request_recon(State(st): State<AppState>, Path((id, agent)): Path<(String, String)>) -> ApiResult {
    st.client.request_recon(&id, &agent).await;
    Ok(Json(json!({ "ok": true })))
}

async fn get_recon(State(st): State<AppState>, Path((id, agent)): Path<(String, String)>) -> ApiResult {
    let recon = st.client.get_cached_recon(&id, &agent).await;
    Ok(Json(json!(recon)))
}

async fn create_terminal(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let terminal_id = st.client.create_terminal(&id).await.map_err(err)?;
    Ok(Json(json!({ "terminal_id": terminal_id })))
}

// ---- Config ----

async fn get_config(State(st): State<AppState>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let keys: Vec<String> = q.get("keys")
        .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let cfg = st.client.get_config(keys).await.map_err(err)?;
    Ok(Json(json!(cfg)))
}

async fn set_config(State(st): State<AppState>, Json(values): Json<HashMap<String, String>>) -> ApiResult {
    st.client.set_config(values).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- Operations ----

async fn get_operations(State(st): State<AppState>) -> ApiResult {
    let ops = st.client.fetch_operations().await.map_err(err)?;
    let defs = st.client.fetch_operation_definitions().await.map_err(err)?;
    Ok(Json(json!({ "operations": ops, "definitions": defs })))
}

#[derive(Deserialize)]
struct RunOpReq { node_id: String, agent_short_name: String, operation_name: String, working_dir: Option<String> }

async fn run_operation(State(st): State<AppState>, Json(b): Json<RunOpReq>) -> ApiResult {
    let id = st.client.run_semantic_op(b.node_id, b.agent_short_name, b.operation_name, b.working_dir).await.map_err(err)?;
    Ok(Json(json!({ "operation_id": id })))
}

async fn cancel_operation(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.cancel_semantic_op(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove_operation(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.remove_semantic_op(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn clear_operations(State(st): State<AppState>) -> ApiResult {
    st.client.clear_all_ops().await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_operation_defs(State(st): State<AppState>) -> ApiResult {
    let defs = st.client.fetch_operation_definitions().await.map_err(err)?;
    Ok(Json(json!(defs)))
}

#[derive(Deserialize)]
struct OpDefReq { content: String }

async fn add_operation_def(State(st): State<AppState>, Json(b): Json<OpDefReq>) -> ApiResult {
    st.client.add_op_def(b.content).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_operation_def(State(st): State<AppState>, Path(name): Path<String>) -> ApiResult {
    st.client.delete_op_def(name).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- Chains ----

async fn get_chains(State(st): State<AppState>) -> ApiResult {
    let defs = st.client.fetch_chain_definitions().await.map_err(err)?;
    Ok(Json(json!(defs)))
}

async fn get_chain_full(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.request_chain_def(&id).await.map_err(err)?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let full = st.client.get_current_chain().await;
    Ok(Json(json!(full)))
}

async fn add_chain(State(st): State<AppState>, Json(def): Json<ChainDefinitionInput>) -> ApiResult {
    st.client.add_chain_def(def).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn update_chain(State(st): State<AppState>, Path(id): Path<String>, Json(def): Json<ChainDefinitionInput>) -> ApiResult {
    st.client.update_chain_def(id, def).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_chain(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.delete_chain_def(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct RunChainReq { chain_id: String, node_id: String, agent_short_name: String, working_dir: Option<String> }

async fn run_chain(State(st): State<AppState>, Json(b): Json<RunChainReq>) -> ApiResult {
    st.client.run_chain(b.chain_id, b.node_id, b.agent_short_name, b.working_dir).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn cancel_chain(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.cancel_chain(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn clear_chains(State(st): State<AppState>) -> ApiResult {
    st.client.clear_all_chains().await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_chain_executions(State(st): State<AppState>) -> ApiResult {
    let execs = st.client.fetch_chain_executions().await.map_err(err)?;
    Ok(Json(json!(execs)))
}

async fn remove_chain_execution(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.remove_chain_execution(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_chain_triggers(State(st): State<AppState>) -> ApiResult {
    let triggers = st.client.fetch_chain_triggers().await.map_err(err)?;
    Ok(Json(json!(triggers)))
}

#[derive(Deserialize)]
struct CreateTriggerReq { chain_id: String, trigger_config: TriggerConfig, target_spec: TargetSpec }

async fn create_chain_trigger(State(st): State<AppState>, Json(b): Json<CreateTriggerReq>) -> ApiResult {
    st.client.create_chain_trigger(b.chain_id, b.trigger_config, b.target_spec).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct UpdateTriggerReq { enabled: Option<bool>, trigger_config: Option<TriggerConfig>, target_spec: Option<TargetSpec> }

async fn update_chain_trigger(State(st): State<AppState>, Path(id): Path<String>, Json(b): Json<UpdateTriggerReq>) -> ApiResult {
    st.client.update_chain_trigger(id, b.enabled, b.trigger_config, b.target_spec).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_chain_trigger(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.delete_chain_trigger(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- Lua agent scripts ----

async fn get_scripts(State(st): State<AppState>) -> ApiResult {
    st.client.request_lua_agent_scripts().await.map_err(err)?;
    tokio::time::sleep(Duration::from_millis(150)).await;
    Ok(Json(json!(st.client.get_lua_agent_scripts().await)))
}

#[derive(Deserialize)]
struct AddScriptReq { name: String, script: String }

async fn add_script(State(st): State<AppState>, Json(b): Json<AddScriptReq>) -> ApiResult {
    st.client.add_lua_agent_script(b.name, b.script).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct UpdateScriptReq { name: String, script: String }

async fn update_script(State(st): State<AppState>, Path(id): Path<String>, Json(b): Json<UpdateScriptReq>) -> ApiResult {
    st.client.update_lua_agent_script(id, b.name, b.script).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_script(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult {
    st.client.delete_lua_agent_script(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ToggleScriptReq { disabled: bool }

async fn toggle_script(State(st): State<AppState>, Path(id): Path<String>, Json(b): Json<ToggleScriptReq>) -> ApiResult {
    st.client.toggle_lua_agent_script_disabled(id, b.disabled).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn reset_scripts(State(st): State<AppState>) -> ApiResult {
    st.client.reset_lua_agent_script_defaults().await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- Intercept targets ----

async fn get_targets(State(st): State<AppState>) -> ApiResult {
    st.client.request_intercept_targets().await.map_err(err)?;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let text = st.client.get_intercept_targets_text().await;
    let parsed = st.client.get_intercept_targets().await;
    let error = st.client.get_intercept_targets_error().await;
    Ok(Json(json!({ "text": text, "parsed": parsed, "error": error })))
}

#[derive(Deserialize)]
struct TargetsReq { text: String }

async fn set_targets(State(st): State<AppState>, Json(b): Json<TargetsReq>) -> ApiResult {
    st.client.set_intercept_targets(b.text).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn reset_targets(State(st): State<AppState>) -> ApiResult {
    st.client.reset_intercept_targets_defaults().await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- Intercept rules ----

async fn get_rules(State(st): State<AppState>) -> ApiResult {
    let rules = st.client.list_intercept_rules().await.map_err(err)?;
    Ok(Json(json!(rules)))
}

#[derive(Deserialize)]
struct CreateRuleReq {
    name: String, regex_pattern: String,
    target_direction: TargetDirection, scope: RuleScope,
    summarization_prompt: Option<String>,
}

async fn create_rule(State(st): State<AppState>, Json(b): Json<CreateRuleReq>) -> ApiResult {
    let rule = st.client.create_intercept_rule(b.name, b.regex_pattern, b.target_direction, b.scope, b.summarization_prompt).await.map_err(err)?;
    Ok(Json(json!(rule)))
}

#[derive(Deserialize)]
struct UpdateRuleReq {
    name: Option<String>, regex_pattern: Option<String>,
    target_direction: Option<TargetDirection>, scope: Option<RuleScope>,
    enabled: Option<bool>,
    #[serde(default)]
    summarization_prompt: Option<Option<String>>,
}

async fn update_rule(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<UpdateRuleReq>) -> ApiResult {
    let rule = st.client.update_intercept_rule(id, b.name, b.regex_pattern, b.target_direction, b.scope, b.enabled, b.summarization_prompt).await.map_err(err)?;
    Ok(Json(json!(rule)))
}

async fn delete_rule(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult {
    let ok = st.client.delete_intercept_rule(id).await.map_err(err)?;
    Ok(Json(json!({ "ok": ok })))
}

#[derive(Deserialize)]
struct EnableInterceptReq { method: Option<InterceptMethod> }

async fn enable_intercept(State(st): State<AppState>, Path(node): Path<String>, Json(b): Json<EnableInterceptReq>) -> ApiResult {
    st.client.enable_intercept(node, b.method).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn disable_intercept(State(st): State<AppState>, Path(node): Path<String>) -> ApiResult {
    st.client.disable_intercept(node).await.map_err(err)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- Traffic ----

async fn traffic_log(State(st): State<AppState>, Json(filters): Json<TrafficLogFilters>) -> ApiResult {
    let (entries, total) = st.client.request_traffic_log(filters).await.map_err(err)?;
    Ok(Json(json!({ "entries": entries, "total": total })))
}

async fn traffic_search(State(st): State<AppState>, Json(filters): Json<TrafficSearchFilters>) -> ApiResult {
    let (entries, total) = st.client.request_traffic_search(filters).await.map_err(err)?;
    Ok(Json(json!({ "entries": entries, "total": total })))
}

#[derive(Deserialize)]
struct MatchesReq { rule_id: Option<i64>, #[serde(default = "default_limit")] limit: usize, #[serde(default)] offset: usize }

fn default_limit() -> usize { 100 }

async fn traffic_matches(State(st): State<AppState>, Json(b): Json<MatchesReq>) -> ApiResult {
    let (matches, total) = st.client.request_traffic_matches(b.rule_id, b.limit, b.offset).await.map_err(err)?;
    Ok(Json(json!({ "matches": matches, "total": total })))
}

async fn traffic_entry(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult {
    let entry = st.client.fetch_traffic_entry(id).await.map_err(err)?;
    Ok(Json(json!(entry)))
}

async fn clear_traffic(State(st): State<AppState>) -> ApiResult {
    let (_instance, deleted, _gen) = st.client.clear_all_traffic().await.map_err(err)?;
    Ok(Json(json!({ "deleted": deleted })))
}

// ---- Log query ----

#[derive(Deserialize)]
struct LogQueryReq { query: String }

async fn log_query(State(st): State<AppState>, Json(b): Json<LogQueryReq>) -> ApiResult {
    match st.client.run_log_query(b.query).await {
        Ok(r) => Ok(Json(json!({ "columns": r.columns, "rows": r.rows, "total_count": r.total_count }))),
        Err(e) => Err((StatusCode::BAD_REQUEST, Json(json!({ "error": e })))),
    }
}
