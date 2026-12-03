--
-- SQLite Schema for Praxis Database
--

-- Operations table
CREATE TABLE IF NOT EXISTS operations (
    operation_id TEXT PRIMARY KEY,
    node_id TEXT NOT NULL,
    agent_short_name TEXT NOT NULL DEFAULT '',
    operation_spec TEXT NOT NULL,
    status TEXT NOT NULL,
    start_time TEXT NOT NULL,
    end_time TEXT,
    summary TEXT,
    result TEXT,
    queue_position INTEGER,
    created_at TEXT NOT NULL,
    output TEXT,
    chain_execution_id TEXT
);
CREATE INDEX IF NOT EXISTS idx_operations_node_id ON operations(node_id);
CREATE INDEX IF NOT EXISTS idx_operations_status ON operations(status);
CREATE INDEX IF NOT EXISTS idx_operations_created_at ON operations(created_at);

-- Session transactions table
CREATE TABLE IF NOT EXISTS session_transactions (
    transaction_id TEXT PRIMARY KEY,
    node_id TEXT NOT NULL,
    prompt_text TEXT NOT NULL,
    request_sent_at TEXT NOT NULL,
    response_received_at TEXT,
    response_text TEXT,
    status TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_transactions_node_id ON session_transactions(node_id);
CREATE INDEX IF NOT EXISTS idx_transactions_request_sent_at ON session_transactions(request_sent_at);

-- Operation definitions table
CREATE TABLE IF NOT EXISTS operation_definitions (
    full_name TEXT PRIMARY KEY,
    category TEXT NOT NULL,
    short_name TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    agent_info TEXT NOT NULL DEFAULT '',
    timeout INTEGER NOT NULL DEFAULT 60,
    operation_prompt TEXT NOT NULL DEFAULT '',
    mode TEXT NOT NULL DEFAULT 'one-shot',
    agent_iterations INTEGER NOT NULL DEFAULT 5,
    operation_chain TEXT NOT NULL DEFAULT '[]',
    disabled INTEGER NOT NULL DEFAULT 0,
    yolo_mode INTEGER NOT NULL DEFAULT 0,
    model_ref TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_op_defs_category ON operation_definitions(category);

-- Intercepted traffic table
CREATE TABLE IF NOT EXISTS intercepted_traffic (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp TEXT NOT NULL,
    node_id TEXT NOT NULL,
    agent_short_name TEXT NOT NULL,
    intercept_method TEXT NOT NULL DEFAULT 'proxy',
    direction TEXT NOT NULL,
    method TEXT,
    url TEXT NOT NULL,
    host TEXT NOT NULL,
    request_headers TEXT,
    request_body BLOB,
    response_status INTEGER,
    response_headers TEXT,
    response_body BLOB,
    created_at TEXT NOT NULL,
    mcp_method TEXT,
    mcp_name TEXT,
    mcp_protocol_version TEXT,
    mcp_session_id TEXT,
    mcp_jsonrpc_id TEXT,
    mcp_is_error INTEGER
);
CREATE INDEX IF NOT EXISTS idx_traffic_node_id ON intercepted_traffic(node_id);
CREATE INDEX IF NOT EXISTS idx_traffic_agent ON intercepted_traffic(agent_short_name);
CREATE INDEX IF NOT EXISTS idx_traffic_timestamp ON intercepted_traffic(timestamp);
CREATE INDEX IF NOT EXISTS idx_traffic_host ON intercepted_traffic(host);
CREATE INDEX IF NOT EXISTS idx_traffic_created_at ON intercepted_traffic(created_at);

-- Intercept rules table
CREATE TABLE IF NOT EXISTS intercept_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    regex_pattern TEXT NOT NULL,
    target_direction TEXT NOT NULL,
    scope_type TEXT NOT NULL,
    scope_node_id TEXT,
    scope_agent TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    summarization_prompt TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_rules_enabled ON intercept_rules(enabled);

-- Traffic matches table
CREATE TABLE IF NOT EXISTS traffic_matches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    traffic_id INTEGER NOT NULL,
    rule_id INTEGER NOT NULL,
    matched_at TEXT NOT NULL,
    summary TEXT,
    FOREIGN KEY (traffic_id) REFERENCES intercepted_traffic(id) ON DELETE CASCADE,
    FOREIGN KEY (rule_id) REFERENCES intercept_rules(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_matches_traffic ON traffic_matches(traffic_id);
CREATE INDEX IF NOT EXISTS idx_matches_rule ON traffic_matches(rule_id);

-- Operation chains table
CREATE TABLE IF NOT EXISTS operation_chains (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    category TEXT NOT NULL,
    definition TEXT NOT NULL,
    disabled INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_chains_category ON operation_chains(category);
CREATE INDEX IF NOT EXISTS idx_chains_name ON operation_chains(name);

-- Chain executions table
CREATE TABLE IF NOT EXISTS chain_executions (
    execution_id TEXT PRIMARY KEY,
    chain_id TEXT NOT NULL,
    chain_name TEXT NOT NULL,
    node_id TEXT NOT NULL,
    agent_short_name TEXT NOT NULL,
    status TEXT NOT NULL,
    elements TEXT NOT NULL,
    outputs TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_chain_exec_status ON chain_executions(status);
CREATE INDEX IF NOT EXISTS idx_chain_exec_chain_id ON chain_executions(chain_id);
CREATE INDEX IF NOT EXISTS idx_chain_exec_created_at ON chain_executions(created_at);

-- Chain triggers table
CREATE TABLE IF NOT EXISTS chain_triggers (
    id TEXT PRIMARY KEY,
    chain_id TEXT NOT NULL,
    trigger_config TEXT NOT NULL,
    target_spec TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    last_fired_at TEXT,
    next_fire_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    webhook_secret_hash TEXT
);
CREATE INDEX IF NOT EXISTS idx_chain_triggers_chain_id ON chain_triggers(chain_id);
CREATE INDEX IF NOT EXISTS idx_chain_triggers_enabled ON chain_triggers(enabled);
CREATE INDEX IF NOT EXISTS idx_chain_triggers_next_fire ON chain_triggers(next_fire_at);

-- Event log table
CREATE TABLE IF NOT EXISTS event_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    source_id TEXT NOT NULL DEFAULT '',
    level TEXT NOT NULL,
    message TEXT NOT NULL,
    target TEXT,
    timestamp TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_event_log_source ON event_log(source);
CREATE INDEX IF NOT EXISTS idx_event_log_level ON event_log(source, level);
CREATE INDEX IF NOT EXISTS idx_event_log_timestamp ON event_log(timestamp DESC);

-- Recon results table
CREATE TABLE IF NOT EXISTS recon_results (
    id TEXT PRIMARY KEY,
    node_id TEXT NOT NULL,
    agent_short_name TEXT NOT NULL,
    is_semantic INTEGER NOT NULL,
    tools_json TEXT NOT NULL,
    config_json TEXT NOT NULL,
    sessions_json TEXT NOT NULL,
    performed_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_recon_node_agent ON recon_results(node_id, agent_short_name);
CREATE INDEX IF NOT EXISTS idx_recon_performed_at ON recon_results(performed_at DESC);
CREATE UNIQUE INDEX IF NOT EXISTS idx_recon_unique_agent ON recon_results(node_id, agent_short_name);

-- Service configuration table (key-value store)
CREATE TABLE IF NOT EXISTS service_config (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

--
-- AgentChat tables - IRC-style multi-agent chat system.
--

-- AgentChat sessions (one active at a time)
CREATE TABLE IF NOT EXISTS agent_chat_sessions (
    id TEXT PRIMARY KEY,
    goal TEXT,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- AgentChat agents participating in session
CREATE TABLE IF NOT EXISTS agent_chat_agents (
    id TEXT PRIMARY KEY,
    agent_chat_session_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    agent_short_name TEXT NOT NULL,
    nickname TEXT NOT NULL,
    precedence INTEGER NOT NULL,
    current_channel_id TEXT,
    status TEXT NOT NULL,
    agent_session_id TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY (agent_chat_session_id) REFERENCES agent_chat_sessions(id) ON DELETE CASCADE,
    UNIQUE(agent_chat_session_id, node_id)
);
CREATE INDEX IF NOT EXISTS idx_agent_chat_agents_session ON agent_chat_agents(agent_chat_session_id);

-- AgentChat channels
CREATE TABLE IF NOT EXISTS agent_chat_channels (
    id TEXT PRIMARY KEY,
    agent_chat_session_id TEXT NOT NULL,
    name TEXT NOT NULL,
    topic TEXT,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY (agent_chat_session_id) REFERENCES agent_chat_sessions(id) ON DELETE CASCADE,
    UNIQUE(agent_chat_session_id, name)
);

-- AgentChat messages (channel + DM)
CREATE TABLE IF NOT EXISTS agent_chat_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_chat_session_id TEXT NOT NULL,
    channel_id TEXT,
    sender_nickname TEXT NOT NULL,
    recipient_nickname TEXT,
    message_type TEXT NOT NULL,
    content TEXT NOT NULL,
    timestamp TEXT NOT NULL,
    FOREIGN KEY (agent_chat_session_id) REFERENCES agent_chat_sessions(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_agent_chat_messages_channel ON agent_chat_messages(channel_id);
CREATE INDEX IF NOT EXISTS idx_agent_chat_messages_timestamp ON agent_chat_messages(timestamp);

-- Chain memories table (key-value store for chain memory blocks)
CREATE TABLE IF NOT EXISTS chain_memories (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Lua agent scripts (centrally managed by service)
CREATE TABLE IF NOT EXISTS lua_agent_scripts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    script TEXT NOT NULL,
    disabled INTEGER NOT NULL DEFAULT 0,
    is_builtin INTEGER NOT NULL DEFAULT 0,
    version TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Chain payloads table (static content for Payload chain elements)
CREATE TABLE IF NOT EXISTS chain_payloads (
    id TEXT PRIMARY KEY,
    shortname TEXT UNIQUE NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Toolkit actions log (generic, tool-agnostic)
CREATE TABLE IF NOT EXISTS toolkit_actions (
    id TEXT PRIMARY KEY,
    execution_id TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    action TEXT NOT NULL,
    status TEXT NOT NULL,
    node_id TEXT,
    agent_short_name TEXT,
    session_id TEXT,
    details_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_toolkit_actions_execution ON toolkit_actions(execution_id);
CREATE INDEX IF NOT EXISTS idx_toolkit_actions_created_at ON toolkit_actions(created_at DESC);

-- Orchestrator playbooks (Agent Skills SKILL.md documents)
CREATE TABLE IF NOT EXISTS orchestrator_playbooks (
    name TEXT PRIMARY KEY,
    description TEXT NOT NULL,
    content TEXT NOT NULL,
    is_builtin INTEGER NOT NULL DEFAULT 0,
    version TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Orchestrator memory, scoped by engagement
CREATE TABLE IF NOT EXISTS orchestrator_memories (
    id TEXT PRIMARY KEY,
    engagement TEXT NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_orchestrator_memories_title ON orchestrator_memories(engagement, title);
CREATE INDEX IF NOT EXISTS idx_orchestrator_memories_updated ON orchestrator_memories(engagement, updated_at DESC);

-- Exposure analysis cache: Semantic Parser verdicts for capabilities no
-- exposure rule matched (llm:*) and probed agent modifiers (modifiers:*).
CREATE TABLE IF NOT EXISTS exposure_cache (
    cache_key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Persistent server-side orchestrator sessions
CREATE TABLE IF NOT EXISTS orchestrator_sessions (
    session_id TEXT PRIMARY KEY,
    client_id TEXT NOT NULL,
    provider TEXT,
    model TEXT,
    title TEXT,
    prompt_tokens INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_orchestrator_sessions_updated_at ON orchestrator_sessions(updated_at DESC);

CREATE TABLE IF NOT EXISTS orchestrator_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    tool_name TEXT,
    tool_call_id TEXT,
    is_error INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    FOREIGN KEY (session_id) REFERENCES orchestrator_sessions(session_id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_orchestrator_messages_session_id ON orchestrator_messages(session_id, id ASC);
