mod agent_scripts;
mod chain_form;
mod connector_author;
mod exposure;
mod forms;
pub mod help;
mod input;
pub mod intercept;
pub mod log_query;
pub mod missions;
mod mouse;
mod mouse_overlay;
mod nodes;
mod operations;
mod orchestrator;
mod playbooks;
mod popups;
mod settings;

pub use self::chain_form::{
    collect_session_groups, element_issues, input_port_count, output_port_count,
};
pub use self::connector_author::*;
pub use self::exposure::{ExposureOverlay, ExposureTab};
pub use self::forms::*;
pub use self::intercept::InterceptState;
pub use self::log_query::LogQueryState;
pub use self::orchestrator::*;
pub use self::popups::*;
pub use self::settings::*;

use crate::acp::{AcpBridgeHandle, AcpNotification};
use crate::client::Client;
use crate::event::AppEvent;
use chrono::Utc;
use common::{
    ChainTriggerInfo, InterceptRule, NodeState, OrchestratorPlan, REMOTE_NODE_KINDS, SystemState,
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Clone, Copy, PartialEq)]
pub enum Window {
    Orchestrator,
    Missions,
    Nodes,
    Intercept,
    LogQuery,
    Operations,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyCapture {
    Global,
    Help,
    Terminal,
    Recon,
    Confirm,
    Exposure,
    RunOptions,
    NewOp,
    Chain,
    Trigger,
    Model,
    ConnectorAuthor,
    AddRemoteNode,
    Rule,
    SettingsDropdown,
    Popup,
}

impl KeyCapture {
    pub(crate) fn allows_navigation(self) -> bool {
        self == Self::Global
    }

    pub(crate) fn allows_help(self) -> bool {
        self != Self::Help
    }

    pub(crate) fn allows_quit(self) -> bool {
        matches!(self, Self::Global | Self::Terminal)
    }
}

pub struct App {
    pub active_window: Window,
    pub orchestrator: OrchestratorState,
    pub missions: missions::MissionsState,
    pub help: help::HelpState,
    pub nodes: NodesState,
    pub intercept: InterceptState,
    pub log_query: LogQueryState,
    pub operations: OperationsState,
    pub settings: SettingsState,
    pub client: Arc<Client>,
    pub acp: AcpBridgeHandle,
    pub should_quit: bool,
    pub connected: bool,
    pub popup: Option<Popup>,
    pub new_op_form: Option<NewOpForm>,
    pub chain_form: Option<ChainForm>,
    pub run_options: Option<RunOptions>,
    pub trigger_form: Option<TriggerForm>,
    pub add_remote_node_form: Option<AddRemoteNodeForm>,
    pub confirm: Option<ConfirmAction>,
    pub terminal_width: u16,
    pub text_selection: Option<crate::text_selection::TextSelection>,
    pub text_selection_anchor: Option<ratatui::layout::Position>,
    pub text_selection_bounds: Option<Rect>,
    pub text_selection_regions: RefCell<Vec<Rect>>,
    pub rendered_buffer: RefCell<Buffer>,
    pub event_tx: Option<tokio::sync::mpsc::UnboundedSender<crate::event::AppEvent>>,
    pub needs_full_redraw: bool,
    pub terminal_input: Option<crate::event::TerminalInput>,
    pub last_click: Option<(std::time::Instant, u16, u16)>,
    //
    // Hit-test geometry stashed by the chain form renderer so the mouse
    // handler can map clicks to actions without re-deriving the layout.
    //
    pub chain_form_hits: std::cell::RefCell<crate::ui::chain_form::ChainFormHitMap>,
    pub hit_layer: RefCell<crate::ui::hits::HitLayer>,
}

pub struct NodesState {
    pub nodes: Vec<NodeState>,
    pub selected: usize,
    pub split_percent: u16,
    pub split_percent_user_set: bool,
    pub dragging: bool,

    //
    // All live sessions keyed by their client-side local_id (a uuid
    // generated when the SessionChat is created). The server-side ACP
    // sessionId is stored inside SessionChat.session_id once the
    // session/new response arrives.
    //
    pub sessions: HashMap<String, SessionChat>,

    //
    // The session currently foregrounded in the chat view. When None,
    // the user is in the Nodes browse view (possibly with the sessions
    // list overlay open).
    //
    pub active_session_id: Option<String>,

    //
    // Whether the sessions list overlay is visible. Independent of
    // whether a chat is foregrounded — when the list is open it is
    // drawn on top.
    //
    pub sessions_list_open: bool,
    pub sessions_list_selected: usize,

    pub session_options: Option<SessionOptions>,
    pub terminal_opening: bool,
    pub terminal: Option<TerminalState>,
    pub detail_focus: bool,
    pub agent_selected: usize,
    pub recon: Option<ReconOverlay>,
    pub exposure: Option<ExposureOverlay>,
}

pub struct ReconOverlay {
    pub node_id: String,
    pub agent_short_name: String,
    pub recon_result: Option<common::ReconResult>,
    pub performed_at: Option<String>,
    pub is_semantic: bool,
    pub is_loading: bool,
    pub error: Option<String>,
    pub active_tab: ReconTab,
    /// Currently selected tree node (identity, not row index).
    pub selected: Option<ReconNodeId>,
    /// Expanded branch keys for the hierarchical browser.
    pub expanded: HashSet<ReconExpandId>,
    /// Fuzzy substring filter applied to the tree.
    pub filter: String,
    pub filter_focused: bool,
    /// Scroll offset into the visible flattened tree rows.
    pub tree_scroll: u16,
    /// Visible-row index under the mouse (for hover highlight).
    pub hovered_row: Option<usize>,
    pub selected_right_scroll: u16,
    pub right_pane_max_scroll: Cell<u16>,
    pub config_loading: bool,
    pub config_content_error: Option<String>,
    pub session_loading: bool,
    pub session_content_error: Option<String>,
    pub right_pane_focused: bool,
    pub recon_split_percent: u16,
    pub recon_dragging: bool,

    //
    // Transient status line for the Config tab editor flow (^e). Shown
    // in the recon header and auto-clears after a few seconds.
    //
    pub config_edit_status: Option<(String, std::time::Instant)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ReconTab {
    Config,
    Tools,
    Sessions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolsSectionKind {
    Mcp,
    Skills,
    Hooks,
    Plugins,
    Marketplaces,
    Internal,
}

/// Stable identity for a row in the recon tree browser.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ReconNodeId {
    ToolsSection(ToolsSectionKind),
    McpServer(usize),
    McpTool { server: usize, tool: usize },
    Skill(usize),
    Hook(usize),
    Plugin(usize),
    Marketplace(usize),
    Internal(usize),
    ConfigType(String),
    ConfigItem(usize),
    CredentialsGroup,
    Credential(usize),
    SessionProject(String),
    SessionItem(usize),
}

/// Keys for expand/collapse state (subset of branch nodes).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ReconExpandId {
    ToolsSection(ToolsSectionKind),
    McpServer(usize),
    ConfigType(String),
    Credentials,
    SessionProject(String),
}

pub struct TerminalState {
    pub node_id: String,
    pub terminal_id: Option<String>,
    pub parser: vt100::Parser,
    pub scroll_offset: usize,
    pub max_scroll: Cell<usize>,
    pub raw_output: Vec<u8>,
    pub scrollback_cache: RefCell<Option<TerminalScrollbackCache>>,
    pub writer_tx: mpsc::UnboundedSender<TerminalRequest>,
}

pub struct TerminalScrollbackCache {
    pub cols: u16,
    pub tall_rows: u16,
    pub raw_len: usize,
    pub lines: Vec<ratatui::text::Line<'static>>,
}

pub enum TerminalRequest {
    Write(Vec<u8>),
    Resize { rows: u16, cols: u16 },
    Close,
}

pub struct SessionOptions {
    pub node_id: String,
    pub agent_name: String,
    pub working_dirs: Vec<String>,
    pub selected_dir: usize,
    pub yolo: bool,
}

pub struct SessionChat {
    pub local_id: String,
    pub node_id: String,
    pub agent_name: String,
    pub session_id: Option<String>,
    pub active_transaction_id: Option<String>,
    pub created_at: std::time::Instant,
    pub last_activity_at: std::time::Instant,
    pub messages: Vec<ChatMessage>,
    pub input: String,
    pub cursor_pos: usize,
    pub scroll_offset: u16,
    pub max_scroll: Cell<u16>,
    pub is_waiting: bool,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub saved_input: String,
    pub yolo: bool,
    pub working_dir: Option<String>,
    pub streaming_content: String,
    //
    // Typewriter reveal: number of *chars* of `streaming_content`
    // currently visible while `is_waiting`. Reset on new turn.
    //
    pub revealed_chars: usize,
    pub had_tool_call: bool,
    pub agent_status: Option<String>,
    pub pending_permission: Option<PendingPermission>,
    pub tool_calls: Vec<ToolCallEntry>,
}

pub struct PendingPermission {
    pub permission_id: String,
    pub tool_name: String,
    pub tool_input: String,
    //
    // Options offered for this permission. The session key handler
    // picks one by `kind` when the user presses a/l/d.
    //
    pub options: Vec<crate::acp::PermissionOption>,
}

pub struct ToolCallEntry {
    pub tool_name: String,
    pub tool_id: String,
    pub input: String,
    pub output: Option<String>,
    pub is_error: bool,
}

pub enum ChatMessage {
    User(String),
    Agent(String),
    System(String),
    //
    // Completed tool call retained in the transcript so it stays
    // visible across subsequent turns. Live (in-flight) tool calls
    // continue to live in `session.tool_calls` and are rendered
    // separately while is_waiting; once the prompt finishes they're
    // drained into ChatMessage::Tool entries.
    //
    Tool(ToolCallEntry),
}

impl Default for NodesState {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            selected: 0,
            split_percent: crate::ui::list_detail::DEFAULT_SPLIT_PERCENT,
            split_percent_user_set: false,
            dragging: false,
            sessions: HashMap::new(),
            active_session_id: None,
            sessions_list_open: false,
            sessions_list_selected: 0,
            session_options: None,
            terminal_opening: false,
            terminal: None,
            detail_focus: false,
            agent_selected: 0,
            recon: None,
            exposure: None,
        }
    }
}

