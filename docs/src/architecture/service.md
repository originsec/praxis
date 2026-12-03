# Service Architecture

The service is the central backend that coordinates nodes, manages data, and
orchestrates operations. It is the only component that talks to nodes —
clients (the TUI and external ACP tools) always reach nodes through the
service's ACP server and proxy layer.

## Overview

```diagram
┌──────────────────────────────────────────────────────────────┐
│                           Service                            │
│                                                              │
│  ┌────────────────┐  ┌────────────────┐  ┌────────────────┐  │
│  │  Node Tracker  │  │  Semantic Ops  │  │     Chain      │  │
│  │                │  │    Manager     │  │    Executor    │  │
│  │  node_1 ─────┐ │  │                │  │                │  │
│  │  node_2 ─────┤ │  │  queue ─────┐  │  │  workflow ──┐  │  │
│  │  node_3 ─────┘ │  │  executor ──┘  │  │  steps ─────┘  │  │
│  └────────────────┘  └────────────────┘  └────────────────┘  │
│                                                              │
│  ┌────────────────┐  ┌────────────────┐  ┌────────────────┐  │
│  │   Trigger      │  │   LLM Client   │  │    Message     │  │
│  │   Engine       │  │                │  │   Processor    │  │
│  │  scheduler ────│  │  providers ────│  │                │  │
│  └────────────────┘  └────────────────┘  └────────────────┘  │
│                                                              │
│  ┌────────────────┐                                          │
│  │    Database    │                                          │
│  │  SQLite/PG ────│                                          │
│  └────────────────┘                                          │
│                                                              │
│                         RabbitMQ                             │
└─────────────────────────────┬────────────────────────────────┘
                              │
                              │
                        Nodes and Clients
```

## ACP server and node proxy

The service hosts an **ACP server** (`service/src/acp_server.rs`) that
external clients speak to. When a client frame carries
`_meta.praxis.nodeId` or names a `session_id` the service has mapped to a
node, the `AcpNodeProxy`
(`service/src/acp_node_proxy.rs`) forwards the frame over RabbitMQ to the
target node's ACP server. Responses and `session/update` notifications
flow back the same way.

The service's internal orchestrator subsystems (e.g. `tools`,
`semantic_ops`, `claude_bridge`) also drive nodes through this same proxy,
using `AcpNodeProxy::request` / `request_collecting_text`. Internal
callers get a `svc_*` pseudo-client-id so their responses are completed
in-process instead of being delivered to any external client queue.

## Node Tracking

The service maintains state for all connected nodes:

```rust
struct NodeState {
    node_id: String,
    node_type: String,
    capabilities: Vec<NodeCapability>,
    machine_name: String,
    os_details: String,
    discovered_agents: Vec<DiscoveredAgent>,
    selected_agent: Option<SelectedAgent>,
    intercept_active: bool,
    intercept_supported: bool,
    intercept_status: Option<InterceptStatus>,
    last_update: DateTime<Utc>,
    status: NodeStatus,
    active_terminal_id: Option<String>,
    privileged: bool,
}
```

### Registration

When a node registers:
1. Node info stored/updated
2. Agent list recorded
3. Acknowledgment sent with node-specific queue name
4. Node subscribes to broadcast exchange
5. Service broadcasts current `application_logs_enabled` state to nodes and clients

### Health Monitoring

Nodes send periodic updates. If a node goes silent:
- Marked as potentially offline
- Can be manually removed from UI
- Automatic cleanup after timeout

## Semantic Operations Manager

Handles execution of semantic operations through agents:

### Operation Queue

Operations are queued per node:
- One operation runs at a time per node
- FIFO ordering
- Can cancel queued or running operations

### Execution Modes

**One-Shot Mode:**
1. Operation prompt sent directly to agent session
2. Agent executes and responds
3. Response captured and returned

**Agent Mode:**
1. Operation sent to orchestrator LLM with system prompt
2. Orchestrator determines action using `session_prompt` tool
3. Action executed via agent
4. Result returned to orchestrator
5. Repeat until complete or max iterations

### System Prompts

Agent mode uses system prompts embedded at build time:

