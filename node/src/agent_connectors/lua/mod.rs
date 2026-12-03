pub mod cdp;
#[cfg(test)]
mod connector_tests;
pub mod dry_run;
pub mod runtime;
mod session;
mod uia;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::Utc;
use common::{LuaRegisteredAgentInfo, ReconResult, SessionContext, SessionItem};
use mlua::Lua;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;
use uuid::Uuid;

use crate::agent_connectors::traits::{Agent, AgentRecon, AgentSession};

pub use session::LuaAgentSession;

#[derive(Clone, Debug)]
pub enum LuaSource {
    Embedded,
    RuntimeMessage,
}

impl LuaSource {
    fn kind(&self) -> String {
        match self {
            Self::Embedded => "embedded".to_string(),
            Self::RuntimeMessage => "runtime_message".to_string(),
        }
    }
}

pub struct LuaAgent {
    name: String,
    short_name: String,
    //
    // Probe VM: long-lived, used by fingerprint, recon, and
    // read_session_content. Not attached to any session. Built from
    // source at agent-load time.
    //
    vm: Arc<Mutex<Lua>>,
    //
    // Precompiled Lua bytecode cached at agent-load time. Each ACP session
    // instantiates its own VM by loading this bytecode via
    // runtime::make_session_vm, avoiding per-session source parsing.
    //
    bytecode: Vec<u8>,
    //
    // Per-session VMs keyed by session_id. Each is independent of the probe
    // VM and of every other session's VM. Populated by
    // create_session_with_id and dropped by drop_session.
    //
    session_vms: RwLock<HashMap<Uuid, Arc<Mutex<Lua>>>>,
    has_recon: bool,
    has_read_session_content: bool,
    has_probe_sessions: bool,
    fingerprint_process_path: RwLock<Option<String>>,
    fingerprint_version: RwLock<Option<String>>,
    fingerprint_at: RwLock<Option<Instant>>,
}

impl LuaAgent {
    fn from_script(script: String) -> Result<Self> {
        let lua = runtime::create_vm(&script)?;
        let manifest = runtime::vm_parse_manifest(&lua)?;
        if !manifest.has_fingerprint {
            return Err(anyhow!(
                "Lua connector '{}' must define 'fingerprint'",
                manifest.short_name
            ));
        }

        let bytecode = runtime::compile_bytecode(&script)?;

        Ok(Self {
            name: manifest.name,
            short_name: manifest.short_name,
            vm: Arc::new(Mutex::new(lua)),
            bytecode,
            session_vms: RwLock::new(HashMap::new()),
            has_recon: manifest.has_recon,
            has_read_session_content: manifest.has_read_session_content,
            has_probe_sessions: manifest.has_probe_sessions,
            fingerprint_process_path: RwLock::new(None),
            fingerprint_version: RwLock::new(None),
            fingerprint_at: RwLock::new(None),
        })
    }
}

#[async_trait]
impl Agent for LuaAgent {
    fn name(&self) -> &str {
        &self.name
    }

    fn short_name(&self) -> &str {
        &self.short_name
    }

    fn as_recon(&self) -> Option<&dyn AgentRecon> {
        if self.has_recon { Some(self) } else { None }
    }

    async fn do_fingerprint(&self) -> bool {
        let vm = Arc::clone(&self.vm);
        let short_name = self.short_name.clone();
        let result = tokio::task::spawn_blocking(move || {
            let lua = match vm.try_lock() {
                Ok(lua) => lua,
                Err(_) => {
                    common::log_warn!("Lua VM busy for '{}', skipping fingerprint", short_name);
                    return None;
                }
            };
            Some(runtime::vm_fingerprint_details(&lua))
        })
        .await;

        let available = match result {
            Ok(Some(Ok(details))) => {
                *self.fingerprint_process_path.write().unwrap() = details.process_path;
                *self.fingerprint_version.write().unwrap() = details.version;
                details.available
            }
            Ok(Some(Err(e))) => {
                common::log_error!("Lua fingerprint failed for '{}': {}", self.short_name, e);
                false
            }
            Ok(None) => {
                //
                // VM was busy. Return last known fingerprint result if we have
                // one, otherwise report unavailable.
                //
                self.fingerprint_at.read().unwrap().is_some()
            }
            Err(e) => {
                common::log_error!(
                    "Lua fingerprint task panicked for '{}': {}",
                    self.short_name,
                    e
                );
                false
            }
        };
        *self.fingerprint_at.write().unwrap() = Some(std::time::Instant::now());
        available
    }

