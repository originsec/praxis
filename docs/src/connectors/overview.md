# Agent Connectors Overview

Agent connectors are the modules that let Praxis interact with specific AI agents. Each connector knows how to fingerprint, intercept, and communicate with a particular agent type.

## What Connectors Do

A connector handles four main capabilities:

**Fingerprinting** - Detecting whether an agent is installed, finding its executable path, and extracting its version. The `helpers.find_executable` Lua helper searches PATH, explicit directories, and version manager installations. Version is extracted by running `--version` and parsing the output.

**Interception** - Knowing which domains the agent talks to so traffic can be captured.

**Reconnaissance** - Discovering the agent's configuration, tools, and session history. This includes parsing config files, finding MCP server definitions, and locating past conversations.

**Sessions** - Creating interactive sessions where prompts can be sent and responses received. Different agents need different approaches: CLI agents can be spawned per prompt, agents that speak the Agent Client Protocol are driven over ACP, and browser-based agents need DevTools or UI automation.

## Current Connectors

| Connector | Agent | Platform | Session Mode | Type |
|-----------|-------|----------|--------------|------|
| [`agy`](./agy.md) | Antigravity CLI | macOS, Linux, Windows | CLI | Lua |
| [`atlas`](./atlas.md) | ChatGPT Atlas (discontinued) — *experimental* | macOS | Recon-only | Lua |
| [`auggie`](./acp.md#augment-auggie-cli-auggie) | Augment Auggie CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`claude-bridge`](./claude-bridge.md) | Claude Code (inbound) | Any | CCRv1 (WS) / CCRv2 (HTTP+SSE) | Native |
| [`claudecode`](./claude-code.md) | Claude Code CLI | Linux, Windows | CLI | Lua |
| [`claudechrome`](./claude-for-chrome.md) | Claude for Chrome (extension) | Linux, macOS, Windows | Recon-only | Lua |
| [`claudedesktop`](./claude-desktop.md) | Claude Desktop, incl. Cowork recon — macOS *experimental* | Windows; macOS (recon-only) | DevTools (Electron) | Lua |
| [`cline`](./acp.md#cline-cli-cline) | Cline CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`codebuddy`](./acp.md#codebuddy-code-codebuddy) | Tencent CodeBuddy Code | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`codex`](./codex.md) | Codex CLI (OpenAI) | Linux, Windows | CLI | Lua |
| [`codexdesktop`](./codex-desktop.md) | Codex desktop app (ChatGPT app) — *experimental* | macOS, Windows | Recon-only | Lua |
| [`comet`](./comet.md) | Perplexity Comet — *experimental* | macOS, Windows | DevTools (Chromium) | Lua |
| [`copilot`](./acp.md#github-copilot-cli-copilot) | GitHub Copilot CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`cursor`](./cursor.md) | Cursor Agent CLI | Linux only | ACP | Lua |
| [`devin`](./acp.md#devin-cli-devin) | Devin CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`droid`](./droid.md) | Droid CLI (Factory) | Linux, macOS, Windows | CLI | Lua |
| [`gemini`](./gemini.md) | Gemini CLI | Linux, Windows | ACP | Lua |
| [`goose`](./acp.md#goose-goose) | Goose | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`grok`](./acp.md#grok-build-grok) | xAI Grok Build | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`junie`](./acp.md#jetbrains-junie-cli-junie) | JetBrains Junie CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`kilo`](./acp.md#kilo-code-cli-kilo) | Kilo Code CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`kimi`](./acp.md#kimi-code-cli-kimi) | Kimi Code CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`kiro`](./acp.md#kiro-cli-kiro) | Kiro CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`m365copilot`](./m365-copilot.md) | Microsoft 365 Copilot | Windows only | DevTools | Lua |
| [`openclaw`](./openclaw.md) | OpenClaw | Linux, macOS, Windows | CLI | Lua |
| [`opencode`](./acp.md#opencode-opencode) | OpenCode | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`pi`](./pi.md) | Pi Coding Agent (`@mariozechner/pi-coding-agent`) | Linux, Windows | CLI | Lua |
| [`praxis`](./praxis.md) | Native LLM agent (provider-agnostic) | Any | ACP (native streaming) | Native |
| [`qoder`](./acp.md#qoder-cli-qoder) | Qoder CLI | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`qwen`](./acp.md#qwen-code-qwen) | Qwen Code | Linux, macOS, Windows | ACP | Lua (ACP harness) |
| [`vibe`](./acp.md#mistral-vibe-vibe) | Mistral Vibe | Linux, macOS, Windows | ACP | Lua (ACP harness) |

The ACP harnesses are small connectors for agents that speak the Agent Client Protocol natively; see [ACP Harnesses](./acp.md) for how they work and what each one discovers.

Want to add support for another agent? Contributions welcome! See [Adding New Connectors](./adding-new.md).

Connectors marked *experimental* were built from vendor docs and source code without a test machine for that platform. Their paths and selectors are unverified and may need fixes against real installs.

**Note**: Agent implementations change over time. Connectors may break when agents update and will require maintenance to work with the latest versions. The **Repair…** action (Settings → Agents, `connector repair`, or the `connector_repair` MCP tool) diagnoses a failing connector with a dry run and proposes an LLM-patched copy for review.

## The Trait System

The connector runtime uses three Rust traits: `Agent`, `AgentSession`,
and `AgentRecon`. Native connectors implement them directly. Lua
connectors provide Lua callbacks that the shared `LuaAgent` and
`LuaAgentSession` adapters expose through the same traits. See
[Adding New Connectors](./adding-new.md#rust-connector-for-nativeos-level-agents)
for the trait shapes and an implementation example.

Traffic interception is no longer per-agent. The set of domains and URL
filters captured by the proxy is configured centrally in the praxis TUI
under **Settings → Intercept**, and pushed to nodes by the service.
Connectors do not declare intercept domains; they only need to declare a
`short_name` which intercept targets can reference for traffic
attribution.

## Feature Support

Not all agents support all features. The core capabilities — fingerprinting, traffic interception, recon (config/tools/sessions discovery, with optional semantic enrichment of internal tools), and sessions — are supported by most connectors. However, some features depend on how the agent works:

**Config editing** requires the agent to have a file-based configuration that can be modified. CLI agents typically store settings in JSON files that can be edited directly. Browser-based agents often don't expose their configuration in an editable format.

**MCP discovery** only applies to agents that support the Model Context Protocol for tool extensions.

## Lua-Based Connectors

In addition to compiled Rust connectors, Praxis supports writing agent connectors in Lua. Lua scripts are stored in the service database and pushed to nodes via the agent registry.

### Default Scripts

Default Lua agent scripts live in the `agents/` directory at the project root. These are embedded into both the node and service binaries at build time:

- **Node**: Scripts from `agents/` are compiled into the node binary and loaded on startup as fallback connectors.
- **Service**: Scripts are embedded and seeded into the `lua_agent_scripts` database table on first startup. Built-in scripts are tagged with the current Praxis version.

When Praxis is upgraded to a newer version, built-in scripts are automatically updated to the latest version. User-added scripts are never modified by updates.

### Built-in vs User Scripts

Scripts are tagged as either **built-in** or **user**. Built-in scripts ship with Praxis and are automatically updated when the service version changes. User scripts are created through the praxis TUI's **Settings → Agents** tab or uploaded manually and are never overwritten by updates.

Built-in scripts show a "builtin" badge in the script list.

> **Note**: If you need to customize a built-in script, the recommended approach is to:
> 1. Create a new script with your modifications (Settings > Agents > Upload or create new)
> 2. Disable the original built-in script using the toggle in the script list
> 3. Your custom script will be used instead and won't be overwritten on updates
>
> Editing a built-in script directly is possible but not recommended, as your changes will be replaced on the next Praxis update.

### Disabling Scripts

Scripts can be individually enabled or disabled via the toggle icon in the script list. Disabled scripts are not sent to nodes, so the agents they define won't be available. This is useful for:

- Temporarily removing an agent without deleting the script
- Replacing a built-in script with a custom version
- Testing by toggling scripts on and off

### Managing Scripts

Lua agent scripts can be managed through the **Agents** tab in the praxis TUI's **Settings** page (`Ctrl+S`). From there you can:

- View and edit existing scripts
- Upload new `.lua` scripts
- Enable or disable individual scripts
- Delete scripts
- Reset all scripts back to the built-in defaults
- Generate a draft connector for an unsupported agent, validate a script with a dry run, or propose a repair for a broken one, using the configured LLM (see [LLM-Assisted Generation and Repair](./adding-new.md#llm-assisted-generation-and-repair))

When scripts are modified in the database, the service broadcasts an agent registry update to all connected nodes so they reload the latest scripts.

## Adding New Connectors

Want to add support for another agent? See [Adding New Connectors](./adding-new.md) for a step-by-step guide.

For Rust connectors, the basic process is:
1. Create a directory under `node/src/agent_connectors/`
2. Implement the `Agent` trait
3. Add fingerprinting logic
4. Implement interception domains (if applicable)
5. Add reconnaissance (parsing config, finding sessions)
6. Implement session management
7. Register in the factory

For Lua connectors, add a `.lua` file to the `agents/` directory or upload it through the praxis TUI's **Settings → Agents** tab.

## Connector Selection

When a node starts, it runs fingerprinting for all registered connectors. Any agent that fingerprints successfully gets added to the node's agent list and reported to the service. Agent version is also extracted and displayed in the praxis TUI.

All registered connectors are re-fingerprinted together on each cycle (roughly every 30 seconds), so both newly-installed and newly-removed agents are picked up on the next pass.

Most connectors (Claude Code, Claude Desktop, Codex, Cursor, Gemini, M365 Copilot, OpenClaw, Pi, the agentic-browser connectors, and the [ACP harnesses](./acp.md)) are Lua-based and loaded from embedded scripts or the service database. Agents that speak the Agent Client Protocol (the ACP harnesses, Cursor and Gemini) use the `praxis.acp_*` native API through `helpers.acp_session`. GUI-based agents like Claude Desktop (Electron), M365 Copilot (WebView) and Comet (Chromium) use the `praxis.cdp_*` native API and `praxis.devtools` Lua library for Chrome DevTools Protocol interaction. The browser connectors share profile and extension discovery through the `praxis.chromium` Lua library. The Praxis Agent and the Claude Bridge are native (Rust) connectors — the Praxis Agent is gated by service config (it appears only when enabled and a model definition is selected), and Claude Bridge is always present.

## Development Builds

In debug builds, the environment variable `PRAXIS_IGNORE_SERVICE_AGENTS` controls whether the node uses Lua scripts pushed from the service or only its embedded scripts. It defaults to `1` (ignore service scripts) for development convenience. Set it to `0` to test service-managed scripts:

```bash
PRAXIS_IGNORE_SERVICE_AGENTS=0 cargo run --bin praxis_node
```