| Prompt | Location | Purpose |
|--------|----------|---------|
| Semantic Op Agent | `service/src/prompts/semantic_op_agent.prompt` | Orchestrator behavior |
| Tool Calling | `common/src/prompts/tool_calling.prompt` | Legacy text tool-call format for semantic agents and explicit chat compatibility mode |
| Task Completion | `common/src/prompts/task_completion.prompt` | Completion signal format |

These prompts are compiled into the binary using `include_str!` and cannot be modified at runtime. The interactive Orchestrator and durable missions send native tool schemas through `common::ai`; the Orchestrator appends the legacy tool-format prompt only when `llm_orchestrator_native_tools=false`. Native calls preserve provider call IDs and signed assistant history. The shared inference engine provides context compaction and cancellable network waits. Embedded prompts provide a consistent baseline but do not by themselves prevent prompt injection.

### Model Override

Operations can specify a different LLM model than the default. The manager resolves the model reference and uses the appropriate provider.

## Chain Executor

Executes multi-step workflows:

### Chain Structure

```diagram
Trigger → Element → Element → ... → Termination
             │
             └── Transform/Operation/Prompt
```

### Execution Flow

1. Chain triggered (manual, scheduled, or event-driven)
2. Target spec resolved into concrete node/agent pairs
3. For multi-target specs, the executor performs a fan-out (one execution per target)
4. Elements executed in order following connections
5. Output from each element passed to next
6. Session groups maintain shared context
7. Termination collects final output

### Session Groups

Elements in the same session group share an agent session:
- Maintains conversation context
- Allows multi-turn interactions
- YOLO mode can be set per group

### Target Resolution

When a chain runs with a `TargetSpec` (from a trigger or advanced targeting), the targeting module resolves it into concrete `(node_id, agent_short_name)` pairs:

1. List all registered nodes
2. Filter by `node_ids` if non-empty
3. Filter by `os_filter` (case-insensitive substring on OS details)
4. If `include_triggering_node` is set, ensure the triggering node passes the filter
5. For each surviving node, filter discovered agents by `agent_short_names`
6. Skip agents that are not currently available
7. Return the flattened list of resolved targets

Each resolved target gets its own independent chain execution.

## Trigger Engine

The trigger engine automates chain execution based on configured triggers. It is initialized at service startup and runs for the lifetime of the service.

### Trigger Types

```rust
enum TriggerConfig {
    Scheduled { schedule: ScheduleSpec, recurring: bool },
    InterceptMatch { rule_id: i64 },
    NewNode,
    ReconChange { agent_short_names, kinds: Vec<ReconChangeKind>, config_types, path_glob },
    AgentChange { agent_short_names, kinds: Vec<AgentChangeKind> },
    SessionActivity { agent_short_names, new_sessions_only: bool, quiet_period_secs: u64 },
    Webhook,
}

enum ScheduleSpec {
    DailyAt { hour: u8, minute: u8 },
    Interval { minutes: u32 },
}
```

### Scheduler Loop

The engine runs a polling loop that checks for due scheduled triggers every 30 seconds. The same tick flushes session-activity observations whose quiet period has elapsed and, while any session-activity trigger is enabled, broadcasts `SessionActivityProbeRequest` to nodes. It also accepts refresh signals (via `Notify`) so that CRUD operations on triggers cause an immediate re-check.

For each due trigger:
1. Load the associated chain definition
2. Resolve the target spec against the current node registry
3. Execute the chain via `execute_fan_out` for each resolved target
4. Mark the trigger as fired (update `last_fired_at`, recompute `next_fire_at`)
5. If the trigger is non-recurring, disable it after firing

### Event-Driven Triggers

Event triggers fire outside the polling loop, in direct response to events:

**InterceptMatch** - When intercepted traffic matches an intercept rule, the node dispatch handler calls `fire_intercept_match_triggers()`. The engine looks up all enabled InterceptMatch triggers whose `rule_id` matches, applies a 60-second debounce per trigger, and fires matching chains.

**NewNode** - When a node registers, the node dispatch handler spawns a delayed task (10 seconds to allow agent discovery) that calls `fire_new_node_triggers()`. The engine fires all enabled NewNode triggers with the registering node ID as the triggering node.

**ReconChange** - `AcpNodeProxy` reads the previously stored recon result before persisting a new `_praxis/recon` response, diffs the two (`recon_diff::diff_recon`: MCP servers, skills, config files by path and content hash) and, if anything changed, calls `fire_recon_change_triggers()` in a background task.

