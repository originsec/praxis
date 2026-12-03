use super::*;

//
// Conversation entries mirror the CLI's orchestrate output: interleaved text
// blocks, tool call groups, and plan updates.
//

pub enum ConversationEntry {
    UserPrompt(String),
    AssistantText(String),
    //
    // Single entry per tool call. `tool_id` pairs start/result under
    // concurrency (including two calls with the same tool name).
    // `outcome` is `None` while the call is in flight and is filled in
    // when the result arrives. Render uses `outcome` to pick the
    // indicator (→ pending / ✓ ok / ✗ failed).
    //
    Tool {
        tool_id: String,
        name: String,
        input: Option<String>,
        outcome: Option<ToolOutcome>,
    },
    Info(String),
    Error(String),
}

#[derive(Clone)]
pub struct ToolOutcome {
    pub success: bool,
    pub result: Option<String>,
}

pub(crate) fn clone_conversation_entry(e: &ConversationEntry) -> ConversationEntry {
    match e {
        ConversationEntry::UserPrompt(s) => ConversationEntry::UserPrompt(s.clone()),
        ConversationEntry::AssistantText(s) => ConversationEntry::AssistantText(s.clone()),
        ConversationEntry::Tool {
            tool_id,
            name,
            input,
            outcome,
        } => ConversationEntry::Tool {
            tool_id: tool_id.clone(),
            name: name.clone(),
            input: input.clone(),
            outcome: outcome.clone(),
        },
        ConversationEntry::Info(s) => ConversationEntry::Info(s.clone()),
        ConversationEntry::Error(s) => ConversationEntry::Error(s.clone()),
    }
}

pub struct OrchestratorSessionState {
    pub session_id: String,
    pub label: String,
    pub loaded: bool,
    pub messages: Vec<ConversationEntry>,
    pub scroll_offset: u16,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    pub is_streaming: bool,
    pub prompt_seq: u64,
    //
    // Typewriter reveal: number of *chars* of the current (last)
    // AssistantText entry that are visible while `is_streaming`.
    // Reset to 0 when a new AssistantText entry opens; advanced on
    // AnimationTick toward the entry's char length.
    //
    pub revealed_chars: usize,
    pub active_tool: Option<String>,
    pub active_tool_input: Option<String>,
    pub current_plan: Option<OrchestratorPlan>,
    pub tools_expanded: bool,
    pub tools_full: bool,
    pub max_scroll: Cell<u16>,
    //
    // Operator approval the service is waiting on (a mutating tool call).
    // Answered with a/l/d; Ctrl+C cancels it along with the turn.
    //
    pub pending_permission: Option<PendingPermission>,
}

impl OrchestratorSessionState {
    pub fn new(session_id: String, label: String) -> Self {
        Self {
            session_id,
            label,
            loaded: false,
            messages: Vec::new(),
            scroll_offset: 0,
            provider: None,
            model: None,
            prompt_tokens: 0,
            completion_tokens: 0,
            total_tokens: 0,
            is_streaming: false,
            prompt_seq: 0,
            revealed_chars: 0,
            active_tool: None,
            active_tool_input: None,
            current_plan: None,
            tools_expanded: false,
            tools_full: false,
            max_scroll: Cell::new(0),
            pending_permission: None,
        }
    }
}

pub struct OrchestratorState {
    pub mission_watch_id: Option<String>,
    pub mission_watch: Option<tokio_util::sync::DropGuard>,
    pub sessions: Vec<OrchestratorSessionState>,
    pub active_session_index: Option<usize>,
    pub input: String,
    pub cursor_pos: usize,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub saved_input: String,
    pub pending_prompt: Option<String>,
    //
    // Conversation history to seed the next orchestrator session
    // (populated when resuming from a local or server-side session).
    //
    pub pending_history: Option<Vec<(String, String)>>,
    //
    // Server-side session ID to resume via `_meta.resumeSessionId`.
    //
    pub pending_resume_session_id: Option<String>,
    //
    // Snapshot of stored messages to render immediately on resume,
    // before the server confirms the new session.
    //
    pub pending_seed_messages: Option<Vec<ConversationEntry>>,
    //
    // Persistent record of the active session, mirrored to
    // ~/.praxis/sessions/{session_id}.json after every turn.
    //
    pub stored: Option<crate::session_store::StoredSession>,
    //
    // Configured default model — populated from settings at launch so
    // the meta row can show the right model before SessionCreated
    // arrives.
    //
    pub configured_model: String,
    //
    // Auto-recovery state for a session the service reported lost (e.g.
    // after a service restart). While `recovering` is true the TUI retries
    // recreating the session with backoff, resending `recovery_prompt` and
    // re-seeding `recovery_history` on each attempt, until it succeeds or
    // `recovery_attempts` reaches the cap.
    //
    pub recovering: bool,
    pub recovery_attempts: u32,
    pub recovery_prompt: Option<String>,
    pub recovery_history: Option<Vec<(String, String)>>,
    //
    // True while a session/new is outstanding. Prevents a second create
    // (e.g. first prompt after /clear before SessionCreated arrives) from
    // racing the first one and dropping the pending prompt onto a session
    // that is immediately replaced.
    //
    pub create_in_flight: bool,
    //
    // A model selection made while session/new is outstanding. This occurs
    // during first setup when the startup create fails for lack of a model
    // while Settings is saving the first model definition and assignment.
    //
    pub pending_model_selection: Option<String>,
    //
    // When a plan is showing, conversation | plan horizontal split.
    // Percentage is the conversation (left) share.
    //
    pub plan_split_percent: u16,
    pub plan_dragging: bool,
    //
    // Engagement sent on session/new; scopes the orchestrator's persistent
    // memory. Switched with /engagement <name>.
    //
    pub engagement: String,
}

//
// Recovery retries before giving up, and the per-attempt backoff. The
// service can be unreachable for ~30-60s after a restart (its MCP backend
// waits on RabbitMQ), so the schedule needs to span that window.
//
pub(crate) const RECOVERY_MAX_ATTEMPTS: u32 = 6;

pub(crate) fn recovery_backoff_ms(attempt: u32) -> u64 {
    (1500u64 * attempt as u64).min(6000)
}

impl OrchestratorState {
    pub fn active_session(&self) -> Option<&OrchestratorSessionState> {
        self.active_session_index.and_then(|i| self.sessions.get(i))
    }

