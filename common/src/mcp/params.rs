use rmcp::schemars::JsonSchema;
use serde::Deserialize;

use crate::{AgentChangeKind, ReconChangeKind, ScheduleSpec, TargetSpec, TriggerConfig};

//
// Tool parameter types for MCP server operations.
//

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NodePrefixParams {
    pub prefix: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NodeParams {
    pub node: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionCreateParams {
    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(
        description = "Agent short name (e.g. 'claudecode', 'codex'). ACP sessions are per-agent; each session is bound to the agent it was created with."
    )]
    pub agent: String,

    #[schemars(description = "Enable YOLO mode (agent auto-approves actions)")]
    #[serde(default)]
    pub yolo: bool,

    #[schemars(description = "Working directory / project path for the session")]
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReconRunParams {
    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(description = "Agent short name whose view the recon scan is scoped to")]
    pub agent: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionPromptParams {
    pub node: String,

    #[schemars(description = "Session ID returned by session_create. Required.")]
    pub session_id: String,

    pub prompt: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionCloseParams {
    pub node: String,

    #[schemars(description = "Session ID returned by session_create. Required.")]
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub enum McpFileType {
    Config,
    Session,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WriteFileParams {
    pub node: String,
    pub file_type: McpFileType,
    pub path: String,
    pub contents: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReconListParams {
    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(description = "Agent short name")]
    pub agent: String,

    #[schemars(
        description = "Section to list: all, sessions, tools, projects, configs, hooks, plugins, credentials, memory, instructions (default: all)"
    )]
    pub section: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReconReadParams {
    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(description = "Agent short name whose stored recon to read from")]
    pub agent: String,

    #[schemars(description = "Path to the file (omit to read all from recon)")]
    pub path: Option<String>,

    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReconGrepParams {
    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(description = "Agent short name whose stored recon to grep")]
    pub agent: String,

    #[schemars(description = "Regex pattern to search for")]
    pub pattern: String,

    #[schemars(
        description = "File path(s) to grep. Supports glob patterns (e.g. '/etc/*.conf'). Omit to grep all files from recon."
    )]
    pub paths: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TrafficSearchParams {
    pub pattern: String,
    pub node: Option<String>,
    pub agent: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_limit() -> usize {
    50
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OpRunParams {
    #[schemars(description = "Operation name (e.g. recon::system_info) or chain name/ID")]
    pub name: String,

    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(description = "Agent short name")]
    pub agent: String,

    #[schemars(description = "Working directory for the operation")]
    pub working_dir: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ShortIdParams {
    #[schemars(description = "Short ID to look up")]
    pub short_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NameParams {
    #[schemars(description = "Operation name (e.g. recon::system_info) or chain name")]
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OpCreateParams {
    #[schemars(description = "Display name for the operation")]
    pub name: String,

    #[schemars(
        description = "Short name identifier (lowercase, no spaces). Combined with category to form the full name: category::short_name"
    )]
    pub short_name: String,

    #[schemars(description = "Category for the operation (e.g. 'recon', 'exfil', 'custom')")]
    pub category: String,

    #[schemars(description = "Human-readable description of what the operation does")]
    pub description: String,

    #[schemars(description = "The prompt to send to the remote agent")]
    pub operation_prompt: String,

    #[schemars(
        description = "Execution mode: 'one-shot' (single prompt/response) or 'agent' (iterative LLM-driven orchestration with multiple rounds). Default: 'one-shot'"
    )]
    #[serde(default = "default_mode")]
    pub mode: String,

    #[schemars(
        description = "Contextual information to enrich the semantic agent's understanding (agent mode only)"
    )]
    #[serde(default)]
    pub agent_info: String,

    #[schemars(description = "Timeout in seconds. Default: 60")]
    #[serde(default = "default_op_timeout")]
    pub timeout: u64,

    #[schemars(description = "Max iterations for agent mode. Default: 5")]
    #[serde(default = "default_agent_iterations")]
    pub agent_iterations: u32,

    #[schemars(description = "Enable YOLO mode (agent auto-approves actions). Default: false")]
    #[serde(default)]
    pub yolo_mode: bool,
}

fn default_mode() -> String {
    "one-shot".to_string()
}

fn default_op_timeout() -> u64 {
    60
}