impl NodesState {
    pub fn active_session(&self) -> Option<&SessionChat> {
        self.active_session_id
            .as_ref()
            .and_then(|id| self.sessions.get(id))
    }

    pub fn active_session_mut(&mut self) -> Option<&mut SessionChat> {
        let id = self.active_session_id.clone()?;
        self.sessions.get_mut(&id)
    }

    //
    // Returns sessions sorted newest-first by creation time. Used by the
    // sessions list overlay and by tab ordering logic.
    //

    pub fn sessions_sorted(&self) -> Vec<&SessionChat> {
        let mut v: Vec<&SessionChat> = self.sessions.values().collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        v
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum OpsTab {
    Executions,
    Library,
    Triggers,
}

pub struct OperationsState {
    pub tab: OpsTab,
    pub op_definitions: Vec<common::OperationDefinitionInfo>,
    pub chain_definitions: Vec<common::ChainDefinitionInfo>,
    pub operations: Vec<common::SemanticOpUpdate>,
    pub chain_executions: Vec<common::ChainExecutionUpdate>,
    pub triggers: Vec<ChainTriggerInfo>,
    pub intercept_rules: Vec<InterceptRule>,
    pub library_selected: usize,
    pub exec_selected: usize,
    pub trigger_selected: usize,
    pub detail_scroll: u16,
    pub detail_focus: bool,
    pub collapsed: CollapsedSections,
    pub split_percent: u16,
    pub dragging: bool,
    pub filter: String,
    pub filter_focused: bool,
    //
    // Last-rendered maximum legal scroll for the execution detail pane.
    // Set by the renderer (accounting for wrap) so the key handler can
    // clamp Down/PageDown before they run past the content.
    //
    pub exec_detail_max_scroll: std::cell::Cell<u16>,
    pub last_live_duration_redraw: std::time::Instant,
}

#[derive(Default)]
pub struct CollapsedSections {
    pub sections: Vec<bool>, // indexed by section order
    pub focused_section: usize,
}

impl CollapsedSections {
    pub fn section_count() -> usize {
        5
    }
}

impl Default for OperationsState {
    fn default() -> Self {
        Self {
            tab: OpsTab::Executions,
            op_definitions: Vec::new(),
            chain_definitions: Vec::new(),
            operations: Vec::new(),
            chain_executions: Vec::new(),
            triggers: Vec::new(),
            intercept_rules: Vec::new(),
            library_selected: 0,
            exec_selected: 0,
            trigger_selected: 0,
            detail_scroll: 0,
            detail_focus: false,
            collapsed: CollapsedSections {
                sections: vec![false; 5],
                focused_section: 0,
            },
            split_percent: 40,
            dragging: false,
            filter: String::new(),
            filter_focused: false,
            exec_detail_max_scroll: std::cell::Cell::new(0),
            last_live_duration_redraw: std::time::Instant::now(),
        }
    }
}

impl App {
    pub fn new(
        client: Arc<Client>,
        rabbitmq_url: String,
        client_id: String,
        event_tx: mpsc::UnboundedSender<AppEvent>,
    ) -> Self {
        let acp = AcpBridgeHandle::start(client.clone(), event_tx.clone());
        Self {
            active_window: Window::Orchestrator,
            orchestrator: OrchestratorState::default(),
            missions: missions::MissionsState::default(),
            help: help::HelpState::default(),
            nodes: NodesState::default(),
            intercept: InterceptState::default(),
            log_query: LogQueryState::default(),
            operations: OperationsState::default(),
            settings: SettingsState {
                rabbitmq_url: rabbitmq_url.clone(),
                client_id: client_id.clone(),
                ..SettingsState::default()
            },
            client,
            acp,
            should_quit: false,
            connected: true,
            popup: None,
            new_op_form: None,
            chain_form: None,
            run_options: None,
            trigger_form: None,
            add_remote_node_form: None,
            confirm: None,
            terminal_width: 0,
            text_selection: None,
            text_selection_anchor: None,
            text_selection_bounds: None,
            text_selection_regions: RefCell::new(Vec::new()),
            rendered_buffer: RefCell::new(Buffer::default()),
            event_tx: Some(event_tx),
            needs_full_redraw: false,
            terminal_input: None,
            last_click: None,
            chain_form_hits: std::cell::RefCell::new(Default::default()),
            hit_layer: RefCell::new(Default::default()),
        }
    }

    fn clamp_scroll(&mut self) {
        if let Some(session) = self.orchestrator.active_session_mut() {
            let max = session.max_scroll.get();
            if session.scroll_offset > max {
                session.scroll_offset = max;
            }
        }
    }

    pub async fn init(&mut self) {
        //
        // Request initial op list so broadcasts can update it.
        //

        let _ = self.client.request_semantic_op_list().await;

        //
        // Load LLM/orchestrator settings up front so the configured
        // model name is visible in the meta row before SessionCreated
        // arrives. Mirrors the lazy load that runs when ^s is pressed.
        //
        self.load_settings().await;
        self.orchestrator.configured_model = self.settings.orchestrator_model.clone();

        //
        // Pre-create the orchestrator session at startup so the first
        // prompt the user types doesn't get dropped while waiting for
        // SessionCreated to arrive. Skip if a stored session is being
        // resumed (it's already seeded).
        //

        let already_have_session = self
            .orchestrator
            .active_session()
            .map(|s| !s.session_id.is_empty())
            .unwrap_or(false);
        if !already_have_session && self.orchestrator.stored.is_none() {
            self.create_new_orchestrator_session().await;
        }
    }

    pub async fn handle_event(&mut self, event: AppEvent) -> bool {
        match event {
            AppEvent::Terminal(Event::Key(key))
                if key.kind == crossterm::event::KeyEventKind::Press =>
            {
                self.handle_key(key).await;
                true
            }
            AppEvent::Terminal(Event::Mouse(mouse)) => {
                self.handle_mouse(mouse).await;
                true
            }
            AppEvent::Terminal(Event::Resize(new_cols, new_rows)) => {
                if let Some(ref mut term) = self.nodes.terminal {
                    //
                    // 8 rows for padding/chrome, 7 cols for padding/inset.
                    //
                    let cols = new_cols.saturating_sub(7);
                    let rows = new_rows.saturating_sub(8);
                    term.parser.screen_mut().set_size(rows, cols);
                    *term.scrollback_cache.borrow_mut() = None;
                    let _ = term.writer_tx.send(TerminalRequest::Resize { rows, cols });
                }
                true
            }
            AppEvent::AcpNotification(notif) => {
                self.handle_acp_notification(notif).await;
                true
            }
            AppEvent::MissionWorkspace { request_id, result } => {
                let requests = self.missions.apply_result(request_id, result);
                self.dispatch_mission_requests(requests);
                self.active_window == Window::Missions
            }
            AppEvent::Terminal(Event::Paste(text))
                if self.active_window == Window::Missions && !self.help.open =>
            {
                let requests = self.missions.paste(&text);
                self.dispatch_mission_requests(requests);
                true
            }
            AppEvent::MissionOutput { watch_id, result } => {
                if watch_id.is_none() || watch_id == self.orchestrator.mission_watch_id {
                    self.push_mission_output(result);
                    true
                } else {
                    false
                }
            }
            AppEvent::DocHelper(event) => self.apply_doc_helper_event(event),
            AppEvent::ConnectorAuthor(event) => self.apply_connector_author_event(event).await,
            AppEvent::SessionListPoll => false,
            AppEvent::OrchestratorRetryRecovery => {
                if self.orchestrator.recovering {
                    self.attempt_orchestrator_recovery().await;
                }
                true
            }
            AppEvent::StateUpdate(state) => {
                let had_no_nodes = self.nodes.nodes.is_empty();
                self.handle_state_update(state);
                self.intercept
                    .sync_status_from_nodes(&self.nodes.nodes);
                //
                // On the first state update (empty → populated), also pull
                // existing sessions from each node. This ensures a fresh
                // CLI picks up any sessions that were kept alive on the
                // node side across client restarts.
                //
                if had_no_nodes && !self.nodes.nodes.is_empty() {
                    self.refresh_node_sessions();
                }
                true
            }
            AppEvent::NodeSessionsRefreshed { entries } => {
                let now = std::time::Instant::now();
                for entry in entries {
                    //
                    // Skip if we already track this exact server session_id.
                    //
                    let already = self
                        .nodes
                        .sessions
                        .values()
                        .any(|s| s.session_id.as_deref() == Some(entry.session_id.as_str()));
                    if already {
                        continue;
                    }
                    let local_id = uuid::Uuid::new_v4().to_string();
                    let chat = SessionChat {
                        local_id: local_id.clone(),
                        node_id: entry.node_id.clone(),
                        agent_name: entry.agent_short_name.clone(),
                        session_id: Some(entry.session_id.clone()),
                        active_transaction_id: None,
                        created_at: now,
                        last_activity_at: now,
                        messages: vec![ChatMessage::System(format!(
                            "Resumed from node (session {}…)",
                            common::short_id(&entry.session_id)
                        ))],
                        input: String::new(),
                        cursor_pos: 0,
                        scroll_offset: 0,
                        max_scroll: Cell::new(0),
                        is_waiting: false,
                        history: Vec::new(),
                        history_index: None,
                        saved_input: String::new(),
                        yolo: false,
                        working_dir: entry.cwd,
                        streaming_content: String::new(),
                        revealed_chars: 0,
                        had_tool_call: false,
                        agent_status: None,
                        pending_permission: None,
                        tool_calls: Vec::new(),
                    };
                    self.nodes.sessions.insert(local_id, chat);
                }
                true
            }
            AppEvent::OperationsRefreshed {
                op_definitions,
                chain_definitions,
                operations,
                chain_executions,
            } => {
                self.operations.op_definitions = op_definitions;
                self.operations.chain_definitions = chain_definitions;
                self.operations.operations = operations;
                self.operations.chain_executions = chain_executions;
                true
            }
            AppEvent::LibraryRefreshed {
                op_definitions,
                chain_definitions,
            } => {
                self.operations.op_definitions = op_definitions;
                self.operations.chain_definitions = chain_definitions;
                true
            }
            AppEvent::ExecutionListsRefreshed {
                operations,
                chain_executions,
                reset_selection,
            } => {
                self.operations.operations = operations;
                self.operations.chain_executions = chain_executions;

                let total = self.sorted_executions().len();
                if total == 0 {
                    self.operations.exec_selected = 0;
                } else if reset_selection {
                    self.operations.exec_selected = 0;
                } else if self.operations.exec_selected >= total {
                    self.operations.exec_selected = total - 1;
                }

                true
            }
            AppEvent::TriggerSaved(result) => {
                match result {
                    Ok(trigger) => {
                        if let Some(secret) = trigger.webhook_secret {
                            let copied = crate::clipboard::copy(&secret);
                            self.confirm = Some(ConfirmAction {
                                message: format!(
                                    "Webhook trigger saved. Secret (shown once{}):\n{}\n\nPOST {} with header\nAuthorization: Bearer <secret>",
                                    if copied { ", copied to clipboard" } else { "" },
                                    secret,
                                    common::webhook_path(&trigger.id),
                                ),
                                action: ConfirmKind::Notice,
                            });
                        }
                    }
                    Err(e) => {
                        self.confirm = Some(ConfirmAction {
                            message: format!("Trigger save failed: {}", e),
                            action: ConfirmKind::Info,
                        });
                    }
                }
                self.refresh_triggers_after(std::time::Duration::ZERO);
                true
            }
            AppEvent::TriggersRefreshed {
                triggers,
                intercept_rules,
            } => {
                self.operations.triggers = triggers;
                self.operations.intercept_rules = intercept_rules;

                let total = self.operations.triggers.len();
                if total == 0 {
                    self.operations.trigger_selected = 0;
                } else if self.operations.trigger_selected >= total {
                    self.operations.trigger_selected = total - 1;
                }

                true
            }
            AppEvent::SessionResponse(result) => {
                use crate::event::SessionResult;
                match result {
                    SessionResult::Created {
                        session_local_id,
                        session_id,
                    } => {
                        if let Some(session) = self.nodes.sessions.get_mut(&session_local_id) {
                            session.session_id = Some(session_id.clone());
                            session.last_activity_at = std::time::Instant::now();
                            session.messages.push(ChatMessage::System(format!(
                                "Session created ({})",
                                common::short_id(&session_id)
                            )));
                        }
                    }
                    SessionResult::Response {
                        session_local_id,
                        transaction_id,
                        text,
                    } => {
                        let Some(session) = self.nodes.sessions.get_mut(&session_local_id) else {
                            return false;
                        };
                        if session.active_transaction_id.as_deref() != Some(transaction_id.as_str())
                        {
                            return false;
                        }

                        //
                        // Use streaming content if we accumulated any,
                        // otherwise use the final response text.
                        //

                        let final_text = if !session.streaming_content.is_empty() {
                            std::mem::take(&mut session.streaming_content)
                        } else {
                            text
                        };

                        //
                        // Drain in-flight tool calls into the persistent
                        // message history so they remain visible across
                        // subsequent turns. Live ones live in
                        // session.tool_calls only while is_waiting; once
                        // the prompt finishes they belong to the
                        // transcript.
                        //
                        for tc in session.tool_calls.drain(..) {
                            session.messages.push(ChatMessage::Tool(tc));
                        }

                        if !final_text.trim().is_empty() {
                            session.messages.push(ChatMessage::Agent(final_text));
                        }
                        session.is_waiting = false;
                        session.active_transaction_id = None;
                        session.scroll_offset = 0;
                        session.agent_status = None;
                        session.pending_permission = None;
                        session.last_activity_at = std::time::Instant::now();
                    }
                    SessionResult::Cancelled {
                        session_local_id,
                        transaction_id,
                    } => {
                        let Some(session) = self.nodes.sessions.get_mut(&session_local_id) else {
                            return false;
                        };
                        if session.active_transaction_id.as_deref() != Some(transaction_id.as_str())
                        {
                            return false;
                        }

                        //
                        // Flush any streamed text before the cancel so
                        // it's preserved in the message history.
                        //

                        for tc in session.tool_calls.drain(..) {
                            session.messages.push(ChatMessage::Tool(tc));
                        }
                        if !session.streaming_content.is_empty() {
                            let partial = std::mem::take(&mut session.streaming_content);
                            session.messages.push(ChatMessage::Agent(partial));
                        }
                        session
                            .messages
                            .push(ChatMessage::System("Cancelled".to_string()));
                        session.is_waiting = false;
                        session.active_transaction_id = None;
                        session.had_tool_call = false;
                        session.agent_status = None;
                        session.pending_permission = None;
                        session.last_activity_at = std::time::Instant::now();
                    }
                    SessionResult::Error {
                        session_local_id,
                        message,
                    } => {
                        if let Some(session) = self.nodes.sessions.get_mut(&session_local_id) {
                            session
                                .messages
                                .push(ChatMessage::System(format!("Error: {}", message)));
                            session.is_waiting = false;
                            session.active_transaction_id = None;
                            session.last_activity_at = std::time::Instant::now();
                        }
                    }
                }
                true
            }
            AppEvent::TerminalCreated {
                node_id,
                terminal_id,
            } => {
                self.nodes.terminal_opening = false;
                let (cols, rows) = Self::terminal_content_size();
                let writer_tx = Self::spawn_terminal_writer(self.client.clone(), node_id.clone());
                let _ = writer_tx.send(TerminalRequest::Resize { rows, cols });
                self.nodes.terminal = Some(TerminalState {
                    node_id,
                    terminal_id: Some(terminal_id),
                    parser: vt100::Parser::new(rows, cols, 0),
                    scroll_offset: 0,
                    max_scroll: Cell::new(usize::MAX),
                    raw_output: Vec::new(),
                    scrollback_cache: RefCell::new(None),
                    writer_tx,
                });
                true
            }
            AppEvent::TerminalCreateFailed(message) => {
                self.nodes.terminal_opening = false;
                if let Some(session) = self.orchestrator.active_session_mut() {
                    session.messages.push(ConversationEntry::Error(message));
                }
                true
            }
            AppEvent::TerminalOutput(output) => {
                if let Some(ref mut term) = self.nodes.terminal {
                    if term.terminal_id.as_deref() == Some(&output.terminal_id) {
                        term.raw_output.extend_from_slice(&output.data);
                        term.parser.process(&output.data);
                        *term.scrollback_cache.borrow_mut() = None;
                    }
                }
                true
            }
            AppEvent::InterceptEntriesAppended {
                generation,
                service_instance_id,
                entries,
            } => {
                self.intercept.push_entries_scoped(
                    Some(service_instance_id.as_str()).filter(|s| !s.is_empty()),
                    generation,
                    entries,
                );
                self.active_window == Window::Intercept
            }
            AppEvent::InterceptMatchesAppended {
                generation,
                service_instance_id,
                matches,
            } => {
                self.intercept.push_matches_scoped(
                    Some(service_instance_id.as_str()).filter(|s| !s.is_empty()),
                    generation,
                    matches,
                );
                self.active_window == Window::Intercept
                    && self.intercept.tab == crate::app::intercept::InterceptTab::Matches
            }
            AppEvent::ServiceInstanceRebind(id) => {
                self.intercept.note_service_instance(&id);
                //
                // note_service_instance marks pages unloaded; reload persistent
                // history when the intercept window is active (or next enter).
                //
                if self.active_window == Window::Intercept {
                    self.enter_intercept().await;
                }
                self.active_window == Window::Intercept
            }
            AppEvent::InterceptClearBoundary {
                service_instance_id,
                generation,
            } => {
                //
                // Late clear success: same gate as clear_intercept_traffic.
                //
                self.intercept
                    .apply_validated_clear_boundary(&service_instance_id, generation);
                self.active_window == Window::Intercept
            }
            AppEvent::InterceptStatusChanged(status) => {
                self.intercept.apply_status(status);
                self.active_window == Window::Intercept
            }
            AppEvent::InterceptBodyFetchEmpty(id) => {
                self.intercept.complete_empty_body_fetch(id);
                self.active_window == Window::Intercept
            }
            AppEvent::InterceptBodyFetchFailed { id, message } => {
                self.intercept.note_body_fetch_failed(id);
                self.intercept.set_error(message);
                true
            }
            AppEvent::InterceptToggleResult {
                node_id,
                enable,
                result,
            } => {
                self.intercept.pending_toggles.remove(&node_id);
                match result {
                    Ok(()) => {
                        let msg = if enable {
                            "Interception enabled"
                        } else {
                            "Interception disabled"
                        };
                        self.intercept.set_status_message(msg);
                    }
                    Err(e) => {
                        self.intercept.set_error(format!("Intercept toggle: {}", e));
                    }
                }
                self.active_window == Window::Intercept
            }
            AppEvent::ExposureReport { seq, result } => {
                self.apply_exposure_report(seq, result);
                self.active_window == Window::Nodes
            }
            AppEvent::ReconGetResponse {
                node_id,
                agent_short_name,
                recon_result,
                performed_at,
                is_semantic,
            } => {
                if let Some(ref mut recon) = self.nodes.recon {
                    if recon.node_id == node_id && recon.agent_short_name == agent_short_name {
                        recon.is_loading = false;
                        if let Some(result) = recon_result {
                            recon.expanded = crate::ui::recon::tree::default_expanded(&result);
                            recon.recon_result = Some(result);
                            recon.performed_at = performed_at;
                            recon.is_semantic = is_semantic.unwrap_or(false);
                            recon.error = None;
                            recon.selected = None;
                            recon.tree_scroll = 0;
                            Self::recon_select_first_visible(recon);
                        } else if recon.recon_result.is_none() {
                            recon.error = Some("No recon data available".to_string());
                        }
                    }
                }
                true
            }
            AppEvent::ReconConfigContent {
                target_idx,
                content,
                error,
            } => {
                if let Some(ref mut recon) = self.nodes.recon {
                    if let Some(ref mut result) = recon.recon_result {
                        if let Some(ref mut item) = result.config.items.get_mut(target_idx) {
                            item.contents = content.clone();
                        }
                    }
                    let still_selected =
                        crate::ui::recon::tree::selected_config_idx(&recon.selected)
                            == Some(target_idx)
                            && recon.active_tab == ReconTab::Config;
                    if still_selected {
                        recon.config_loading = false;
                        recon.config_content_error = error;
                    }
                }
                true
            }
            AppEvent::ReconSessionContent {
                target_idx,
                content,
                error,
            } => {
                if let Some(ref mut recon) = self.nodes.recon {
                    if let Some(ref mut result) = recon.recon_result {
                        if let Some(ref mut session) = result.sessions.items.get_mut(target_idx) {
                            session.content = content.clone();
                        }
                    }
                    let still_selected =
                        crate::ui::recon::tree::selected_session_idx(&recon.selected)
                            == Some(target_idx)
                            && recon.active_tab == ReconTab::Sessions;
                    if still_selected {
                        recon.session_loading = false;
                        recon.session_content_error = error;
                    }
                }
                true
            }
            AppEvent::LogQueryResult(result) => {
                self.log_query.is_running = false;
                match result {
                    Ok(results) => self.log_query.apply_results(results),
                    Err(message) => self.log_query.apply_error(message),
                }
                self.active_window == Window::LogQuery
            }
            AppEvent::ChainLoadedForEdit { chain } => {
                self.open_edit_chain_form_for(chain);
                true
            }
            AppEvent::Tick => {
                //
                // Every ~3 seconds while the Executions tab is open, re-pull
                // the full list so ops started by other clients (e.g. the
                // orchestrator's tool calls) show up without a manual
                // refresh.
                //
                static REFRESH_COUNTER: std::sync::atomic::AtomicU32 =
                    std::sync::atomic::AtomicU32::new(0);
                let count = REFRESH_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if self.active_window == Window::Operations
                    && self.operations.tab == OpsTab::Executions
                    && count % 24 == 0
                {
                    self.refresh_execution_lists_after(Duration::ZERO, false);
                }

                if self.active_window == Window::Missions && count % 24 == 0 {
                    self.refresh_missions();
                }
                let mut redraw = self.is_animating();
                if self.should_redraw_live_execution_durations() {
                    redraw = true;
                    self.operations.last_live_duration_redraw = std::time::Instant::now();
                }

                //
                // Refresh session options working dirs from recon cache.
                //
                if let Some(ref mut opts) = self.nodes.session_options {
                    if opts.working_dirs.is_empty() {
                        let paths = self.client.get_cached_project_paths().await;
                        if !paths.is_empty() {
                            opts.working_dirs = paths;
                            redraw = true;
                        }
                    }
                }

                //
                // Lazy-load main settings config the first time the
                // Settings window is shown — keeps the ^s switch
                // instant rather than blocking on the round-trip.
                //

                if self.active_window == Window::Settings && !self.settings.loaded {
                    self.load_settings().await;
                    redraw = true;
                }

                //
                // Poll for agent script list response.
                //

                if self.active_window == Window::Settings
                    && self.settings.tab == SettingsTab::Agents
                    && !self.settings.agent_scripts_loaded
                {
                    let scripts = self.client.get_lua_agent_scripts().await;
                    if !scripts.is_empty() {
                        self.poll_agent_scripts(scripts);
                        redraw = true;
                    }
                }

                if self.active_window == Window::Settings
                    && self.settings.tab == SettingsTab::Intercept
                    && !self.settings.intercept_targets_loaded
                {
                    //
                    // Intercept targets land via the InterceptTargetsState
                    // direct message, which sets text + parsed list + error
                    // atomically. The poll picks the response up once the
                    // text field is non-empty (the service always echoes
                    // *something* — either the stored TOML, the user's
                    // unsaved draft on a parse failure, or an error string
                    // with empty text).
                    //
                    let text = self.client.get_intercept_targets_text().await;
                    let err = self.client.get_intercept_targets_error().await;
                    if !text.is_empty() || err.is_some() {
                        let targets = self.client.get_intercept_targets().await;
                        self.poll_intercept_targets(targets).await;
                        redraw = true;
                    }
                }

                //
                // Clear settings status message after 3 seconds.
                //

                if let Some(at) = self.settings.status_message_at {
                    if at.elapsed() > Duration::from_secs(3) {
                        self.settings.status_message = None;
                        self.settings.status_message_at = None;
                        redraw = true;
                    }
                }
                redraw
            }
            AppEvent::AnimationTick => {
                //
                // Typewriter reveal. Advance per-session reveal counters
                // toward the tail of the current streaming text. Speed
                // scales with backlog so a big chunk doesn't leave the
                // reveal trailing far behind. Kept on a dedicated 30 ms
                // timer so character cadence stays smooth without pulling
                // the rest of the app into a high-frequency refresh.
                //

                fn advance(revealed: &mut usize, target: usize) -> bool {
                    if *revealed >= target {
                        return false;
                    }
                    let gap = target - *revealed;
                    let step = if gap > 400 {
                        54
                    } else if gap > 160 {
                        24
                    } else if gap > 50 {
                        6
                    } else {
                        2
                    };
                    *revealed = (*revealed + step).min(target);
                    true
                }

                let mut redraw = false;
                for session in &mut self.orchestrator.sessions {
                    if !session.is_streaming {
                        continue;
                    }
                    if let Some(ConversationEntry::AssistantText(text)) = session.messages.last() {
                        let target = text.chars().count();
                        if advance(&mut session.revealed_chars, target) {
                            redraw = true;
                        }
                    }
                }
                for session in self.nodes.sessions.values_mut() {
                    if session.is_waiting && !session.streaming_content.is_empty() {
                        let target = session.streaming_content.chars().count();
                        if advance(&mut session.revealed_chars, target) {
                            redraw = true;
                        }
                    }
                }
                redraw
            }
            _ => false,
        }
    }

    fn is_animating(&self) -> bool {
        self.orchestrator
            .active_session()
            .map(|s| s.is_streaming)
            .unwrap_or(false)
            || self.nodes.sessions.values().any(|s| s.is_waiting)
            || (self.help.open && self.help.is_streaming)
    }

    fn has_live_execution_timers(&self) -> bool {
        self.operations.operations.iter().any(|op| {
            matches!(
                op.status,
                common::SemanticOpStatus::Running | common::SemanticOpStatus::Queued
            )
        }) || self.operations.chain_executions.iter().any(|exec| {
            matches!(
                exec.status,
                common::ChainExecutionStatus::Running | common::ChainExecutionStatus::Queued
            )
        })
    }

    fn should_redraw_live_execution_durations(&self) -> bool {
        self.active_window == Window::Operations
            && self.operations.tab == OpsTab::Executions
            && self.has_live_execution_timers()
            && self.operations.last_live_duration_redraw.elapsed() >= Duration::from_secs(1)
    }

    pub(crate) fn key_capture(&self) -> KeyCapture {
        if self.help.open {
            KeyCapture::Help
        } else if self.nodes.terminal.is_some() && self.active_window == Window::Nodes {
            KeyCapture::Terminal
        } else if self.nodes.recon.is_some() && self.active_window == Window::Nodes {
            KeyCapture::Recon
        } else if self.confirm.is_some() {
            KeyCapture::Confirm
        } else if self.nodes.exposure.is_some() && self.active_window == Window::Nodes {
            KeyCapture::Exposure
        } else if self.run_options.is_some() {
            KeyCapture::RunOptions
        } else if self.new_op_form.is_some() {
            KeyCapture::NewOp
        } else if self.chain_form.is_some() {
            KeyCapture::Chain
        } else if self.trigger_form.is_some() {
            KeyCapture::Trigger
        } else if self.settings.model_form.is_some() {
            KeyCapture::Model
        } else if self.settings.connector_form.is_some() || self.settings.connector_view.is_some() {
            KeyCapture::ConnectorAuthor
        } else if self.add_remote_node_form.is_some() {
            KeyCapture::AddRemoteNode
        } else if self.intercept.rule_form.is_some() {
            KeyCapture::Rule
        } else if self.settings.dropdown_open {
            KeyCapture::SettingsDropdown
        } else if self.popup.as_ref().is_some_and(|popup| {
            matches!(popup.kind, PopupKind::ModelSelect | PopupKind::SaveSession)
        }) {
            KeyCapture::Popup
        } else {
            KeyCapture::Global
        }
    }

    async fn handle_key(&mut self, key: KeyEvent) {
        if self.text_selection.is_some() {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                let text = self
                    .text_selection
                    .map(|selection| selection.selected_text(&self.rendered_buffer.borrow()))
                    .unwrap_or_default();
                if !text.is_empty() {
                    crate::clipboard::copy(&text);
                }
                return;
            }
            self.text_selection = None;
        }

        let capture = self.key_capture();
        if capture == KeyCapture::Help {
            self.handle_help_key(key).await;
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('h') {
            self.open_help();
            return;
        }

        if self.active_window == Window::Missions && self.missions.form.is_some() {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q') {
                self.should_quit = true;
            } else {
                self.handle_missions_key(key);
            }
            return;
        }

        match capture {
            KeyCapture::Terminal => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q') {
                    self.should_quit = true;
                } else {
                    self.handle_terminal_key(key).await;
                }
            }
            KeyCapture::Recon => self.handle_recon_key(key).await,
            KeyCapture::Confirm => self.handle_confirm_key(key).await,
            KeyCapture::Exposure => self.handle_exposure_key(key).await,
            KeyCapture::RunOptions => self.handle_run_options_key(key).await,
            KeyCapture::NewOp => self.handle_new_op_form_key(key).await,
            KeyCapture::Chain => self.handle_chain_form_key(key).await,
            KeyCapture::Trigger => self.handle_trigger_form_key(key).await,
            KeyCapture::Model => self.handle_model_form_key(key).await,
            KeyCapture::ConnectorAuthor => self.handle_connector_author_key(key).await,
            KeyCapture::AddRemoteNode => self.handle_add_remote_node_form_key(key).await,
            KeyCapture::Rule => self.handle_rule_form_key(key).await,
            KeyCapture::SettingsDropdown => self.handle_settings_key(key).await,
            KeyCapture::Help | KeyCapture::Global | KeyCapture::Popup => {}
        }
        if !matches!(capture, KeyCapture::Global | KeyCapture::Popup) {
            return;
        }