    pub fn active_session_mut(&mut self) -> Option<&mut OrchestratorSessionState> {
        self.active_session_index
            .and_then(|i| self.sessions.get_mut(i))
    }

    pub fn session_by_id_mut(&mut self, id: &str) -> Option<&mut OrchestratorSessionState> {
        self.sessions.iter_mut().find(|s| s.session_id == id)
    }
}

impl Default for OrchestratorState {
    fn default() -> Self {
        Self {
            mission_watch_id: None,
            mission_watch: None,
            sessions: Vec::new(),
            active_session_index: None,
            input: String::new(),
            cursor_pos: 0,
            history: Vec::new(),
            history_index: None,
            saved_input: String::new(),
            pending_prompt: None,
            pending_history: None,
            pending_resume_session_id: None,
            pending_seed_messages: None,
            stored: None,
            configured_model: String::new(),
            recovering: false,
            recovery_attempts: 0,
            recovery_prompt: None,
            recovery_history: None,
            create_in_flight: false,
            pending_model_selection: None,
            plan_split_percent: 67,
            plan_dragging: false,
            engagement: common::acp_ext::DEFAULT_ENGAGEMENT.to_string(),
        }
    }
}

impl App {
    //
    // Append a message to the on-disk session record. Best-effort:
    // disk errors are swallowed so transient I/O failures don't
    // disrupt the running TUI.
    //

    //
    // Populate the TUI with a saved orchestrator session so the user
    // sees prior turns immediately. The saved messages are also queued
    // as pending_history so the next service-side session is seeded
    // with the same context.
    //

    pub(crate) fn seed_orchestrator_resume(&mut self, stored: crate::session_store::StoredSession) {
        let mut entries: Vec<ConversationEntry> = Vec::new();
        let history: Vec<(String, String)> = stored
            .messages
            .iter()
            .map(|m| (m.role.clone(), m.text.clone()))
            .collect();

        for m in &stored.messages {
            match m.role.as_str() {
                "user" => entries.push(ConversationEntry::UserPrompt(m.text.clone())),
                "assistant" => entries.push(ConversationEntry::AssistantText(m.text.clone())),
                _ => {}
            }
        }

        //
        // Install a placeholder session with empty session_id so the
        // saved transcript renders immediately. The Enter handler
        // checks for an empty session_id and creates a fresh
        // service-side session (seeded via pending_history) on the
        // first prompt.
        //
        let mut session = OrchestratorSessionState::new(String::new(), "Session".to_string());
        session.loaded = true;
        session.provider = stored.provider.clone();
        session.model = stored.model.clone();
        session.messages = entries;
        self.orchestrator.sessions.clear();
        self.orchestrator.sessions.push(session);
        self.orchestrator.active_session_index = Some(0);

        if let Some(engagement) = stored.engagement.clone() {
            self.orchestrator.engagement = engagement;
        }
        self.orchestrator.pending_history = Some(history);
        self.orchestrator.pending_resume_session_id = if stored.session_id.is_empty() {
            None
        } else {
            Some(stored.session_id.clone())
        };
        self.orchestrator.stored = Some(stored);
    }

    pub(crate) fn persist_message(&mut self, role: &str, text: &str) {
        let Some(stored) = self.orchestrator.stored.as_mut() else {
            return;
        };
        //
        // De-dupe: ACP user-prompt notifications echo back our local
        // input so we don't want to record the same turn twice.
        //
        if stored
            .messages
            .last()
            .map(|m| m.role == role && m.text == text)
            .unwrap_or(false)
        {
            return;
        }
        stored.messages.push(crate::session_store::StoredMessage {
            role: role.to_string(),
            text: text.to_string(),
        });
        let _ = crate::session_store::save(stored);
    }

    //
    // Start a fresh orchestrator conversation via standard ACP:
    // session/close (if any) then session/new. The service holds a
    // shared MCP client, so warm close+new is milliseconds after the
    // first connect. Prior session files under ~/.praxis/sessions/ are
    // left for `praxis --resume`.
    //

    pub(crate) async fn clear_orchestrator_session(&mut self) {
        //
        // Abort any in-flight recovery so a delayed retry cannot
        // recreate the old conversation after we start fresh.
        //
        self.orchestrator.recovering = false;
        self.orchestrator.recovery_attempts = 0;
        self.orchestrator.recovery_prompt = None;
        self.orchestrator.recovery_history = None;
        self.orchestrator.create_in_flight = false;
        self.orchestrator.pending_model_selection = None;

        let active_sid = self
            .orchestrator
            .active_session()
            .map(|s| s.session_id.clone())
            .filter(|s| !s.is_empty());
        if let Some(sid) = active_sid {
            //
            // Await close so session/new cannot race service-side
            // teardown (bridge commands are otherwise concurrent).
            //
            let _ = self.acp.close_session(&sid).await;
        }

        self.orchestrator.stored = None;
        self.orchestrator.sessions.clear();
        self.orchestrator.active_session_index = None;
        self.orchestrator.pending_history = None;
        self.orchestrator.pending_resume_session_id = None;
        self.orchestrator.pending_seed_messages = None;
        self.orchestrator.pending_prompt = None;

        self.create_new_orchestrator_session().await;
    }

    pub(crate) async fn create_new_orchestrator_session(&mut self) {
        //
        // A second session/new while one is already outstanding replaces
        // the first service session and can steal/drop a pending_prompt
        // that was already attached to the first SessionCreated.
        //
        if self.orchestrator.create_in_flight {
            return;
        }

        let history = self.orchestrator.pending_history.take().unwrap_or_default();
        let resume_session_id = self.orchestrator.pending_resume_session_id.take();
        self.orchestrator.create_in_flight = true;
        let engagement = self.orchestrator.engagement.clone();
        if let Err(e) = self
            .acp
            .create_session(".", None, &engagement, history, resume_session_id.as_deref())
            .await
        {
            self.orchestrator.create_in_flight = false;
            self.push_orchestrator_error(format!("Failed to create session: {e}"));
        }
    }

    //
    // Attach an error to the active/streaming session, or install a
    // placeholder empty-id session so the message is visible (e.g.
    // create failed after /clear left sessions empty).
    //
    pub(crate) fn push_orchestrator_error(&mut self, message: String) {
        let idx = self
            .orchestrator
            .sessions
            .iter()
            .position(|s| s.is_streaming)
            .or(self.orchestrator.active_session_index);

        if let Some(session) = idx.and_then(|i| self.orchestrator.sessions.get_mut(i)) {
            session.is_streaming = false;
            session.messages.push(ConversationEntry::Error(message));
            return;
        }

        let mut session = OrchestratorSessionState::new(String::new(), "Session".to_string());
        session.loaded = true;
        session.messages.push(ConversationEntry::Error(message));
        self.orchestrator.sessions.clear();
        self.orchestrator.sessions.push(session);
        self.orchestrator.active_session_index = Some(0);
    }