    fn version(&self) -> Option<String> {
        self.fingerprint_version.read().unwrap().clone()
    }

    fn create_session_with_id(
        &self,
        context: &SessionContext,
        session_id: Uuid,
    ) -> Option<Arc<dyn AgentSession>> {
        let process_path = self.fingerprint_process_path.read().unwrap().clone();
        common::log_info!(
            "Lua agent '{}': create_session_with_id (session_id={}, process_path={:?}, working_dir={:?}, yolo={}, prompt_timeout={:?})",
            self.short_name,
            session_id,
            process_path,
            context.working_dir,
            context.yolo_mode,
            context.prompt_timeout_secs
        );

        //
        // Instantiate a fresh per-session VM from the cached bytecode. Each
        // session's VM has its own heap, so Lua-level state does not leak
        // between sessions sharing the same connector script.
        //

        let lua = match runtime::make_session_vm(&self.bytecode) {
            Ok(lua) => lua,
            Err(e) => {
                common::log_error!(
                    "Lua agent '{}': failed to build session VM for {}: {}",
                    self.short_name,
                    session_id,
                    e
                );
                return None;
            }
        };
        let session_vm = Arc::new(Mutex::new(lua));
        self.session_vms
            .write()
            .unwrap()
            .insert(session_id, Arc::clone(&session_vm));

        match LuaAgentSession::new(session_vm, context, process_path) {
            Ok(session) => Some(Arc::new(session) as Arc<dyn AgentSession>),
            Err(e) => {
                common::log_error!(
                    "Lua agent '{}': session creation failed for {}: {}",
                    self.short_name,
                    session_id,
                    e
                );
                self.session_vms.write().unwrap().remove(&session_id);
                None
            }
        }
    }

    fn drop_session(&self, session_id: Uuid) {
        if self
            .session_vms
            .write()
            .unwrap()
            .remove(&session_id)
            .is_some()
        {
            common::log_debug!(
                "Lua agent '{}': dropped session VM for {}",
                self.short_name,
                session_id
            );
        }
    }

    fn read_session_content(&self, session_file: &str) -> Option<String> {
        if self.has_read_session_content {
            let lua = match self.vm.try_lock() {
                Ok(lua) => lua,
                Err(_) => return std::fs::read_to_string(session_file).ok(),
            };
            match runtime::vm_read_session_content(&lua, session_file) {
                Ok(content) => return content,
                Err(e) => {
                    common::log_error!(
                        "Lua read_session_content failed for '{}': {}",
                        self.short_name,
                        e
                    );
                }
            }
        }
        std::fs::read_to_string(session_file).ok()
    }
}

#[async_trait]
impl AgentRecon for LuaAgent {
    async fn perform_recon(&self, is_semantic: bool) -> Option<ReconResult> {
        let vm = Arc::clone(&self.vm);
        let process_path = self.fingerprint_process_path.read().unwrap().clone();
        let short_name = self.short_name.clone();

        let mut result = match tokio::task::spawn_blocking(move || {
            let lua = match vm.try_lock() {
                Ok(lua) => lua,
                Err(_) => {
                    common::log_warn!("Lua VM busy for '{}', skipping recon", short_name);
                    return None;
                }
            };
            Some(runtime::vm_recon(
                &lua,
                is_semantic,
                process_path.as_deref(),
            ))
        })
        .await
        {
            Ok(Some(Ok(result))) => result,
            Ok(Some(Err(e))) => {
                common::log_error!("Lua recon failed for '{}': {}", self.short_name, e);
                return None;
            }
            Ok(None) => return None,
            Err(e) => {
                common::log_error!("Lua recon task panicked for '{}': {}", self.short_name, e);
                return None;
            }
        };

        //
        // Fetch MCP server tools. Lua scripts return servers with empty tool
        // lists; we populate them here using the shared async fetcher.
        //

        if !result.tools.mcp_servers.is_empty() {
            let servers = std::mem::take(&mut result.tools.mcp_servers);
            result.tools.mcp_servers = crate::utils::mcp::fetch_all_mcp_server_tools(servers).await;
        }

        Some(result)
    }