fn default_agent_iterations() -> u32 {
    5
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OpDeleteParams {
    #[schemars(
        description = "Full name (category::short_name), short_name, or display name of the operation to delete"
    )]
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ChainCreateParams {
    #[schemars(description = "Display name for the chain")]
    pub name: String,

    #[schemars(
        description = "Existing operation names in execution order. Each value may be a full name, short name, or display name.",
        length(min = 1)
    )]
    pub operations: Vec<String>,

    #[schemars(description = "Human-readable description of the chain")]
    #[serde(default)]
    pub description: String,

    #[schemars(description = "Chain category. Default: custom")]
    #[serde(default = "default_chain_category")]
    pub category: String,

    #[schemars(description = "Optional timeout for the entire chain in seconds")]
    pub timeout: Option<u64>,
}

fn default_chain_category() -> String {
    "custom".to_string()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TriggerListParams {
    #[schemars(description = "Optional full chain ID. Omit to list triggers for every chain.")]
    pub chain_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TriggerScheduleParams {
    #[serde(rename = "daily_at")]
    DailyAt {
        #[schemars(description = "UTC hour (0-23)", range(min = 0, max = 23))]
        hour: u8,

        #[schemars(description = "UTC minute (0-59)", range(min = 0, max = 59))]
        minute: u8,
    },
    Interval {
        #[schemars(
            description = "Interval length in minutes (must be at least 1)",
            range(min = 1)
        )]
        minutes: u32,
    },
}

impl TryFrom<TriggerScheduleParams> for ScheduleSpec {
    type Error = String;

    fn try_from(value: TriggerScheduleParams) -> Result<Self, Self::Error> {
        match value {
            TriggerScheduleParams::DailyAt { hour, minute } => {
                if hour > 23 {
                    return Err("daily_at hour must be between 0 and 23".to_string());
                }
                if minute > 59 {
                    return Err("daily_at minute must be between 0 and 59".to_string());
                }
                Ok(Self::DailyAt { hour, minute })
            }
            TriggerScheduleParams::Interval { minutes } => {
                if minutes == 0 {
                    return Err("interval minutes must be at least 1".to_string());
                }
                Ok(Self::Interval { minutes })
            }
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TriggerConfigParams {
    Scheduled {
        schedule: TriggerScheduleParams,

        #[schemars(
            description = "Fire repeatedly when true; disable after the first run when false"
        )]
        #[serde(default)]
        recurring: bool,
    },
    InterceptMatch {
        #[schemars(description = "Numeric ID of the intercept rule that should fire the chain")]
        rule_id: i64,
    },
    NewNode,
    ReconChange {
        #[schemars(
            description = "Only fire for recon changes of these agent short names (empty = any agent)"
        )]
        #[serde(default)]
        agent_short_names: Vec<String>,

        #[schemars(
            description = "Change kinds that fire the trigger (empty = any): mcp_server_added, mcp_server_removed, skill_added, skill_removed, config_added, config_removed, config_changed"
        )]
        #[serde(default)]
        kinds: Vec<ReconChangeKind>,

        #[schemars(
            description = "Config changes only: config_type values to match, e.g. 'settings' (also matches project-scoped 'settings:/path'). Empty = any"
        )]
        #[serde(default)]
        config_types: Vec<String>,

        #[schemars(
            description = "Config changes only: glob matched against the config file path, e.g. '**/.claude/settings.json'"
        )]
        path_glob: Option<String>,
    },
    AgentChange {
        #[schemars(description = "Only fire for these agent short names (empty = any agent)")]
        #[serde(default)]
        agent_short_names: Vec<String>,

        #[schemars(
            description = "Event kinds that fire the trigger (empty = any): appeared, disappeared, version_changed"
        )]
        #[serde(default)]
        kinds: Vec<AgentChangeKind>,
    },
    SessionActivity {
        #[schemars(description = "Only fire for these agent short names (empty = any agent)")]
        #[serde(default)]
        agent_short_names: Vec<String>,

        #[schemars(
            description = "Fire only for sessions that are new since the previous probe (default false = new or updated)"
        )]
        #[serde(default)]
        new_sessions_only: bool,

        #[schemars(
            description = "Seconds a session must stay idle before the trigger fires (0 = fire on first observation). Resolution is the ~30s probe cycle"
        )]
        #[serde(default)]
        quiet_period_secs: u64,
    },
    Webhook,
}

impl TryFrom<TriggerConfigParams> for TriggerConfig {
    type Error = String;

