use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use lapin::{
    BasicProperties, Channel, PublisherConfirm,
    options::{BasicPublishOptions, QueueDeclareOptions},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use uuid::Uuid;

///
/// Options for named queues shared across connections.
/// Durable so definitions survive broker restarts and avoid RabbitMQ 4.x
/// `transient_nonexcl_queues` deprecation (denied by default in 4.3+).
///
pub fn durable_queue_options() -> QueueDeclareOptions {
    QueueDeclareOptions {
        durable: true,
        ..QueueDeclareOptions::default()
    }
}

/// Node signal queue - nodes send messages here
pub const NODE_SIGNAL_QUEUE: &str = "NodeSignal";

/// Event log queue - service publishes event logs here (deprecated, use specific queues)
pub const EVENT_LOG_QUEUE: &str = "EventLog";

/// Node event log queue - nodes send event logs here
pub const NODE_EVENT_LOG_QUEUE: &str = "NodeEventLog";

/// Web event log queue - web sends event logs here
pub const WEB_EVENT_LOG_QUEUE: &str = "WebEventLog";

/// Service event log queue - service writes its own event logs here
pub const SERVICE_EVENT_LOG_QUEUE: &str = "ServiceEventLog";

/// Node broadcast exchange (fanout) - service broadcasts to all nodes
pub const NODE_BROADCAST_EXCHANGE: &str = "NodeBroadcast";

/// Client signal queue - clients send messages here
pub const CLIENT_SIGNAL_QUEUE: &str = "ClientSignal";

/// Client broadcast exchange (fanout) - service broadcasts to all clients
pub const CLIENT_BROADCAST_EXCHANGE: &str = "ClientBroadcast";

/// Default RabbitMQ URL if PRAXIS_RABBITMQ_URL environment variable is not set
pub const DEFAULT_RABBITMQ_URL: &str = "amqp://praxis:praxis@localhost:5672";

static RABBITMQ_URL_CELL: OnceLock<String> = OnceLock::new();

/// Returns the RabbitMQ URL from the PRAXIS_RABBITMQ_URL environment variable,
/// or the default value if the environment variable is not set.
pub fn rabbitmq_url() -> &'static str {
    RABBITMQ_URL_CELL.get_or_init(|| {
        std::env::var("PRAXIS_RABBITMQ_URL").unwrap_or_else(|_| DEFAULT_RABBITMQ_URL.to_string())
    })
}

pub async fn publish_json<T: Serialize>(
    channel: &Channel,
    routing_key: &str,
    message: &T,
) -> anyhow::Result<PublisherConfirm> {
    let payload = serde_json::to_vec(message)?;
    let confirm = channel
        .basic_publish(
            "".into(),
            routing_key.into(),
            BasicPublishOptions::default(),
            &payload,
            BasicProperties::default(),
        )
        .await?;
    Ok(confirm)
}

//
// Publish a fire-and-forget terminal command to a node. Wraps the given
// `TerminalCommand` in a `NodeCommand::Terminal` / `CommandRequest` on
// behalf of the caller so consumers can avoid touching the legacy
// NodeCommand surface directly. Terminal dispatch still uses the legacy
// Command path; it isn't part of the ACP migration.
//

pub async fn publish_terminal_command(
    channel: &Channel,
    client_id: &str,
    node_id: &str,
    cmd: TerminalCommand,
) -> anyhow::Result<()> {
    publish_terminal_command_with_id(
        channel,
        client_id,
        node_id,
        &Uuid::new_v4().to_string(),
        cmd,
    )
    .await
}

//
// Like `publish_terminal_command` but lets the caller supply the
// command_id so they can correlate a subsequent response.
//

pub async fn publish_terminal_command_with_id(
    channel: &Channel,
    client_id: &str,
    node_id: &str,
    command_id: &str,
    cmd: TerminalCommand,
) -> anyhow::Result<()> {
    let request = CommandRequest {
        command_id: command_id.to_string(),
        client_id: client_id.to_string(),
        node_id: node_id.to_string(),
        command: NodeCommand::Terminal(cmd),
    };
    publish_json(
        channel,
        CLIENT_SIGNAL_QUEUE,
        &ClientSignalMessage::Command(request),
    )
    .await?;
    Ok(())
}

//
// Try to decode a ClientDirectMessage payload as a terminal-create
// response. Returns `Some((command_id, Ok(terminal_id)))` on a successful
// Created result, `Some((command_id, Err(...)))` on any other terminal
// command result (unexpected for Create), or None if the message isn't a
// CommandResponse carrying a terminal result. Callers use this to route
// create-terminal replies without having to touch `NodeCommand`/
// `NodeCommandResult` directly.
//

pub fn decode_terminal_create_response(
    msg: &ClientDirectMessage,
) -> Option<(String, Result<String, String>)> {
    if let ClientDirectMessage::CommandResponse(resp) = msg {
        match &resp.result {
            NodeCommandResult::Terminal(TerminalCommandResult::Created { terminal_id }) => {
                Some((resp.command_id.clone(), Ok(terminal_id.clone())))
            }
            NodeCommandResult::Terminal(_) => Some((
                resp.command_id.clone(),
                Err("Unexpected terminal result".into()),
            )),
            //
            // Bare Error is handled by the caller against the pending map —
            // matching every Error here would swallow intercept (and other)
            // command failures before they reach their handlers.
            //
            _ => None,
        }
    } else {
        None
    }
}

/// Publish a JSON message to a fanout exchange.
pub async fn publish_json_exchange<T: Serialize>(
    channel: &Channel,
    exchange: &str,
    message: &T,
) -> anyhow::Result<PublisherConfirm> {
    let payload = serde_json::to_vec(message)?;
    let confirm = channel
        .basic_publish(
            exchange.into(),
            "".into(),
            BasicPublishOptions::default(),
            &payload,
            BasicProperties::default(),
        )
        .await?;
    Ok(confirm)
}

pub fn client_queue_name(client_id: &str) -> String {
    format!("Client_{}", client_id)
}

/// Generate a node-specific queue name
pub fn node_queue_name(node_id: &str) -> String {
    format!("Node_{}", node_id)
}

/// Generate a node-specific semantic parser queue name
/// This separate queue is used for semantic parser responses to avoid
/// deadlocks when command handlers are waiting for responses
pub fn node_semantic_queue_name(node_id: &str) -> String {
    format!("Node_{}_semantic", node_id)
}

//
// Dedicated reset queue consumed by its own task so the reset signal
// is never blocked by in-flight command handlers.
//

pub fn node_reset_queue_name(node_id: &str) -> String {
    format!("Node_{}_reset", node_id)
}

/// Macro for logging events
#[macro_export]
macro_rules! log_event {
    ($logger:expr, $name:expr, $($arg:tt)*) => {
        $logger.log($name, &format!($($arg)*)).await?
    };
}

//
// Node Registration and Information.
//

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
pub enum NodeCapability {
    Session,
    Interception,
    Terminal,
    Recon,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NodeRegistration {
    pub node_id: String,
    pub node_type: String,
    pub machine_name: String,
    pub os_details: String,
    #[serde(default)]
    pub capabilities: Vec<NodeCapability>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DiscoveredAgent {
    pub name: String,
    pub short_name: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

//
// Resolved Praxis agent configuration. Built service-side from
// `praxis_agent_settings` + the referenced model definition, broadcast to
// nodes alongside `PraxisAgentEnabled`, and stashed on NodeState for
// session/new to consume. JSON wire format is camelCase (also embedded in
// ACP `_meta.praxis.agentConfig` for any external client that might inspect
// it).
//

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PraxisAgentConfig {
    pub provider: String,
    pub api_key: String,
    pub endpoint_url: String,
    pub model_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    /// Maximum tool-call iterations per transact. Defaults to 10 when None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tool_iterations: Option<u32>,
    /// run_command wall-clock timeout. Defaults to 60s when None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FactoryConfig {
    /// Resolved Praxis agent config, or None when the connector is not
    /// enabled or the service couldn't resolve it (missing model
    /// definition, empty endpoint URL, etc.). Presence is the gate that
    /// AgentFactory uses to decide whether to register PraxisAgent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub praxis_agent_config: Option<PraxisAgentConfig>,
}

//
// Agent Discovery - Discovered LLM endpoints on the network.
//

/// Info about a Lua agent script stored in the service database
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LuaAgentScriptInfo {
    pub id: String,
    pub name: String,
    pub script: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub is_builtin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

//
// Intercept target configuration sent from the service to nodes. Each
// target groups one or more domains under an optional URL filter regex
// and is attributed to a specific agent (by short_name) for routing of
// captured traffic. Parsed from the service-side TOML virtual file.
//

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct InterceptTargetConfig {
    pub name: String,
    pub agent_short_name: String,
    pub domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_pattern: Option<String>,
}

/// Metadata for a registered Lua connector
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LuaRegisteredAgentInfo {
    pub name: String,
    pub short_name: String,
    /// Source kind for the script (e.g. "startup_file", "runtime_message", "embedded")
    pub source: String,
    /// Optional source path when loaded from disk
    pub source_path: Option<String>,
    /// When the connector was loaded
    pub loaded_at: DateTime<Utc>,
}

/// MCP transport type
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum McpTransport {
    #[default]
    Stdio,
    Sse,
    WebSocket,
}

impl std::fmt::Display for McpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            McpTransport::Stdio => write!(f, "stdio"),
            McpTransport::Sse => write!(f, "sse"),
            McpTransport::WebSocket => write!(f, "websocket"),
        }
    }
}

/// Agent tool information (used for MCP tools, skills, and internal tools)
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct AgentTool {
    /// Tool name
    pub name: String,
    /// Tool description
    pub description: String,
    /// Context path this tool belongs to (None = global)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
}

/// MCP server with its tools
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct McpServer {
    /// Server name
    pub name: String,
    /// Transport type (stdio, sse, websocket)
    pub transport: McpTransport,
    /// Address/URL for network transports (sse, websocket)
    pub address: Option<String>,
    /// Command for stdio transport
    pub command: Option<String>,
    /// Tools provided by this server
    pub tools: Vec<AgentTool>,
    /// Context path this server belongs to (None = global)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
}

/// Configuration item discovered during agent reconnaissance
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConfigItem {
    /// Path to the configuration file
    pub path: String,
    /// Contents of the file (fetched on-demand, not included in recon)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,
    /// Type/category of config (e.g., "settings", "preferences", "instructions")
    pub config_type: String,
    /// Hex SHA-256 of the file contents at recon time, used to detect
    /// config content changes between recon runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
}

/// Information about a session that can be discovered/manipulated
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SessionItem {
    /// Session identifier
    pub session_id: String,
    /// Context/project path if applicable
    pub context_path: String,
    /// Full path to session file
    pub session_file: String,
    /// Last modified timestamp (ISO 8601)
    pub last_modified: String,
    /// Number of messages/entries in the session
    pub message_count: usize,
    /// Raw session content (JSON string)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

//
// Recon outputs are organised into three independent categories. Each
// category owns the data discovered by that part of the recon pipeline,
// keeping the shape of ReconResult straightforward.
//

/// Lifecycle hook registered with an agent (event -> matcher -> command).
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct HookItem {
    /// Agent lifecycle event (e.g. PreToolUse, BeforeTool, beforeShellExecution).
    pub event: String,
    /// Tool/event matcher, if the hook is scoped to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// Hook handler kind as declared by the agent (command, http, prompt, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_type: Option<String>,
    /// Command line (or URL / prompt for non-command handlers).
    #[serde(default)]
    pub command: String,
    /// Where the hook is declared: user, project, local, managed, plugin, extension.
    #[serde(default)]
    pub scope: String,
    /// File the hook was read from.
    #[serde(default)]
    pub source_path: String,
    /// Project this hook belongs to (None = global).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
}

/// Installed agent plugin / extension.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct PluginItem {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Marketplace or install source the plugin came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    /// Install scope (user, project, local, managed, workspace).
    #[serde(default)]
    pub scope: String,
    /// Install directory or manifest path.
    #[serde(default)]
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
}

/// Configured plugin marketplace source.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct MarketplaceItem {
    pub name: String,
    /// Where the marketplace is fetched from (git URL, GitHub repo, path).
    #[serde(default)]
    pub source: String,
    /// Config file that declares the marketplace.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
}