    //
    // An empty session id is the local placeholder used to show a failed
    // session/new error. A later explicit model choice replaces that failed
    // attempt, so its stale errors must not be copied into the new session.
    //
    pub(crate) fn discard_empty_orchestrator_placeholder(&mut self) {
        discard_empty_active_orchestrator_session(&mut self.orchestrator);
    }

    //
    // Issue a fresh session/new as part of recovering a lost session.
    // Re-populates pending_prompt/pending_history each call because
    // create_new_orchestrator_session consumes them, and keeps the current
    // session in a streaming state so the UI reads as "reconnecting"
    // rather than a dead turn.
    //

    pub(crate) async fn attempt_orchestrator_recovery(&mut self) {
        self.orchestrator.pending_prompt = self.orchestrator.recovery_prompt.clone();
        self.orchestrator.pending_history = self.orchestrator.recovery_history.clone();

        if let Some(session) = self.orchestrator.active_session_mut() {
            session.is_streaming = true;
        }

        //
        // Recovery must always issue a fresh session/new; clear any stale
        // in-flight guard left by a prior failed create.
        //
        self.orchestrator.create_in_flight = false;
        self.create_new_orchestrator_session().await;
    }

    //
    // A recovery recreate attempt failed (service still starting). Retry
    // with backoff up to RECOVERY_MAX_ATTEMPTS, then give up with a
    // visible, actionable error.
    //