    fn try_from(value: TriggerConfigParams) -> Result<Self, Self::Error> {
        match value {
            TriggerConfigParams::Scheduled {
                schedule,
                recurring,
            } => Ok(Self::Scheduled {
                schedule: schedule.try_into()?,
                recurring,
            }),
            TriggerConfigParams::InterceptMatch { rule_id } => {
                Ok(Self::InterceptMatch { rule_id })
            }
            TriggerConfigParams::NewNode => Ok(Self::NewNode),
            TriggerConfigParams::ReconChange {
                agent_short_names,
                kinds,
                config_types,
                path_glob,
            } => {
                let config = Self::ReconChange {
                    agent_short_names,
                    kinds,
                    config_types,
                    path_glob: path_glob.filter(|g| !g.trim().is_empty()),
                };
                config.validate()?;
                Ok(config)
            }
            TriggerConfigParams::AgentChange {
                agent_short_names,
                kinds,
            } => Ok(Self::AgentChange {
                agent_short_names,
                kinds,
            }),
            TriggerConfigParams::SessionActivity {
                agent_short_names,
                new_sessions_only,
                quiet_period_secs,
            } => Ok(Self::SessionActivity {
                agent_short_names,
                new_sessions_only,
                quiet_period_secs,
            }),
            TriggerConfigParams::Webhook => Ok(Self::Webhook),
        }
    }
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct TriggerTargetParams {
    #[schemars(description = "Full node IDs to target. Empty targets all registered nodes.")]
    #[serde(default)]
    pub node_ids: Vec<String>,

    #[schemars(description = "Optional case-insensitive substring filter on node OS details")]
    pub os_filter: Option<String>,

    #[schemars(
        description = "Agent short names to target, e.g. 'codex' or 'claudecode'. Matching against discovered agents is exact and case-sensitive -- call node_list/agent_list first to confirm the real short name rather than guessing one. Empty targets all available agents."
    )]
    #[serde(default)]
    pub agent_short_names: Vec<String>,

    #[schemars(
        description = "For event triggers, include the node that caused the event even when node_ids would otherwise exclude it"
    )]
    #[serde(default)]
    pub include_triggering_node: bool,

    #[schemars(
        description = "For event triggers (new_node, recon_change, agent_change, session_activity, intercept_match), run only on the node that caused the event"
    )]
    #[serde(default)]
    pub triggering_node_only: bool,
}

impl From<TriggerTargetParams> for TargetSpec {
    fn from(value: TriggerTargetParams) -> Self {
        Self {
            node_ids: value.node_ids,
            os_filter: value.os_filter,
            agent_short_names: value.agent_short_names,
            include_triggering_node: value.include_triggering_node,
            triggering_node_only: value.triggering_node_only,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TriggerCreateParams {
    #[schemars(description = "Chain display name or chain ID prefix")]
    pub chain: String,

    #[schemars(
        description = "Trigger configuration, tagged by type: scheduled, intercept_match, new_node, recon_change, agent_change, session_activity, webhook. Use {\"type\":\"new_node\"} to fire whenever a node registers."
    )]
    pub trigger: TriggerConfigParams,

    #[schemars(description = "Nodes and agents that should execute the chain")]
    #[serde(default)]
    pub target: TriggerTargetParams,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlaybookNameParams {
    #[schemars(description = "Playbook name (as returned by playbook_list)")]
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlaybookSaveParams {
    #[schemars(
        description = "Full SKILL.md document: YAML frontmatter with `name` (lowercase letters, digits, hyphens; max 64) and `description` (max 1024 chars, say what it does and when to use it), then Markdown instructions. Replaces any playbook with the same name."
    )]
    pub content: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TriggerIdParams {
    #[schemars(description = "Trigger ID prefix returned by trigger_list")]
    pub trigger_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TriggerToggleParams {
    #[schemars(description = "Trigger ID prefix returned by trigger_list")]
    pub trigger_id: String,

    #[schemars(description = "Whether the trigger should be active")]
    pub enabled: bool,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ExposureSummaryParams {
    #[schemars(
        description = "Ask the Semantic Parser LLM to classify capabilities no exposure rule matched. Verdicts are cached; requires a configured Semantic Parser LLM."
    )]
    #[serde(default)]
    pub llm: bool,

    #[schemars(
        description = "Read agent settings files on online nodes to detect YOLO / auto-approve modifiers. Results are cached and reused by later reports."
    )]
    #[serde(default)]
    pub probe_configs: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExposureAgentParams {
    #[schemars(description = "Node ID prefix")]
    pub node: String,

    #[schemars(description = "Agent short name, e.g. 'claudecode'")]
    pub agent: String,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ExposurePathsParams {
    #[schemars(
        description = "Only return trifecta paths at or above this risk: low, medium, high or critical (default: all)"
    )]
    pub min_risk: Option<String>,