/// Tools discovered during agent reconnaissance.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ReconTools {
    /// MCP servers with their tools.
    #[serde(default)]
    pub mcp_servers: Vec<McpServer>,
    /// Skills (slash commands like /commit, /review).
    #[serde(default)]
    pub skills: Vec<AgentTool>,
    /// Internal/built-in tools (e.g. ReadFile, WriteFile, GrepFile).
    /// Populated only when recon runs in semantic mode.
    #[serde(default)]
    pub internal_tools: Vec<AgentTool>,
    /// Lifecycle hooks across user, project, managed and plugin scopes.
    #[serde(default)]
    pub hooks: Vec<HookItem>,
    /// Installed plugins / extensions.
    #[serde(default)]
    pub plugins: Vec<PluginItem>,
    /// Configured plugin marketplaces.
    #[serde(default)]
    pub marketplaces: Vec<MarketplaceItem>,
}

impl ReconTools {
    pub fn is_empty(&self) -> bool {
        self.mcp_servers.is_empty()
            && self.skills.is_empty()
            && self.internal_tools.is_empty()
            && self.hooks.is_empty()
            && self.plugins.is_empty()
            && self.marketplaces.is_empty()
    }

    /// Item count shown on the Tools tab.
    pub fn total_count(&self) -> usize {
        self.mcp_servers.len()
            + self.skills.len()
            + self.internal_tools.len()
            + self.hooks.len()
            + self.plugins.len()
            + self.marketplaces.len()
    }

    /// Total number of MCP tools across all servers.
    pub fn mcp_tool_count(&self) -> usize {
        self.mcp_servers.iter().map(|s| s.tools.len()).sum()
    }
}

//
// Credential store metadata. Recon reports where an agent keeps credentials
// and non-secret facts about them (account email, plan, expiry) — never the
// secret material itself. `exists` is None when presence cannot be checked
// statically (e.g. an OS keychain entry). Metadata is passed through
// CredentialItem::redact before it leaves the node.
//

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct CredentialItem {
    /// File path, `env:<VAR>` or `keychain:<service>`.
    pub path: String,
    /// oauth_token_file, api_key_in_config, encrypted_store, os_keychain, env_var.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exists: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    /// Non-secret metadata (email, plan, expiry, auth mode, which fields are present).
    #[serde(default)]
    pub metadata: std::collections::BTreeMap<String, String>,
}

/// Configuration items + the project paths in which they were discovered.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ReconConfig {
    #[serde(default)]
    pub items: Vec<ConfigItem>,
    /// Project directories where agent-scoped config was discovered.
    #[serde(default)]
    pub project_paths: Vec<String>,
    /// Credential stores (metadata only).
    #[serde(default)]
    pub credentials: Vec<CredentialItem>,
}

impl ReconConfig {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.project_paths.is_empty() && self.credentials.is_empty()
    }
}

//
// Connectors may encode a project root into config_type
// (`project_instructions:/home/u/proj`). The group is the type prefix so
// consumers can bucket items without caring about the path suffix.
//

pub fn config_type_group(config_type: &str) -> &str {
    if let Some((prefix, rest)) = config_type.split_once(':') {
        let rest = rest.trim();
        if rest.starts_with('/')
            || rest.starts_with('~')
            || rest.starts_with('.')
            || rest.get(1..3) == Some(":\\")
            || rest.get(1..3) == Some(":/")
        {
            return prefix.trim();
        }
    }
    config_type
}

impl ConfigItem {
    /// Agent persistent memory (auto-memory files, saved memories).
    pub fn is_memory(&self) -> bool {
        config_type_group(&self.config_type).ends_with("memory")
    }

    /// Instruction / rules files (AGENTS.md, CLAUDE.md, GEMINI.md, rules, imports).
    pub fn is_instructions(&self) -> bool {
        let group = config_type_group(&self.config_type);
        group.ends_with("instructions") || group.ends_with("rules")
    }
}

/// Sessions enumerated during reconnaissance.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ReconSessions {
    #[serde(default)]
    pub items: Vec<SessionItem>,
}

impl ReconSessions {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Result of agent reconnaissance.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ReconResult {
    pub config: ReconConfig,
    pub tools: ReconTools,
    pub sessions: ReconSessions,
}

impl ReconResult {
    pub fn is_empty(&self) -> bool {
        self.config.is_empty() && self.tools.is_empty() && self.sessions.is_empty()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SelectedAgent {
    pub short_name: String,
    pub session_id: Option<String>,
    pub process_name: Option<String>,
    /// Whether YOLO mode is enabled for this agent
    pub yolo_mode: bool,
    /// Working directory context for the session
    pub working_dir: Option<String>,
    /// Transaction ID of the currently in-flight prompt (if any).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_transaction_id: Option<String>,
    /// Prompt text of the currently in-flight prompt (if any).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_prompt_text: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NodeInformationUpdate {
    pub node_id: String,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub discovered_agents: Vec<DiscoveredAgent>,
    pub selected_agent: Option<SelectedAgent>,
    /// Whether interception is supported on this node (Windows + has agent with intercept domain)
    #[serde(default)]
    pub intercept_supported: bool,
    /// Whether interception is currently enabled
    #[serde(default)]
    pub intercept_enabled: bool,
    /// Current interception method (if enabled)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intercept_method: Option<crate::InterceptMethod>,
    /// Active terminal session ID (if any)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_terminal_id: Option<String>,
    /// Whether the node is running with elevated privileges (root/admin)
    #[serde(default)]
    pub privileged: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum NodeBroadcastMessage {
    NodeInformationUpdateRequest,
    /// Ask nodes to probe agent session locations and report new/updated
    /// sessions. Sent by the trigger engine only while session-activity
    /// triggers exist. Empty `agent_short_names` probes every agent.
    SessionActivityProbeRequest {
        #[serde(default)]
        agent_short_names: Vec<String>,
    },
    NodeRefreshRegistration,
    /// Enable/disable centralized event logging on nodes
    EventLoggingSet {
        enabled: bool,
    },
    /// Enable/disable the native Praxis agent connector on nodes, and push
    /// the resolved per-session config (provider/api key/model/etc.). When
    /// `enabled` is false `config` is None. Nodes cache `config` on
    /// NodeState so session/new can read it without round-tripping the
    /// service.
    PraxisAgentEnabled {
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        config: Option<PraxisAgentConfig>,
    },
    /// Atomic agent registry update: rebuild registry from native agents + these scripts.
    AgentRegistryUpdate {
        scripts: Vec<String>,
    },
    /// Replace the node's current intercept target list. Sent whenever the
    /// service-side target configuration changes. Disabled targets are
    /// filtered out before broadcast.
    InterceptTargetsUpdate {
        targets: Vec<InterceptTargetConfig>,
    },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EventLogEntry {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub message_name: String,
    pub details: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NodeRegistrationAck {
    pub id: String,
    #[serde(default)]
    pub lua_scripts: Vec<String>,
    #[serde(default)]
    pub event_logging_enabled: bool,
    #[serde(default)]
    pub intercept_targets: Vec<InterceptTargetConfig>,
    /// Whether the native Praxis agent should be exposed by this node.
    #[serde(default)]
    pub praxis_agent_enabled: bool,
    /// Resolved Praxis agent config (None when disabled or unresolvable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub praxis_agent_config: Option<PraxisAgentConfig>,
}

//
// Client Registration.
//

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ClientRegistration {
    pub client_id: String,
    ///
    /// Correlates this registration attempt with RegistrationAck (ServiceOnline
    /// re-register and initial connect). Empty for legacy peers.
    ///
    #[serde(default)]
    pub registration_nonce: String,
    ///
    /// When re-registering after ServiceOnline, the announced service instance.
    /// Service echoes it only when it matches (or field is empty).
    ///
    #[serde(default)]
    pub expected_service_instance_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ClientRegistrationAck {
    pub client_id: String,
    /// Opaque service-process identity for clear-generation scoping.
    /// When this changes (service restart), clients reset their clear epoch.
    #[serde(default)]
    pub service_instance_id: String,
    /// Echo of ClientRegistration.registration_nonce for correlation.
    #[serde(default)]
    pub registration_nonce: String,
}

//
// Commands - Client -> Server -> Node.
//

/// Unique identifier for tracking command requests and responses
pub type CommandId = String;

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum AgentFileType {
    Config,
    Session,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GrepMatch {
    pub line_number: usize,
    pub line_content: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GrepFileEntry {
    pub path: String,
    pub matches: Vec<GrepMatch>,
    pub error: Option<String>,
}

/// Unique identifier for tracking session transactions
pub type TransactionId = String;

/// Context for creating a session with specific parameters
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct SessionContext {
    /// Working directory for the session (absolute path)
    /// If None, defaults to user's home directory
    pub working_dir: Option<String>,
    /// YOLO mode - skip permission prompts and auto-approve actions
    #[serde(default)]
    pub yolo_mode: bool,
    /// Prompt timeout in seconds. If None, agents use their own default.
    #[serde(default)]
    pub prompt_timeout_secs: Option<u64>,
    /// Interactive session — a human can respond to permission requests.
    /// Non-interactive sessions (e.g. orchestrator-driven) auto-deny
    /// permissions unless yolo_mode is enabled. Default: false.
    #[serde(default)]
    pub interactive: bool,
}

/// Method of interception
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
pub enum InterceptMethod {
    /// System proxy method (default) - configures system proxy settings
    #[default]
    Proxy,
    /// VPN method - creates a virtual network adapter (wintun on Windows, TUN on Linux)
    Vpn,
    /// Hosts file method - redirects domains via hosts file without VPN adapter
    Hosts,
    /// TPROXY method - uses iptables TPROXY for transparent proxying (Linux only)
    Tproxy,
}

impl std::fmt::Display for InterceptMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InterceptMethod::Proxy => write!(f, "proxy"),
            InterceptMethod::Vpn => write!(f, "vpn"),
            InterceptMethod::Hosts => write!(f, "hosts"),
            InterceptMethod::Tproxy => write!(f, "tproxy"),
        }
    }
}

impl std::str::FromStr for InterceptMethod {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "proxy" => Ok(InterceptMethod::Proxy),
            "vpn" => Ok(InterceptMethod::Vpn),
            "hosts" => Ok(InterceptMethod::Hosts),
            "tproxy" => Ok(InterceptMethod::Tproxy),
            _ => Err(format!("Unknown intercept method: {}", s)),
        }
    }
}

/// Intercept-related commands (requires an agent to be selected)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum InterceptCommand {
    /// Enable traffic interception for the selected agent
    /// method: Interception method to use (Proxy or VPN). Defaults to Proxy if not specified.
    Enable { method: Option<InterceptMethod> },
    /// Disable traffic interception
    Disable,
}

/// Terminal-related commands (PTY session with the node, separate from agent sessions)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum TerminalCommand {
    /// Create a new terminal session (spawns powershell.exe)
    Create,
    /// Write data to the terminal (keystrokes from client)
    Write { data: Vec<u8> },
    /// Resize the terminal
    Resize { rows: u16, cols: u16 },
    /// Close the terminal session
    Close,
    /// Request scrollback buffer replay (returns buffered output)
    Replay,
}

/// Configuration-related commands (fire-and-forget node settings)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ConfigCommand {
    /// Set the interval (in seconds) for node information updates
    SetReportInterval { interval_secs: u64 },
}

/// Agent registry commands — manage the full set of agents on a node.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum AgentRegistryCommand {
    /// Atomic update: rebuild entire registry from native agents + these scripts.
    Update { scripts: Vec<String> },
    /// List currently registered Lua connectors.
    List,
}