    pub(crate) fn schedule_orchestrator_recovery_retry(&mut self) {
        self.orchestrator.recovery_attempts += 1;
        let attempt = self.orchestrator.recovery_attempts;

        if attempt >= RECOVERY_MAX_ATTEMPTS {
            self.orchestrator.recovering = false;
            self.orchestrator.recovery_attempts = 0;
            self.orchestrator.recovery_prompt = None;
            self.orchestrator.recovery_history = None;
            self.orchestrator.pending_prompt = None;
            self.orchestrator.pending_seed_messages = None;

            let idx = self
                .orchestrator
                .sessions
                .iter()
                .position(|s| s.is_streaming)
                .or(self.orchestrator.active_session_index);
            if let Some(session) = idx.and_then(|i| self.orchestrator.sessions.get_mut(i)) {
                session.is_streaming = false;
                session.messages.push(ConversationEntry::Error(
                    "Could not reconnect to the orchestrator service after several attempts — it may still be starting. Send another message to retry, or /clear to start fresh.".to_string(),
                ));
            }
            return;
        }

        let delay = recovery_backoff_ms(attempt);
        if let Some(tx) = self.event_tx.clone() {
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                let _ = tx.send(crate::event::AppEvent::OrchestratorRetryRecovery);
            });
        }
    }

    pub(crate) async fn handle_orchestrator_key(&mut self, key: KeyEvent) {
        if self.handle_orchestrator_permission_key(key) {
            return;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.open_save_session();
                    return;
                }
                KeyCode::Char('c') => {
                    if self.orchestrator.mission_watch.take().is_some() {
                        self.orchestrator.mission_watch_id = None;
                        self.push_mission_output(Ok(
                            "Detached from mission; it continues running.".into(),
                        ));
                    }
                    if let Some(session) = self.orchestrator.active_session() {
                        if session.is_streaming {
                            let sid = session.session_id.clone();
                            let _ = self.acp.cancel_prompt(&sid).await;
                        }
                    }
                    return;
                }
                KeyCode::Char('e') => {
                    if let Some(session) = self.orchestrator.active_session_mut() {
                        if key.modifiers.contains(KeyModifiers::ALT) {
                            session.tools_full = !session.tools_full;
                            if session.tools_full {
                                session.tools_expanded = true;
                            }
                        } else {
                            session.tools_expanded = !session.tools_expanded;
                            if !session.tools_expanded {
                                session.tools_full = false;
                            }
                        }
                    }
                    return;
                }
                _ => {}
            }
        }

        if input::wants_newline(key) {
            input::insert_newline(
                &mut self.orchestrator.input,
                &mut self.orchestrator.cursor_pos,
            );
            return;
        }

        match key.code {
            KeyCode::Enter if input::wants_submit(key) => {
                let input = self.orchestrator.input.trim().to_string();
                let is_streaming = self
                    .orchestrator
                    .active_session()
                    .map(|s| s.is_streaming)
                    .unwrap_or(false);

                if !input.is_empty() && (!is_streaming || input.starts_with("/mission")) {
                    //
                    // Save to history.
                    //
                    self.orchestrator.history.push(input.clone());
                    self.orchestrator.history_index = None;

                    //
                    // Handle / commands.
                    //
                    if input.starts_with('/') {
                        self.orchestrator.input.clear();
                        self.orchestrator.cursor_pos = 0;
                        self.popup = None;
                        self.handle_slash_command(&input).await;
                        return;
                    }

                    //
                    // Create a session if none exists (or create is still
                    // outstanding after /clear / init). The prompt is
                    // held in pending_prompt and sent on SessionCreated.
                    //

                    let needs_create = self.orchestrator.create_in_flight
                        || self
                            .orchestrator
                            .active_session()
                            .map(|s| s.session_id.is_empty())
                            .unwrap_or(true);
                    if needs_create {
                        self.orchestrator.pending_prompt = Some(input.clone());
                        self.orchestrator.input.clear();
                        self.orchestrator.cursor_pos = 0;
                        //
                        // create_new is a no-op when create_in_flight —
                        // only queue the prompt for the outstanding create.
                        //
                        self.create_new_orchestrator_session().await;
                        return;
                    }

                    if let Some(session) = self.orchestrator.active_session_mut() {
                        session
                            .messages
                            .push(ConversationEntry::UserPrompt(input.clone()));
                        session.is_streaming = true;
                        session.scroll_offset = 0;
                        session.prompt_seq += 1;

                        let session_id = session.session_id.clone();
                        self.orchestrator.input.clear();
                        self.orchestrator.cursor_pos = 0;

                        if let Err(e) = self.acp.send_prompt(&session_id, &input).await {
                            if let Some(session) = self.orchestrator.active_session_mut() {
                                session
                                    .messages
                                    .push(ConversationEntry::Error(format!("Send failed: {}", e)));
                                session.is_streaming = false;
                            }
                        }
                    }
                }
            }
            KeyCode::Char(c) if c != '\n' => {
                //
                // Opening / at start of empty input opens command palette.
                // Literal '\n' is handled by wants_newline above.
                //
                input::insert_char(
                    &mut self.orchestrator.input,
                    &mut self.orchestrator.cursor_pos,
                    c,
                );

                //
                // Open command palette when typing / at start.
                //
                if c == '/' && self.orchestrator.input == "/" {
                    self.open_command_palette();
                } else if self.popup.is_some() && self.orchestrator.input.starts_with('/') {
                    //
                    // Update palette filter as user types more.
                    //
                    if let Some(ref mut popup) = self.popup {
                        if matches!(popup.kind, PopupKind::CommandPalette) {
                            popup.filter = self.orchestrator.input[1..].to_string();
                            popup.selected = 0;
                        }
                    }
                } else {
                    self.popup = None;
                }
            }
            KeyCode::Backspace => {
                if input::backspace(
                    &mut self.orchestrator.input,
                    &mut self.orchestrator.cursor_pos,
                ) {
                    //
                    // Update or close command palette on backspace.
                    //
                    if self.orchestrator.input.starts_with('/') {
                        if let Some(ref mut popup) = self.popup {
                            if matches!(popup.kind, PopupKind::CommandPalette) {
                                popup.filter = self.orchestrator.input[1..].to_string();
                                popup.selected = 0;
                            }
                        }
                    } else {
                        if self
                            .popup
                            .as_ref()
                            .is_some_and(|p| matches!(p.kind, PopupKind::CommandPalette))
                        {
                            self.popup = None;
                        }
                    }
                }
            }
            KeyCode::Delete => {
                input::delete(&mut self.orchestrator.input, &self.orchestrator.cursor_pos);
            }
            KeyCode::Left => {
                input::move_left(&self.orchestrator.input, &mut self.orchestrator.cursor_pos);
            }
            KeyCode::Right => {
                input::move_right(&self.orchestrator.input, &mut self.orchestrator.cursor_pos);
            }
            KeyCode::Home => {
                input::move_home(&mut self.orchestrator.cursor_pos);
            }
            KeyCode::End => {
                input::move_end(&self.orchestrator.input, &mut self.orchestrator.cursor_pos);
            }
            KeyCode::Up => {
                //
                // Prefer line movement inside a multi-line draft; fall
                // back to history when already on the first line.
                //
                if !input::move_line_up(&self.orchestrator.input, &mut self.orchestrator.cursor_pos)
                {
                    input::history_up(
                        &mut self.orchestrator.input,
                        &mut self.orchestrator.cursor_pos,
                        &self.orchestrator.history,
                        &mut self.orchestrator.history_index,
                        &mut self.orchestrator.saved_input,
                    );
                }
            }
            KeyCode::Down => {
                if !input::move_line_down(
                    &self.orchestrator.input,
                    &mut self.orchestrator.cursor_pos,
                ) {
                    input::history_down(
                        &mut self.orchestrator.input,
                        &mut self.orchestrator.cursor_pos,
                        &self.orchestrator.history,
                        &mut self.orchestrator.history_index,
                        &self.orchestrator.saved_input,
                    );
                }
            }
            KeyCode::Esc => {
                self.orchestrator.input.clear();
                self.orchestrator.cursor_pos = 0;
                self.popup = None;
            }
            KeyCode::PageUp => {
                if let Some(session) = self.orchestrator.active_session_mut() {
                    session.scroll_offset = session.scroll_offset.saturating_add(10);
                }
                self.clamp_scroll();
            }
            KeyCode::PageDown => {
                if let Some(session) = self.orchestrator.active_session_mut() {
                    session.scroll_offset = session.scroll_offset.saturating_sub(10);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn push_mission_output(&mut self, result: Result<String, String>) {
        if self.orchestrator.active_session().is_none() {
            self.orchestrator
                .sessions
                .push(OrchestratorSessionState::new(
                    String::new(),
                    "Session".into(),
                ));
            self.orchestrator.active_session_index = Some(self.orchestrator.sessions.len() - 1);
        }
        if let Some(session) = self.orchestrator.active_session_mut() {
            session.messages.push(match result {
                Ok(text) => ConversationEntry::Info(text),
                Err(error) => ConversationEntry::Error(error),
            });
            session.scroll_offset = 0;
        }
    }

    fn handle_mission_command(&mut self, input: &str) {
        use crate::commands::mission::{self, MissionSubcommand};
        if input == "detach" {
            self.orchestrator.mission_watch.take();
            self.orchestrator.mission_watch_id = None;
            self.push_mission_output(Ok("Detached; mission continues. Use /mission pause ID or /mission cancel ID to stop it.".into()));
            return;
        }
        let args = match mission::parse(input) {
            Ok(args) => args,
            Err(error) => {
                self.push_mission_output(Err(error.to_string()));
                return;
            }
        };
        let Some(tx) = self.event_tx.clone() else {
            return;
        };
        let client = self.client.clone();
        if let MissionSubcommand::Watch { id, after } = args.command {
            self.orchestrator.mission_watch.take();
            let token = tokio_util::sync::CancellationToken::new();
            self.orchestrator.mission_watch = Some(token.clone().drop_guard());
            let watch_id = uuid::Uuid::new_v4().to_string();
            self.orchestrator.mission_watch_id = Some(watch_id.clone());
            self.push_mission_output(Ok(format!(
                "Watching mission {id}. /mission detach leaves it running."
            )));
            tokio::spawn(async move {
                let result = tokio::select! {
                    _ = token.cancelled() => return,
                    result = mission::watch(&client, id, after, |response| {
                        tx.send(AppEvent::MissionOutput {
                            watch_id: Some(watch_id.clone()),
                            result: Ok(mission::format_response(&response, args.json)),
                        }).is_ok()
                    }) => result,
                };
                let _ = tx.send(AppEvent::MissionOutput {
                    watch_id: Some(watch_id),
                    result: result
                        .map(|_| "Mission watch ended; use attach to reconnect.".into())
                        .map_err(|e| e.to_string()),
                });
            });
        } else {
            let command = match args.command.into_request() {
                Ok(command) => command,
                Err(error) => {
                    self.push_mission_output(Err(error.to_string()));
                    return;
                }
            };
            tokio::spawn(async move {
                let result = client
                    .mission(command)
                    .await
                    .map(|response| mission::format_response(&response, args.json))
                    .map_err(|e| e.to_string());
                let _ = tx.send(AppEvent::MissionOutput {
                    watch_id: None,
                    result,
                });
            });
        }
    }

    //
    // While the service waits on an approval, a/l/d answer it (allow once,
    // always allow this tool for the session, deny). Ctrl+C cancels the
    // approval and falls through to cancelling the turn.
    //
    fn handle_orchestrator_permission_key(&mut self, key: KeyEvent) -> bool {
        let Some(session) = self.orchestrator.active_session_mut() else {
            return false;
        };
        if session.pending_permission.is_none() {
            return false;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('c')
                && let Some(perm) = session.pending_permission.take()
            {
                self.acp.resolve_permission(
                    &perm.permission_id,
                    agent_client_protocol::schema::RequestPermissionOutcome::Cancelled,
                );
            }
            return false;
        }

        let decision = match key.code {
            KeyCode::Char('a') | KeyCode::Char('A') => common::PermissionDecision::Allow,
            KeyCode::Char('l') | KeyCode::Char('L') => common::PermissionDecision::AllowAlways,
            KeyCode::Char('d') | KeyCode::Char('D') => common::PermissionDecision::Deny,
            _ => return false,
        };
        if let Some(perm) = session.pending_permission.take() {
            let outcome = super::nodes::decision_to_outcome(&perm.options, decision);
            self.acp.resolve_permission(&perm.permission_id, outcome);
        }
        true
    }

    //
    // Release any approval still pending on orchestrator sessions so the
    // ACP bridge does not hold the request open after the turn ended.
    //
    fn cancel_orchestrator_permissions(&mut self) {
        for session in &mut self.orchestrator.sessions {
            if let Some(perm) = session.pending_permission.take() {
                self.acp.resolve_permission(
                    &perm.permission_id,
                    agent_client_protocol::schema::RequestPermissionOutcome::Cancelled,
                );
            }
        }
    }

    //
    // /engagement shows the current engagement; /engagement <name> switches
    // to another one and starts a fresh session so the new engagement's
    // memory is loaded.
    //
    async fn handle_engagement_command(&mut self, arg: &str) {
        if arg.is_empty() {
            let message = format!(
                "Engagement: {} (orchestrator memory is scoped to it). Use /engagement <name> to switch; this starts a fresh session.",
                self.orchestrator.engagement
            );
            if let Some(session) = self.orchestrator.active_session_mut() {
                session.messages.push(ConversationEntry::Info(message));
            }
            return;
        }
        let name = common::acp_ext::normalize_engagement(arg);
        if name == self.orchestrator.engagement {
            if let Some(session) = self.orchestrator.active_session_mut() {
                session.messages.push(ConversationEntry::Info(format!(
                    "Already in engagement {}",
                    name
                )));
            }
            return;
        }
        self.orchestrator.engagement = name;
        self.clear_orchestrator_session().await;
    }

    pub(crate) async fn handle_slash_command(&mut self, input: &str) {
        let cmd = input.trim_start_matches('/').trim();
        let (cmd, arg) = cmd
            .split_once(char::is_whitespace)
            .map(|(c, a)| (c, a.trim()))
            .unwrap_or((cmd, ""));

        if cmd == "mission" || cmd.starts_with("mission ") {
            self.handle_mission_command(cmd.strip_prefix("mission").unwrap().trim());
            return;
        }

        match cmd {
            "clear" => {
                self.clear_orchestrator_session().await;
            }
            "model" => {
                self.open_model_select().await;
            }
            "engagement" => {
                self.handle_engagement_command(arg).await;
            }
            _ => {
                if let Some(session) = self.orchestrator.active_session_mut() {
                    session.messages.push(ConversationEntry::Error(format!(
                        "Unknown command: /{}",
                        cmd
                    )));
                }
            }
        }
    }

    pub(crate) async fn handle_acp_notification(&mut self, notif: AcpNotification) {
        match notif {
            AcpNotification::SessionCreated {
                session_id,
                provider,
                model,
                engagement,
            } => {
                if let Some(engagement) = engagement {
                    self.orchestrator.engagement = engagement;
                }
                //
                // One orchestrator session per client. Drop any prior
                // local session state and install the new one.
                //

                self.orchestrator.create_in_flight = false;
                self.orchestrator.pending_model_selection = None;

                let label = "Session".to_string();
                let mut session = OrchestratorSessionState::new(session_id.clone(), label);
                session.loaded = true;
                session.provider = provider.clone();
                session.model = model.clone();
                if let Some(seed) = self.orchestrator.pending_seed_messages.take() {
                    session.messages = seed;
                } else if let Some(existing) = self.orchestrator.active_session() {
                    //
                    // Carry messages over from a resume placeholder
                    // (empty session_id) so the prior transcript stays
                    // visible after the service confirms creation.
                    //
                    if existing.session_id.is_empty() {
                        session.messages = existing
                            .messages
                            .iter()
                            .map(clone_conversation_entry)
                            .collect();
                    }
                }
                self.orchestrator.sessions.clear();
                self.orchestrator.sessions.push(session);
                self.orchestrator.active_session_index = Some(0);

                //
                // Session is live — clear any in-progress recovery.
                //
                self.orchestrator.recovering = false;
                self.orchestrator.recovery_attempts = 0;
                self.orchestrator.recovery_prompt = None;
                self.orchestrator.recovery_history = None;

                //
                // Initialise the on-disk record for this session. If we
                // were resuming, carry the prior stored history forward
                // under the new session_id.
                //
                let mut stored = self.orchestrator.stored.take().unwrap_or_else(|| {
                    crate::session_store::StoredSession::new(session_id.clone())
                });
                stored.session_id = session_id.clone();
                stored.provider = provider;
                stored.model = model;
                stored.engagement = Some(self.orchestrator.engagement.clone());
                let _ = crate::session_store::save(&stored);
                self.orchestrator.stored = Some(stored);

                //
                // If there's a pending prompt (from typing on the welcome
                // screen before any session existed), send it now.
                //

                if let Some(prompt) = self.orchestrator.pending_prompt.take() {
                    if let Some(session) = self.orchestrator.active_session_mut() {
                        session
                            .messages
                            .push(ConversationEntry::UserPrompt(prompt.clone()));
                        session.is_streaming = true;
                        session.prompt_seq += 1;
                    }
                    let _ = self.acp.send_prompt(&session_id, &prompt).await;
                }
            }

            AcpNotification::SessionClosed { session_id } => {
                if let Some(idx) = self
                    .orchestrator
                    .sessions
                    .iter()
                    .position(|s| s.session_id == session_id)
                {
                    self.orchestrator.sessions.remove(idx);

                    //
                    // Fix up the active index after removal.
                    //
                    if self.orchestrator.sessions.is_empty() {
                        self.orchestrator.active_session_index = None;
                    } else if let Some(active) = self.orchestrator.active_session_index {
                        if active >= self.orchestrator.sessions.len() {
                            self.orchestrator.active_session_index =
                                Some(self.orchestrator.sessions.len() - 1);
                        } else if active > idx {
                            self.orchestrator.active_session_index = Some(active - 1);
                        }
                    }
                }
            }

            AcpNotification::SessionLost { session_id, prompt } => {
                //
                // The service no longer has this orchestrator session (it
                // most likely restarted). Recreate a fresh session and
                // resend the prompt so the turn isn't dead-ended.
                //
                // If we're already recovering, this is a stale duplicate
                // (e.g. the user sent another prompt to the dead session
                // mid-recovery) — the in-flight recovery already resends the
                // original prompt, so ignore it rather than restarting.
                //
                if self.orchestrator.recovering {
                    return;
                }
                self.orchestrator.recovering = true;
                self.orchestrator.recovery_attempts = 0;
                self.orchestrator.recovery_prompt = Some(prompt.clone());

                //
                // Preserve the visible transcript across the recreate. Drop
                // the trailing user prompt — it is resent and re-added when
                // the new session is confirmed.
                //
                let mut seed: Vec<ConversationEntry> = self
                    .orchestrator
                    .session_by_id_mut(&session_id)
                    .map(|s| s.messages.iter().map(clone_conversation_entry).collect())
                    .unwrap_or_default();
                if matches!(seed.last(), Some(ConversationEntry::UserPrompt(t)) if *t == prompt) {
                    seed.pop();
                }
                self.orchestrator.pending_seed_messages = Some(seed);

                //
                // Reseed the model context from the on-disk record so the
                // recreated service session isn't blank. Held in
                // recovery_history so it survives across retry attempts.
                //
                if let Some(stored) = self.orchestrator.stored.as_ref() {
                    let history: Vec<(String, String)> = stored
                        .messages
                        .iter()
                        .map(|m| (m.role.clone(), m.text.clone()))
                        .collect();
                    if !history.is_empty() {
                        self.orchestrator.recovery_history = Some(history);
                    }
                }

                self.attempt_orchestrator_recovery().await;
            }

            AcpNotification::InitializeResult => {}

            AcpNotification::UserPrompt { session_id, text } => {
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    //
                    // Only add if the message isn't already there (replay).
                    //

                    let already = session
                        .messages
                        .iter()
                        .any(|m| matches!(m, ConversationEntry::UserPrompt(t) if t == &text));
                    if !already {
                        session
                            .messages
                            .push(ConversationEntry::UserPrompt(text.clone()));
                    }
                }
                self.persist_message("user", &text);
            }

            AcpNotification::TextContent { session_id, text } => {
                if self.dispatch_node_text_chunk(&session_id, &text) {
                    return;
                }
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    session.active_tool = None;

                    match session.messages.last_mut() {
                        Some(ConversationEntry::AssistantText(existing)) => {
                            close_thought(existing);
                            existing.push_str(&text);
                        }
                        _ => {
                            //
                            // A fresh AssistantText entry opens — restart the
                            // typewriter reveal so characters type in instead
                            // of popping in as a chunk.
                            //
                            session.revealed_chars = 0;
                            session
                                .messages
                                .push(ConversationEntry::AssistantText(text));
                        }
                    }
                }
            }

            AcpNotification::ThoughtContent { session_id, text } => {
                //
                // Node sessions do not render reasoning; keep their
                // transcript unchanged.
                //
                if self
                    .nodes
                    .sessions
                    .values()
                    .any(|s| s.session_id.as_deref() == Some(session_id.as_str()))
                {
                    return;
                }
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    session.active_tool = None;
                    match session.messages.last_mut() {
                        Some(ConversationEntry::AssistantText(existing)) => {
                            append_thought(existing, &text);
                        }
                        _ => {
                            session.revealed_chars = 0;
                            let mut entry = String::new();
                            append_thought(&mut entry, &text);
                            session.messages.push(ConversationEntry::AssistantText(entry));
                        }
                    }
                }
            }

            AcpNotification::ToolCall {
                session_id,
                tool_id,
                name,
                raw_input,
            } => {
                //
                // Node-session sessions live in app.nodes.sessions; check
                // there first so cursor/claude tool calls render inline in
                // the node-session view.
                //
                if self.dispatch_node_tool_call(&session_id, &tool_id, &name, raw_input.clone()) {
                    return;
                }
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    if let Some(ConversationEntry::AssistantText(existing)) =
                        session.messages.last_mut()
                    {
                        close_thought(existing);
                    }
                    if name != "report_plan" {
                        session.active_tool = Some(name.clone());
                        session.active_tool_input = raw_input.clone();
                        session.messages.push(ConversationEntry::Tool {
                            tool_id,
                            name,
                            input: raw_input,
                            outcome: None,
                        });
                    }
                }
            }

            AcpNotification::ToolResult {
                session_id,
                tool_id,
                success,
                result,
            } => {
                if self.dispatch_node_tool_result(&session_id, &tool_id, success, &result) {
                    return;
                }
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    //
                    // Pair strictly by tool_call_id. Unmatched results
                    // (report_plan is never stored as a Tool entry; plan
                    // arrives via PlanUpdate) are ignored — never fall
                    // back to active_tool/name matching, which cross-wires
                    // concurrent same-batch tools.
                    //
                    if apply_orchestrator_tool_result(
                        &mut session.messages,
                        &tool_id,
                        success,
                        result,
                    ) {
                        if !has_pending_orchestrator_tool(&session.messages) {
                            session.active_tool = None;
                            session.active_tool_input = None;
                        }
                    }
                }
            }

            AcpNotification::PlanUpdate { session_id, plan } => {
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    session.current_plan = Some(plan);
                }
            }

            AcpNotification::TokenUsage {
                session_id,
                prompt_tokens,
                completion_tokens,
                total_tokens,
            } => {
                if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    session.prompt_tokens += prompt_tokens;
                    session.completion_tokens += completion_tokens;
                    session.total_tokens += total_tokens;
                }
            }

            AcpNotification::PromptComplete { .. } => {
                self.cancel_orchestrator_permissions();
                //
                // A turn completed, so any prior session-loss recovery
                // succeeded — clear the guard.
                //
                self.orchestrator.recovering = false;
                self.orchestrator.recovery_attempts = 0;
                self.orchestrator.recovery_prompt = None;
                self.orchestrator.recovery_history = None;
                //
                // Find the session that was streaming, flush pending
                // tools, and snapshot the assistant turn to disk.
                //
                let mut last_assistant: Option<String> = None;
                for session in &mut self.orchestrator.sessions {
                    if session.is_streaming {
                        session.active_tool = None;
                        session.current_plan = None;
                        session.is_streaming = false;
                        last_assistant = session.messages.iter().rev().find_map(|m| {
                            if let ConversationEntry::AssistantText(t) = m {
                                Some(t.clone())
                            } else {
                                None
                            }
                        });
                        break;
                    }
                }
                if let Some(text) = last_assistant {
                    //
                    // Reasoning is display-only; resumed sessions only need
                    // the visible answer.
                    //
                    let visible = strip_thoughts(&text);
                    if !visible.trim().is_empty() {
                        self.persist_message("assistant", visible.trim());
                    }
                }
            }

            AcpNotification::PermissionRequest {
                session_id,
                permission_id,
                tool_name,
                tool_input,
                options,
            } => {
                //
                // Surface the permission prompt on whichever node-session
                // owns the session_id. Falls through silently if the
                // session isn't tracked locally — the bridge will time
                // out the request_permission and fall back to cancel.
                //
                let target = self
                    .nodes
                    .sessions
                    .iter_mut()
                    .find(|(_, s)| s.session_id.as_deref() == Some(session_id.as_str()));
                let permission = PendingPermission {
                    permission_id,
                    tool_name,
                    tool_input,
                    options,
                };
                if let Some((_, session)) = target {
                    session.pending_permission = Some(permission);
                } else if let Some(session) = self.orchestrator.session_by_id_mut(&session_id) {
                    //
                    // The orchestrator's approval gate for a mutating tool.
                    //
                    session.pending_permission = Some(permission);
                } else {
                    self.acp.resolve_permission(
                        &permission.permission_id,
                        agent_client_protocol::schema::RequestPermissionOutcome::Cancelled,
                    );
                }
            }

            AcpNotification::Error { message } => {
                self.cancel_orchestrator_permissions();
                //
                // Create failures also arrive here; release the in-flight
                // guard so the user can retry (or /clear again).
                //
                self.orchestrator.create_in_flight = false;

                if let Some(model) = self.orchestrator.pending_model_selection.take() {
                    self.select_model(&model).await;
                    return;
                }

                //
                // While recovering, an error means the recreate attempt
                // failed (the service is still coming up). Retry with
                // backoff rather than surfacing it, until the attempt cap.
                //
                if self.orchestrator.recovering {
                    self.schedule_orchestrator_recovery_retry();
                    return;
                }

                self.push_orchestrator_error(message);
            }
        }
    }
    //
    // Route a streaming text chunk to a node session matching `session_id`.
    // Returns true if the session was found and updated. Mirrors the
    // legacy SessionUpdateKind::TextChunk handling: pending tool calls
    // get a separator before fresh text, and the typewriter reveal is
    // restarted on the new text block.
    //

    fn dispatch_node_text_chunk(&mut self, session_id: &str, text: &str) -> bool {
        let Some(session) = self
            .nodes
            .sessions
            .values_mut()
            .find(|s| s.session_id.as_deref() == Some(session_id))
        else {
            return false;
        };
        session.last_activity_at = std::time::Instant::now();
        //
        // Reset the post-tool-call flag on the very first text chunk
        // after a tool call regardless of whether we inserted a
        // separator. Otherwise the flag stayed true after an empty
        // streaming_content and the SECOND text chunk got `\n\n`
        // wedged in front of it — splitting "You are" into "You" and
        // "are" on separate lines.
        //
        if session.had_tool_call {
            if !session.streaming_content.is_empty() {
                session.streaming_content.push_str("\n\n");
            }
            session.had_tool_call = false;
        }
        session.streaming_content.push_str(text);
        true
    }

    fn dispatch_node_tool_call(
        &mut self,
        session_id: &str,
        tool_id: &str,
        name: &str,
        raw_input: Option<String>,
    ) -> bool {
        let Some(session) = self
            .nodes
            .sessions
            .values_mut()
            .find(|s| s.session_id.as_deref() == Some(session_id))
        else {
            return false;
        };
        session.last_activity_at = std::time::Instant::now();
        session.had_tool_call = true;
        session.tool_calls.push(ToolCallEntry {
            tool_name: name.to_string(),
            tool_id: tool_id.to_string(),
            input: raw_input.unwrap_or_default(),
            output: None,
            is_error: false,
        });
        true
    }

    fn dispatch_node_tool_result(
        &mut self,
        session_id: &str,
        tool_id: &str,
        success: bool,
        result: &str,
    ) -> bool {
        let Some(session) = self
            .nodes
            .sessions
            .values_mut()
            .find(|s| s.session_id.as_deref() == Some(session_id))
        else {
            return false;
        };
        session.last_activity_at = std::time::Instant::now();
        if let Some(tc) = session.tool_calls.iter_mut().find(|t| t.tool_id == tool_id) {
            tc.output = Some(result.to_string());
            tc.is_error = !success;
        }
        true
    }

    pub(crate) fn cycle_tools_display(&mut self) {
        if let Some(session) = self.orchestrator.active_session_mut() {
            if !session.tools_expanded {
                session.tools_expanded = true;
            } else if !session.tools_full {
                session.tools_full = true;
            } else {
                session.tools_expanded = false;
                session.tools_full = false;
            }
        }
    }

}