**AgentChange** - `NodeRegistry::update_node_info` keeps the last available-agent list per node (outside the registration record, so it survives re-registration) and publishes an `AgentChangeEvent` (appeared / disappeared / version_changed) on a `tokio::sync::broadcast` channel for every difference. Any service component can call `NodeRegistry::subscribe_agent_events()`; the trigger engine is one subscriber.

**SessionActivity** - Nodes answer `SessionActivityProbeRequest` with a `NodeSignalMessage::SessionActivity` report listing sessions that are new or modified since their previous probe; `handle_session_activity()` fires immediately or parks the session until its quiet period elapses.

**Webhook** - `webhook::WebhookServerManager` runs an axum listener (disabled by default) for `POST /hooks/{trigger_id}`. It verifies the bearer token against the stored SHA-256 hash in constant time, caps bodies at 64 KiB, rate-limits each trigger to one call per 5 seconds and fires the chain in the background (`202 Accepted`).

Recon-change, agent-change and session-activity firings are debounced for 60 seconds per (trigger, node, agent or session). Event context is passed to the chain as the Trigger element's output (pretty-printed JSON for the new types), so the first block receives it as input.

### Trigger Storage

Triggers are stored in the `chain_triggers` database table with JSON-serialized `trigger_config` and `target_spec` columns. The engine queries this table for due triggers and event-based triggers, and updates it after firing.

## Durable Missions

The mission manager owns background Orchestrator workers independently of client
connections. Each mission persists its objective, budget, model history and
structured checkpoint in `missions`. Compare-and-swap revisions reject stale
writers. The append-only `mission_events` journal records steering, dispatch,
results, usage and verification; per-mission ordering supports cursor-based
watching and steering delivery on SQLite and PostgreSQL.

Workers reserve model budgets before inference and record tool intent before
execution. Startup marks unfinished work interrupted and preserves durable stop
requests. Resumption recovers recorded outcomes and requires operator
reconciliation for dispatched calls with unknown outcomes. Atomic flags interrupt
model and tool waits; child cleanup is bounded. See [Durable Missions](../usage/missions.md)
for controls and verification limits.

## Database

The service uses SQLAlchemy-style database abstraction supporting SQLite and PostgreSQL:

### Schema

```sql
-- Configuration
CREATE TABLE service_config (
    key TEXT PRIMARY KEY,
    value TEXT
);

-- Operation definitions
CREATE TABLE operation_definitions (
    id INTEGER PRIMARY KEY,
    full_name TEXT UNIQUE,
    content TEXT,
    created_at TIMESTAMP,
    updated_at TIMESTAMP
);

-- Operation executions
CREATE TABLE operations (
    operation_id TEXT PRIMARY KEY,
    node_id TEXT,
    agent_short_name TEXT,
    operation_spec TEXT,
    status TEXT,
    start_time TIMESTAMP,
    end_time TIMESTAMP,
    output TEXT,
    created_at TIMESTAMP,
    -- ...
);

-- Intercepted traffic
CREATE TABLE intercepted_traffic (
    id INTEGER PRIMARY KEY,
    timestamp TIMESTAMP,
    node_id TEXT,
    agent_short_name TEXT,
    direction TEXT,
    url TEXT,
    request_body BLOB,
    response_body BLOB,
    mcp_method TEXT,  -- set when the node classified the exchange as MCP
    -- ...
);

-- Lua agent scripts
CREATE TABLE lua_agent_scripts (
    id TEXT PRIMARY KEY,
    name TEXT,
    script TEXT,
    created_at TEXT,
    updated_at TEXT
);

-- Chain triggers
CREATE TABLE chain_triggers (
    id TEXT PRIMARY KEY,
    chain_id TEXT NOT NULL,
    trigger_config TEXT NOT NULL,    -- JSON: TriggerConfig
    target_spec TEXT NOT NULL,       -- JSON: TargetSpec
    enabled INTEGER DEFAULT 1,
    last_fired_at TEXT,
    next_fire_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Operation chains, chain executions, etc.
```

### Connection

Default: SQLite at `~/.praxis/operations.db`

For production: PostgreSQL via `PRAXIS_DATABASE_URL`

## LLM Client

Handles communication with LLM providers:

### Supported Providers