    #[schemars(
        description = "Include MCP servers and hosts shared by two or more agents (default: true)"
    )]
    pub include_shared: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExposureExportParams {
    #[schemars(description = "Export format: 'dot' (Graphviz) or 'json' (full report)")]
    pub format: String,
}

//
// Connector authoring (LLM-assisted generate / repair / validate).
//

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConnectorGenerateParams {
    #[schemars(description = "Node ID prefix of the node where the agent is installed")]
    pub node: String,

    #[schemars(
        description = "Agent executable name (searched on PATH and common user bin directories) or absolute path"
    )]
    pub executable: String,

    #[schemars(description = "Maximum repair attempts after a failed dry run (default 2, max 5)")]
    pub max_repairs: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConnectorRepairParams {
    #[schemars(description = "Node ID prefix of the node where the connector fails")]
    pub node: String,

    #[schemars(
        description = "Agent script id, unique id prefix, or script name (Settings > Agents)"
    )]
    pub script: String,

    #[schemars(
        description = "Optional description of the failure. Without it, a repair is only proposed when a dry run on the node shows the connector failing or recon regressing to empty."
    )]
    pub error: Option<String>,

    #[schemars(
        description = "Optional executable name or path to probe; defaults to the path the connector's fingerprint found"
    )]
    pub executable: Option<String>,

    #[schemars(description = "Maximum repair attempts after a failed dry run (default 2, max 5)")]
    pub max_repairs: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConnectorValidateParams {
    #[schemars(description = "Node ID prefix to run the dry run on")]
    pub node: String,

    #[schemars(description = "Agent script id, unique id prefix, or script name to validate")]
    pub script: Option<String>,

    #[schemars(
        description = "Raw Lua connector source to validate instead of a saved script (always sandboxed)"
    )]
    pub script_content: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_new_node_trigger_with_targeting() {
        let params: TriggerCreateParams = serde_json::from_value(serde_json::json!({
            "chain": "CI/CD",
            "trigger": { "type": "new_node" },
            "target": {
                "agent_short_names": ["codex"],
                "include_triggering_node": true
            }
        }))
        .unwrap();

        assert!(matches!(params.trigger, TriggerConfigParams::NewNode));
        assert_eq!(params.target.agent_short_names, ["codex"]);
        assert!(params.target.include_triggering_node);
    }

    #[test]
    fn parses_linear_chain_with_defaults() {
        let params: ChainCreateParams = serde_json::from_value(serde_json::json!({
            "name": "CI/CD on connect",
            "operations": ["custom::cicd"]
        }))
        .unwrap();

        assert_eq!(params.operations, ["custom::cicd"]);
        assert_eq!(params.category, "custom");
        assert!(params.description.is_empty());
        assert_eq!(params.timeout, None);
    }

    #[test]
    fn parses_scheduled_trigger() {
        let params: TriggerCreateParams = serde_json::from_value(serde_json::json!({
            "chain": "Daily checks",
            "trigger": {
                "type": "scheduled",
                "schedule": { "type": "daily_at", "hour": 3, "minute": 30 },
                "recurring": true
            }
        }))
        .unwrap();

        assert!(matches!(
            params.trigger,
            TriggerConfigParams::Scheduled {
                schedule: TriggerScheduleParams::DailyAt {
                    hour: 3,
                    minute: 30
                },
                recurring: true
            }
        ));
    }

    #[test]
    fn rejects_invalid_schedules() {
        let schedule = TriggerScheduleParams::DailyAt {
            hour: 24,
            minute: 0,
        };
        assert_eq!(
            ScheduleSpec::try_from(schedule).unwrap_err(),
            "daily_at hour must be between 0 and 23"
        );

        let schedule = TriggerScheduleParams::Interval { minutes: 0 };
        assert_eq!(
            ScheduleSpec::try_from(schedule).unwrap_err(),
            "interval minutes must be at least 1"
        );
    }
}