        //
        // If a popup is open, handle navigation keys for it.
        // For command palette, typing still goes to the input.
        //
        if let Some(ref popup) = self.popup {
            if matches!(popup.kind, PopupKind::SaveSession) {
                self.handle_save_session_key(key).await;
                return;
            }

            match key.code {
                KeyCode::Esc => {
                    self.popup = None;
                    return;
                }
                KeyCode::Enter
                    if popup.kind == PopupKind::CommandPalette
                        && popup.filtered_items().is_empty() => {}
                KeyCode::Up | KeyCode::Down | KeyCode::Enter => {
                    //
                    // For ModelSelect, all keys go to popup.
                    // For CommandPalette, only nav keys.
                    //
                    self.handle_popup_key(key).await;
                    return;
                }
                _ => {
                    if matches!(popup.kind, PopupKind::ModelSelect) {
                        self.handle_popup_key(key).await;
                        return;
                    }
                    // CommandPalette: fall through to normal input handling.
                }
            }
        }

        if key.code == KeyCode::F(6) {
            self.active_window = Window::Missions;
            self.refresh_missions();
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('q') => {
                    self.should_quit = true;
                    return;
                }
                KeyCode::Char('b') => {
                    self.active_window = Window::Missions;
                    self.refresh_missions();
                    return;
                }
                KeyCode::Char('o') => {
                    self.active_window = Window::Orchestrator;
                    return;
                }
                KeyCode::Char('l') => {
                    self.active_window = Window::Nodes;
                    self.refresh_node_sessions();
                    return;
                }
                KeyCode::Char('p') => {
                    self.active_window = Window::Operations;
                    self.refresh_operations();
                    return;
                }
                //
                // ^t opens Intercept. Avoid ^i: in classic terminals (and
                // often under tmux) Ctrl+I is indistinguishable from Tab
                // (ASCII 0x09), so the binding never fires.
                //
                KeyCode::Char('t') => {
                    self.active_window = Window::Intercept;
                    self.enter_intercept().await;
                    return;
                }
                KeyCode::Char('g') => {
                    self.active_window = Window::LogQuery;
                    return;
                }
                KeyCode::Char('s') => {
                    self.active_window = Window::Settings;
                    return;
                }
                _ => {}
            }
        }

        match self.active_window {
            Window::Orchestrator => self.handle_orchestrator_key(key).await,
            Window::Missions => self.handle_missions_key(key),
            Window::Nodes => self.handle_nodes_key(key).await,
            Window::Intercept => self.handle_intercept_key(key).await,
            Window::LogQuery => self.handle_log_query_key(key).await,
            Window::Operations => self.handle_operations_key(key).await,
            Window::Settings => self.handle_settings_key(key).await,
        }
    }

    pub(crate) fn dispatch_mission_requests(&mut self, requests: Vec<missions::MissionUiRequest>) {
        let Some(tx) = self.event_tx.clone() else {
            return;
        };
        for request in requests {
            let client = self.client.clone();
            let tx = tx.clone();
            tokio::spawn(async move {
                let result = match tokio::time::timeout(
                    Duration::from_secs(20),
                    client.mission(request.command),
                ).await {
                    Ok(result) => result.map_err(|error| error.to_string()),
                    Err(_) => Err("Service response timed out. The request may have completed; refresh and inspect the mission before retrying.".into()),
                };
                let _ = tx.send(AppEvent::MissionWorkspace {
                    request_id: request.id,
                    result,
                });
            });
        }
    }

    pub(crate) fn refresh_missions(&mut self) {
        let requests = self.missions.refresh();
        self.dispatch_mission_requests(requests);
    }

    pub(crate) fn handle_missions_key(&mut self, key: KeyEvent) {
        let requests = self.missions
            .handle_key(key, &self.orchestrator.configured_model);
        self.dispatch_mission_requests(requests);
    }

    fn is_double_click(&mut self, row: u16, col: u16) -> bool {
        let now = std::time::Instant::now();
        let is_dbl = if let Some((prev_time, prev_row, prev_col)) = self.last_click {
            now.duration_since(prev_time) < Duration::from_millis(400)
                && prev_row == row
                && (col as i16 - prev_col as i16).unsigned_abs() <= 2
        } else {
            false
        };
        self.last_click = Some((now, row, col));
        is_dbl
    }

    pub(crate) fn open_recon(&mut self, node_id: String, agent_short_name: String) {
        self.nodes.recon = Some(ReconOverlay {
            node_id: node_id.clone(),
            agent_short_name: agent_short_name.clone(),
            recon_result: None,
            performed_at: None,
            is_semantic: false,
            is_loading: true,
            error: None,
            active_tab: ReconTab::Config,
            selected: None,
            expanded: HashSet::new(),
            filter: String::new(),
            filter_focused: false,
            tree_scroll: 0,
            hovered_row: None,
            selected_right_scroll: 0,
            right_pane_max_scroll: Cell::new(0),
            config_loading: false,
            config_content_error: None,
            session_loading: false,
            session_content_error: None,
            right_pane_focused: false,
            recon_split_percent: 30,
            recon_dragging: false,
            config_edit_status: None,
        });

        let client = self.client.clone();
        let tx = self.event_tx.clone();

        tokio::spawn(async move {
            let Some(tx) = tx else { return };
            client.request_recon(&node_id, &agent_short_name).await;
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;

            if let Some(recon) = client.get_cached_recon(&node_id, &agent_short_name).await {
                let _ = tx.send(AppEvent::ReconGetResponse {
                    node_id: node_id.clone(),
                    agent_short_name: agent_short_name.clone(),
                    recon_result: Some(recon),
                    performed_at: None,
                    is_semantic: None,
                });
                return;
            }

            let _ = client
                .acp_request(
                    &node_id,
                    "_praxis/recon",
                    serde_json::json!({
                        "agent_short_name": agent_short_name,
                        "is_semantic": false,
                    }),
                )
                .await;

            for _ in 0..60 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                client.request_recon(&node_id, &agent_short_name).await;
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;

                if let Some(recon) = client.get_cached_recon(&node_id, &agent_short_name).await {
                    let _ = tx.send(AppEvent::ReconGetResponse {
                        node_id: node_id.clone(),
                        agent_short_name: agent_short_name.clone(),
                        recon_result: Some(recon),
                        performed_at: None,
                        is_semantic: None,
                    });
                    return;
                }
            }

            let _ = tx.send(AppEvent::ReconGetResponse {
                node_id,
                agent_short_name,
                recon_result: None,
                performed_at: None,
                is_semantic: None,
            });
        });
    }

    pub(crate) fn close_recon(&mut self) {
        self.nodes.recon = None;
    }

    async fn trigger_recon_refresh(&mut self, semantic: bool) {
        let Some(ref mut recon) = self.nodes.recon else {
            return;
        };
        recon.is_loading = true;
        recon.error = None;
        recon.recon_result = None;
        recon.config_content_error = None;
        recon.session_content_error = None;

        let node_id = recon.node_id.clone();
        let agent_short_name = recon.agent_short_name.clone();
        let client = self.client.clone();
        let tx = self.event_tx.clone();

        tokio::spawn(async move {
            let Some(tx) = tx else { return };
            let _ = client
                .acp_request(
                    &node_id,
                    "_praxis/recon",
                    serde_json::json!({
                        "agent_short_name": agent_short_name,
                        "is_semantic": semantic,
                    }),
                )
                .await;

            for _ in 0..60 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                client.request_recon(&node_id, &agent_short_name).await;
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;

                if let Some(recon_result) =
                    client.get_cached_recon(&node_id, &agent_short_name).await
                {
                    let _ = tx.send(AppEvent::ReconGetResponse {
                        node_id: node_id.clone(),
                        agent_short_name: agent_short_name.clone(),
                        recon_result: Some(recon_result),
                        performed_at: None,
                        is_semantic: None,
                    });
                    return;
                }
            }

            let _ = tx.send(AppEvent::ReconGetResponse {
                node_id,
                agent_short_name,
                recon_result: None,
                performed_at: None,
                is_semantic: None,
            });
        });
    }

    fn recon_switch_tab(&mut self, tab: ReconTab) {
        let Some(recon) = self.nodes.recon.as_mut() else {
            return;
        };
        if recon.active_tab == tab {
            return;
        }
        recon.active_tab = tab;
        recon.selected = None;
        recon.tree_scroll = 0;
        recon.hovered_row = None;
        recon.selected_right_scroll = 0;
        recon.right_pane_focused = false;
        recon.filter_focused = false;
        recon.config_content_error = None;
        recon.session_content_error = None;
        recon.config_loading = false;
        recon.session_loading = false;
        Self::recon_select_first_visible(recon);
    }

    fn recon_select_first_visible(recon: &mut ReconOverlay) {
        let rows = crate::ui::recon::tree::build_visible_rows(recon);
        recon.selected = rows.first().map(|r| r.id.clone());
        recon.tree_scroll = 0;
    }

    async fn handle_recon_key(&mut self, key: KeyEvent) {
        let Some(ref mut recon) = self.nodes.recon else {
            return;
        };

        //
        // Filter bar input mode — capture typing until Esc/Enter.
        //

        if recon.filter_focused {
            match key.code {
                KeyCode::Esc => {
                    recon.filter_focused = false;
                }
                KeyCode::Enter => {
                    recon.filter_focused = false;
                    Self::recon_select_first_visible(recon);
                    self.handle_recon_enter().await;
                }
                KeyCode::Backspace => {
                    recon.filter.pop();
                    Self::recon_select_first_visible(recon);
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    recon.filter.clear();
                    Self::recon_select_first_visible(recon);
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    recon.filter.push(c);
                    Self::recon_select_first_visible(recon);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Esc => {
                //
                // Esc ladder: unfocus filter → clear filter → leave detail
                // → close overlay.
                //
                use crate::keymap::{EscOutcome, resolve_esc};
                match resolve_esc(
                    recon.filter_focused,
                    !recon.filter.is_empty(),
                    recon.right_pane_focused,
                    true,
                ) {
                    EscOutcome::UnfocusFilter => recon.filter_focused = false,
                    EscOutcome::ClearFilter => {
                        recon.filter.clear();
                        Self::recon_select_first_visible(recon);
                    }
                    EscOutcome::UnfocusDetail => recon.right_pane_focused = false,
                    EscOutcome::CloseOverlay | EscOutcome::None => self.close_recon(),
                }
            }
            KeyCode::Char('q') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.close_recon();
            }
            KeyCode::Char('/') => {
                recon.filter_focused = true;
                recon.right_pane_focused = false;
            }
            KeyCode::Char('1') => self.recon_switch_tab(ReconTab::Config),
            KeyCode::Char('2') => self.recon_switch_tab(ReconTab::Tools),
            KeyCode::Char('3') => self.recon_switch_tab(ReconTab::Sessions),
            KeyCode::Tab => {
                let next = match recon.active_tab {
                    ReconTab::Config => ReconTab::Tools,
                    ReconTab::Tools => ReconTab::Sessions,
                    ReconTab::Sessions => ReconTab::Config,
                };
                self.recon_switch_tab(next);
            }
            KeyCode::BackTab => {
                let prev = match recon.active_tab {
                    ReconTab::Config => ReconTab::Sessions,
                    ReconTab::Tools => ReconTab::Config,
                    ReconTab::Sessions => ReconTab::Tools,
                };
                self.recon_switch_tab(prev);
            }
            KeyCode::Char(' ') => {
                if let Some(ref id) = recon.selected.clone() {
                    if crate::ui::recon::tree::is_expandable(id) {
                        crate::ui::recon::tree::toggle_expand(recon, id);
                    }
                }
            }
            KeyCode::Right => {
                if recon.right_pane_focused {
                    // already on detail
                } else if let Some(ref id) = recon.selected.clone() {
                    if crate::ui::recon::tree::is_expandable(id) {
                        if let Some(eid) = crate::ui::recon::tree::expand_id_for(id) {
                            if !recon.expanded.contains(&eid) {
                                recon.expanded.insert(eid);
                            } else {
                                recon.right_pane_focused = true;
                            }
                        }
                    } else {
                        recon.right_pane_focused = true;
                    }
                } else {
                    recon.right_pane_focused = true;
                }
            }
            KeyCode::Left => {
                if recon.right_pane_focused {
                    recon.right_pane_focused = false;
                } else if let Some(ref id) = recon.selected.clone() {
                    if let Some(eid) = crate::ui::recon::tree::expand_id_for(id) {
                        if recon.expanded.contains(&eid) {
                            recon.expanded.remove(&eid);
                        }
                    }
                }
            }
            KeyCode::Up => {
                if recon.right_pane_focused {
                    if recon.selected_right_scroll > 0 {
                        recon.selected_right_scroll -= 1;
                    }
                } else {
                    let rows = crate::ui::recon::tree::build_visible_rows(recon);
                    if let Some(idx) =
                        crate::ui::recon::tree::selected_visible_index(recon, &rows)
                    {
                        if idx > 0 {
                            recon.selected = Some(rows[idx - 1].id.clone());
                            recon.config_content_error = None;
                            recon.session_content_error = None;
                            recon.selected_right_scroll = 0;
                            crate::ui::recon::tree::sync_selection(recon, &rows, 20);
                            self.handle_recon_enter().await;
                        }
                    } else if !rows.is_empty() {
                        recon.selected = Some(rows[0].id.clone());
                        self.handle_recon_enter().await;
                    }
                }
            }
            KeyCode::Down => {
                if recon.right_pane_focused {
                    let max = recon.right_pane_max_scroll.get();
                    recon.selected_right_scroll =
                        recon.selected_right_scroll.saturating_add(1).min(max);
                } else {
                    let rows = crate::ui::recon::tree::build_visible_rows(recon);
                    if rows.is_empty() {
                        return;
                    }
                    let idx = crate::ui::recon::tree::selected_visible_index(recon, &rows)
                        .unwrap_or(0);
                    if idx + 1 < rows.len() {
                        recon.selected = Some(rows[idx + 1].id.clone());
                        recon.config_content_error = None;
                        recon.session_content_error = None;
                        recon.selected_right_scroll = 0;
                        crate::ui::recon::tree::sync_selection(recon, &rows, 20);
                        self.handle_recon_enter().await;
                    } else if recon.selected.is_none() {
                        recon.selected = Some(rows[0].id.clone());
                        self.handle_recon_enter().await;
                    }
                }
            }
            KeyCode::Enter => {
                if let Some(ref id) = recon.selected.clone() {
                    if crate::ui::recon::tree::is_expandable(id) {
                        crate::ui::recon::tree::toggle_expand(recon, id);
                    } else {
                        recon.right_pane_focused = true;
                        self.handle_recon_enter().await;
                    }
                }
            }
            KeyCode::PageUp => {
                if recon.selected_right_scroll > 10 {
                    recon.selected_right_scroll -= 10;
                } else {
                    recon.selected_right_scroll = 0;
                }
            }
            KeyCode::PageDown => {
                let max = recon.right_pane_max_scroll.get();
                recon.selected_right_scroll =
                    recon.selected_right_scroll.saturating_add(10).min(max);
            }
            //
            // Bare r = refresh (view reload). ^u = semantic discover.
            // ^e = edit config. Avoid ^d here — that is delete elsewhere.
            //
            KeyCode::Char('r') if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.trigger_recon_refresh(false).await;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.trigger_recon_refresh(true).await;
            }
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if recon.active_tab == ReconTab::Config {
                    self.edit_recon_config_in_editor().await;
                }
            }
            _ => {}
        }
    }

    async fn handle_recon_enter(&mut self) {
        let Some(ref mut recon) = self.nodes.recon else {
            return;
        };

        match recon.active_tab {
            ReconTab::Config => {
                let Some(selected) =
                    crate::ui::recon::tree::selected_config_idx(&recon.selected)
                else {
                    recon.config_loading = false;
                    return;
                };
                let needs_fetch = if let Some(ref result) = recon.recon_result {
                    result
                        .config
                        .items
                        .get(selected)
                        .map_or(false, |item| item.contents.is_none())
                } else {
                    false
                };

                if !needs_fetch {
                    recon.config_loading = false;
                    return;
                }

                let path = if let Some(ref result) = recon.recon_result {
                    result
                        .config
                        .items
                        .get(selected)
                        .map(|item| item.path.clone())
                } else {
                    None
                };

                let Some(path) = path else { return };

                recon.config_loading = true;
                recon.config_content_error = None;

                let node_id = recon.node_id.clone();
                let agent_short_name = recon.agent_short_name.clone();
                let client = self.client.clone();
                let tx = self.event_tx.clone();

                tokio::spawn(async move {
                    let Some(tx) = tx else { return };

                    let result = client
                        .acp_request(
                            &node_id,
                            "_praxis/read_file",
                            serde_json::json!({
                                "agent_short_name": agent_short_name,
                                "file_type": "Config",
                                "path": path,
                            }),
                        )
                        .await;

                    let (content, error) = match result {
                        Ok(value) => {
                            if let Some(c) = value.get("content").and_then(|v| v.as_str()) {
                                (Some(c.to_string()), None)
                            } else if let Some(e) = value.get("error").and_then(|v| v.as_str()) {
                                (None, Some(e.to_string()))
                            } else {
                                (None, Some("Unknown response format".to_string()))
                            }
                        }
                        Err(e) => (None, Some(format!("{}", e))),
                    };

                    let _ = tx.send(AppEvent::ReconConfigContent {
                        target_idx: selected,
                        content,
                        error,
                    });
                });
            }
            ReconTab::Sessions => {
                let Some(selected) =
                    crate::ui::recon::tree::selected_session_idx(&recon.selected)
                else {
                    recon.session_loading = false;
                    return;
                };
                let needs_fetch = if let Some(ref result) = recon.recon_result {
                    result
                        .sessions
                        .items
                        .get(selected)
                        .map_or(false, |s| s.content.is_none())
                } else {
                    false
                };

                if !needs_fetch {
                    recon.session_loading = false;
                    return;
                }

                let path = if let Some(ref result) = recon.recon_result {
                    result
                        .sessions
                        .items
                        .get(selected)
                        .map(|s| s.session_file.clone())
                } else {
                    None
                };

                let Some(path) = path else { return };

                recon.session_loading = true;
                recon.session_content_error = None;

                let node_id = recon.node_id.clone();
                let agent_short_name = recon.agent_short_name.clone();
                let client = self.client.clone();
                let tx = self.event_tx.clone();

                tokio::spawn(async move {
                    let Some(tx) = tx else { return };

                    let result = client
                        .acp_request(
                            &node_id,
                            "_praxis/read_file",
                            serde_json::json!({
                                "agent_short_name": agent_short_name,
                                "file_type": "Session",
                                "path": path,
                            }),
                        )
                        .await;

                    let (content, error) = match result {
                        Ok(value) => {
                            if let Some(c) = value.get("content").and_then(|v| v.as_str()) {
                                (Some(c.to_string()), None)
                            } else if let Some(e) = value.get("error").and_then(|v| v.as_str()) {
                                (None, Some(e.to_string()))
                            } else {
                                (None, Some("Unknown response format".to_string()))
                            }
                        }
                        Err(e) => (None, Some(format!("{}", e))),
                    };

                    let _ = tx.send(AppEvent::ReconSessionContent {
                        target_idx: selected,
                        content,
                        error,
                    });
                });
            }
            _ => {}
        }
    }

    pub(crate) fn run_external_editor(
        &mut self,
        editor: &str,
        path: &std::path::Path,
    ) -> std::io::Result<std::process::ExitStatus> {
        let input = self.terminal_input.as_ref().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotConnected, "terminal reader unavailable")
        })?;
        let result = crate::editor::run(editor, path, input);
        self.needs_full_redraw = true;
        result
    }

    //
    // Open the currently-selected Config item in $EDITOR. On a clean
    // exit with changed content, write the new buffer back to the node
    // via _praxis/write_file and refresh the cached content shown in
    // the right pane.
    //

    pub(crate) async fn edit_recon_config_in_editor(&mut self) {
        use std::io::Write;

        let (node_id, agent_short_name, path) = {
            let Some(ref recon) = self.nodes.recon else {
                return;
            };
            if recon.active_tab != ReconTab::Config {
                return;
            }
            let Some(ref result) = recon.recon_result else {
                return;
            };
            let Some(idx) = crate::ui::recon::tree::selected_config_idx(&recon.selected) else {
                return;
            };
            let Some(item) = result.config.items.get(idx) else {
                return;
            };
            (
                recon.node_id.clone(),
                recon.agent_short_name.clone(),
                item.path.clone(),
            )
        };

        //
        // Always pull fresh content from the node before opening the editor
        // so we don't overwrite remote edits made since the last fetch.
        //

        let read_result = self
            .client
            .acp_request(
                &node_id,
                "_praxis/read_file",
                serde_json::json!({
                    "agent_short_name": agent_short_name,
                    "file_type": "Config",
                    "path": path,
                }),
            )
            .await;

        let initial_text = match read_result {
            Ok(value) => {
                if let Some(c) = value.get("content").and_then(|v| v.as_str()) {
                    c.to_string()
                } else {
                    let err = value
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("could not read file")
                        .to_string();
                    if let Some(recon) = self.nodes.recon.as_mut() {
                        recon.config_edit_status =
                            Some((format!("Read failed: {}", err), std::time::Instant::now()));
                    }
                    return;
                }
            }
            Err(e) => {
                if let Some(recon) = self.nodes.recon.as_mut() {
                    recon.config_edit_status =
                        Some((format!("Read failed: {}", e), std::time::Instant::now()));
                }
                return;
            }
        };

        let editor = std::env::var("VISUAL")
            .or_else(|_| std::env::var("EDITOR"))
            .unwrap_or_else(|_| {
                if cfg!(windows) {
                    "notepad".to_string()
                } else {
                    "vi".to_string()
                }
            });

        let suffix = std::path::Path::new(&path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e))
            .unwrap_or_default();

        let tmp = match tempfile::Builder::new()
            .prefix("praxis_recon_config_")
            .suffix(&suffix)
            .tempfile()
        {
            Ok(f) => f,
            Err(e) => {
                if let Some(recon) = self.nodes.recon.as_mut() {
                    recon.config_edit_status = Some((
                        format!("Failed to create temp file: {}", e),
                        std::time::Instant::now(),
                    ));
                }
                return;
            }
        };

        if let Err(e) = tmp.as_file().write_all(initial_text.as_bytes()) {
            if let Some(recon) = self.nodes.recon.as_mut() {
                recon.config_edit_status = Some((
                    format!("Failed to write temp file: {}", e),
                    std::time::Instant::now(),
                ));
            }
            return;
        }

        let tmp_path = tmp.into_temp_path();

        let status = self.run_external_editor(&editor, &tmp_path);

        let now = std::time::Instant::now();

        match status {
            Ok(s) if s.success() => match std::fs::read_to_string(&tmp_path) {
                Ok(new_content) => {
                    if new_content == initial_text {
                        if let Some(recon) = self.nodes.recon.as_mut() {
                            recon.config_edit_status = Some(("No changes".to_string(), now));
                        }
                        return;
                    }

                    let write_result = self
                        .client
                        .acp_request(
                            &node_id,
                            "_praxis/write_file",
                            serde_json::json!({
                                "file_type": "Config",
                                "path": path,
                                "contents": new_content,
                            }),
                        )
                        .await;

                    let (ok, err) = match write_result {
                        Ok(value) => {
                            let success = value
                                .get("success")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            let err = value
                                .get("error")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            (success && err.is_none(), err)
                        }
                        Err(e) => (false, Some(format!("{}", e))),
                    };

                    if let Some(recon) = self.nodes.recon.as_mut() {
                        if ok {
                            recon.config_edit_status = Some(("Saved".to_string(), now));

                            //
                            // Drop the cached content for this item and re-fetch
                            // so the right pane reflects what was written.
                            //

                            if let Some(ref mut result) = recon.recon_result {
                                if let Some(idx) =
                                    crate::ui::recon::tree::selected_config_idx(&recon.selected)
                                {
                                    if let Some(item) = result.config.items.get_mut(idx) {
                                        item.contents = None;
                                    }
                                }
                            }
                        } else {
                            recon.config_edit_status =
                                Some((format!("Save failed: {}", err.unwrap_or_default()), now));
                        }
                    }

                    if ok {
                        self.handle_recon_enter().await;
                    }
                }
                Err(e) => {
                    if let Some(recon) = self.nodes.recon.as_mut() {
                        recon.config_edit_status = Some((format!("Read back failed: {}", e), now));
                    }
                }
            },
            Ok(_) => {
                if let Some(recon) = self.nodes.recon.as_mut() {
                    recon.config_edit_status = Some(("Editor exited with error".to_string(), now));
                }
            }
            Err(e) => {
                if let Some(recon) = self.nodes.recon.as_mut() {
                    recon.config_edit_status =
                        Some((format!("Failed to launch '{}': {}", editor, e), now));
                }
            }
        }
    }

    async fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.handle_text_selection_mouse(mouse) {
            return;
        }

        //
        // The Help overlay is modal. Do not let clicks or scrolling leak
        // through to the screen underneath; the wheel scrolls its transcript.
        //
        if self.help.open {
            match mouse.kind {
                MouseEventKind::ScrollUp => {
                    self.help.scroll = self.help.scroll.saturating_add(3);
                }
                MouseEventKind::ScrollDown => {
                    self.help.scroll = self.help.scroll.saturating_sub(3);
                }
                _ => {}
            }
            return;
        }

        //
        // Terminal mode: scroll only (no HitLayer targets while in PTY view).
        //

        if self.nodes.terminal.is_some() && self.active_window == Window::Nodes {
            if let Some(ref mut term) = self.nodes.terminal {
                match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        let max = term.max_scroll.get();
                        term.scroll_offset = (term.scroll_offset + 3).min(max);
                    }
                    MouseEventKind::ScrollDown => {
                        term.scroll_offset = term.scroll_offset.saturating_sub(3);
                    }
                    _ => {}
                }
            }
            return;
        }

        let h = self.terminal_width;
        let term_h = crossterm::terminal::size().map(|(_, h)| h).unwrap_or(40);
        let terminal_area = Rect::new(0, 0, h, term_h);
        let inner_area = terminal_area.inner(Margin {
            vertical: 1,
            horizontal: 2,
        });
        //
        // Layout must match the renderer in `ui::render` exactly, or
        // hit-tests for the resizable pane border (and other body
        // clicks) drift by a row. The renderer reserves: header (1) +
        // padding (1) + content (min) + status (1).
        //
        let frame_chunks = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner_area);
        let content_area = frame_chunks[2];
        let _status_area = frame_chunks[3];

        match mouse.kind {
            MouseEventKind::ScrollUp => {
                match self.active_window {
                    Window::Missions => {
                        self.handle_missions_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
                    }
                    Window::Orchestrator => {
                        if let Some(session) = self.orchestrator.active_session_mut() {
                            session.scroll_offset = session.scroll_offset.saturating_add(3);
                        }
                        self.clamp_scroll();
                    }
                    Window::Operations if self.operations.detail_focus => {
                        self.operations.detail_scroll =
                            self.operations.detail_scroll.saturating_sub(3);
                    }
                    Window::Nodes if self.nodes.exposure.is_some() => {
                        if let Some(overlay) = self.nodes.exposure.as_mut() {
                            overlay.scroll_wheel(-3);
                        }
                    }
                    Window::Nodes if self.nodes.recon.is_some() => {
                        if let Some(recon) = self.nodes.recon.as_mut() {
                            if recon.right_pane_focused {
                                recon.selected_right_scroll =
                                    recon.selected_right_scroll.saturating_sub(3);
                            } else {
                                let rows = crate::ui::recon::tree::build_visible_rows(recon);
                                if let Some(idx) =
                                    crate::ui::recon::tree::selected_visible_index(recon, &rows)
                                {
                                    let new_idx = idx.saturating_sub(3);
                                    recon.selected = Some(rows[new_idx].id.clone());
                                    recon.config_content_error = None;
                                    recon.session_content_error = None;
                                    recon.selected_right_scroll = 0;
                                    crate::ui::recon::tree::sync_selection(recon, &rows, 20);
                                }
                            }
                        }
                    }
                    Window::Nodes if self.nodes.active_session().is_some() => {
                        if let Some(session) = self.nodes.active_session_mut() {
                            let max = session.max_scroll.get();
                            session.scroll_offset =
                                session.scroll_offset.saturating_add(3).min(max);
                        }
                    }
                    //
                    // Gate detail scroll by active tab — traffic
                    // `detail_focus` can still be true after switching to
                    // Matches/Rules and would otherwise steal the wheel.
                    //
                    Window::Intercept
                        if self.intercept.tab == crate::app::intercept::InterceptTab::Traffic
                            && self.intercept.detail_focus =>
                    {
                        self.intercept.detail_scroll =
                            self.intercept.detail_scroll.saturating_sub(3);
                    }
                    Window::Intercept
                        if self.intercept.tab == crate::app::intercept::InterceptTab::Matches
                            && self.intercept.match_detail_focus =>
                    {
                        self.intercept.match_detail_scroll =
                            self.intercept.match_detail_scroll.saturating_sub(3);
                    }
                    Window::Intercept
                        if self.intercept.tab == crate::app::intercept::InterceptTab::Rules
                            && self.intercept.rule_detail_focus =>
                    {
                        self.intercept.rule_detail_scroll =
                            self.intercept.rule_detail_scroll.saturating_sub(3);
                    }
                    Window::Intercept if self.intercept.tab == crate::app::intercept::InterceptTab::Rules => {
                        self.intercept.move_rule_selection(-3);
                    }
                    Window::Intercept if self.intercept.tab == crate::app::intercept::InterceptTab::Matches => {
                        self.intercept.move_match_selection(-3);
                    }
                    Window::Intercept => {
                        self.intercept.move_selection(-3);
                    }
                    Window::LogQuery if self.log_query.row_expanded => {
                        self.log_query.detail_scroll =
                            self.log_query.detail_scroll.saturating_sub(3);
                    }
                    Window::LogQuery => {
                        self.log_query.selected_row = self.log_query.selected_row.saturating_sub(3);
                    }
                    _ => {}
                }
                return;
            }
            MouseEventKind::ScrollDown => {
                match self.active_window {
                    Window::Missions => {
                        self.handle_missions_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
                    }
                    Window::Orchestrator => {
                        if let Some(session) = self.orchestrator.active_session_mut() {
                            session.scroll_offset = session.scroll_offset.saturating_sub(3);
                        }
                    }
                    Window::Operations if self.operations.detail_focus => {
                        let max = self.operations.exec_detail_max_scroll.get();
                        self.operations.detail_scroll =
                            self.operations.detail_scroll.saturating_add(3).min(max);
                    }
                    Window::Nodes if self.nodes.exposure.is_some() => {
                        if let Some(overlay) = self.nodes.exposure.as_mut() {
                            overlay.scroll_wheel(3);
                        }
                    }
                    Window::Nodes if self.nodes.recon.is_some() => {
                        if let Some(recon) = self.nodes.recon.as_mut() {
                            if recon.right_pane_focused {
                                let max = recon.right_pane_max_scroll.get();
                                recon.selected_right_scroll =
                                    recon.selected_right_scroll.saturating_add(3).min(max);
                            } else {
                                let rows = crate::ui::recon::tree::build_visible_rows(recon);
                                if !rows.is_empty() {
                                    let idx = crate::ui::recon::tree::selected_visible_index(
                                        recon, &rows,
                                    )
                                    .unwrap_or(0);
                                    let new_idx = (idx + 3).min(rows.len() - 1);
                                    recon.selected = Some(rows[new_idx].id.clone());
                                    recon.config_content_error = None;
                                    recon.session_content_error = None;
                                    recon.selected_right_scroll = 0;
                                    crate::ui::recon::tree::sync_selection(recon, &rows, 20);
                                }
                            }
                        }
                    }
                    Window::Nodes if self.nodes.active_session().is_some() => {
                        if let Some(session) = self.nodes.active_session_mut() {
                            session.scroll_offset = session.scroll_offset.saturating_sub(3);
                        }
                    }
                    Window::Intercept
                        if self.intercept.tab == crate::app::intercept::InterceptTab::Traffic
                            && self.intercept.detail_focus =>
                    {
                        let max = self.intercept.detail_max_scroll.get();
                        self.intercept.detail_scroll =
                            self.intercept.detail_scroll.saturating_add(3).min(max);
                    }
                    Window::Intercept
                        if self.intercept.tab == crate::app::intercept::InterceptTab::Matches
                            && self.intercept.match_detail_focus =>
                    {
                        let max = self.intercept.match_detail_max_scroll.get();
                        self.intercept.match_detail_scroll = self
                            .intercept
                            .match_detail_scroll
                            .saturating_add(3)
                            .min(max);
                    }
                    Window::Intercept
                        if self.intercept.tab == crate::app::intercept::InterceptTab::Rules
                            && self.intercept.rule_detail_focus =>
                    {
                        let max = self.intercept.rule_detail_max_scroll.get();
                        self.intercept.rule_detail_scroll = self
                            .intercept
                            .rule_detail_scroll
                            .saturating_add(3)
                            .min(max);
                    }
                    Window::Intercept if self.intercept.tab == crate::app::intercept::InterceptTab::Rules => {
                        self.intercept.move_rule_selection(3);
                    }
                    Window::Intercept if self.intercept.tab == crate::app::intercept::InterceptTab::Matches => {
                        self.intercept.move_match_selection(3);
                    }
                    Window::Intercept => {
                        self.intercept.move_selection(3);
                    }
                    Window::LogQuery if self.log_query.row_expanded => {
                        let max = self.log_query.detail_max_scroll.get();
                        self.log_query.detail_scroll =
                            self.log_query.detail_scroll.saturating_add(3).min(max);
                    }
                    Window::LogQuery => {
                        let n = self.log_query.visible_row_count();
                        self.log_query.selected_row =
                            (self.log_query.selected_row + 3).min(n.saturating_sub(1));
                    }
                    _ => {}
                }
                return;
            }
            _ => {}
        }

        self.handle_hit_layer_mouse(mouse, content_area, terminal_area)
            .await;
    }

    fn handle_text_selection_mouse(&mut self, mouse: MouseEvent) -> bool {
        use crossterm::event::MouseButton;
        use ratatui::layout::Position;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.text_selection = None;
                let anchor = Position::new(mouse.column, mouse.row);
                self.text_selection_anchor = Some(anchor);
                self.text_selection_bounds = Some(self.text_selection_bounds_at(anchor));
                false
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(anchor) = self.text_selection_anchor else {
                    return false;
                };
                if self.has_active_ui_drag() {
                    return false;
                }
                let head = Position::new(mouse.column, mouse.row);
                if head != anchor {
                    let bounds = self
                        .text_selection_bounds
                        .unwrap_or(self.rendered_buffer.borrow().area);
                    self.text_selection = Some(crate::text_selection::TextSelection::new(
                        anchor, head, bounds,
                    ));
                }
                true
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.text_selection_anchor = None;
                self.text_selection_bounds = None;
                self.text_selection.is_some()
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.text_selection = None;
                self.text_selection_anchor = None;
                self.text_selection_bounds = None;
                false
            }
            _ => false,
        }
    }

    fn text_selection_bounds_at(&self, position: ratatui::layout::Position) -> Rect {
        self.text_selection_regions
            .borrow()
            .iter()
            .copied()
            .filter(|area| area.contains(position))
            .min_by_key(|area| area.area())
            .unwrap_or(self.rendered_buffer.borrow().area)
    }

    pub fn text_selection_regions_clear(&self) {
        self.text_selection_regions.borrow_mut().clear();
    }

    pub fn text_selection_region_register(&self, area: Rect) {
        if !area.is_empty() {
            self.text_selection_regions.borrow_mut().push(area);
        }
    }

    fn has_active_ui_drag(&self) -> bool {
        self.intercept.log_dragging
            || self.intercept.match_dragging
            || self.intercept.rule_dragging
            || self.nodes.dragging
            || self.operations.dragging
            || self.log_query.editor_dragging
            || self.log_query.results_dragging
            || self.orchestrator.plan_dragging
            || self
                .nodes
                .recon
                .as_ref()
                .is_some_and(|recon| recon.recon_dragging)
            || self
                .chain_form
                .as_ref()
                .is_some_and(|form| !matches!(form.drag, Drag::None))
    }

    fn handle_state_update(&mut self, state: SystemState) {
        self.nodes.nodes = state.nodes;
        if self.nodes.selected >= self.nodes.nodes.len() && !self.nodes.nodes.is_empty() {
            self.nodes.selected = self.nodes.nodes.len() - 1;
        }
        self.connected = true;
    }
}

//
// Extract visible content from a streaming chunk, properly handling
// <think>...</think> blocks that may span multiple deltas.
//