    async fn probe_sessions(&self) -> Option<Vec<SessionItem>> {
        if !self.has_probe_sessions {
            return None;
        }
        let vm = Arc::clone(&self.vm);
        let process_path = self.fingerprint_process_path.read().unwrap().clone();
        let short_name = self.short_name.clone();

        //
        // Never wait on a VM that a recon/fingerprint is using: skip this
        // probe cycle instead and try again on the next request.
        //
        let result = tokio::task::spawn_blocking(move || {
            let lua = vm.try_lock().ok()?;
            Some(runtime::vm_probe_sessions(&lua, process_path.as_deref()))
        })
        .await;

        match result {
            Ok(Some(Ok(sessions))) => Some(sessions.items),
            Ok(Some(Err(e))) => {
                common::log_warn!("Lua session probe failed for '{}': {}", short_name, e);
                None
            }
            Ok(None) => None,
            Err(e) => {
                common::log_error!(
                    "Lua session probe task panicked for '{}': {}",
                    short_name,
                    e
                );
                None
            }
        }
    }
}

pub fn create_agent_from_script(
    script: &str,
    source: LuaSource,
) -> Result<(Arc<dyn Agent>, LuaRegisteredAgentInfo)> {
    let agent = LuaAgent::from_script(script.to_string())?;
    let info = LuaRegisteredAgentInfo {
        name: agent.name.clone(),
        short_name: agent.short_name.clone(),
        source: source.kind(),
        source_path: None,
        loaded_at: Utc::now(),
    };
    Ok((Arc::new(agent) as Arc<dyn Agent>, info))
}

include!(concat!(env!("OUT_DIR"), "/embedded_lua.rs"));

#[cfg(test)]
mod helper_tests;

#[cfg(test)]
mod tests {
    use super::{EMBEDDED_LUA_SCRIPTS, runtime};
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn embedded_connectors_load() {
        for script in EMBEDDED_LUA_SCRIPTS {
            let lua = runtime::create_vm(script).expect("embedded connector should load");
            runtime::vm_parse_manifest(&lua).expect("embedded connector should have a manifest");
        }
    }