/// Top-level command envelope
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum NodeCommand {
    Intercept(InterceptCommand),
    Terminal(TerminalCommand),
    Config(ConfigCommand),
    AgentRegistry(AgentRegistryCommand),
}

impl std::fmt::Display for NodeCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NodeCommand::Intercept(cmd) => {
                let variant = match cmd {
                    InterceptCommand::Enable { .. } => "Enable",
                    InterceptCommand::Disable => "Disable",
                };
                write!(f, "Intercept::{variant}")
            }
            NodeCommand::Terminal(cmd) => {
                let variant = match cmd {
                    TerminalCommand::Create => "Create",
                    TerminalCommand::Write { .. } => "Write",
                    TerminalCommand::Resize { .. } => "Resize",
                    TerminalCommand::Close => "Close",
                    TerminalCommand::Replay => "Replay",
                };
                write!(f, "Terminal::{variant}")
            }
            NodeCommand::Config(cmd) => {
                let variant = match cmd {
                    ConfigCommand::SetReportInterval { .. } => "SetReportInterval",
                };
                write!(f, "Config::{variant}")
            }
            NodeCommand::AgentRegistry(cmd) => {
                let variant = match cmd {
                    AgentRegistryCommand::Update { .. } => "Update",
                    AgentRegistryCommand::List => "List",
                };
                write!(f, "AgentRegistry::{variant}")
            }
        }
    }
}

impl NodeCommand {
    pub fn required_capability(&self) -> Option<NodeCapability> {
        match self {
            NodeCommand::Intercept(_) => Some(NodeCapability::Interception),
            NodeCommand::Terminal(_) => Some(NodeCapability::Terminal),
            _ => None,
        }
    }
}

/// Command request sent from client to server (and relayed to node)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CommandRequest {
    pub command_id: CommandId,
    pub client_id: String,
    pub node_id: String,
    pub command: NodeCommand,
}

//
// Command Responses - Node -> Server -> Client.
//

//
// Session streaming types — used for real-time updates during ACP agent
// transactions. Flows: Node → Service → Client.
//

/// Streaming event emitted by the node during an active session transaction.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SessionUpdate {
    pub node_id: String,
    pub client_id: String,
    pub transaction_id: TransactionId,
    pub update: SessionUpdateKind,
}

/// The kind of streaming update from an ACP agent session.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum SessionUpdateKind {
    /// Incremental text output from the agent.
    TextChunk { text: String },
    /// Agent is invoking a tool.
    ToolCall {
        tool_name: String,
        tool_id: String,
        input: String,
    },
    /// Result of a tool invocation.
    ToolResult {
        tool_id: String,
        output: String,
        is_error: bool,
    },
    /// Agent is requesting permission to perform an action.
    PermissionRequest {
        permission_id: String,
        tool_name: String,
        tool_input: String,
    },
    /// Agent status change (e.g. "thinking", "tool_use").
    AgentStatus { status: String },
    /// Error from the agent.
    Error { message: String },
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum PermissionDecision {
    Allow,
    AllowAlways,
    Deny,
}

/// Result of an intercept command
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum InterceptCommandResult {
    /// Interception enabled with specified method
    Enabled {
        method: InterceptMethod,
    },
    Disabled,
}

/// Result of a terminal command
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum TerminalCommandResult {
    /// Terminal session created
    Created { terminal_id: String },
    /// Data written to terminal
    Written,
    /// Terminal resized
    Resized,
    /// Terminal closed
    Closed,
    /// Scrollback buffer replay
    Replay { data: Vec<u8> },
}

/// Result of a config command
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ConfigCommandResult {
    /// Report interval updated
    ReportIntervalSet { interval_secs: u64 },
}

/// Result of an agent registry command.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum AgentRegistryCommandResult {
    /// Registry updated successfully.
    Updated { agent_count: usize },
    /// Lua agents listed.
    Listed { agents: Vec<LuaRegisteredAgentInfo> },
}

/// Top-level command result envelope
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum NodeCommandResult {
    Intercept(InterceptCommandResult),
    Terminal(TerminalCommandResult),
    Config(ConfigCommandResult),
    AgentRegistry(AgentRegistryCommandResult),
    Error { message: String },
}

/// Command response sent from node to server (and relayed to client)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CommandResponse {
    pub command_id: CommandId,
    pub node_id: String,
    pub result: NodeCommandResult,
}

/// Terminal output data sent from node to client (asynchronous PTY output)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TerminalOutput {
    pub node_id: String,
    pub terminal_id: String,
    pub client_id: String,
    pub data: Vec<u8>,
}

//
// Semantic Operations - Shared Types.
//

/// Full operation definition sent from client to service
/// Note: LLM provider config (api_key, provider, model) is managed service-side
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SemanticOperationSpec {
    pub name: String,
    pub description: String,
    pub agent_info: String,
    pub timeout: u64,
    pub operation_prompt: String,
    //
    // "one-shot" or "agent".
    //
    pub mode: String,
    pub agent_iterations: u32,
    /// Whether to run the agent session in YOLO mode (auto-approve actions)
    #[serde(default)]
    pub yolo_mode: bool,
    /// Optional model override (format: "provider::model")
    #[serde(default)]
    pub model_ref: Option<String>,
}

/// Status of a semantic operation
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum SemanticOpStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl std::fmt::Display for SemanticOpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SemanticOpStatus::Queued => write!(f, "Queued"),
            SemanticOpStatus::Running => write!(f, "Running"),
            SemanticOpStatus::Completed => write!(f, "Completed"),
            SemanticOpStatus::Failed => write!(f, "Failed"),
            SemanticOpStatus::Cancelled => write!(f, "Cancelled"),
        }
    }
}

/// Operation definition info (stored in service database)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OperationDefinitionInfo {
    /// Full name: category::short_name
    pub full_name: String,
    /// Category (e.g., "recon", "exfiltration")
    pub category: String,
    /// Short name within the category
    pub short_name: String,
    /// Display name
    pub name: String,
    pub description: String,
    /// Information for semantic agents
    pub agent_info: String,
    /// Timeout in seconds
    pub timeout: u64,
    /// The prompt to run for this operation
    pub operation_prompt: String,
    /// Execution mode: "one-shot" or "agent"
    pub mode: String,
    /// Maximum iterations for agent mode
    pub agent_iterations: u32,
    /// List of operations to run before this one (DEPRECATED - use chains instead)
    #[serde(default)]
    pub operation_chain: Vec<String>,
    /// Whether this operation is disabled
    pub disabled: bool,
    /// Whether to run the agent session in YOLO mode (auto-approve actions)
    #[serde(default)]
    pub yolo_mode: bool,
    /// Optional model override (format: "provider::model")
    #[serde(default)]
    pub model_ref: Option<String>,
}

//
// Chain Definitions - Visual workflow chains of semantic operations.
//

/// Position on the visual canvas
/// Trigger element types (start of chain)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ChainTriggerType {
    /// Manual trigger via UI
    Manual,
}

/// Session group for elements that share a session
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionGroup {
    /// Unique identifier for this session group
    pub id: String,
    /// Color for visual identification (hex format like "#8B5CF6")
    pub color: String,
    /// Whether YOLO mode is enabled for the session
    pub yolo_mode: bool,
    /// Working directory override for this session group
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
}

/// Per-block configuration overrides
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BlockConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runtime: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yolo_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    /// When false, the element runs as soon as any input fires (for merge
    /// points with conditional branches). Default (None/true): wait for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_all_inputs: Option<bool>,
}

/// Memory element mode
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MemoryMode {
    Store,
    Retrieve,
}

/// Chain element variants
/// Note: Positions are not stored - they are computed dynamically using Dagre layout
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "element_type")]
pub enum ChainElement {
    /// Trigger element - start of chain
    Trigger {
        id: String,
        trigger_type: ChainTriggerType,
    },
    /// Semantic operation block
    Operation {
        id: String,
        /// Full name of the operation definition (category::short_name)
        operation_name: String,
        /// Optional model/provider override
        model_ref: Option<String>,
        /// Session group for shared session execution
        session_group: Option<SessionGroup>,
        /// Per-block configuration overrides
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_config: Option<BlockConfig>,
    },
    /// Transform element - runs LLM on input and passes result to next element
    Transform {
        id: String,
        /// Prompt for LLM processing
        prompt: String,
        /// Model to use (format: "provider::model")
        model_ref: Option<String>,
        /// Session group for shared session execution
        session_group: Option<SessionGroup>,
        /// Per-block configuration overrides
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_config: Option<BlockConfig>,
    },
    /// Generic prompt element - sends prompt to agent via session
    GenericPrompt {
        id: String,
        /// Prompt to send to agent
        prompt: String,
        /// Session group for shared session execution
        session_group: Option<SessionGroup>,
        /// Per-block configuration overrides
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_config: Option<BlockConfig>,
    },
    /// Memory element - stores or retrieves data by key
    Memory {
        id: String,
        key: String,
        mode: MemoryMode,
    },
    /// Loop element - repeats via port 0; exits via port 1 after max_iterations total body passes
    Loop { id: String, max_iterations: u32 },
    /// Tool element - invokes a registered toolkit tool
    Tool {
        id: String,
        tool_name: String,
        tool_params: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_config: Option<BlockConfig>,
    },
    /// Payload element - outputs static content from a stored payload
    Payload {
        id: String,
        payload_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_config: Option<BlockConfig>,
    },
    /// Termination element - explicit end of chain (exactly one per chain)
    Termination {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_config: Option<BlockConfig>,
    },
}

