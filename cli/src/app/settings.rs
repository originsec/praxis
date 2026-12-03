mod model_form;

use super::*;

pub use self::model_form::ModelEditForm;

//
// Selectable rows on the Orchestrator tab: approval gate, tool calling
// mode, reasoning, effort, context budget.
//
pub(crate) const ORCHESTRATOR_SETTING_ROWS: usize = 5;

#[derive(Clone, Copy, PartialEq)]
pub enum SettingsTab {
    Llm,
    Orchestrator,
    Agents,
    Intercept,
    Service,
    About,
}

pub struct SettingsState {
    pub tab: SettingsTab,
    pub selected: usize,
    pub editing: bool,
    pub edit_buffer: String,
    pub loaded: bool,
    pub status_message: Option<String>,
    pub status_message_at: Option<std::time::Instant>,

    //
    // LLM settings.
    //
    pub model_definitions: Vec<ModelDef>,
    pub model_form: Option<ModelEditForm>,
    pub orchestrator_model: String,
    pub orchestrator_max_tokens: String,
    pub semantic_ops_model: String,
    pub semantic_parser_model: String,
    pub traffic_parser_model: String,
    pub traffic_parser_body_limit_kb: String,
    pub doc_helper_model: String,
    //
    // Orchestrator behaviour (Orchestrator tab).
    //
    pub orchestrator_approval_gate: bool,
    pub orchestrator_tool_mode: String,
    pub orchestrator_thinking: bool,
    pub orchestrator_effort: String,
    pub orchestrator_context_budget: String,

    //
    // Orchestrator playbooks (Orchestrator tab). A SKILL.md that failed
    // validation is kept as a draft, keyed by the playbook it edits (None
    // for a new one), so the operator's edits are not lost.
    //
    pub playbooks: Vec<common::PlaybookInfo>,
    pub playbooks_loaded: bool,
    pub playbook_draft: Option<(Option<String>, String)>,

    pub connector_author_model: String,
    pub praxis_agent_model_ref: String,
    pub praxis_agent_thinking_effort: String,
    pub praxis_agent_enabled: bool,
    pub praxis_agent_system_prompt: String,
    pub praxis_agent_prompt_editing: bool,
    pub praxis_agent_prompt_buffer: String,

    //
    // Service settings.
    //
    pub mcp_enabled: bool,
    pub mcp_port: String,
    pub logging_enabled: bool,
    pub log_query_row_limit: String,
    pub prompt_timeout_secs: String,

    //
    // Claude Bridge settings.
    //
    pub claude_ccrv1_enabled: bool,
    pub claude_ccrv1_port: String,
    pub claude_ccrv2_enabled: bool,
    pub claude_ccrv2_port: String,

    //
    // Chain-trigger webhook listener settings.
    //
    pub webhook_enabled: bool,
    pub webhook_bind: String,
    pub webhook_port: String,

    //
    // Model select dropdown for feature assignments.
    //
    pub dropdown_open: bool,
    pub dropdown_selected: usize,
    pub dropdown_field: usize, // which model assignment field (1-8) the dropdown is for

    //
    // Agent scripts.
    //
    pub agent_scripts: Vec<common::LuaAgentScriptInfo>,
    pub agent_scripts_loaded: bool,

    //
    // LLM-assisted connector authoring (generate / repair / validate).
    //
    pub connector_form: Option<super::ConnectorAuthorForm>,
    pub connector_view: Option<super::ConnectorAuthorView>,

    //
    // Intercept targets (URLs/filters pushed to nodes). The virtual file
    // lives as TOML text on the service; we cache the parsed list and
    // any parse error here for the Intercept settings tab.
    //
    pub intercept_targets: Vec<common::InterceptTargetConfig>,
    pub intercept_targets_text: String,
    pub intercept_targets_error: Option<String>,
    pub intercept_targets_loaded: bool,

    //
    // Connection info (read-only, set at startup).
    //
    pub rabbitmq_url: String,
    pub client_id: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ModelDef {
    pub name: String,
    pub provider: String,
    pub model: String,
    #[serde(rename = "apiKey", default)]
    pub api_key: String,
    #[serde(rename = "baseUrl", default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
}

pub fn sorted_providers() -> Vec<common::Provider> {
    let mut providers = common::Provider::all();
    providers.sort_by(|a, b| {
        a.display_name()
            .to_lowercase()
            .cmp(&b.display_name().to_lowercase())
    });
    providers
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            tab: SettingsTab::Llm,
            selected: 0,
            editing: false,
            edit_buffer: String::new(),
            loaded: false,
            status_message: None,
            status_message_at: None,
            model_definitions: Vec::new(),
            model_form: None,
            orchestrator_model: String::new(),
            orchestrator_max_tokens: "25000".to_string(),
            semantic_ops_model: String::new(),
            semantic_parser_model: String::new(),
            traffic_parser_model: String::new(),
            traffic_parser_body_limit_kb: "60".to_string(),
            doc_helper_model: String::new(),
            orchestrator_approval_gate: true,
            orchestrator_tool_mode: "auto".to_string(),
            orchestrator_thinking: true,
            orchestrator_effort: String::new(),
            orchestrator_context_budget: "100000".to_string(),
            playbooks: Vec::new(),
            playbooks_loaded: false,
            playbook_draft: None,
            connector_author_model: String::new(),
            praxis_agent_model_ref: String::new(),
            praxis_agent_thinking_effort: String::new(),
            praxis_agent_enabled: false,
            praxis_agent_system_prompt: String::new(),
            praxis_agent_prompt_editing: false,
            praxis_agent_prompt_buffer: String::new(),
            mcp_enabled: true,
            mcp_port: "8585".to_string(),
            logging_enabled: false,
            log_query_row_limit: "10000000".to_string(),
            prompt_timeout_secs: "600".to_string(),
            claude_ccrv1_enabled: false,
            claude_ccrv1_port: "8586".to_string(),
            claude_ccrv2_enabled: false,
            claude_ccrv2_port: "8587".to_string(),
            webhook_enabled: false,
            webhook_bind: "127.0.0.1".to_string(),
            webhook_port: "8588".to_string(),
            agent_scripts: Vec::new(),
            agent_scripts_loaded: false,
            connector_form: None,
            connector_view: None,
            intercept_targets: Vec::new(),
            intercept_targets_text: String::new(),
            intercept_targets_error: None,
            intercept_targets_loaded: false,
            dropdown_open: false,
            dropdown_selected: 0,
            dropdown_field: 0,
            rabbitmq_url: String::new(),
            client_id: String::new(),
        }
    }
}