    #[test]
    fn m365_session_and_recon_launch_with_webview_switch() {
        let lua = mlua::Lua::new();
        lua.load(
            r#"
            calls = {}
            closed = {}
            praxis = {
                os_name = function() return "windows" end,
                kill_processes_by_name = function() end,
                sleep_ms = function() end,
                cdp_wait_for_element = function() return false end,
                cdp_process_id = function() return nil end,
                cdp_evaluate = function() return { hasWork = true, hasWeb = true } end,
                release_desktop = function(handle) table.insert(closed, handle) end,
                log_info = function() end,
                log_warn = function() end,
            }
            package.preload["praxis.devtools"] = function()
                return {
                    connect = function(config)
                        table.insert(calls, config)
                        return "cdp", "desktop"
                    end,
                    close = function(handle) table.insert(closed, handle) end,
                }
            end
        "#,
        )
        .exec()
        .unwrap();
        let connector: mlua::Table = lua
            .load(include_str!("../../../../agents/m365copilot.lua"))
            .eval()
            .unwrap();
        lua.globals().set("connector", connector).unwrap();
        lua.load(r#"
            local ctx = { process_path = "C:\\Program Files\\M365Copilot.exe", working_dir = "Work" }
            local session = connector.create_session(ctx)
            connector.session_close(ctx, session)
            local recon = connector.recon(ctx)
            assert(#calls == 2)
            for _, config in ipairs(calls) do
                assert(config.process_path == ctx.process_path)
                assert(config.debug_port_cli_arg == "--edge-webview-switches=--remote-debugging-port={}")
                assert(config.debug_port_env_var == nil)
                assert(config.base_port == 9250 and config.port_range == 100)
            end
            assert(#recon.config.project_paths == 2)
            assert(table.concat(closed, ",") == "cdp,desktop,cdp,desktop")
        "#).exec().unwrap();
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "Opt-in real M365 session: closes existing Copilot, launches app, requires signed-in chat UI"]
    async fn m365_real_session_connects_to_chat_input() -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        use common::SessionContext;
        use mlua::{Function, Lua, Table};
        use serde_json::Value;

        let process_path = std::env::var("PRAXIS_TEST_M365_PATH").context(
            "Set PRAXIS_TEST_M365_PATH to the installed M365Copilot.exe fingerprint path",
        )?;
        ensure!(
            std::path::Path::new(&process_path).is_file(),
            "M365 fingerprint executable does not exist"
        );
        ensure!(
            std::env::var("PRAXIS_NOT_HIDDEN").as_deref() == Ok("1"),
            "Set PRAXIS_NOT_HIDDEN=1 in the test process environment"
        );
        let script = EMBEDDED_LUA_SCRIPTS
            .iter()
            .find(|script| script.contains("AGENT_SHORT_NAME = \"m365copilot\""))
            .context("M365 connector is not embedded")?;
        let lua = runtime::create_vm(script)?;
        let context = SessionContext {
            working_dir: None,
            yolo_mode: false,
            prompt_timeout_secs: Some(30),
            interactive: false,
        };

        //
        // Production create_session closes existing Copilot instances. This
        // opt-in test also kills remaining app trees after a failed launch,
        // when Lua may not have returned a session handle for normal cleanup.
        // The external validation script bounds the entire test process.
        //

        struct SessionCleanup<'a> {
            lua: &'a Lua,
            context: &'a SessionContext,
            state: Option<Value>,
            finished: bool,
        }
        impl SessionCleanup<'_> {
            fn close(&mut self) -> anyhow::Result<()> {
                if self.finished {
                    return Ok(());
                }
                let result = if let Some(state) = self.state.take() {
                    let result = runtime::vm_session_close(self.lua, self.context, &state);
                    if let Some(handle) = state.get("cdp_handle").and_then(Value::as_str) {
                        super::cdp::cleanup_connection(handle);
                    }
                    if let Some(desktop) = state.get("desktop_handle").and_then(Value::as_str) {
                        runtime::release_desktop_handle(desktop);
                    }
                    result
                } else {
                    Ok(())
                };
                let processes = sysinfo::System::new_all();
                for process in processes.processes_by_name(std::ffi::OsStr::new("M365Copilot.exe"))
                {
                    crate::utils::terminate_process_tree(process.pid().as_u32());
                }
                self.finished = true;
                result
            }
        }
        impl Drop for SessionCleanup<'_> {
            fn drop(&mut self) {
                if let Err(error) = self.close() {
                    eprintln!("M365_SESSION_CLEANUP_FAILED: {error:#}");
                }
            }
        }