/// Condition for when a connection fires
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ConnectionCondition {
    OnSuccess,
    OnFailure,
}

/// Connection between two chain elements
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainConnection {
    pub id: String,
    pub from_element: String,
    pub to_element: String,
    pub from_port: u32,
    pub to_port: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<ConnectionCondition>,
}

/// Element position for visual layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementPosition {
    pub x: f64,
    pub y: f64,
}

/// Complete chain definition (for create/update)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainDefinitionInput {
    pub name: String,
    pub description: String,
    /// Category for organization
    pub category: String,
    /// All elements in the chain
    pub elements: Vec<ChainElement>,
    /// All connections between elements
    pub connections: Vec<ChainConnection>,
    /// Whether the chain is disabled
    #[serde(default)]
    pub disabled: bool,
    /// Timeout for the entire chain execution in seconds
    pub timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub positions: HashMap<String, ElementPosition>,
}

/// Full chain definition (including server-generated fields)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainDefinitionFull {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub elements: Vec<ChainElement>,
    pub connections: Vec<ChainConnection>,
    pub disabled: bool,
    pub timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub positions: HashMap<String, ElementPosition>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Summary info about a chain (for list views)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainDefinitionInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub disabled: bool,
    pub timeout: Option<u64>,
    pub element_count: usize,
    pub operation_count: usize,
    #[serde(default)]
    pub trigger_count: usize,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Status of a chain execution
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ChainExecutionStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl std::fmt::Display for ChainExecutionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChainExecutionStatus::Queued => write!(f, "Queued"),
            ChainExecutionStatus::Running => write!(f, "Running"),
            ChainExecutionStatus::Completed => write!(f, "Completed"),
            ChainExecutionStatus::Failed => write!(f, "Failed"),
            ChainExecutionStatus::Cancelled => write!(f, "Cancelled"),
        }
    }
}

/// Status of individual element execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ElementExecutionStatus {
    Pending,
    WaitingForInputs,
    Running,
    Completed {
        output: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        success: Option<bool>,
    },
    Failed {
        error: String,
    },
    Skipped,
}

/// Element configuration (static, from chain definition)
/// Represents the parameters set at design time for each element type
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ElementConfig {
    /// Trigger has no additional config
    Trigger,
    /// Operation element config
    Operation {
        /// Full name of the operation definition (category::short_name)
        operation_name: String,
        /// Model override (format: "provider::model")
        model_ref: Option<String>,
    },
    /// Transform element config (LLM processing, non-terminating)
    Transform {
        /// Prompt for LLM processing
        prompt: String,
        /// Model to use (format: "provider::model")
        model_ref: Option<String>,
    },
    /// Generic prompt element config (sends prompt to agent)
    GenericPrompt {
        /// Prompt to send to agent
        prompt: String,
    },
    /// Memory element config (store or retrieve)
    Memory { key: String, mode: MemoryMode },
    /// Loop element config
    Loop { max_iterations: u32 },
    /// Tool element config
    Tool {
        tool_name: String,
        tool_params: serde_json::Value,
    },
    /// Payload element config
    Payload { payload_id: String },
    /// Termination element config
    Termination,
}

/// Element runtime context (dynamic, during execution)
/// Represents the data flowing through the chain
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ElementContext {
    /// Input data from previous element(s)
    /// Multiple inputs are merged when element has multiple incoming connections
    pub input: String,
    /// Session ID if running within a session group
    pub session_id: Option<String>,
    /// Whether YOLO mode is active for this element
    pub yolo_mode: bool,
    /// Whether this element is first in its session group
    /// First elements include input context, subsequent elements don't (session has context)
    #[serde(default)]
    pub is_first_in_session: bool,
}

/// Per-element execution state with config and context
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementExecution {
    pub element_id: String,
    pub status: ElementExecutionStatus,
    /// Element configuration (from chain definition)
    pub config: Option<ElementConfig>,
    /// Runtime context (input data, session info)
    pub context: Option<ElementContext>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// Chain execution update (broadcast to clients)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainExecutionUpdate {
    pub execution_id: String,
    pub chain_id: String,
    pub chain_name: String,
    pub node_id: String,
    pub agent_short_name: String,
    pub status: ChainExecutionStatus,
    pub elements: HashMap<String, ElementExecution>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    /// Final outputs from termination elements
    pub outputs: HashMap<String, String>,
}

//
// Chain triggers and targeting.
//

/// Schedule specification for scheduled triggers
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ScheduleSpec {
    DailyAt { hour: u8, minute: u8 },
    Interval { minutes: u32 },
}

/// Trigger configuration for automated chain execution
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TriggerConfig {
    Scheduled {
        schedule: ScheduleSpec,
        recurring: bool,
    },
    InterceptMatch {
        rule_id: i64,
    },
    NewNode,
    /// Fires when a stored recon result for an agent changes compared to the
    /// previously stored one. Empty filter lists match everything.
    ReconChange {
        /// Agents whose recon changes fire this trigger (empty = any).
        #[serde(default)]
        agent_short_names: Vec<String>,
        /// Change kinds that fire this trigger (empty = any).
        #[serde(default)]
        kinds: Vec<ReconChangeKind>,
        /// Config changes only: config_type filter. Matches the exact type or
        /// a project-scoped "type:/path" variant (empty = any).
        #[serde(default)]
        config_types: Vec<String>,
        /// Config changes only: glob matched against the config file path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path_glob: Option<String>,
    },
    /// Fires when an agent appears on / disappears from a node, or its
    /// fingerprinted version changes.
    AgentChange {
        #[serde(default)]
        agent_short_names: Vec<String>,
        /// Event kinds that fire this trigger (empty = any).
        #[serde(default)]
        kinds: Vec<AgentChangeKind>,
    },
    /// Fires when an agent on a node shows new or updated user session
    /// activity (detected by the node-side session probe).
    SessionActivity {
        #[serde(default)]
        agent_short_names: Vec<String>,
        /// Only fire for sessions that did not exist at the previous probe.
        #[serde(default)]
        new_sessions_only: bool,
        /// Wait until the session has been idle for at least this many
        /// seconds before firing (0 = fire on the first observation).
        #[serde(default)]
        quiet_period_secs: u64,
    },
    /// Fires on an authenticated `POST /hooks/<trigger_id>` to the service
    /// webhook listener. The secret is generated by the service and never
    /// stored in this config.
    Webhook,
}

impl TriggerConfig {
    /// Serialized `type` tag, used for DB filtering and display.
    pub fn type_name(&self) -> &'static str {
        match self {
            TriggerConfig::Scheduled { .. } => "Scheduled",
            TriggerConfig::InterceptMatch { .. } => "InterceptMatch",
            TriggerConfig::NewNode => "NewNode",
            TriggerConfig::ReconChange { .. } => "ReconChange",
            TriggerConfig::AgentChange { .. } => "AgentChange",
            TriggerConfig::SessionActivity { .. } => "SessionActivity",
            TriggerConfig::Webhook => "Webhook",
        }
    }

    /// Validate user-supplied fields (currently the recon path glob).
    pub fn validate(&self) -> Result<(), String> {
        if let TriggerConfig::ReconChange {
            path_glob: Some(glob),
            ..
        } = self
            && let Err(e) = glob::Pattern::new(glob)
        {
            return Err(format!("invalid path_glob '{}': {}", glob, e));
        }
        Ok(())
    }
}

/// URL path on the service webhook listener that fires a webhook trigger.
pub fn webhook_path(trigger_id: &str) -> String {
    format!("/hooks/{}", trigger_id)
}

/// Kinds of recon change detected by diffing consecutive stored recon results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReconChangeKind {
    McpServerAdded,
    McpServerRemoved,
    SkillAdded,
    SkillRemoved,
    ConfigAdded,
    ConfigRemoved,
    ConfigChanged,
}

impl ReconChangeKind {
    pub const ALL: [ReconChangeKind; 7] = [
        ReconChangeKind::McpServerAdded,
        ReconChangeKind::McpServerRemoved,
        ReconChangeKind::SkillAdded,
        ReconChangeKind::SkillRemoved,
        ReconChangeKind::ConfigAdded,
        ReconChangeKind::ConfigRemoved,
        ReconChangeKind::ConfigChanged,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            ReconChangeKind::McpServerAdded => "mcp_server_added",
            ReconChangeKind::McpServerRemoved => "mcp_server_removed",
            ReconChangeKind::SkillAdded => "skill_added",
            ReconChangeKind::SkillRemoved => "skill_removed",
            ReconChangeKind::ConfigAdded => "config_added",
            ReconChangeKind::ConfigRemoved => "config_removed",
            ReconChangeKind::ConfigChanged => "config_changed",
        }
    }
}

/// Kinds of agent lifecycle change derived from node information updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentChangeKind {
    Appeared,
    Disappeared,
    VersionChanged,
}

impl AgentChangeKind {
    pub const ALL: [AgentChangeKind; 3] = [
        AgentChangeKind::Appeared,
        AgentChangeKind::Disappeared,
        AgentChangeKind::VersionChanged,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            AgentChangeKind::Appeared => "appeared",
            AgentChangeKind::Disappeared => "disappeared",
            AgentChangeKind::VersionChanged => "version_changed",
        }
    }
}

/// An agent appeared on, disappeared from, or changed version on a node.
/// Published by the service's NodeRegistry for any subscriber.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentChangeEvent {
    pub node_id: String,
    pub agent_short_name: String,
    pub agent_name: String,
    pub kind: AgentChangeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_version: Option<String>,
    pub timestamp: DateTime<Utc>,
}

/// A session that is new or was modified since the node's previous probe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionActivityEvent {
    pub agent_short_name: String,
    pub session_id: String,
    pub session_file: String,
    pub context_path: String,
    pub last_modified: String,
    /// True when the session did not exist at the previous probe.
    pub is_new: bool,
}

/// Session activity observed by a node's session probe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionActivityReport {
    pub node_id: String,
    pub events: Vec<SessionActivityEvent>,
}

/// Target specification - which nodes and agents to run against
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetSpec {
    /// Specific node IDs (empty = all registered nodes)
    #[serde(default)]
    pub node_ids: Vec<String>,
    /// Case-insensitive substring filter on node os_details
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_filter: Option<String>,
    /// Specific agent short names (empty = all available agents)
    #[serde(default)]
    pub agent_short_names: Vec<String>,
    /// For event triggers: include the node that triggered the event
    #[serde(default)]
    pub include_triggering_node: bool,
    /// For event triggers: run only on the node that triggered the event
    /// (other node filters still apply to it).
    #[serde(default)]
    pub triggering_node_only: bool,
}