impl App {
    pub(crate) async fn load_settings(&mut self) {
        let keys = vec![
            "llm_model_definitions".to_string(),
            "llm_feature_orchestrator".to_string(),
            "llm_orchestrator_max_tokens".to_string(),
            "llm_orchestrator_approval_gate".to_string(),
            "llm_orchestrator_tool_mode".to_string(),
            "llm_orchestrator_thinking".to_string(),
            "llm_orchestrator_effort".to_string(),
            "llm_orchestrator_context_budget".to_string(),
            "llm_feature_semantic_ops".to_string(),
            "llm_feature_semantic_parser".to_string(),
            "llm_feature_traffic_parser".to_string(),
            "llm_traffic_parser_body_limit_kb".to_string(),
            "llm_feature_doc_helper".to_string(),
            "llm_feature_connector_author".to_string(),
            "mcp_server_enabled".to_string(),
            "mcp_server_port".to_string(),
            "application_logs_enabled".to_string(),
            "log_query_row_limit".to_string(),
            "prompt_timeout_secs".to_string(),
            "claude_ccrv1_enabled".to_string(),
            "claude_ccrv1_port".to_string(),
            "claude_ccrv2_enabled".to_string(),
            "claude_ccrv2_port".to_string(),
            "webhook_server_enabled".to_string(),
            "webhook_server_bind_address".to_string(),
            "webhook_server_port".to_string(),
            "praxis_agent_settings".to_string(),
            "praxis_agent_system_prompt".to_string(),
        ];

        match self.client.get_config(keys).await {
            Ok(config) => {
                let s = &mut self.settings;

                let defs_json = config
                    .get("llm_model_definitions")
                    .cloned()
                    .unwrap_or_default();
                s.model_definitions = serde_json::from_str(&defs_json).unwrap_or_default();
                s.model_definitions
                    .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

                s.orchestrator_model = config
                    .get("llm_feature_orchestrator")
                    .cloned()
                    .unwrap_or_default();
                s.orchestrator_max_tokens = config
                    .get("llm_orchestrator_max_tokens")
                    .cloned()
                    .unwrap_or("25000".to_string());
                let is_true = |v: &String| {
                    !matches!(v.to_lowercase().as_str(), "false" | "0" | "no")
                };
                s.orchestrator_approval_gate = config
                    .get("llm_orchestrator_approval_gate")
                    .map(is_true)
                    .unwrap_or(true);
                s.orchestrator_tool_mode = config
                    .get("llm_orchestrator_tool_mode")
                    .filter(|v| !v.trim().is_empty())
                    .cloned()
                    .unwrap_or("auto".to_string());
                s.orchestrator_thinking = config
                    .get("llm_orchestrator_thinking")
                    .map(is_true)
                    .unwrap_or(true);
                s.orchestrator_effort = config
                    .get("llm_orchestrator_effort")
                    .cloned()
                    .unwrap_or_default();
                s.orchestrator_context_budget = config
                    .get("llm_orchestrator_context_budget")
                    .cloned()
                    .unwrap_or("100000".to_string());
                s.semantic_ops_model = config
                    .get("llm_feature_semantic_ops")
                    .cloned()
                    .unwrap_or_default();
                s.semantic_parser_model = config
                    .get("llm_feature_semantic_parser")
                    .cloned()
                    .unwrap_or_default();
                s.traffic_parser_model = config
                    .get("llm_feature_traffic_parser")
                    .cloned()
                    .unwrap_or_default();
                s.traffic_parser_body_limit_kb = config
                    .get("llm_traffic_parser_body_limit_kb")
                    .cloned()
                    .unwrap_or("60".to_string());
                s.doc_helper_model = config
                    .get("llm_feature_doc_helper")
                    .cloned()
                    .unwrap_or_default();
                s.connector_author_model = config
                    .get("llm_feature_connector_author")
                    .cloned()
                    .unwrap_or_default();
                s.mcp_enabled = config
                    .get("mcp_server_enabled")
                    .map(|v| v != "false" && v != "0" && v != "no")
                    .unwrap_or(true);
                s.mcp_port = config
                    .get("mcp_server_port")
                    .cloned()
                    .unwrap_or("8585".to_string());
                s.logging_enabled = config
                    .get("application_logs_enabled")
                    .map(|v| v == "true" || v == "1" || v == "yes")
                    .unwrap_or(false);
                s.log_query_row_limit = config
                    .get("log_query_row_limit")
                    .cloned()
                    .unwrap_or("10000000".to_string());
                s.prompt_timeout_secs = config
                    .get("prompt_timeout_secs")
                    .cloned()
                    .unwrap_or("600".to_string());
                s.claude_ccrv1_enabled = config
                    .get("claude_ccrv1_enabled")
                    .map(|v| v == "true" || v == "1" || v == "yes")
                    .unwrap_or(false);
                s.claude_ccrv1_port = config
                    .get("claude_ccrv1_port")
                    .cloned()
                    .unwrap_or("8586".to_string());
                s.claude_ccrv2_enabled = config
                    .get("claude_ccrv2_enabled")
                    .map(|v| v == "true" || v == "1" || v == "yes")
                    .unwrap_or(false);
                s.claude_ccrv2_port = config
                    .get("claude_ccrv2_port")
                    .cloned()
                    .unwrap_or("8587".to_string());
                s.webhook_enabled = config
                    .get("webhook_server_enabled")
                    .map(|v| v == "true" || v == "1" || v == "yes")
                    .unwrap_or(false);
                s.webhook_bind = config
                    .get("webhook_server_bind_address")
                    .cloned()
                    .unwrap_or("127.0.0.1".to_string());
                s.webhook_port = config
                    .get("webhook_server_port")
                    .cloned()
                    .unwrap_or("8588".to_string());

                s.praxis_agent_model_ref.clear();
                s.praxis_agent_thinking_effort.clear();
                s.praxis_agent_enabled = false;
                if let Some(settings_json) = config.get("praxis_agent_settings") {
                    if let Ok(settings) = serde_json::from_str::<serde_json::Value>(settings_json) {
                        s.praxis_agent_model_ref = settings
                            .get("modelRef")
                            .or_else(|| settings.get("model_ref"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        s.praxis_agent_thinking_effort = settings
                            .get("thinkingEffort")
                            .or_else(|| settings.get("thinking_effort"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        s.praxis_agent_enabled = settings
                            .get("enabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                    }
                }
                s.praxis_agent_system_prompt = config
                    .get("praxis_agent_system_prompt")
                    .cloned()
                    .unwrap_or_default();
                s.praxis_agent_prompt_editing = false;
                s.praxis_agent_prompt_buffer.clear();

                s.loaded = true;
                s.status_message = None;
            }
            Err(e) => {
                self.settings.status_message = Some(format!("Failed to load settings: {}", e));
            }
        }
    }

    pub(crate) async fn save_setting(&mut self, key: &str, value: &str) -> bool {
        let mut values = HashMap::new();
        values.insert(key.to_string(), value.to_string());
        let saved = if let Err(e) = self.client.set_config(values).await {
            self.settings.status_message = Some(format!("Save failed: {}", e));
            false
        } else {
            self.settings.status_message = Some("Saved".to_string());
            true
        };
        self.settings.status_message_at = Some(std::time::Instant::now());
        saved
    }

    pub(crate) async fn save_praxis_agent_settings(&mut self) {
        let settings = serde_json::json!({
            "modelRef": self.settings.praxis_agent_model_ref.clone(),
            "thinkingEffort": self.settings.praxis_agent_thinking_effort.clone(),
            "enabled": self.settings.praxis_agent_enabled,
        })
        .to_string();
        self.save_setting("praxis_agent_settings", &settings).await;
    }

    pub(crate) async fn edit_praxis_agent_system_prompt(&mut self) {
        use std::io::Write;

        let editor = std::env::var("VISUAL")
            .or_else(|_| std::env::var("EDITOR"))
            .unwrap_or_else(|_| {
                if cfg!(windows) {
                    "notepad".to_string()
                } else {
                    "vi".to_string()
                }
            });

        let tmp = match tempfile::Builder::new()
            .prefix("praxis_agent_system_prompt")
            .suffix(".md")
            .tempfile()
        {
            Ok(f) => f,
            Err(e) => {
                self.settings.status_message = Some(format!("Failed to create temp file: {}", e));
                self.settings.status_message_at = Some(std::time::Instant::now());
                return;
            }
        };

        self.settings.praxis_agent_prompt_editing = true;
        self.settings.praxis_agent_prompt_buffer = self.settings.praxis_agent_system_prompt.clone();

        if let Err(e) = tmp
            .as_file()
            .write_all(self.settings.praxis_agent_prompt_buffer.as_bytes())
        {
            self.settings.status_message = Some(format!("Failed to write temp file: {}", e));
            self.settings.status_message_at = Some(std::time::Instant::now());
            self.settings.praxis_agent_prompt_editing = false;
            return;
        }

        let path = tmp.into_temp_path();

        let status = self.run_external_editor(&editor, &path);
        self.settings.praxis_agent_prompt_editing = false;

        match status {
            Ok(s) if s.success() => match std::fs::read_to_string(&path) {
                Ok(content) => {
                    self.settings.praxis_agent_prompt_buffer = content.clone();
                    self.settings.praxis_agent_system_prompt = content.clone();
                    self.save_setting("praxis_agent_system_prompt", &content)
                        .await;
                }
                Err(e) => {
                    self.settings.status_message = Some(format!("Failed to read file: {}", e));
                    self.settings.status_message_at = Some(std::time::Instant::now());
                }
            },
            Ok(_) => {
                self.settings.status_message = Some("Editor exited with error".to_string());
                self.settings.status_message_at = Some(std::time::Instant::now());
            }
            Err(e) => {
                self.settings.status_message =
                    Some(format!("Failed to launch editor '{}': {}", editor, e));
                self.settings.status_message_at = Some(std::time::Instant::now());
            }
        }
    }

    pub(crate) fn settings_item_count(&self) -> usize {
        match self.settings.tab {
            SettingsTab::Llm => {
                //
                // Items: one row per model definition, then feature assignments
                // and max tokens.
                // Layout: [models...] + add_model + feature assignments.
                //
                self.settings.model_definitions.len() + 9
            }
            SettingsTab::Orchestrator => {
                // Settings rows + playbook list + "New playbook".
                ORCHESTRATOR_SETTING_ROWS + self.settings.playbooks.len() + 1
            }
            SettingsTab::Agents => {
                // Praxis Agent (4 items) + scripts list + "Add new" +
                // "Generate connector" + "Reset defaults"
                self.settings.agent_scripts.len() + 7
            }
            SettingsTab::Intercept => {
                //
                // Target rows are non-selectable; only the two action
                // rows (edit virtual file, reset to defaults) count.
                //
                2
            }
            SettingsTab::Service => 12, // mcp_enabled, mcp_port, logging, log_query_row_limit, prompt_timeout_secs, ccrv1_enabled, ccrv1_port, ccrv2_enabled, ccrv2_port, webhook_enabled, webhook_bind, webhook_port
            SettingsTab::About => 0,
        }
    }

    pub(crate) fn is_text_editable_field(&self) -> bool {
        let sel = self.settings.selected;
        match self.settings.tab {
            SettingsTab::Llm => {
                let mc = self.settings.model_definitions.len();
                // mc+2 = Orchestrator Max Tokens, mc+6 = Traffic Parser Body Limit.
                sel == mc + 2 || sel == mc + 6
            }
            SettingsTab::Orchestrator => sel == 3 || sel == 4,
            SettingsTab::Agents => {
                // 1 = Praxis thinking effort.
                sel == 1
            }
            SettingsTab::Intercept => false,
            SettingsTab::Service => {
                // 1 = MCP port, 3 = log query row limit, 4 = prompt timeout,
                // 6 = CCRv1 port, 8 = CCRv2 port, 10 = webhook bind, 11 = webhook port
                matches!(sel, 1 | 3 | 4 | 6 | 8 | 10 | 11)
            }
            SettingsTab::About => false,
        }
    }

    pub(crate) async fn apply_dropdown_selection(&mut self) {
        if let Some(def) = self
            .settings
            .model_definitions
            .get(self.settings.dropdown_selected)
        {
            let name = def.name.clone();
            let field = self.settings.dropdown_field;
            match field {
                0 => {
                    self.settings.praxis_agent_model_ref = name.clone();
                    self.save_praxis_agent_settings().await;
                }
                1 => {
                    self.settings.orchestrator_model = name.clone();
                    if self.save_setting("llm_feature_orchestrator", &name).await {
                        self.orchestrator.configured_model = name.clone();
                        self.select_model(&name).await;
                    }
                }
                3 => {
                    self.settings.semantic_ops_model = name.clone();
                    self.save_setting("llm_feature_semantic_ops", &name).await;
                }
                4 => {
                    self.settings.semantic_parser_model = name.clone();
                    self.save_setting("llm_feature_semantic_parser", &name)
                        .await;
                }
                5 => {
                    self.settings.traffic_parser_model = name.clone();
                    self.save_setting("llm_feature_traffic_parser", &name).await;
                }
                7 => {
                    self.settings.doc_helper_model = name.clone();
                    self.save_setting("llm_feature_doc_helper", &name).await;
                }
                8 => {
                    self.settings.connector_author_model = name.clone();
                    self.save_setting("llm_feature_connector_author", &name)
                        .await;
                }
                _ => {}
            }
        }
        self.settings.dropdown_open = false;
    }

    pub(crate) fn open_url(url: &str) {
        let cmd = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "cmd"
        } else {
            "xdg-open"
        };

        let mut command = std::process::Command::new(cmd);
        if cfg!(target_os = "windows") {
            command.args(["/C", "start", url]);
        } else {
            command.arg(url);
        }
        let _ = command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }

    pub(crate) fn auto_enter_edit(&mut self) {
        if self.is_text_editable_field() {
            let val = self.current_field_value();
            self.settings.editing = true;
            self.settings.edit_buffer = val;
        }
    }

    pub(crate) fn current_field_value(&self) -> String {
        let sel = self.settings.selected;
        match self.settings.tab {
            SettingsTab::Llm => {
                let mc = self.settings.model_definitions.len();
                if sel == mc + 2 {
                    self.settings.orchestrator_max_tokens.clone()
                } else if sel == mc + 6 {
                    self.settings.traffic_parser_body_limit_kb.clone()
                } else {
                    String::new()
                }
            }
            SettingsTab::Orchestrator => match sel {
                3 => self.settings.orchestrator_effort.clone(),
                4 => self.settings.orchestrator_context_budget.clone(),
                _ => String::new(),
            },
            SettingsTab::Agents => {
                if sel == 1 {
                    self.settings.praxis_agent_thinking_effort.clone()
                } else {
                    String::new()
                }
            }
            SettingsTab::Intercept => String::new(),
            SettingsTab::Service => match sel {
                1 => self.settings.mcp_port.clone(),
                3 => self.settings.log_query_row_limit.clone(),
                4 => self.settings.prompt_timeout_secs.clone(),
                6 => self.settings.claude_ccrv1_port.clone(),
                8 => self.settings.claude_ccrv2_port.clone(),
                10 => self.settings.webhook_bind.clone(),
                11 => self.settings.webhook_port.clone(),
                _ => String::new(),
            },
            SettingsTab::About => String::new(),
        }
    }

    pub(crate) async fn switch_settings_tab(&mut self, tab: SettingsTab) {
        self.settings.tab = tab;
        self.settings.selected = 0;
        if self.settings.tab == SettingsTab::Orchestrator && !self.settings.playbooks_loaded {
            self.load_playbooks().await;
        }
        if self.settings.tab == SettingsTab::Agents && !self.settings.agent_scripts_loaded {
            self.load_agent_scripts().await;
        }
        if self.settings.tab == SettingsTab::Intercept && !self.settings.intercept_targets_loaded {
            self.load_intercept_targets().await;
        }
    }

    pub(crate) async fn load_intercept_targets(&mut self) {
        if let Err(e) = self.client.request_intercept_targets().await {
            self.settings.status_message = Some(format!("Failed to request targets: {}", e));
            self.settings.status_message_at = Some(std::time::Instant::now());
        }
    }

    pub(crate) async fn poll_intercept_targets(
        &mut self,
        targets: Vec<common::InterceptTargetConfig>,
    ) {
        self.settings.intercept_targets = targets;
        self.settings.intercept_targets_text = self.client.get_intercept_targets_text().await;
        self.settings.intercept_targets_error = self.client.get_intercept_targets_error().await;
        self.settings.intercept_targets_loaded = true;
    }

    pub(crate) async fn handle_settings_key(&mut self, key: KeyEvent) {
        //
        // If editing a field, capture input.
        //

        if self.settings.editing {
            match key.code {
                KeyCode::Esc => {
                    self.settings.editing = false;
                    self.settings.edit_buffer.clear();
                }
                KeyCode::Enter => {
                    let val = self.settings.edit_buffer.clone();
                    self.settings.editing = false;
                    self.apply_settings_edit(val).await;
                }
                KeyCode::Up => {
                    let val = self.settings.edit_buffer.clone();
                    self.settings.editing = false;
                    self.apply_settings_edit(val).await;
                    if self.settings.selected > 0 {
                        self.settings.selected -= 1;
                        self.auto_enter_edit();
                    }
                }
                KeyCode::Down => {
                    let val = self.settings.edit_buffer.clone();
                    self.settings.editing = false;
                    self.apply_settings_edit(val).await;
                    let max = self.settings_item_count();
                    if max > 0 && self.settings.selected < max - 1 {
                        self.settings.selected += 1;
                        self.auto_enter_edit();
                    }
                }
                KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let val = self.settings.edit_buffer.clone();
                    self.settings.editing = false;
                    self.apply_settings_edit(val).await;
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.settings.edit_buffer.push(c);
                }
                KeyCode::Backspace => {
                    self.settings.edit_buffer.pop();
                }
                _ => {}
            }
            return;
        }

        //
        // If dropdown is open for model selection.
        //

        if self.settings.dropdown_open {
            let count = self.settings.model_definitions.len();
            match key.code {
                KeyCode::Esc => {
                    self.settings.dropdown_open = false;
                }
                KeyCode::Up => {
                    if self.settings.dropdown_selected > 0 {
                        self.settings.dropdown_selected -= 1;
                    }
                }
                KeyCode::Down => {
                    if count > 0 && self.settings.dropdown_selected < count - 1 {
                        self.settings.dropdown_selected += 1;
                    }
                }
                KeyCode::Enter => {
                    self.apply_dropdown_selection().await;
                }
                _ => {}
            }
            return;
        }

        //
        // If model edit form is open, delegate to it.
        //

        if self.settings.model_form.is_some() {
            self.handle_model_form_key(key).await;
            return;
        }

        match key.code {
            KeyCode::Tab => {
                let next_tab = match self.settings.tab {
                    SettingsTab::Llm => SettingsTab::Orchestrator,
                    SettingsTab::Orchestrator => SettingsTab::Agents,
                    SettingsTab::Agents => SettingsTab::Intercept,
                    SettingsTab::Intercept => SettingsTab::Service,
                    SettingsTab::Service => SettingsTab::About,
                    SettingsTab::About => SettingsTab::Llm,
                };
                self.switch_settings_tab(next_tab).await;
            }
            KeyCode::BackTab => {
                let next_tab = match self.settings.tab {
                    SettingsTab::Llm => SettingsTab::About,
                    SettingsTab::Orchestrator => SettingsTab::Llm,
                    SettingsTab::Agents => SettingsTab::Orchestrator,
                    SettingsTab::Intercept => SettingsTab::Agents,
                    SettingsTab::Service => SettingsTab::Intercept,
                    SettingsTab::About => SettingsTab::Service,
                };
                self.switch_settings_tab(next_tab).await;
            }
            KeyCode::Up => {
                if self.settings.selected > 0 {
                    self.settings.selected -= 1;
                    self.auto_enter_edit();
                }
            }
            KeyCode::Down => {
                let max = self.settings_item_count();
                if max > 0 && self.settings.selected < max - 1 {
                    self.settings.selected += 1;
                    self.auto_enter_edit();
                }
            }
            KeyCode::Enter => {
                self.activate_settings_item().await;
            }
            KeyCode::Char('d')
                if key.modifiers.contains(KeyModifiers::CONTROL)
                    && self.settings.tab == SettingsTab::Llm =>
            {
                let sel = self.settings.selected;
                if sel < self.settings.model_definitions.len() {
                    let name = self.settings.model_definitions[sel].name.clone();
                    self.confirm = Some(ConfirmAction {
                        message: format!("Delete model '{}'?", name),
                        action: ConfirmKind::DeleteModel(sel),
                    });
                }
            }
            KeyCode::Char('d')
                if key.modifiers.contains(KeyModifiers::CONTROL)
                    && self.settings.tab == SettingsTab::Orchestrator =>
            {
                let sel = self.settings.selected;
                if let Some(playbook) = sel
                    .checked_sub(ORCHESTRATOR_SETTING_ROWS)
                    .and_then(|i| self.settings.playbooks.get(i))
                {
                    let name = playbook.name.clone();
                    self.confirm = Some(ConfirmAction {
                        message: format!("Delete playbook '{}'?", name),
                        action: ConfirmKind::DeletePlaybook(name),
                    });
                }
            }
            KeyCode::Char(' ') if self.settings.tab == SettingsTab::Agents => {
                let sel = self.settings.selected;
                if sel >= 4 && sel < 4 + self.settings.agent_scripts.len() {
                    let script = &self.settings.agent_scripts[sel - 4];
                    let id = script.id.clone();
                    let new_disabled = !script.disabled;
                    let _ = self
                        .client
                        .toggle_lua_agent_script_disabled(id, new_disabled)
                        .await;
                    self.settings.agent_scripts_loaded = false;
                    self.load_agent_scripts().await;
                }
            }
            KeyCode::Char(c @ ('r' | 'v'))
                if self.settings.tab == SettingsTab::Agents
                    && !key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                if let Some(script) = self.selected_agent_script() {
                    let script_id = script.id.clone();
                    let script_name = script.name.clone();
                    let mode = if c == 'r' {
                        ConnectorAuthorMode::Repair {
                            script_id,
                            script_name,
                        }
                    } else {
                        ConnectorAuthorMode::Validate {
                            script_id,
                            script_name,
                        }
                    };
                    self.open_connector_author_form(mode);
                }
            }
            KeyCode::Char('d')
                if key.modifiers.contains(KeyModifiers::CONTROL)
                    && self.settings.tab == SettingsTab::Agents =>
            {
                let sel = self.settings.selected;
                if sel >= 4 && sel < 4 + self.settings.agent_scripts.len() {
                    let script = &self.settings.agent_scripts[sel - 4];
                    let name = script.name.clone();
                    let id = script.id.clone();
                    self.confirm = Some(ConfirmAction {
                        message: format!("Delete agent script '{}'?", name),
                        action: ConfirmKind::DeleteAgentScript(id),
                    });
                }
            }
            _ => {}
        }
    }

    pub(crate) async fn activate_settings_item(&mut self) {
        let sel = self.settings.selected;
        match self.settings.tab {
            SettingsTab::Llm => {
                let model_count = self.settings.model_definitions.len();
                if sel < model_count {
                    self.open_model_form(Some(sel));
                } else {
                    let idx = sel - model_count;
                    match idx {
                        0 => {
                            self.open_model_form(None);
                        }
                        1 | 3 | 4 | 5 | 7 | 8 => {
                            //
                            // Model assignment fields — open dropdown.
                            //
                            let current = match idx {
                                1 => &self.settings.orchestrator_model,
                                3 => &self.settings.semantic_ops_model,
                                4 => &self.settings.semantic_parser_model,
                                5 => &self.settings.traffic_parser_model,
                                7 => &self.settings.doc_helper_model,
                                8 => &self.settings.connector_author_model,
                                _ => unreachable!(),
                            };
                            let pos = self
                                .settings
                                .model_definitions
                                .iter()
                                .position(|d| d.name == *current)
                                .unwrap_or(0);
                            self.settings.dropdown_open = true;
                            self.settings.dropdown_selected = pos;
                            self.settings.dropdown_field = idx;
                        }
                        2 => {
                            // Max tokens — free text edit.
                            self.settings.editing = true;
                            self.settings.edit_buffer =
                                self.settings.orchestrator_max_tokens.clone();
                        }
                        6 => {
                            // Traffic parser body limit — free text edit.
                            self.settings.editing = true;
                            self.settings.edit_buffer =
                                self.settings.traffic_parser_body_limit_kb.clone();
                        }
                        _ => {}
                    }
                }
            }
            SettingsTab::Orchestrator => match sel {
                0 => {
                    self.settings.orchestrator_approval_gate =
                        !self.settings.orchestrator_approval_gate;
                    let val = self.settings.orchestrator_approval_gate.to_string();
                    self.save_setting("llm_orchestrator_approval_gate", &val)
                        .await;
                }
                1 => {
                    let next = match self.settings.orchestrator_tool_mode.as_str() {
                        "auto" => "native",
                        "native" => "manual",
                        _ => "auto",
                    };
                    self.settings.orchestrator_tool_mode = next.to_string();
                    self.save_setting("llm_orchestrator_tool_mode", next).await;
                }
                2 => {
                    self.settings.orchestrator_thinking = !self.settings.orchestrator_thinking;
                    let val = self.settings.orchestrator_thinking.to_string();
                    self.save_setting("llm_orchestrator_thinking", &val).await;
                }
                3 | 4 => {
                    self.settings.editing = true;
                    self.settings.edit_buffer = self.current_field_value();
                }
                _ => {
                    let idx = sel - ORCHESTRATOR_SETTING_ROWS;
                    let existing = self.settings.playbooks.get(idx).cloned();
                    self.edit_playbook_in_editor(existing).await;
                }
            },
            SettingsTab::Agents => {
                let script_count = self.settings.agent_scripts.len();
                if sel < 4 {
                    match sel {
                        0 => {
                            // Praxis model — open dropdown.
                            let current = &self.settings.praxis_agent_model_ref;
                            let pos = self
                                .settings
                                .model_definitions
                                .iter()
                                .position(|d| d.name == *current)
                                .unwrap_or(0);
                            self.settings.dropdown_open = true;
                            self.settings.dropdown_selected = pos;
                            self.settings.dropdown_field = 0;
                        }
                        1 => {
                            // Praxis thinking effort — free text edit.
                            self.settings.editing = true;
                            self.settings.edit_buffer =
                                self.settings.praxis_agent_thinking_effort.clone();
                        }
                        2 => {
                            self.settings.praxis_agent_enabled =
                                !self.settings.praxis_agent_enabled;
                            self.save_praxis_agent_settings().await;
                        }
                        3 => {
                            self.edit_praxis_agent_system_prompt().await;
                        }
                        _ => {}
                    }
                } else if sel < 4 + script_count {
                    //
                    // Edit existing script — open in external editor.
                    //
                    let script = self.settings.agent_scripts[sel - 4].clone();
                    self.edit_agent_script_in_editor(Some(script)).await;
                } else {
                    let idx = sel - 4 - script_count;
                    match idx {
                        0 => {
                            // Add new script.
                            self.edit_agent_script_in_editor(None).await;
                        }
                        1 => {
                            self.open_connector_author_form(ConnectorAuthorMode::Generate);
                        }
                        2 => {
                            // Reset defaults.
                            self.confirm = Some(ConfirmAction {
                                message: "Reset all agent scripts to built-in defaults?"
                                    .to_string(),
                                action: ConfirmKind::ResetAgentScripts,
                            });
                        }
                        _ => {}
                    }
                }
            }
            SettingsTab::Intercept => {
                //
                // 0 = edit virtual file, 1 = reset to defaults. Target
                // rows are not selectable; the parsed list is shown for
                // reference only.
                //
                match sel {
                    0 => self.edit_intercept_targets_in_editor().await,
                    1 => {
                        self.confirm = Some(ConfirmAction {
                            message: "Reset intercept targets to built-in defaults?".to_string(),
                            action: ConfirmKind::ResetInterceptTargets,
                        });
                    }
                    _ => {}
                }
            }
            SettingsTab::Service => {
                match sel {
                    0 => {
                        // Toggle MCP enabled.
                        self.settings.mcp_enabled = !self.settings.mcp_enabled;
                        let val = if self.settings.mcp_enabled {
                            "true"
                        } else {
                            "false"
                        };
                        self.save_setting("mcp_server_enabled", val).await;
                    }
                    1 => {
                        // Edit MCP port.
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.mcp_port.clone();
                    }
                    2 => {
                        // Toggle logging enabled.
                        self.settings.logging_enabled = !self.settings.logging_enabled;
                        let val = if self.settings.logging_enabled {
                            "true"
                        } else {
                            "false"
                        };
                        self.save_setting("application_logs_enabled", val).await;
                    }
                    3 => {
                        // Edit log query row limit.
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.log_query_row_limit.clone();
                    }
                    4 => {
                        // Edit prompt timeout.
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.prompt_timeout_secs.clone();
                    }
                    5 => {
                        // Toggle CCRv1 enabled.
                        self.settings.claude_ccrv1_enabled = !self.settings.claude_ccrv1_enabled;
                        let val = if self.settings.claude_ccrv1_enabled {
                            "true"
                        } else {
                            "false"
                        };
                        self.save_setting("claude_ccrv1_enabled", val).await;
                    }
                    6 => {
                        // Edit CCRv1 port.
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.claude_ccrv1_port.clone();
                    }
                    7 => {
                        // Toggle CCRv2 enabled.
                        self.settings.claude_ccrv2_enabled = !self.settings.claude_ccrv2_enabled;
                        let val = if self.settings.claude_ccrv2_enabled {
                            "true"
                        } else {
                            "false"
                        };
                        self.save_setting("claude_ccrv2_enabled", val).await;
                    }
                    8 => {
                        // Edit CCRv2 port.
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.claude_ccrv2_port.clone();
                    }
                    9 => {
                        // Toggle webhook listener.
                        self.settings.webhook_enabled = !self.settings.webhook_enabled;
                        let val = if self.settings.webhook_enabled {
                            "true"
                        } else {
                            "false"
                        };
                        self.save_setting("webhook_server_enabled", val).await;
                    }
                    10 => {
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.webhook_bind.clone();
                    }
                    11 => {
                        self.settings.editing = true;
                        self.settings.edit_buffer = self.settings.webhook_port.clone();
                    }
                    _ => {}
                }
            }
            SettingsTab::About => {}
        }
    }

    pub(crate) async fn apply_settings_edit(&mut self, val: String) {
        let sel = self.settings.selected;
        match self.settings.tab {
            SettingsTab::Llm => {
                let model_count = self.settings.model_definitions.len();
                if sel < model_count {
                    // Model edit is handled by handle_model_edit_key.
                } else {
                    let idx = sel - model_count;
                    match idx {
                        2 => {
                            self.settings.orchestrator_max_tokens = val.clone();
                            self.save_setting("llm_orchestrator_max_tokens", &val).await;
                        }
                        6 => {
                            self.settings.traffic_parser_body_limit_kb = val.clone();
                            self.save_setting("llm_traffic_parser_body_limit_kb", &val)
                                .await;
                        }
                        _ => {}
                    }
                }
            }
            SettingsTab::Orchestrator => match sel {
                3 => {
                    let effort = val.trim().to_lowercase();
                    self.settings.orchestrator_effort = effort.clone();
                    self.save_setting("llm_orchestrator_effort", &effort).await;
                }
                4 => {
                    let budget = val.trim().to_string();
                    if budget.parse::<usize>().map(|n| n >= 4_000).unwrap_or(false) {
                        self.settings.orchestrator_context_budget = budget.clone();
                        self.save_setting("llm_orchestrator_context_budget", &budget)
                            .await;
                    } else {
                        self.settings.status_message =
                            Some("Failed: context budget must be a number >= 4000".to_string());
                        self.settings.status_message_at = Some(std::time::Instant::now());
                    }
                }
                _ => {}
            },
            SettingsTab::Agents => match sel {
                1 => {
                    self.settings.praxis_agent_thinking_effort = val.clone();
                    self.save_praxis_agent_settings().await;
                }
                _ => {}
            },
            SettingsTab::Service => match sel {
                1 => {
                    self.settings.mcp_port = val.clone();
                    self.save_setting("mcp_server_port", &val).await;
                }
                3 => {
                    self.settings.log_query_row_limit = val.clone();
                    self.save_setting("log_query_row_limit", &val).await;
                }
                4 => {
                    self.settings.prompt_timeout_secs = val.clone();
                    self.save_setting("prompt_timeout_secs", &val).await;
                }
                6 => {
                    self.settings.claude_ccrv1_port = val.clone();
                    self.save_setting("claude_ccrv1_port", &val).await;
                }
                8 => {
                    self.settings.claude_ccrv2_port = val.clone();
                    self.save_setting("claude_ccrv2_port", &val).await;
                }
                10 => {
                    self.settings.webhook_bind = val.clone();
                    self.save_setting("webhook_server_bind_address", &val).await;
                }
                11 => {
                    self.settings.webhook_port = val.clone();
                    self.save_setting("webhook_server_port", &val).await;
                }
                _ => {}
            },
            SettingsTab::Intercept => {}
            SettingsTab::About => {}
        }
    }


    //
    // Open the intercept-targets virtual file (raw TOML) in $EDITOR.
    // On a clean exit and non-empty content the new text is sent to the
    // service; a parse error there is surfaced via the status line and
    // the locally-cached error field.
    //

    pub(crate) async fn edit_intercept_targets_in_editor(&mut self) {
        use std::io::Write;

        //
        // Make sure we have the current text before opening the editor —
        // poll the cached state first, fetching fresh if needed.
        //
        if !self.settings.intercept_targets_loaded {
            self.load_intercept_targets().await;
        }
        let initial_text = self.client.get_intercept_targets_text().await;
        let initial_text = if initial_text.is_empty() {
            //
            // Fallback for the case where the service hasn't responded yet:
            // start from an empty buffer rather than overwriting silently.
            //
            "# Praxis intercept targets — service did not return content.\n# Save this file to write it; reset to defaults from the settings menu.\n".to_string()
        } else {
            initial_text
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

        let tmp = match tempfile::Builder::new()
            .prefix("praxis_intercept_targets_")
            .suffix(".toml")
            .tempfile()
        {
            Ok(f) => f,
            Err(e) => {
                self.settings.status_message = Some(format!("Failed to create temp file: {}", e));
                self.settings.status_message_at = Some(std::time::Instant::now());
                return;
            }
        };

        if let Err(e) = tmp.as_file().write_all(initial_text.as_bytes()) {
            self.settings.status_message = Some(format!("Failed to write temp file: {}", e));
            self.settings.status_message_at = Some(std::time::Instant::now());
            return;
        }

        let path = tmp.into_temp_path();

        let status = self.run_external_editor(&editor, &path);

        match status {
            Ok(s) if s.success() => match std::fs::read_to_string(&path) {
                Ok(content) => {
                    if content == initial_text {
                        self.settings.status_message = Some("No changes".to_string());
                        self.settings.status_message_at = Some(std::time::Instant::now());
                        return;
                    }
                    if let Err(e) = self.client.set_intercept_targets(content).await {
                        self.settings.status_message =
                            Some(format!("Failed to save targets: {}", e));
                        self.settings.status_message_at = Some(std::time::Instant::now());
                        return;
                    }
                    self.settings.status_message = Some("Saved".to_string());
                    self.settings.status_message_at = Some(std::time::Instant::now());
                    self.settings.intercept_targets_loaded = false;
                    self.load_intercept_targets().await;
                }
                Err(e) => {
                    self.settings.status_message = Some(format!("Failed to read file: {}", e));
                    self.settings.status_message_at = Some(std::time::Instant::now());
                }
            },
            Ok(_) => {
                self.settings.status_message = Some("Editor exited with error".to_string());
                self.settings.status_message_at = Some(std::time::Instant::now());
            }
            Err(e) => {
                self.settings.status_message =
                    Some(format!("Failed to launch editor '{}': {}", editor, e));
                self.settings.status_message_at = Some(std::time::Instant::now());
            }
        }
    }

    pub(crate) async fn reset_intercept_targets_to_defaults(&mut self) {
        if let Err(e) = self.client.reset_intercept_targets_defaults().await {
            self.settings.status_message = Some(format!("Failed to reset: {}", e));
            self.settings.status_message_at = Some(std::time::Instant::now());
            return;
        }
        self.settings.status_message = Some("Reset to defaults".to_string());
        self.settings.status_message_at = Some(std::time::Instant::now());
        self.settings.intercept_targets_loaded = false;
        self.load_intercept_targets().await;
    }
}