//
// Reasoning is stored inline in AssistantText entries as `<think>` blocks so
// it renders through the same thinking segment used for models that emit
// literal think tags. A block stays open while thought chunks stream and is
// closed when visible text or a tool call follows.
//

fn has_open_thought(entry: &str) -> bool {
    match (entry.rfind("<think>"), entry.rfind("</think>")) {
        (Some(open), Some(close)) => open > close,
        (Some(_), None) => true,
        _ => false,
    }
}

pub(crate) fn append_thought(entry: &mut String, text: &str) {
    if !has_open_thought(entry) {
        entry.push_str("<think>");
    }
    entry.push_str(text);
}

pub(crate) fn close_thought(entry: &mut String) {
    if has_open_thought(entry) {
        entry.push_str("</think>");
    }
}

fn strip_thoughts(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

//
// Pair a tool-result notification to a pending Tool conversation entry by
// tool_call_id only. Returns true when an entry was updated.
//
// Unmatched ids (e.g. report_plan, which is never pushed as a Tool entry)
// are intentionally ignored — never match by name / active_tool, which
// would attach a report_plan result onto a concurrent sibling tool.
//
fn apply_orchestrator_tool_result(
    messages: &mut [ConversationEntry],
    tool_id: &str,
    success: bool,
    result: String,
) -> bool {
    let matched = messages.iter_mut().find_map(|m| match m {
        ConversationEntry::Tool {
            tool_id: id,
            outcome: outcome @ None,
            ..
        } if *id == tool_id => Some(outcome),
        _ => None,
    });
    if let Some(slot) = matched {
        *slot = Some(ToolOutcome {
            success,
            result: Some(result),
        });
        true
    } else {
        false
    }
}

fn has_pending_orchestrator_tool(messages: &[ConversationEntry]) -> bool {
    messages
        .iter()
        .any(|m| matches!(m, ConversationEntry::Tool { outcome: None, .. }))
}

fn discard_empty_active_orchestrator_session(orchestrator: &mut OrchestratorState) {
    let has_empty_active_session = orchestrator
        .active_session()
        .map(|session| session.session_id.is_empty())
        .unwrap_or(false);

    if has_empty_active_session {
        orchestrator.sessions.clear();
        orchestrator.active_session_index = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending_tool(tool_id: &str, name: &str) -> ConversationEntry {
        ConversationEntry::Tool {
            tool_id: tool_id.to_string(),
            name: name.to_string(),
            input: None,
            outcome: None,
        }
    }

    #[test]
    fn pairs_result_by_tool_id_not_name() {
        let mut messages = vec![
            pending_tool("uuid-a", "node_list"),
            pending_tool("uuid-b", "node_list"),
        ];

        assert!(apply_orchestrator_tool_result(
            &mut messages,
            "uuid-b",
            true,
            "second".into(),
        ));

        match &messages[0] {
            ConversationEntry::Tool {
                tool_id,
                outcome: None,
                ..
            } => assert_eq!(tool_id, "uuid-a"),
            other => panic!("first entry should still be pending: {:?}", other_debug(other)),
        }
        match &messages[1] {
            ConversationEntry::Tool {
                tool_id,
                outcome: Some(o),
                ..
            } => {
                assert_eq!(tool_id, "uuid-b");
                assert!(o.success);
                assert_eq!(o.result.as_deref(), Some("second"));
            }
            _ => panic!("second entry should be completed"),
        }
    }

    #[test]
    fn report_plan_result_does_not_consume_pending_sibling() {
        //
        // report_plan ToolCall is never stored; its ToolResult must be a
        // no-op and must not fill the pending node_list entry.
        //
        let mut messages = vec![pending_tool("uuid-node", "node_list")];

        assert!(!apply_orchestrator_tool_result(
            &mut messages,
            "uuid-plan",
            true,
            r#"{"status":"success"}"#.into(),
        ));

        match &messages[0] {
            ConversationEntry::Tool {
                tool_id,
                name,
                outcome: None,
                ..
            } => {
                assert_eq!(tool_id, "uuid-node");
                assert_eq!(name, "node_list");
            }
            _ => panic!("node_list must remain pending after unmatched report_plan result"),
        }
        assert!(has_pending_orchestrator_tool(&messages));
    }

    #[test]
    fn unmatched_result_does_not_create_ghost_entry() {
        let mut messages = vec![pending_tool("uuid-a", "agent_list")];
        assert!(!apply_orchestrator_tool_result(
            &mut messages,
            "unknown-id",
            false,
            "err".into(),
        ));
        assert_eq!(messages.len(), 1);
        assert!(has_pending_orchestrator_tool(&messages));
    }

    #[test]
    fn discarding_empty_placeholder_removes_prior_create_error() {
        let mut state = OrchestratorState::default();
        let mut session = OrchestratorSessionState::new(String::new(), "Session".to_string());
        session.messages.push(ConversationEntry::Error(
            "No model selected for Orchestrator".to_string(),
        ));
        state.sessions.push(session);
        state.active_session_index = Some(0);

        discard_empty_active_orchestrator_session(&mut state);

        assert!(state.sessions.is_empty());
        assert_eq!(state.active_session_index, None);
    }

    #[test]
    fn discarding_placeholder_keeps_live_session() {
        let mut state = OrchestratorState::default();
        state.sessions.push(OrchestratorSessionState::new(
            "live-session".to_string(),
            "Session".to_string(),
        ));
        state.active_session_index = Some(0);

        discard_empty_active_orchestrator_session(&mut state);

        assert_eq!(state.sessions.len(), 1);
        assert_eq!(state.sessions[0].session_id, "live-session");
        assert_eq!(state.active_session_index, Some(0));
    }

    #[test]
    fn thought_chunks_open_and_close_think_block() {
        let mut entry = String::new();
        append_thought(&mut entry, "Let me ");
        append_thought(&mut entry, "check.");
        assert_eq!(entry, "<think>Let me check.");
        close_thought(&mut entry);
        entry.push_str("Done.");
        assert_eq!(entry, "<think>Let me check.</think>Done.");
        close_thought(&mut entry);
        assert_eq!(entry, "<think>Let me check.</think>Done.");
        append_thought(&mut entry, "More");
        assert_eq!(entry, "<think>Let me check.</think>Done.<think>More");
        assert_eq!(strip_thoughts(&entry), "Done.");
    }

    fn other_debug(entry: &ConversationEntry) -> String {
        match entry {
            ConversationEntry::Tool { tool_id, name, outcome, .. } => {
                format!("Tool {{ tool_id={tool_id}, name={name}, outcome={} }}", outcome.is_some())
            }
            ConversationEntry::UserPrompt(_) => "UserPrompt".into(),
            ConversationEntry::AssistantText(_) => "AssistantText".into(),
            ConversationEntry::Info(_) => "Info".into(),
            ConversationEntry::Error(_) => "Error".into(),
        }
    }
}