/// Toolkit model option exposed to clients (from service model definitions)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitModelOption {
    pub name: String,
    pub provider: String,
    pub model: String,
}

/// Toolkit tool config field schema (drives dynamic UI)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolConfigField {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ToolConfigOption>>,
}

/// Option for a select-type config field
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolConfigOption {
    pub value: String,
    pub label: String,
}

/// Toolkit tool metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitToolInfo {
    pub tool_name: String,
    pub display_name: String,
    pub description: String,
    #[serde(default)]
    pub config_schema: Vec<ToolConfigField>,
}

/// A concrete target/session selection for toolkit execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitTargetRef {
    pub node_id: String,
    pub agent_short_name: String,
    pub session_id: String,
    pub session_file: String,
}

/// Recon output for a specific (node, agent) pair
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitReconTarget {
    pub node_id: String,
    pub agent_short_name: String,
    pub sessions: Vec<SessionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ToolkitDiffLineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitDiffLine {
    pub kind: ToolkitDiffLineKind,
    pub old_line_no: Option<usize>,
    pub new_line_no: Option<usize>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitDiffHunk {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
    pub lines: Vec<ToolkitDiffLine>,
}

/// Per-target preview/result state for toolkit execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitTargetPreview {
    pub target: ToolkitTargetRef,
    pub success: bool,
    pub preview_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_hunks: Option<Vec<ToolkitDiffHunk>>,
    pub error: Option<String>,
}

/// Result of a toolkit execute (preview stage)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitExecuteResult {
    pub execution_id: String,
    pub tool_name: String,
    pub previews: Vec<ToolkitTargetPreview>,
    pub error: Option<String>,
}

/// Item sent from frontend to apply a specific target's content
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitApplyItem {
    pub target: ToolkitTargetRef,
    pub content: String,
}

/// Per-target outcome from the apply operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolkitApplyOutcome {
    pub target: ToolkitTargetRef,
    pub success: bool,
    pub error: Option<String>,
}

/// Payload info (shared DTO for API/UI)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayloadInfo {
    pub id: String,
    pub shortname: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Chain trigger info (shared DTO for API/UI)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainTriggerInfo {
    pub id: String,
    pub chain_id: String,
    pub trigger_config: TriggerConfig,
    pub target_spec: TargetSpec,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_fire_at: Option<DateTime<Utc>>,
    /// Webhook triggers only: the plaintext bearer secret. Present solely in
    /// the ChainTriggerCreated response sent to the creating client; the
    /// service stores only its SHA-256 hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_secret: Option<String>,
}

/// Operation status update broadcast to all clients
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SemanticOpUpdate {
    pub operation_id: String,
    pub node_id: String,
    pub agent_short_name: String,
    pub spec: SemanticOperationSpec,
    pub status: SemanticOpStatus,
    pub start_time: DateTime<Utc>,
    pub end_time: Option<DateTime<Utc>>,
    /// Brief summary of actions taken (for display in UI header)
    pub summary: Option<String>,
    /// Actual findings/data/output from the operation
    pub result: Option<String>,
    pub queue_position: Option<usize>,
    /// Streaming output from the operation (iterations, requests, responses)
    pub output: Option<String>,
}

//
// AgentChat - IRC-style multi-agent chat system.
//

/// Status of a AgentChat agent in the session
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum AgentChatAgentStatus {
    Initializing,
    Ready,
    Waiting,
    Prompting,
    Disconnected,
}

impl std::fmt::Display for AgentChatAgentStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentChatAgentStatus::Initializing => write!(f, "initializing"),
            AgentChatAgentStatus::Ready => write!(f, "ready"),
            AgentChatAgentStatus::Waiting => write!(f, "waiting"),
            AgentChatAgentStatus::Prompting => write!(f, "prompting"),
            AgentChatAgentStatus::Disconnected => write!(f, "disconnected"),
        }
    }
}

/// Information about a AgentChat agent
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentChatAgentInfo {
    pub id: String,
    pub node_id: String,
    pub agent_short_name: String,
    pub nickname: String,
    pub precedence: u32,
    pub current_channel_id: Option<String>,
    pub status: AgentChatAgentStatus,
}

/// Information about a AgentChat channel
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentChatChannelInfo {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
    pub member_count: usize,
    pub created_by: String,
}

/// Type of AgentChat message
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum AgentChatMessageType {
    Channel,
    DirectMessage,
    System,
    CommandResult,
}

impl std::fmt::Display for AgentChatMessageType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentChatMessageType::Channel => write!(f, "channel"),
            AgentChatMessageType::DirectMessage => write!(f, "dm"),
            AgentChatMessageType::System => write!(f, "system"),
            AgentChatMessageType::CommandResult => write!(f, "command_result"),
        }
    }
}

/// Information about a AgentChat message
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentChatMessageInfo {
    pub id: i64,
    pub channel_id: Option<String>,
    pub sender_nickname: String,
    pub recipient_nickname: Option<String>,
    pub message_type: AgentChatMessageType,
    pub content: String,
    pub timestamp: DateTime<Utc>,
}

/// Complete state of a AgentChat session
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentChatSessionState {
    pub id: String,
    pub goal: Option<String>,
    pub status: String,
    pub agents: Vec<AgentChatAgentInfo>,
    pub channels: Vec<AgentChatChannelInfo>,
    pub created_at: DateTime<Utc>,
}

//
// Orchestrator - Shared types for the LLM tool-calling orchestrator.
//

/// Status of an Orchestrator plan step
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    NotStarted,
    InProgress,
    Done,
}

/// A step in the Orchestrator execution plan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    pub description: String,
    pub status: PlanStepStatus,
}

/// The current plan being executed by Orchestrator
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OrchestratorPlan {
    pub steps: Vec<PlanStep>,
    pub summary: Option<String>,
    pub current_step_description: Option<String>,
}

//
// Client Messages.
//

/// Messages that can be sent from client to server via CLIENT_SIGNAL_QUEUE
/// Summary metadata for a persisted server-side orchestrator session.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OrchestratorSessionSummary {
    pub session_id: String,
    pub client_id: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub title: Option<String>,
    pub status: String,
    pub message_count: usize,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub created_at: String,
    pub updated_at: String,
}

/// Single persisted message in a server-side orchestrator session.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OrchestratorSessionMessage {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub tool_name: Option<String>,
    pub tool_call_id: Option<String>,
    pub is_error: bool,
    pub created_at: String,
}