- Anthropic (Claude)
- OpenAI (GPT)
- Google (Gemini)
- Groq
- Cerebras
- Mistral
- xAI
- Ollama (local)
- NVIDIA
- MiniMax
- Moonshot AI
- Fireworks AI
- OpenRouter
- Custom (OpenAI-compatible)

### Configuration

Stored in database as key-value pairs:
- `llm.semantic_ops.provider`
- `llm.semantic_ops.model`
- `llm.semantic_ops.api_key`
- (similar for other features)

### Usage

Different features use different LLM assignments:
- **Semantic Operations** - operation orchestration
- **Semantic Parser** - tool discovery during recon
- **Traffic Parser** - traffic summarization

## Message Processing

The service processes messages from multiple queues:

### Node Messages (NodeSignal)

- `Registration` - node startup
- `InformationUpdate` - periodic state update
- `CommandResponse` - response to command
- `TerminalOutput` - terminal session output
- `InterceptedTraffic` - captured traffic
- `InterceptStatusUpdate` - intercept status change
- `Acp` - ACP JSON-RPC frame from the node's ACP server
- `SemanticParserRequest` - parser request from node

### Client Messages (ClientSignal)

- `Registration` - client connection
- `Command` - forward to node
- `SemanticOpRun` - execute operation
- `ChainRun` - execute chain
- `TrafficLogRequest` - query traffic
- Configuration and management requests

### Broadcasts

The service sends broadcasts (fanout exchange) to keep all clients in sync:
- `StateUpdate` - periodic full state
- `ChainExecutionUpdate` - chain progress
- `ServiceOnline` - service restart notification
- `EventLoggingSet` - centralized logging toggle

## Lua Agent Script Management

The service manages Lua agent connector scripts stored in the database. Default scripts from the `agents/` directory are embedded at build time and seeded into the `lua_agent_scripts` table on first startup when the table is empty.

When a node registers, the service includes all Lua scripts in the `NodeRegistrationAck` message sent to the node's direct queue. This avoids a race condition where a fanout broadcast could arrive before the node's exchange consumer is ready.

Scripts can be added, updated, or deleted via the praxis TUI (**Settings** → **Agents** tab). When scripts change, the service broadcasts an `AgentRegistryUpdate` to all connected nodes so they reload the latest scripts.

A "Reset Defaults" operation clears all scripts and re-inserts the embedded defaults.

Agent version information (extracted during fingerprinting) is included in the `DiscoveredAgent` data reported by nodes and displayed in the praxis TUI.

## Claude Bridge

The service can optionally run Claude Bridge listeners that accept inbound connections from Claude Code instances. Each connection creates a virtual node with an active session, allowing Claude to be controlled through Praxis without deploying a full node.

Two protocol versions are supported:

**CCRv1** - WebSocket listener with bidirectional NDJSON. Simpler protocol, fewer requirements on the Claude side.

**CCRv2** - HTTP server with SSE for server-to-client messages and POST for client-to-server messages. Includes epoch-based versioning and heartbeat-based disconnect detection.

Both bridges are managed by dedicated manager structs (`CcrV1Manager`, `CcrV2Manager`) that start and stop based on configuration changes. When enabled, they bind to their configured ports and accept connections. Each connection runs a `BridgeSession` that handles the protocol handshake, registers a virtual node via RabbitMQ, and relays messages between the Claude worker and the Praxis service.

Bridge nodes only support the Session capability. They do not support interception, recon, or terminal access. See [Claude Bridge](../connectors/claude-bridge.md) for protocol details and operator setup.

## Startup Sequence

1. Connect to RabbitMQ
2. Declare queues and broadcast exchanges
3. Load configuration from database
4. Seed default Lua agent scripts (if table is empty)
5. Start message consumers
6. Initialize semantic ops manager
7. Initialize chain executor
8. Initialize trigger engine and start scheduler
9. Start Claude Bridge listeners (if enabled)
10. Request node re-registration (broadcast)
11. Begin processing messages

## Error Handling

The service handles various failure scenarios:

- **Node disconnect**: State preserved, node can reconnect
- **RabbitMQ failure**: Reconnection with backoff
- **LLM errors**: Reported to operation caller
- **Database errors**: Logged, operation may fail

Errors are logged and surfaced to the UI where appropriate.