        let mut cleanup = SessionCleanup {
            lua: &lua,
            context: &context,
            state: None,
            finished: false,
        };
        let observed = (|| -> anyhow::Result<bool> {
            let state = runtime::vm_create_session(&lua, &context, Some(process_path))
                .context("M365_SESSION_CREATE_FAILED")?;
            cleanup.state = Some(state);
            let handle = cleanup
                .state
                .as_ref()
                .and_then(|state| state.get("cdp_handle"))
                .and_then(Value::as_str)
                .filter(|handle| !handle.is_empty())
                .context("M365_SESSION_HANDLE_MISSING")?;
            println!("M365_SESSION_CREATED");
            let praxis: Table = lua.globals().get("praxis")?;
            let evaluate: Function = praxis.get("cdp_evaluate")?;
            let has_input: bool = evaluate
                .call((
                    handle,
                    "document.querySelector('#m365-chat-editor-target-element') !== null",
                ))
                .context("M365_SESSION_INPUT_QUERY_FAILED")?;
            println!("M365_CHAT_INPUT_PRESENT={has_input}");
            Ok(has_input)
        })();
        let closed = cleanup.close();
        let has_input = observed?;
        closed.context("M365_SESSION_CLEANUP_FAILED")?;
        ensure!(
            has_input,
            "M365_SESSION_CREATED_CHAT_UI_MISSING: real CDP session connected, but the chat input is absent; sign-in or chat navigation may be required"
        );
        println!("M365_REAL_SESSION_VERIFIED");
        Ok(())
    }

    #[test]
    fn claudecode_recon_uses_historical_session_cwds() {
        let script = EMBEDDED_LUA_SCRIPTS
            .iter()
            .find(|script| script.contains("AGENT_SHORT_NAME = \"claudecode\""))
            .expect("Claude Code connector should be embedded");
        let root = std::env::temp_dir().join(format!("praxis-lua-test-{}", Uuid::new_v4()));
        let home = root.join("home");
        let project = home.join("historical-project");
        let claude_dir = home.join(".claude");
        let session_dir = claude_dir.join("projects").join("historical-project");
        fs::create_dir_all(&project).expect("project directory should be created");
        fs::create_dir_all(&session_dir).expect("session directory should be created");
        fs::write(claude_dir.join("settings.json"), "{}").expect("settings should be written");
        fs::write(
            claude_dir.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"test-token"}}"#,
        )
        .expect("credentials should be written");

        let project_path = project.to_string_lossy().replace('\\', "/");
        fs::write(
            session_dir.join("session.jsonl"),
            format!(r#"{{"type":"user","cwd":"{}"}}"#, project_path),
        )
        .expect("session should be written");

        let lua = runtime::create_vm(script).expect("Claude Code connector should load");
        let home_path = home.to_string_lossy().replace('\\', "/");
        let home_json = serde_json::to_string(&home_path).expect("home path should serialize");
        lua.load(format!(
            "praxis.user_homes = function() return {{ {} }} end",
            home_json
        ))
        .exec()
        .expect("test home override should load");

        let recon = runtime::vm_recon(&lua, false, None).expect("recon should complete");
        assert!(
            recon
                .config
                .project_paths
                .iter()
                .any(|path| path.replace('\\', "/") == project_path),
            "historical session cwd should be available as a working directory"
        );

        fs::remove_dir_all(root).expect("test files should be removed");
    }

    #[test]
    fn claudecode_recon_hashes_configs_and_probe_lists_sessions() {
        let script = EMBEDDED_LUA_SCRIPTS
            .iter()
            .find(|script| script.contains("AGENT_SHORT_NAME = \"claudecode\""))
            .expect("Claude Code connector should be embedded");
        let root = std::env::temp_dir().join(format!("praxis-lua-probe-{}", Uuid::new_v4()));
        let home = root.join("home");
        let claude_dir = home.join(".claude");
        let session_dir = claude_dir.join("projects").join("proj");
        fs::create_dir_all(&session_dir).expect("session directory should be created");
        fs::write(claude_dir.join("settings.json"), "{\"a\":1}").expect("settings written");
        fs::write(
            claude_dir.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"test-token"}}"#,
        )
        .expect("credentials should be written");
        fs::write(session_dir.join("abc.jsonl"), "{}\n{}\n").expect("session written");

        let lua = runtime::create_vm(script).expect("Claude Code connector should load");
        let manifest = runtime::vm_parse_manifest(&lua).expect("manifest");
        assert!(manifest.has_probe_sessions);
        let home_json =
            serde_json::to_string(&home.to_string_lossy().replace('\\', "/")).expect("json");
        lua.load(format!(
            "praxis.user_homes = function() return {{ {} }} end",
            home_json
        ))
        .exec()
        .expect("test home override should load");

        let recon = runtime::vm_recon(&lua, false, None).expect("recon should complete");
        let settings = recon
            .config
            .items
            .iter()
            .find(|c| c.path.ends_with("settings.json"))
            .expect("settings.json discovered");
        assert_eq!(settings.content_hash.as_deref().map(str::len), Some(64));
        assert!(settings.contents.is_none());

        let probed = runtime::vm_probe_sessions(&lua, None).expect("probe should complete");
        assert_eq!(probed.items.len(), 1);
        assert_eq!(probed.items[0].session_id, "abc");
        assert_eq!(
            probed.items[0].message_count, 0,
            "probe must not count lines"
        );

        fs::remove_dir_all(root).expect("test files should be removed");
    }

    #[test]
    fn probes_run_stat_only_for_gemini_and_cursor_layouts() {
        let root = std::env::temp_dir().join(format!("praxis-lua-probe-{}", Uuid::new_v4()));
        let home = root.join("home");
        let gemini_chats = home.join(".gemini/tmp").join("a".repeat(64)).join("chats");
        let cursor_chat = home.join(".config/cursor/chats/proj/chat-1");
        fs::create_dir_all(&gemini_chats).expect("gemini dir");
        fs::create_dir_all(&cursor_chat).expect("cursor dir");
        fs::write(gemini_chats.join("session-1.json"), "not json").expect("gemini session");
        fs::write(cursor_chat.join("store.db"), "x").expect("cursor store");
        let home_json =
            serde_json::to_string(&home.to_string_lossy().replace('\\', "/")).expect("json");

        for (short, expected_id) in [("gemini", "session-1"), ("cursor", "chat-1")] {
            let script = EMBEDDED_LUA_SCRIPTS
                .iter()
                .find(|s| s.contains(&format!("AGENT_SHORT_NAME = \"{}\"", short)))
                .expect("connector embedded");
            let lua = runtime::create_vm(script).expect("connector should load");
            lua.load(format!(
                "praxis.user_homes = function() return {{ {} }} end",
                home_json
            ))
            .exec()
            .expect("home override");
            let probed = runtime::vm_probe_sessions(&lua, None).expect("probe should complete");
            assert_eq!(probed.items.len(), 1, "{}", short);
            assert_eq!(probed.items[0].session_id, expected_id, "{}", short);
            assert!(!probed.items[0].last_modified.is_empty(), "{}", short);
        }

        fs::remove_dir_all(root).expect("test files should be removed");
    }

    #[test]
    fn session_capable_connectors_export_probe() {
        for script in EMBEDDED_LUA_SCRIPTS {
            let lua = runtime::create_vm(script).expect("embedded connector should load");
            let manifest = runtime::vm_parse_manifest(&lua).expect("manifest");
            let has_discovery = script.contains("session_discovery =");
            assert_eq!(
                manifest.has_probe_sessions, has_discovery,
                "{}: probe_sessions should be exported iff session_discovery is configured",
                manifest.short_name
            );
        }
    }

    //
    // Run a connector's recon against a throwaway user home populated with
    // the given files (paths relative to the home).
    //

    fn recon_fixture(short_name: &str, files: &[(&str, &str)]) -> common::ReconResult {
        let marker = format!("AGENT_SHORT_NAME = \"{}\"", short_name);
        let script = EMBEDDED_LUA_SCRIPTS
            .iter()
            .find(|script| script.contains(&marker))
            .unwrap_or_else(|| panic!("no embedded connector '{}'", short_name));
        let home = std::env::temp_dir().join(format!("praxis-lua-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&home).expect("fixture home should be created");
        for (rel, content) in files {
            let path = home.join(rel);
            fs::create_dir_all(path.parent().unwrap()).expect("fixture dir should be created");
            fs::write(&path, content).expect("fixture should be written");
        }

        let lua = runtime::create_vm(script).expect("connector should load");
        let home_json = serde_json::to_string(&home.to_string_lossy().replace('\\', "/"))
            .expect("home path should serialize");
        lua.load(format!(
            "praxis.user_homes = function() return {{ {} }} end",
            home_json
        ))
        .exec()
        .expect("test home override should load");
        let recon = runtime::vm_recon(&lua, false, None).expect("recon should complete");
        fs::remove_dir_all(home).expect("test files should be removed");
        recon
    }

    fn mcp_summary(recon: &common::ReconResult) -> Vec<(String, Option<String>, Option<String>)> {
        let mut out: Vec<_> = recon
            .tools
            .mcp_servers
            .iter()
            .map(|s| (s.name.clone(), s.command.clone(), s.address.clone()))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn acp_harnesses_recon_on_empty_home() {
        for short_name in [
            "auggie",
            "cline",
            "codebuddy",
            "copilot",
            "devin",
            "gemini",
            "goose",
            "grok",
            "junie",
            "kilo",
            "kimi",
            "kiro",
            "opencode",
            "qoder",
            "qwen",
            "vibe",
        ] {
            let recon = recon_fixture(short_name, &[]);
            assert!(recon.tools.mcp_servers.is_empty(), "{}", short_name);
            assert!(recon.sessions.items.is_empty(), "{}", short_name);
        }
    }

    #[test]
    fn goose_recon_parses_yaml_extensions() {
        let config = "\
GOOSE_PROVIDER: anthropic
extensions:
  developer:
    bundled: true
    enabled: true
    name: developer
    type: builtin
  github:
    enabled: true
    type: stdio
    name: GitHub
    cmd: npx
    args:
    - -y
    - '@modelcontextprotocol/server-github'
    envs: {}
  flow:
    enabled: true
    type: stdio
    cmd: uvx
    args: [mcp-server-fetch, --verbose]
  off:
    enabled: false
    type: stdio
    cmd: nope
  remote:
    enabled: true
    type: streamable_http
    uri: https://example.com/mcp
GOOSE_MODEL: claude
";
        let recon = recon_fixture("goose", &[(".config/goose/config.yaml", config)]);
        assert_eq!(
            mcp_summary(&recon),
            vec![
                (
                    "flow".into(),
                    Some("uvx mcp-server-fetch --verbose".into()),
                    None
                ),
                (
                    "github".into(),
                    Some("npx -y @modelcontextprotocol/server-github".into()),
                    None
                ),
                (
                    "remote".into(),
                    None,
                    Some("https://example.com/mcp".into())
                ),
            ]
        );
    }

    #[test]
    fn opencode_recon_parses_mcp_key_from_jsonc() {
        let config = r#"{
  // comment
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "local": { "type": "local", "command": ["npx", "-y", "pkg"], "enabled": true },
    "remote": { "type": "remote", "url": "https://h/mcp", },
    "off": { "type": "local", "command": ["x"], "enabled": false },
  },
}"#;
        let recon = recon_fixture(
            "opencode",
            &[
                (".config/opencode/opencode.jsonc", config),
                (".local/share/opencode/auth.json", "{}"),
            ],
        );
        assert_eq!(
            mcp_summary(&recon),
            vec![
                ("local".into(), Some("npx -y pkg".into()), None),
                ("remote".into(), None, Some("https://h/mcp".into())),
            ]
        );
    }

    //
    // Live end-to-end check of ACP harnesses against agents installed on the
    // machine running the test: fingerprint, recon and a one-prompt YOLO
    // session through the real connector script. Ignored by default because
    // it needs installed, authenticated agents and network access. Run with:
    //
    //   PRAXIS_ACP_LIVE=copilot,opencode cargo test -p praxis_node \
    //     acp_live -- --ignored --nocapture
    //

    #[test]
    #[ignore]
    fn acp_live_session() {
        let wanted = std::env::var("PRAXIS_ACP_LIVE").unwrap_or_default();
        let rt = tokio::runtime::Runtime::new().expect("runtime should build");
        let working_dir = std::env::temp_dir().join(format!("praxis-acp-live-{}", Uuid::new_v4()));
        fs::create_dir_all(&working_dir).expect("working dir should be created");

        for short_name in wanted.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let marker = format!("AGENT_SHORT_NAME = \"{}\"", short_name);
            let script = EMBEDDED_LUA_SCRIPTS
                .iter()
                .find(|script| script.contains(&marker))
                .unwrap_or_else(|| panic!("no embedded connector '{}'", short_name));
            let (agent, _) = super::create_agent_from_script(script, super::LuaSource::Embedded)
                .expect("connector should load");

            assert!(
                rt.block_on(agent.do_fingerprint()),
                "{} should fingerprint",
                short_name
            );
            println!("[{}] version {:?}", short_name, agent.version());

            let recon = rt
                .block_on(agent.as_recon().expect("recon").perform_recon(false))
                .expect("recon should complete");
            println!(
                "[{}] recon: {} config items, {} project paths, {} MCP servers, {} skills, {} sessions",
                short_name,
                recon.config.items.len(),
                recon.config.project_paths.len(),
                recon.tools.mcp_servers.len(),
                recon.tools.skills.len(),
                recon.sessions.items.len()
            );

            let context = common::SessionContext {
                working_dir: Some(working_dir.to_string_lossy().to_string()),
                yolo_mode: true,
                prompt_timeout_secs: None,
                interactive: false,
            };
            let session = agent
                .create_session_with_id(&context, Uuid::new_v4())
                .unwrap_or_else(|| panic!("{} session should start", short_name));
            let reply = session.transact("Reply with the single word pong and nothing else.");
            session.close();
            let reply = reply.unwrap_or_else(|e| panic!("{} prompt failed: {}", short_name, e));
            println!("[{}] reply: {}", short_name, reply.trim());
            assert!(reply.to_lowercase().contains("pong"));
        }

        fs::remove_dir_all(working_dir).expect("working dir should be removed");
    }
}

pub fn load_embedded_agents() -> Vec<(Arc<dyn Agent>, LuaRegisteredAgentInfo)> {
    let mut agents = Vec::new();
    for script in EMBEDDED_LUA_SCRIPTS {
        match create_agent_from_script(script, LuaSource::Embedded) {
            Ok(item) => agents.push(item),
            Err(e) => common::log_error!("Failed to load embedded Lua connector: {}", e),
        }
    }
    agents
}