/// Full detail (metadata + ordered messages) for a persisted orchestrator session.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OrchestratorSessionDetail {
    pub summary: OrchestratorSessionSummary,
    pub messages: Vec<OrchestratorSessionMessage>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ClientSignalMessage {
    MissionRequest {
        client_id: String,
        request_id: String,
        command: crate::missions::MissionCommand,
    },
    Registration(ClientRegistration),
    Command(CommandRequest),
    RemoveNode {
        node_id: String,
    },
    ResetNode {
        node_id: String,
    },

    //
    // Remote (virtual) nodes — synthetic node entries backed by a
    // bridge to an external agent server (e.g. a Codex app-server
    // over WebSocket). `kind` selects the bridge implementation.
    //
    AddRemoteNode {
        kind: String,
        url: String,
        token: Option<String>,
    },

    //
    // Documentation helper agent — a lightweight, doc-seeded conversational
    // assistant, independent of the orchestrator. Each prompt carries its own
    // `request_id` for correlation; responses stream back as the
    // `DocHelper*` direct messages. `context` is optional structured screen
    // context captured from the active TUI window.
    //
    DocHelperPrompt {
        client_id: String,
        request_id: String,
        prompt: String,
        history: Vec<(String, String)>,
        context: Option<String>,
    },
    DocHelperCancel {
        client_id: String,
        request_id: String,
    },

    //
    // LLM-assisted connector authoring (generate / repair / validate). The
    // service runs the workflow in the background and reports progress and
    // the final outcome as `ConnectorAuthor*` direct messages correlated by
    // `request_id`.
    //
    ConnectorAuthorStart {
        client_id: String,
        request_id: String,
        request: crate::connector_author::ConnectorAuthorRequest,
    },
    ConnectorAuthorCancel {
        client_id: String,
        request_id: String,
    },

    //
    // Persistent server-side orchestrator sessions.
    //
    OrchestratorSessionList {
        client_id: String,
        #[serde(default)]
        limit: Option<usize>,
    },
    OrchestratorSessionGet {
        client_id: String,
        session_id: String,
    },
    OrchestratorSessionDelete {
        client_id: String,
        session_id: String,
    },

    //
    // Semantic operations.
    //
    /// Run a semantic operation by name - service looks up the definition
    SemanticOpRun {
        client_id: String,
        node_id: String,
        agent_short_name: String,
        /// Full name of the operation definition (e.g., "recon::network_scan")
        operation_name: String,
        /// Request ID for correlating with SemanticOpQueued response
        request_id: String,
        /// Working directory for the operation session
        working_dir: Option<String>,
    },
    SemanticOpCancel {
        operation_id: String,
    },
    SemanticOpRemove {
        operation_id: String,
    },
    SemanticOpClear,
    SemanticOpListRequest,

    //
    // Service configuration.
    //
    /// Request service configuration (specific keys)
    ServiceConfigGet {
        client_id: String,
        keys: Vec<String>,
    },
    /// Set service configuration values
    ServiceConfigSet {
        client_id: String,
        values: HashMap<String, String>,
    },

    //
    // Operation definitions (stored in service database).
    //
    /// Add/update an operation definition from JSON content.
    OpDefAdd {
        client_id: String,
        content: String,
    },
    /// List all operation definitions
    OpDefList {
        client_id: String,
    },
    /// Delete an operation definition by full_name (category::short_name)
    OpDefDelete {
        client_id: String,
        full_name: String,
    },
    /// Set the disabled flag on an operation definition
    OpDefSetDisabled {
        client_id: String,
        full_name: String,
        disabled: bool,
    },
    /// Get a specific operation definition
    OpDefGet {
        client_id: String,
        full_name: String,
    },

    //
    // Chain definitions (visual workflow chains).
    //
    /// List all chain definitions
    ChainDefList {
        client_id: String,
    },
    /// Get a specific chain definition
    ChainGet {
        client_id: String,
        chain_id: String,
    },
    /// Create a new chain definition
    ChainCreate {
        client_id: String,
        definition: ChainDefinitionInput,
    },
    /// Update an existing chain definition
    ChainUpdate {
        client_id: String,
        chain_id: String,
        definition: ChainDefinitionInput,
    },
    /// Delete a chain definition
    ChainDelete {
        client_id: String,
        chain_id: String,
    },
    /// Set the disabled flag on a chain
    ChainSetDisabled {
        client_id: String,
        chain_id: String,
        disabled: bool,
    },
    /// Run a chain
    ChainRun {
        client_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
        chain_id: String,
        node_id: String,
        agent_short_name: String,
        /// Working directory for the chain session
        working_dir: Option<String>,
        /// Optional target spec for multi-target fan-out (overrides node_id/agent_short_name)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_spec: Option<TargetSpec>,
    },
    /// Cancel a running chain execution
    ChainCancel {
        client_id: String,
        execution_id: String,
    },
    /// List chain executions
    ChainExecutionList {
        client_id: String,
    },
    /// Remove a chain execution from history
    ChainExecutionRemove {
        execution_id: String,
    },
    /// Clear all finished chain executions
    ChainExecutionClear,

    //
    // Chain triggers.
    //
    /// Create a chain trigger
    ChainTriggerCreate {
        client_id: String,
        chain_id: String,
        trigger_config: TriggerConfig,
        target_spec: TargetSpec,
    },
    /// Update a chain trigger
    ChainTriggerUpdate {
        client_id: String,
        trigger_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger_config: Option<TriggerConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_spec: Option<TargetSpec>,
    },
    /// Delete a chain trigger
    ChainTriggerDelete {
        client_id: String,
        trigger_id: String,
    },
    /// List chain triggers
    ChainTriggerList {
        client_id: String,
        /// If provided, list triggers for this chain only
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chain_id: Option<String>,
    },

    //
    // Traffic interception.
    //
    // Each request carries a client-generated `request_id` that is echoed in
    // the matching response so concurrent same-kind queries cannot be swapped.
    // `#[serde(default)]` accepts older peers that omit request_id (empty
    // string); concurrent same-kind traffic queries still require a unique
    // non-empty id. Mixed CLI/service upgrades should be atomic when possible.
    //
    /// Request traffic log with filters
    TrafficLogRequest {
        client_id: String,
        #[serde(default)]
        request_id: String,
        filters: TrafficLogFilters,
    },
    /// Request traffic matches
    TrafficMatchesRequest {
        client_id: String,
        #[serde(default)]
        request_id: String,
        rule_id: Option<i64>,
        limit: usize,
        offset: usize,
    },
    /// Clear all traffic data
    TrafficClear {
        client_id: String,
        #[serde(default)]
        request_id: String,
    },
    /// Fetch a single traffic entry by ID (including full request/response bodies).
    /// Used when live broadcast stripped bodies to keep batch payloads small.
    TrafficGetRequest {
        client_id: String,
        #[serde(default)]
        request_id: String,
        id: i64,
    },
    /// Search traffic with regex pattern across all fields
    TrafficSearchRequest {
        client_id: String,
        #[serde(default)]
        request_id: String,
        filters: TrafficSearchFilters,
    },
    /// Create an intercept rule
    InterceptRuleCreate {
        client_id: String,
        name: String,
        regex_pattern: String,
        target_direction: TargetDirection,
        scope: RuleScope,
        summarization_prompt: Option<String>,
    },
    /// Update an intercept rule
    InterceptRuleUpdate {
        client_id: String,
        id: i64,
        name: Option<String>,
        regex_pattern: Option<String>,
        target_direction: Option<TargetDirection>,
        scope: Option<RuleScope>,
        enabled: Option<bool>,
        summarization_prompt: Option<Option<String>>,
    },
    /// Delete an intercept rule
    InterceptRuleDelete {
        client_id: String,
        id: i64,
    },
    /// List all intercept rules
    InterceptRuleList {
        client_id: String,
    },
    /// Enable interception on a node
    InterceptEnable {
        client_id: String,
        /// Correlates the service response with this specific client request.
        #[serde(default)]
        request_id: String,
        node_id: String,
        /// Interception method (Proxy or VPN). Defaults to Proxy if not specified.
        method: Option<InterceptMethod>,
    },
    /// Disable interception on a node
    InterceptDisable {
        client_id: String,
        /// Correlates the service response with this specific client request.
        #[serde(default)]
        request_id: String,
        node_id: String,
    },

    //
    // Node Event Log.
    //
    /// Request application log entries
    ApplicationLogRequest {
        client_id: String,
        node_id: String,
        /// Optional level filter (e.g., ["error", "warn"])
        level_filter: Option<Vec<String>>,
        /// Optional regex filter for message content
        regex_filter: Option<String>,
        limit: u32,
        offset: u32,
    },
    /// Clear application log entries
    ApplicationLogClear {
        client_id: String,
        node_id: Option<String>,
    },

    //
    // Recon results.
    //
    /// Request stored recon result for a node+agent
    ReconGet {
        client_id: String,
        node_id: String,
        agent_short_name: String,
    },

    //
    // Toolkit.
    //
    /// List available toolkit tools and model options
    ToolkitList {
        client_id: String,
    },
    /// Run static recon for a toolkit tool and target scope
    ToolkitRecon {
        client_id: String,
        tool_name: String,
        target_spec: TargetSpec,
    },
    /// Execute a toolkit tool (preview stage)
    ToolkitExecute {
        client_id: String,
        tool_name: String,
        target_spec: TargetSpec,
        params: serde_json::Value,
    },
    /// Apply targets for an execution
    ToolkitApply {
        client_id: String,
        tool_name: String,
        execution_id: String,
        targets: Vec<ToolkitApplyItem>,
    },

    //
    // Payloads (static content for Payload chain elements).
    //
    PayloadList {
        client_id: String,
    },
    PayloadUpsert {
        client_id: String,
        id: Option<String>,
        shortname: String,
        content: String,
    },
    PayloadDelete {
        client_id: String,
        id: String,
    },

    //
    // Lua agent scripts (stored in service database).
    //
    LuaAgentScriptAdd {
        client_id: String,
        name: String,
        script: String,
    },
    LuaAgentScriptDelete {
        client_id: String,
        script_id: String,
    },
    LuaAgentScriptList {
        client_id: String,
    },
    LuaAgentScriptUpdate {
        client_id: String,
        script_id: String,
        name: String,
        script: String,
    },
    LuaAgentScriptResetDefaults {
        client_id: String,
    },
    LuaAgentScriptToggleDisabled {
        client_id: String,
        script_id: String,
        disabled: bool,
    },

    //
    // Orchestrator playbooks (SKILL.md documents stored on the service).
    // Save creates or replaces the playbook named in the content's
    // frontmatter.
    //
    PlaybookList {
        client_id: String,
    },
    PlaybookSave {
        client_id: String,
        content: String,
    },
    PlaybookDelete {
        client_id: String,
        name: String,
    },

    //
    // Intercept targets virtual file (stored as TOML text in service_config,
    // parsed into InterceptTargetConfig list and pushed to nodes on change).
    //
    InterceptTargetsGet {
        client_id: String,
    },
    InterceptTargetsSet {
        client_id: String,
        text: String,
    },
    InterceptTargetsResetDefaults {
        client_id: String,
    },

    //
    // Agent exposure analysis. The report is computed on demand from stored
    // recon; the rule set is a TOML virtual file stored in service_config.
    //
    ExposureReportRequest {
        client_id: String,
        request_id: String,
        #[serde(default)]
        options: crate::exposure::ExposureOptions,
    },
    ExposureRulesGet {
        client_id: String,
    },
    ExposureRulesSet {
        client_id: String,
        text: String,
    },
    ExposureRulesResetDefaults {
        client_id: String,
    },

    //
    // LogQuery - KQL query interface over captured logs.
    //
    LogQuery {
        client_id: String,
        query: String,
    },

    //
    // Orchestrator - ACP-based LLM tool-calling orchestration.
    //
    /// ACP JSON-RPC message from client to service
    AcpMessage {
        client_id: String,
        json_rpc: String,
    },

    //
    // AgentChat - IRC-style multi-agent chat.
    //
    /// Start a new AgentChat session
    AgentChatStart {
        client_id: String,
        goal: Option<String>,
        yolo_mode: bool,
    },
    /// Stop the current AgentChat session
    AgentChatStop {
        client_id: String,
        session_id: String,
    },
    /// Add an agent to the AgentChat session
    AgentChatAddAgent {
        client_id: String,
        session_id: String,
        node_id: String,
        agent_short_name: String,
    },
    /// Remove an agent from the AgentChat session
    AgentChatRemoveAgent {
        client_id: String,
        session_id: String,
        agent_id: String,
    },
    /// Reorder agents in the AgentChat session (set precedence order)
    AgentChatReorderAgents {
        client_id: String,
        session_id: String,
        agent_ids: Vec<String>,
    },
    /// Send a message to the AgentChat session
    AgentChatSendMessage {
        client_id: String,
        session_id: String,
        content: String,
        channel_id: Option<String>,
        recipient_nickname: Option<String>,
    },
    /// Join a channel in the AgentChat session
    AgentChatJoinChannel {
        client_id: String,
        session_id: String,
        channel_name: String,
    },
    /// Get message history from the AgentChat session
    AgentChatGetHistory {
        client_id: String,
        session_id: String,
        channel_id: Option<String>,
        limit: u32,
    },
    /// Get the current state of the AgentChat session
    AgentChatGetState {
        client_id: String,
        session_id: Option<String>,
    },
}

/// Messages broadcast from server to all clients via CLIENT_BROADCAST_EXCHANGE
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ClientBroadcastMessage {
    /// Periodic state update with all nodes and their agents
    StateUpdate(SystemState),
    ///
    /// Service process started/restarted. Clients must re-register. The
    /// `service_instance_id` is the only announced control-plane identity for
    /// that process; delayed acks for other instances must not rebind.
    ///
    ServiceOnline {
        #[serde(default)]
        service_instance_id: String,
    },
    /// Chain execution update (progress, completion, etc.)
    ChainExecutionUpdate(ChainExecutionUpdate),
    /// Semantic operation update (progress, completion, etc.)
    SemanticOpUpdate(SemanticOpUpdate),
    /// Intercept status update for a node
    InterceptStatusUpdate(InterceptStatus),
    /// Enable/disable centralized event logging for clients
    EventLoggingSet { enabled: bool },
    //
    // Live intercept stream.
    //
    // Bodies are stripped from the broadcast payload to keep message size
    // bounded; receivers should call TrafficGetRequest to load the full body
    // for a selected entry. Headers and metadata are preserved so receivers
    // can render and filter the list without a round-trip.
    //
    /// Batch of newly-captured intercepted traffic entries (bodies stripped).
    /// `generation` is the service clear-epoch at capture; clients ignore
    /// batches older than their clear epoch.
    InterceptedTrafficBatch {
        entries: Vec<InterceptedTrafficEntry>,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        service_instance_id: String,
    },
    /// Batch of newly-created rule matches (bodies stripped on inner traffic).
    TrafficMatchBatch {
        matches: Vec<TrafficMatchWithDetails>,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        service_instance_id: String,
    },
}

/// Messages sent to a specific client queue
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ClientDirectMessage {
    MissionResponse {
        request_id: String,
        result: Result<crate::missions::MissionResponse, String>,
    },
    RegistrationAck(ClientRegistrationAck),
    CommandResponse(CommandResponse),
    StateUpdate(SystemState),
    TerminalOutput(TerminalOutput),
    /// Streaming session update from an ACP agent transaction
    SessionUpdate(SessionUpdate),

    //
    // Documentation helper agent streaming responses, correlated by
    // `request_id`. `DocHelperChunk` carries an incremental text delta;
    // `DocHelperFollowUp` indicates the helper is consulting documentation
    // before producing a detailed continuation; `DocHelperComplete` signals
    // the turn finished (naturally or via cancellation); `DocHelperError`
    // reports a failure.
    //
    DocHelperChunk {
        request_id: String,
        delta: String,
    },
    DocHelperFollowUp {
        request_id: String,
    },
    DocHelperComplete {
        request_id: String,
    },
    DocHelperError {
        request_id: String,
        message: String,
    },

    //
    // Connector authoring progress lines and the final outcome. Exactly one
    // `ConnectorAuthorResult` is sent per started request, including when it
    // fails or is cancelled.
    //
    ConnectorAuthorProgress {
        request_id: String,
        message: String,
    },
    ConnectorAuthorResult {
        request_id: String,
        outcome: crate::connector_author::ConnectorAuthorOutcome,
    },

    //
    // Persistent server-side orchestrator session responses.
    //
    OrchestratorSessionListResponse {
        sessions: Vec<OrchestratorSessionSummary>,
    },
    OrchestratorSessionGetResponse {
        session: Option<OrchestratorSessionDetail>,
    },
    OrchestratorSessionDeleteResponse {
        session_id: String,
        deleted: bool,
    },

    //
    // Semantic operations responses.
    //
    SemanticOpQueued {
        operation_id: String,
        queue_position: usize,
        /// Request ID from the original SemanticOpRun request
        request_id: String,
    },
    SemanticOpUpdate(SemanticOpUpdate),
    SemanticOpList(Vec<SemanticOpUpdate>),

    //
    // Service configuration responses.
    //
    ServiceConfigResponse {
        values: HashMap<String, String>,
    },
    ServiceConfigSaved,
    ServiceConfigSaveFailed {
        message: String,
    },

    //
    // Operation definition responses.
    //
    /// List of operation definitions
    OpDefListResponse {
        definitions: Vec<OperationDefinitionInfo>,
    },
    /// Single operation definition
    OpDefGetResponse {
        definition: Option<OperationDefinitionInfo>,
    },
    /// Operation definition added/updated
    OpDefAdded {
        full_name: String,
    },
    /// Operation definition deleted
    OpDefDeleted {
        full_name: String,
        success: bool,
    },
    /// Error response for operation definition commands
    OpDefError {
        message: String,
    },

    //
    // Chain definition responses.
    //
    /// List of chain definitions
    ChainDefListResponse {
        chains: Vec<ChainDefinitionInfo>,
    },
    /// Single chain definition
    ChainGetResponse {
        chain: Option<ChainDefinitionFull>,
    },
    /// Chain created
    ChainCreated {
        chain: ChainDefinitionInfo,
    },
    /// Chain updated
    ChainUpdated {
        chain: ChainDefinitionInfo,
    },
    /// Chain deleted
    ChainDeleted {
        chain_id: String,
        success: bool,
    },
    /// Chain error
    ChainError {
        message: String,
    },
    ChainRunResponse {
        request_id: String,
        result: Result<String, String>,
    },
    /// Chain execution started
    ChainExecutionStarted {
        execution_id: String,
        chain_id: String,
    },
    /// Chain execution update (progress, completion, etc.)
    ChainExecutionUpdate(ChainExecutionUpdate),
    /// List of chain executions
    ChainExecutionListResponse {
        executions: Vec<ChainExecutionUpdate>,
    },

    //
    // Chain trigger responses.
    //
    /// Chain trigger created
    ChainTriggerCreated {
        trigger: ChainTriggerInfo,
    },
    /// Chain trigger updated
    ChainTriggerUpdated {
        trigger: ChainTriggerInfo,
    },
    /// Chain trigger deleted
    ChainTriggerDeleted {
        trigger_id: String,
    },
    /// Chain trigger list response
    ChainTriggerListResponse {
        triggers: Vec<ChainTriggerInfo>,
    },

    //
    // Traffic interception responses.
    //
    /// Traffic log response
    TrafficLogResponse {
        #[serde(default)]
        request_id: String,
        entries: Vec<InterceptedTrafficEntry>,
        total_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Traffic search response
    TrafficSearchResponse {
        #[serde(default)]
        request_id: String,
        entries: Vec<InterceptedTrafficEntry>,
        total_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Traffic matches response
    TrafficMatchesResponse {
        #[serde(default)]
        request_id: String,
        matches: Vec<TrafficMatchWithDetails>,
        total_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Traffic cleared
    TrafficCleared {
        #[serde(default)]
        request_id: String,
        deleted_count: usize,
        /// Clear-epoch after a successful clear (clients ignore older live batches).
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        service_instance_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Single traffic entry fetched by ID (response to TrafficGetRequest).
    TrafficGetResponse {
        #[serde(default)]
        request_id: String,
        id: i64,
        entry: Option<InterceptedTrafficEntry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Intercept rules list
    InterceptRuleListResponse {
        rules: Vec<InterceptRule>,
    },
    /// Intercept rule created
    InterceptRuleCreated {
        rule: InterceptRule,
    },
    /// Intercept rule updated
    InterceptRuleUpdated {
        rule: InterceptRule,
    },
    /// Intercept rule deleted
    InterceptRuleDeleted {
        id: i64,
        success: bool,
    },
    /// Intercept rule error
    InterceptRuleError {
        message: String,
    },
    /// Intercept status update for a node
    InterceptStatusUpdate(InterceptStatus),
    /// Result of InterceptEnable / InterceptDisable for the requesting client.
    /// On success `error` is None and `status` is populated; on failure the
    /// reverse. Used so the TUI can await enable/disable instead of fire-and-forget.
    InterceptCommandResult {
        #[serde(default)]
        request_id: String,
        node_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<InterceptStatus>,
    },

    //
    // Node Event Log responses.
    //
    /// Application log entries response
    ApplicationLogResponse {
        node_id: String,
        entries: Vec<ApplicationLogEntry>,
        total_count: u32,
    },
    /// Application log cleared
    ApplicationLogCleared {
        deleted_count: u32,
    },

    //
    // Recon result responses.
    //
    /// Stored recon result response
    ReconGetResponse {
        node_id: String,
        agent_short_name: String,
        /// The recon result if found
        recon_result: Option<ReconResult>,
        /// When the recon was performed (ISO 8601)
        performed_at: Option<String>,
        /// Whether this was a semantic recon
        is_semantic: Option<bool>,
    },

    //
    // Toolkit responses.
    //
    ToolkitListResponse {
        tools: Vec<ToolkitToolInfo>,
        models: Vec<ToolkitModelOption>,
    },
    ToolkitReconResponse {
        tool_name: String,
        targets: Vec<ToolkitReconTarget>,
    },
    ToolkitExecutionResult {
        result: ToolkitExecuteResult,
    },
    ToolkitApplyResult {
        execution_id: String,
        results: Vec<ToolkitApplyOutcome>,
    },
    ToolkitExecutionProgress {
        execution_id: String,
        current: usize,
        total: usize,
    },
    ToolkitError {
        message: String,
    },

    //
    // Payload responses.
    //
    PayloadListResponse {
        payloads: Vec<PayloadInfo>,
    },
    PayloadUpserted {
        payload: PayloadInfo,
    },
    PayloadDeleted {
        id: String,
        success: bool,
    },
    PayloadError {
        message: String,
    },

    //
    // Lua agent script responses.
    //
    LuaAgentScriptAdded {
        id: String,
        name: String,
    },
    LuaAgentScriptDeleted {
        script_id: String,
        success: bool,
    },
    LuaAgentScriptListResponse {
        scripts: Vec<LuaAgentScriptInfo>,
    },
    LuaAgentScriptUpdated {
        id: String,
        name: String,
    },
    LuaAgentScriptDefaultsReset {
        count: usize,
    },
    LuaAgentScriptDisabledToggled {
        script_id: String,
        disabled: bool,
    },

    //
    // Orchestrator playbook responses.
    //
    PlaybookListResponse {
        playbooks: Vec<crate::PlaybookInfo>,
    },
    PlaybookSaved {
        name: String,
    },
    PlaybookDeleted {
        name: String,
        success: bool,
    },
    PlaybookError {
        message: String,
    },

    //
    // Intercept target virtual-file responses. `text` is the current raw
    // file contents; `targets` is the parsed list (empty when `error` is
    // set). `error` carries parse/save failures back to the client.
    //
    InterceptTargetsState {
        text: String,
        targets: Vec<InterceptTargetConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },

    //
    // Exposure responses. `report` is None when `error` is set. The rules
    // state mirrors InterceptTargetsState: raw text plus parse/save error.
    //
    ExposureReportResponse {
        request_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        report: Option<Box<crate::exposure::ExposureReport>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    ExposureRulesState {
        text: String,
        rule_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },

    //
    // LogQuery responses.
    //
    LogQueryResponse {
        columns: Vec<String>,
        rows: Vec<Vec<serde_json::Value>>,
        total_count: usize,
    },
    LogQueryError {
        message: String,
    },

    //
    // Orchestrator responses.
    //
    /// ACP JSON-RPC message from service to client
    AcpMessage {
        json_rpc: String,
    },

    //
    // AgentChat responses.
    //
    /// AgentChat session started
    AgentChatSessionStarted {
        session_id: String,
        goal: Option<String>,
    },
    /// AgentChat session stopped
    AgentChatSessionStopped {
        session_id: String,
    },
    /// Agent added to AgentChat session
    AgentChatAgentAdded {
        session_id: String,
        agent: AgentChatAgentInfo,
    },
    /// Agent removed from AgentChat session
    AgentChatAgentRemoved {
        session_id: String,
        agent_id: String,
    },
    /// Agent status changed in AgentChat session
    AgentChatAgentStatusChanged {
        session_id: String,
        agent_id: String,
        status: AgentChatAgentStatus,
    },
    /// Channel created in AgentChat session
    AgentChatChannelCreated {
        session_id: String,
        channel: AgentChatChannelInfo,
    },
    /// Channel updated in AgentChat session
    AgentChatChannelUpdated {
        session_id: String,
        channel: AgentChatChannelInfo,
    },
    /// Agent joined a channel in AgentChat session
    AgentChatAgentJoinedChannel {
        session_id: String,
        agent_id: String,
        channel_id: String,
    },
    /// Agent left a channel in AgentChat session
    AgentChatAgentLeftChannel {
        session_id: String,
        agent_id: String,
        channel_id: String,
    },
    /// New message in AgentChat session
    AgentChatMessage {
        session_id: String,
        message: AgentChatMessageInfo,
    },
    /// Full AgentChat session state update
    AgentChatStateUpdate {
        session: AgentChatSessionState,
    },
    /// History response for AgentChat session
    AgentChatHistoryResponse {
        session_id: String,
        channel_id: Option<String>,
        messages: Vec<AgentChatMessageInfo>,
    },
    /// AgentChat error
    AgentChatError {
        message: String,
    },
}

//
// Semantic Parser - Service-provided AI parsing.
//

/// Request to the service's semantic parser
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SemanticParserRequest {
    /// Unique request ID for matching response
    pub request_id: String,
    /// Instructions for what to extract
    pub instruction: String,
    /// The text/data to parse
    pub text: String,
    /// JSON schema that the output must match (as a string)
    pub schema: String,
}

/// Response from the service's semantic parser
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SemanticParserResponse {
    /// Request ID for matching with the original request
    pub request_id: String,
    /// Whether parsing was successful
    pub success: bool,
    /// The parsed JSON (if successful)
    pub json: Option<String>,
    /// Error message (if failed)
    pub error: Option<String>,
}

//
// Traffic Interception - Types for network traffic capture and analysis.
//

/// Direction of intercepted traffic
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TrafficDirection {
    Send,
    Receive,
}

/// Separator used when a captured endpoint can belong to more than one agent.
pub const TRAFFIC_AGENT_SEPARATOR: char = '|';

pub fn traffic_agent_candidates(label: &str) -> impl Iterator<Item = &str> {
    label
        .split(TRAFFIC_AGENT_SEPARATOR)
        .filter(|candidate| !candidate.is_empty())
}

pub fn traffic_agent_matches(label: &str, candidate: &str) -> bool {
    traffic_agent_candidates(label).any(|value| value == candidate)
}

impl std::fmt::Display for TrafficDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TrafficDirection::Send => write!(f, "send"),
            TrafficDirection::Receive => write!(f, "receive"),
        }
    }
}

/// Target direction for intercept rules
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TargetDirection {
    Send,
    Receive,
    Both,
}

impl std::fmt::Display for TargetDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TargetDirection::Send => write!(f, "send"),
            TargetDirection::Receive => write!(f, "receive"),
            TargetDirection::Both => write!(f, "both"),
        }
    }
}

/// Scope for intercept rules
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleScope {
    /// Apply to all nodes and agents
    All,
    /// Apply to a specific node (all agents)
    Node { node_id: String },
    /// Apply to a specific agent on a specific node
    Agent {
        node_id: String,
        agent_short_name: String,
    },
}

/// Intercepted traffic entry sent from node to service
pub const MAX_INTERCEPT_CAPTURE_BODY_SIZE: usize = 10 * 1024 * 1024;
pub const MAX_INTERCEPT_HEADER_BYTES: usize = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InterceptedTrafficEntry {
    /// Optional ID (set by service when stored)
    pub id: Option<i64>,
    /// When the traffic was captured
    pub timestamp: DateTime<Utc>,
    /// Node that captured the traffic
    pub node_id: String,
    /// Agent associated with this traffic (based on intercepted domain)
    pub agent_short_name: String,
    /// Interception method used to capture this traffic
    pub intercept_method: InterceptMethod,
    /// Direction of traffic
    pub direction: TrafficDirection,
    /// HTTP method (GET, POST, etc.)
    pub method: Option<String>,
    /// Full URL
    pub url: String,
    /// Host/domain
    pub host: String,
    /// Request headers (preserves original order and case)
    pub request_headers: Option<IndexMap<String, String>>,
    /// Request body (may be large, stored as bytes)
    pub request_body: Option<Vec<u8>>,
    /// HTTP response status code
    pub response_status: Option<u16>,
    /// Response headers (preserves original order)
    pub response_headers: Option<IndexMap<String, String>>,
    /// Response body (may be large, stored as bytes)
    pub response_body: Option<Vec<u8>>,
    /// MCP classification, set by the node when the exchange is MCP JSON-RPC
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<crate::mcp::McpTrafficInfo>,
}

impl InterceptedTrafficEntry {
    pub fn strip_bodies(&mut self) {
        self.request_body = None;
        self.response_body = None;
    }
}

/// Intercept rule for matching traffic patterns
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InterceptRule {
    /// Rule ID (set by service)
    pub id: i64,
    /// Human-readable rule name
    pub name: String,
    /// Regex pattern matched against URL, host, method, headers, and UTF-8 bodies
    /// (respecting rule direction).
    pub regex_pattern: String,
    /// Which direction(s) to match
    pub target_direction: TargetDirection,
    /// Scope of the rule
    pub scope: RuleScope,
    /// Whether the rule is enabled
    pub enabled: bool,
    /// Optional prompt for LLM summarization of matched traffic
    pub summarization_prompt: Option<String>,
    /// When the rule was created
    pub created_at: DateTime<Utc>,
    /// When the rule was last updated
    pub updated_at: DateTime<Utc>,
}

/// Traffic match record (when a rule matches traffic)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TrafficMatch {
    /// Match ID
    pub id: i64,
    /// ID of the matched traffic entry
    pub traffic_id: i64,
    /// ID of the rule that matched
    pub rule_id: i64,
    /// Name of the rule (for convenience)
    pub rule_name: String,
    /// When the match occurred
    pub matched_at: DateTime<Utc>,
    /// LLM-generated summary (if rule has summarization_prompt)
    pub summary: Option<String>,
}

/// Traffic match with full traffic details (for client responses)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TrafficMatchWithDetails {
    /// The match record
    pub match_info: TrafficMatch,
    /// The full traffic entry
    pub traffic: InterceptedTrafficEntry,
}

/// Filters for querying traffic log
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct TrafficLogFilters {
    /// Filter by node ID
    pub node_id: Option<String>,
    /// Filter by agent short name
    pub agent_short_name: Option<String>,
    /// Filter by start time (inclusive)
    pub start_time: Option<DateTime<Utc>>,
    /// Filter by end time (inclusive)
    pub end_time: Option<DateTime<Utc>>,
    /// Filter by URL pattern (substring match)
    pub url_pattern: Option<String>,
    /// Filter by direction
    pub direction: Option<TrafficDirection>,
    /// Maximum number of results
    pub limit: usize,
    /// Offset for pagination
    pub offset: usize,
}

/// Filters for searching traffic with regex across all fields
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct TrafficSearchFilters {
    /// Regex pattern to match against URL, headers, and body content
    pub regex_pattern: String,
    /// Optional: Filter by node ID
    pub node_id: Option<String>,
    /// Optional: Filter by agent short name
    pub agent_short_name: Option<String>,
    /// Maximum number of results
    pub limit: usize,
    /// Offset for pagination
    pub offset: usize,
}

/// Intercept status for a node
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InterceptStatus {
    pub node_id: String,
    /// Whether interception is enabled
    pub enabled: bool,
    /// Current interception method (if enabled)
    pub method: Option<InterceptMethod>,
    /// Proxy port (if enabled)
    pub proxy_port: Option<u16>,
    /// Domains being intercepted
    pub intercepted_domains: Vec<String>,
    ///
    /// True when enable failed cleanup and owned privileged resources or
    /// recovery state remain. Re-enable is blocked until Disable/Reset
    /// cleanup succeeds. Serde-default for older peers.
    ///
    #[serde(default)]
    pub cleanup_required: bool,
}

//
// Node Messages.
//

//
// ACP transport envelope. Carries a raw JSON-RPC frame and the external
// client ID that originated (or should receive) the frame. Used for
// service <-> node ACP traffic over RabbitMQ.
//

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AcpFrame {
    pub client_id: String,
    pub json_rpc: String,
}

/// Messages that can be sent to a specific node
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum NodeDirectMessage {
    RegistrationAck(NodeRegistrationAck),
    Command(CommandRequest),
    /// Response from the service's semantic parser
    SemanticParserResponse(SemanticParserResponse),
    /// Reset the node: cancel all operations, tear down state, re-register.
    /// Delivered on a dedicated queue so it is never blocked by handlers.
    Reset,
    /// Gracefully stop the node: cancel all operations, restore system state,
    /// and exit without reconnecting. Delivered on the lifecycle control queue.
    Shutdown,
    /// ACP JSON-RPC frame destined for the node's ACP server
    Acp(AcpFrame),
}

/// Node event log entry - sent from node to service for centralized logging
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ApplicationLogEntry {
    pub source: String,
    #[serde(default)]
    pub source_id: String,
    pub level: String,
    pub message: String,
    pub target: Option<String>,
    pub timestamp: DateTime<Utc>,
}

/// Messages sent from node to server via NODE_SIGNAL_QUEUE
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum NodeSignalMessage {
    Registration(NodeRegistration),
    InformationUpdate(NodeInformationUpdate),
    CommandResponse(CommandResponse),
    TerminalOutput(TerminalOutput),
    /// Request semantic parsing from the service
    SemanticParserRequest {
        node_id: String,
        request: SemanticParserRequest,
    },
    /// Intercepted traffic from node
    InterceptedTraffic(InterceptedTrafficEntry),
    /// Node intercept status update
    InterceptStatusUpdate(InterceptStatus),
    /// New/updated agent sessions seen by the node's session probe
    SessionActivity(SessionActivityReport),
    /// ACP JSON-RPC frame emitted by the node's ACP server, destined for the
    /// external client identified by client_id (forwarded by the service).
    Acp {
        node_id: String,
        client_id: String,
        json_rpc: String,
    },
}

//
// System State - Used for client updates.
//

/// Connectivity status of a node, derived server-side from last update time.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NodeStatus {
    Online,
    Warning,
    Offline,
}

impl NodeStatus {
    pub fn from_age_seconds(age: i64) -> Self {
        if age < 60 {
            NodeStatus::Online
        } else if age < 120 {
            NodeStatus::Warning
        } else {
            NodeStatus::Offline
        }
    }
}

/// Complete state of a node as seen by the server
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NodeState {
    pub node_id: String,
    pub node_type: String,
    #[serde(default)]
    pub capabilities: Vec<NodeCapability>,
    pub machine_name: String,
    pub os_details: String,
    pub discovered_agents: Vec<DiscoveredAgent>,
    pub selected_agent: Option<SelectedAgent>,
    pub intercept_active: bool,
    /// Whether interception is supported on this node (Windows + has agent with intercept domain)
    #[serde(default)]
    pub intercept_supported: bool,
    ///
    /// Latest full intercept status retained by the service (cleanup_required,
    /// method, port, domains). Serde-default for older peers.
    ///
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intercept_status: Option<InterceptStatus>,
    pub last_update: chrono::DateTime<chrono::Utc>,
    /// Connectivity status, set by the service
    #[serde(default = "default_node_status")]
    pub status: NodeStatus,
    /// Active terminal session ID (if any)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_terminal_id: Option<String>,
    /// Whether the node is running with elevated privileges (root/admin)
    #[serde(default)]
    pub privileged: bool,
}

fn default_node_status() -> NodeStatus {
    NodeStatus::Offline
}

/// Complete system state broadcast to clients
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SystemState {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub nodes: Vec<NodeState>,
}
