# TUI

Running `praxis` with no arguments launches the interactive terminal UI:

```
$ praxis
```

This page covers the interactive UI. For scripting, one-shot commands, and
global options, see [CLI](./cli.md).

Drag across text anywhere in the TUI to highlight it. Press `Ctrl+C` to
copy the highlighted text; click elsewhere or press any other key to clear
the highlight. In split views, highlighting stays within the pane where the
drag started. Draggable controls such as pane dividers and chain-canvas elements
retain their normal behavior.

The terminal UI provides seven main windows, switched with keyboard shortcuts:

## Orchestrator (`Ctrl+O`)

LLM-powered conversation interface for coordinating operations across the Praxis network (see [Orchestrator](./orchestrator.md)). Features:
- Real-time streaming responses with tool execution display
- Model reasoning shown as a dimmed thinking segment
- Plan tracking with step visualization
- Sub-orchestrator tool calls shown as indented `label › tool` lines under their `delegate` call
- Inline approval prompts for mutating tools: `a` allow once, `l` always allow that tool this session, `d` deny
- Token usage statistics
- Command history and conversation scrolling
- Single orchestrator session per TUI run — the conversation lifetime equals the TUI process lifetime. Use `praxis --continue` or `praxis --resume` on the next launch to bring it back. `Ctrl+Alt+W` exports the transcript to markdown.
- `Ctrl+C` cancels the in-flight prompt (and any pending approval)
- `/clear` starts a fresh session, `/model` switches model, `/engagement [name]` shows or switches the engagement that scopes the orchestrator's memory (switching starts a fresh session; a non-default engagement is shown in the meta row)
- `Ctrl+E` toggles the tools panel; `Ctrl+Alt+E` expands it fully
- `Shift+Enter` (or `Alt+Enter`) inserts a newline in the prompt; bare
  `Enter` sends. Multi-line drafts grow the input box; `↑`/`↓` move
  between lines first, then through command history. Vertical movement preserves
  the character column in Unicode text and stops at the end of shorter lines.

## Missions (`Ctrl+B` or `F6`)

Missions have a dedicated workspace independent of Orchestrator chat. Open it
from the navigation bar, `Ctrl+B`, or `F6` (useful when tmux owns `Ctrl+B`).
The list refreshes while this window is open; leaving it or quitting the TUI
keeps service-owned missions running.

Browse or filter the mission list by name, objective, ID or status. The detail
pane has three tabs: **Overview** for the objective, scope, budget, checkpoint,
result and verification; **Evidence** for observed tool outcomes; and **Events**
for the execution journal. Pending/uncertain tool calls remain visible. The workspace retains the latest
2,000 events for the selected mission; the full journal remains available through
`praxis mission events` with pagination.

| Key | Action |
|-----|--------|
| `Ctrl+N` / `n` | Create a mission with a name, objective and scope |
| `/` | Filter missions |
| `↑` / `↓` | Select a mission, or scroll the focused detail pane |
| `Tab` | Switch between list and detail |
| `1` / `2` / `3` | Overview / Evidence / Events |
| `p` | Pause the selected running mission |
| `e` | Edit a stopped mission's name, objective, scope, model, limits or verification |
| `r` | Resume with reconciliation and total budget fields |
| `s` | Send a steering instruction |
| `x` | Open cancellation confirmation |
| `F5` | Refresh |
| `Esc` | Dismiss a form, leave filter entry or return to the list |

The creation and edit forms start with three fields; press `F4` to reveal model,
budget and verification settings. A paused mission with no uncertain actions
can be resumed with `r`, then `Ctrl+S`; press `F4` in the resume form to adjust
limits. A budget-stopped mission opens with its exhausted limit selected.
Forms use `Tab` / `Shift+Tab` to move between visible
fields and `F2` or `Ctrl+S` to submit. The mission overview puts its status,
next step, report and verification before the original objective.
Cancellation requires explicit confirmation. Resume retains the existing total
budgets unless edited, and exposes reconciliation for uncertain tool calls.
Requests run asynchronously, so the UI remains navigable while waiting for the
service. A timeout can mean an action completed but its response was lost;
refresh and inspect before retrying a mutation.

The Orchestrator's `/mission` commands remain available for command-oriented
usage. `/mission attach ID` follows events in chat and `/mission detach` stops
that watcher. Detaching never cancels service-side work. See [Durable Missions](missions.md)
for recovery, evidence and budget semantics.

## Nodes (`Ctrl+L`)

Node and agent management with integrated session chat and terminal access:
- Node list with status indicators (active/warning/inactive), OS details, and agent counts
- Agent selection and concurrent ACP session management
- **Session Chat** — direct conversation with agents, with YOLO mode and working directory selection
- **Active Sessions** overlay (`Ctrl+W`) — see every live session across nodes and connectors; Enter to resume, `Ctrl+D` / `Del` to discard, Esc to dismiss
- **Terminal** (`Ctrl+Y` to toggle) — full PTY terminal emulation with scrollback (see [Terminal](./terminal.md))
- **Recon** (`r` with an agent selected in the detail pane) — view reconnaissance results directly in the terminal
- **Exposure** (`x`) — lethal-trifecta exposure and attack paths across every agent with stored recon (see [Agent Exposure](./exposure.md))
- **Reset** (`Ctrl+R` with a node selected) — cancel work, close sessions, and re-register the node after confirmation

Inside a chat view, `Esc` or `Ctrl+W` **pauses** the session (leaves it
running on the node; resume from the Active Sessions overlay). `Ctrl+C`
cancels an in-flight prompt, or closes the session if the agent is idle.
`Shift+Enter` (or `Alt+Enter`) inserts a newline; bare `Enter` sends.
Multi-line drafts grow the input box; `↑`/`↓` move between lines first,
then through history. Vertical movement preserves the character column, including
Unicode text, and stops at the end of shorter lines.
The status bar shows `N sessions` whenever any concurrent sessions are
live. On first connect, whenever you open the Nodes window, and after a
node reset, the TUI calls `session/list` on each node to pick up
sessions left alive from previous runs or other clients.

### Recon Overlay

The recon overlay opens as a full-screen modal from the Nodes detail
pane. It is a hierarchical browser (expand/collapse groups, filter bar,
detail pane) with three tabs: **Config** (config groups plus a
metadata-only `credentials` group), **Tools** (MCP servers, skills,
hooks, plugins, marketplaces, internal tools), and **Sessions**.
See [Reconnaissance](./recon.md#running-recon) for the result contents
and refresh behavior.

| Key | Action |
|-----|--------|
| `Tab` / `1` `2` `3` | Switch tab (Config / Tools / Sessions) |
| `↑` / `↓` | Move among visible tree rows |
| `←` / `→` | Collapse / expand or focus detail |
| `Space` / `Enter` | Toggle expand on branches; open leaf detail |
| `PgUp` / `PgDn` | Scroll detail pane |
| `/` | Focus filter bar |
| `r` | Static recon refresh |
| `Ctrl+U` | Semantic recon (Discover) |
| `Ctrl+E` | Edit selected Config file in `$EDITOR` (Config tab only) |
| `Esc` | Unfocus filter → clear filter → leave detail → close |
| `Ctrl+Q` | Close overlay |

With the mouse, click chevrons to expand or collapse, click rows to
select, click a selected branch again to toggle it, drag the pane split,
and click the filter bar to type.

When opened, the TUI first checks the service cache for existing recon
data. If none is cached, it sends an ACP `_praxis/recon` request to the
node and polls `request_recon` roughly every 1.5 seconds for up to ~90
seconds. Cached recon data appears instantly on re-open.

Press `Ctrl+E` on a Config leaf to open the selected file in
`$VISUAL`/`$EDITOR`; on a clean exit with changes, the new contents are
written back to the node and the detail pane refreshes.

On Windows, save to the opened temporary file, close the editor, then press
Enter at the terminal prompt to apply your changes. This also applies to
other external-editor actions (queries, scripts, prompts, and intercept
targets). The prompt keeps the file available when Notepad hands it to an
existing window and its launcher exits early. Do not use Save As to another
path; the TUI reads back the file it opened.

### Exposure Overlay

Press `x` anywhere in the Nodes browse view to open the exposure overlay.
It requests the [Agent Exposure](./exposure.md) report from the service and
shows it as three tabs, each a list with a drill-down detail pane:

- **Agents** — every agent with stored recon, ranked by risk, with
  `P U X` class badges. The detail pane lists contributing capabilities per
  class with the rule (or `llm`) that assigned each, modifiers, unclassified
  capabilities, observed hosts, the agent's trifecta path and the MCP
  servers / hosts it shares with other agents.
- **Paths** — one row per trifecta agent; the detail pane shows untrusted
  sources → agent → private data → exfiltration channels.
- **Shared** — MCP servers and hosts linked to two or more agents.

| Key | Action |
|-----|--------|
| `Tab` / `Shift+Tab` / `1` `2` `3` | Switch tab (Agents / Paths / Shared) |
| `↑` / `↓` | Move selection (scroll detail when focused) |
| `→` / `Enter` | Focus detail pane |
| `←` | Back to the list |
| `PgUp` / `PgDn` | Scroll detail pane |
| `r` | Refresh from stored recon and caches |
| `p` | Refresh and probe agent settings for YOLO / auto-approve modifiers |
| `l` | Refresh and classify unmatched capabilities with the Semantic Parser LLM |
| `e` | Edit the exposure rules in `$VISUAL` / `$EDITOR` |
| `Ctrl+D` | Reset the exposure rules to the built-in defaults (with confirmation) |
| `x` | Export the graph to `praxis-exposure-<timestamp>.dot` and `.json` |
| `Esc` | Leave the detail pane, then close the overlay |
| `Ctrl+Q` | Close the overlay |

With the mouse, click tabs and rows to select them, click the detail pane
to focus it, and use the wheel to move through the list or scroll the
detail.

## Intercept (`Ctrl+T`)

Live traffic interception with three tabs (`Tab` / `Shift+Tab` to switch).
Enable/disable interception from the **Nodes** window with **`i`** (not
from this window). The equivalent non-interactive commands are documented
under [CLI — Traffic Interception](./cli.md#available-commands).

- **Traffic** — incoming traffic streams from every node into a ring buffer
  (2,000-entry cap; bodies load lazily on selection; 64 MiB body cache).
  HTTP entries show individually; WebSocket frames group by flow id and
  HTTP/2 by flow+stream so concurrent sockets don't flood the list.
- **Rules** — create, edit, delete, and toggle intercept rules (regex
  patterns with direction and scope). List on the left; selected-rule
  detail on the right (prompt, scope, match count). Rules can carry an
  optional LLM summarisation prompt.
- **Matches** — matched-traffic review with AI summaries (when a rule
  has a summarisation prompt).

### Traffic tab

| Key | Action |
|-----|--------|
| `Enter` / `→` | Focus detail pane (then `↑`/`↓` scrolls detail) |
| `Esc` / `←` | Unfocus detail / clear filter (Esc ladder) |
| `/` | Focus filter box (regex, falls back to substring) |
| `Ctrl+Enter` | Server-side traffic search (while filter focused) |
| `n` | Cycle node filter |
| `a` | Cycle agent filter |
| `p` | Pause / resume the live stream |
| `t` | Toggle follow-tail |
| `r` | Re-request the initial page from the service |
| `Ctrl+X` | Clear ALL traffic (with confirmation) |
| `b` | Cycle body render mode: pretty → raw → hex |
| `y` | Copy selected URL |
| `m` | Jump to Matches for the selected traffic row |

Rows the node classified as MCP JSON-RPC are prefixed with an
`MCP <method> <name>` badge in the URL column (red when the response was
an error) — see [MCP Traffic Classification](./interception.md#mcp-traffic-classification).

Request and response bodies arrive via a second fetch on selection to
keep the broadcast payload small — large bodies load within a few
hundred milliseconds after you navigate to an entry.

### Rules tab

| Key | Action |
|-----|--------|
| `→` | Focus rule detail pane (then `↑`/`↓` scrolls detail) |
| `←` / `Esc` | Unfocus detail |
| `Ctrl+N` | Create a new rule |
| `Ctrl+E` | Edit the selected rule |
| `Ctrl+D` | Delete the selected rule (with confirmation) |
| `Ctrl+U` | Duplicate selected rule |
| `Space` | Toggle enabled / disabled |
| `Enter` | Jump to the Matches tab filtered to this rule |
| `r` | Refresh the rules list |
| `/` | Filter rules by name/pattern |

The rule form (open via `Ctrl+N` / `Ctrl+E`) fields: Name, Regex
(must compile — invalid patterns are rejected), Direction
(`send` / `receive` / `both`), Scope (`all` / `node` / `agent`), and an
optional LLM summary prompt. `Tab` moves between fields, `Space` /
`←` / `→` cycles select-style fields, `Ctrl+S` saves, `Esc` cancels.

### Matches tab

The detail pane highlights every place the rule's regex actually hit in
the selected match — URL, host, method, headers, and request/response
bodies (rendered per the current body mode). Every occurrence is boxed;
the current one is a bright green block with white text, the rest are a
dimmer green box. `n` / `p` jump between occurrences, auto-scrolling the
pane, and spill over to the next / previous match row once the current
one is exhausted.

| Key | Action |
|-----|--------|
| `Enter` / `→` | Focus match detail pane |
| `f` | Cycle rule filter |
| `n` / `p` | Jump to next / previous highlighted regex-match occurrence |
| `Esc` / `←` | Unfocus detail / clear filters |
| `r` | Refresh |
| `/` | Filter matches |
| `y` | Copy URL |
| `b` | Cycle body mode |
| `Ctrl+N` | Create rule from match |

## Log Query (`Ctrl+G`)

KQL-style query interface over captured logs (intercepted traffic, event
logs, recon results, operations history, and more — 12 virtual tables in
total). See [Log Query](./log-query.md) for the full query reference.

- Multi-line editor with basic KQL keyword highlighting
- `Ctrl+R` runs the query (`Ctrl+Enter` is kept as an alias); the spinner
  in the hint line indicates in-flight execution
- `Ctrl+E` opens the current query in `$VISUAL` / `$EDITOR` (falls back
  to `vi` / `notepad`). Save and quit cleanly to replace the in-app
  editor buffer with the saved text
- `Tab` opens a context-aware autocomplete popup (tables at start of
  query, operators after `|`, columns inside `where` / `project` /
  `sort`, functions & keywords inline). `↑`/`↓` navigate, `Enter`
  accepts, `Esc` dismisses
- `?` toggles a schema sidebar listing every available table with its
  columns and descriptions
- `Esc` from the editor moves focus to the results; `i` from the results
  moves focus back to the editor (Log Query is the exception to the
  list/detail focus model — it is editor-first)

Results pane:

| Key | Action |
|-----|--------|
| `↑` `↓` `PgUp` `PgDn` `g` `G` | Row navigation |
| `Enter` | Expand the selected row into a key/value detail pane (JSON fields pretty-printed) |
| `/` | Open a row filter (substring match across all cells) |
| `s` | Cycle the sort column |
| `S` | Toggle sort direction |
| `r` | Re-run the last query |
| `Esc` | Close expanded row / clear filter / return to editor |

Response bodies in `TrafficLogs` and JSON columns like
`ToolkitActionsLog.details_json` auto-pretty-print in the detail pane.

## Operations (`Ctrl+P`)

Operation and chain management with three tabs (`Tab` / `Shift+Tab` to switch):

- **Executions** — live tracking of running/queued/completed operations and chains
  with duration timers. Operation result previews stay on one line and truncate
  without splitting Unicode characters.
- **Library** — browse operation and chain definitions with search filtering and detail view
- **Triggers** — automated chain firing rules

Common actions:
- Create new operations inline (`Ctrl+N` on the Library tab)
- Create new chains via the chain builder (`Ctrl+Alt+N` on the Library tab, or click `^!n new chain` in the hint bar)
- Edit an existing op or chain (`Ctrl+E` with the row selected — opens the op form for ops, the chain builder for chains)
- Run operations and chains with node/agent selection and YOLO mode (`Ctrl+R`)
- Delete the selected op or chain (`Ctrl+D`)
- In **Executions**, cancel the selected running operation or chain (`Ctrl+C`) or clear completed history (`Ctrl+X`, with confirmation)
- Create, edit, enable/disable and delete chain triggers

### Library tab — chain builder

The chain builder is a full-screen TUI canvas with draggable element blocks and
orthogonal line connectors between ports. It is mouse-first but fully usable
from the keyboard for core authoring actions.

- **Canvas** — drag a block by its body to move it (drag starts only after a small movement threshold so a plain click does not nudge the block); drag empty space to pan; the mouse wheel scrolls vertically. Block positions persist in `ChainDefinitionInput.positions` so each chain remembers its layout.
- **Ports** — every block exposes filled circles `●` on its left (input) and right (output) edges. Ports and connector segments hit-test with a multi-cell tolerance. Click an output port and drag to an input port on another block to create a connection. A rubber-band line follows the cursor while you drag. Loop outputs are labeled `r` (repeat / port 0) and `x` (exit / port 1).
- **Selection** — single-click a block or connector segment to select it. `Enter` or double-click opens the **properties modal** for that selection.
- **Properties modal** — for blocks: click fields to edit inline; prompts and tool params accept multi-line input (`Shift+Enter` inserts a newline); pickers for operation / model / tool / payload / session group; kind cycler `◂ Kind ▸` only among body kinds (Trigger and Termination stay fixed); memory mode store/retrieve; session group + per-block config (max runtime, YOLO, working dir, require-all-inputs). For connections: condition cycler toggles `any` / `on success` / `on failure` (also shown as ✓/✗ glyphs on the edge); `c` cycles condition when a connection is selected.
- **Header strip** — `Name`, `Category`, `Timeout`, and `Description` at the top; click to edit. Incomplete blocks show a `!` badge on the canvas; save rejects invalid graphs with a clear error list.
- **Palette** — `[+ OP]`, `[+ TXR]`, … buttons along the bottom. New blocks place to the right of the current selection (when one exists) and auto-wire into the graph. New chains pre-select the Trigger so the first add wires in automatically. Adding an Operation opens the op picker immediately. Keyboard (canvas only, not while the properties modal is open): `o` op, `t` transform, `g` generic prompt, `m` memory, `p` loop, `k` tool, `y` payload.
- **Keyboard selection** — `Tab` / `Shift+Tab` cycle selection through blocks then connections (no mouse required). `Enter` opens properties for the selection. `c` selects the first connection if needed and cycles its condition (`any` / on success / on failure).
- **Layout** — `Layout` button or `l` re-runs left-to-right auto-layout from triggers.
- **Save / Cancel** — top-right buttons; `Ctrl+S` saves; `Esc` closes the properties modal first, then cancels the form (confirms if there are unsaved changes). A dirty `*` marker appears in the hint bar while editing.

A newly created chain is seeded with a connected `Trigger → Termination` pair so the graph is valid out of the box; auto-layout is applied to existing chains that don't yet have stored positions.

### Triggers tab

Triggers fire a chain on a schedule, when an intercept rule matches, when a new node connects, when an agent's stored recon changes, when an agent appears / disappears / changes version, when an agent shows new session activity, or when a webhook is called. Each trigger picks a target chain, a trigger type (`←/→` on the **Type** row), the type's settings, and a target spec (nodes + agents, with an optional OS substring filter and, for event triggers, **Include triggering node** and **Triggering node only** toggles; the latter defaults on for new triggers). See [Chain Triggers](./semantic-operations.md#chain-triggers).

Type-specific rows:

- **Recon Change** — **Changes** checklist (MCP server / skill / config added, removed, changed; none ticked = any), **Event agents** (whose recon; none = any), **Config types** (comma-separated) and **Path glob**
- **Agent Change** — **Changes** (`appeared`, `disappeared`, `version_changed`) and **Event agents**
- **Session Activity** — **Event agents**, **New sessions only**, **Quiet period (s)** (type digits or `←/→` in steps of 10)
- **Webhook** — no settings. After `Ctrl+S` a notice shows the generated bearer secret once (also copied to the clipboard when `wl-copy`/`xclip`/`xsel`/`pbcopy`/`clip` is available) together with the `/hooks/<id>` path. The edit form and the trigger detail pane show the path

| Key | Action |
|-----|--------|
| `Enter` | Toggle enabled/disabled for the selected trigger |
| `Ctrl+N` | New trigger |
| `Ctrl+E` | Edit selected trigger |
| `Ctrl+D` | Delete selected trigger |

In the trigger form, `↑/↓` or `Tab`/`Shift+Tab` move between fields, `←/→` cycle picker options, `Space`/`Enter` toggle checkboxes and list items, `Ctrl+S` saves, and `Esc` cancels. The form is fully mouse-driven: click a row to focus/toggle it, click `Ctrl+S`/`Esc` in the hint bar to save or cancel.

## Settings (`Ctrl+S`)

Configuration management:
- **LLM** — model definitions, provider selection, API keys, feature assignment (orchestrator, documentation helper, semantic ops, semantic parser, traffic parser, connector author), and the Traffic Parser body limit
- **Orchestrator** — approval gate, tool calling mode (auto/native/manual), reasoning on/off and effort, context budget for compaction, and the **Playbooks** list: `Enter` views/edits a playbook in `$EDITOR`, **+ New playbook** creates one from a template, `Ctrl+D` deletes (see [Orchestrator](./orchestrator.md#playbooks))
- **Agents** — the Praxis Agent settings and the Lua connector scripts. `Space` toggles a script, `Enter` edits it in `$EDITOR`, `Ctrl+D` deletes it. The LLM-assisted connector actions live here too (see [LLM-Assisted Generation and Repair](../connectors/adding-new.md#llm-assisted-generation-and-repair)):
  - **✦ Generate connector…** opens a form (node, executable name or path, repair attempts) that drafts a connector for an agent Praxis does not support yet.
  - `r` on a script opens **Repair…** (node, optional error description, optional executable, repair attempts) and proposes a patched copy.
  - `v` on a script opens **Validate…**, a dry run on the chosen node.

  Each action opens a review view that streams progress and then shows the dry-run report and the saved script — or, for a repair, a colourised diff (`d` toggles diff/script). `↑/↓`/`PgUp`/`PgDn` scroll, `Esc` cancels a running workflow or closes the view. When the dry run passed, `e` enables the saved draft; for a repair it also disables the original so the two don't collide on the same `short_name`. Drafts whose dry run failed can't be enabled from the review — fix them in `$EDITOR` first.
- **Service** — MCP server toggle, MCP port, Claude Bridge settings (CCRv1/CCRv2 enable and port configuration), Webhook Listener (enable, bind address, port; applied immediately), logging, log query row limits, prompt timeout
- **About** — connection info

## Help Assistant (`Ctrl+H`)

Press `Ctrl+H` from **any** window to open the floating [Help Assistant](./help-assistant.md)
overlay — a documentation-aware chat that answers questions about Praxis
without leaving the TUI. Press `Ctrl+H` again or `Esc` to dismiss.

| Key | Action |
| --- | --- |
| `Ctrl+H` | Open / close the assistant |
| `Enter` | Send the current question |
| `Ctrl+T` | Toggle inclusion of screen context (when available) |
| `Ctrl+C` | Stop a streaming response; close the overlay when idle |
| `Ctrl+L` | Clear the conversation |
| `Esc` | Close the assistant (cancels any in-flight response) |
| `Up` / `Down` / `PageUp` / `PageDown` | Scroll the conversation |
| Mouse wheel | Scroll the conversation |

## Mouse Support

The TUI supports mouse interactions across all windows:

- **Click** — select items in lists, tabs, and interactive elements
- **Double-click** — activate items (e.g. open an operation, select a node)
- **Drag** — scroll through lists and content areas
- **Scroll wheel** — scroll through lists, chat history, and scrollable content
- **Status bar** — every hint in the bottom bar is a button: the seven window
  names switch windows (narrow terminals show shortcut keys with the active name), `^h help` opens the Help Assistant, and `^q quit` exits

Mouse interactions work alongside keyboard controls in all windows and popups.

## Global Keybindings

| Key | Action |
|-----|--------|
| `Ctrl+O` | Orchestrator window |
| `Ctrl+B` / `F6` | Missions window |
| `Ctrl+L` | Nodes window |
| `Ctrl+P` | Operations window |
| `Ctrl+T` | Intercept window |
| `Ctrl+G` | Log Query window |
| `Ctrl+S` | Settings window |
| `Ctrl+H` | Help Assistant overlay (any window) |
| `Ctrl+Y` | Toggle terminal mode (Nodes) |
| `Ctrl+Q` | Quit |

Status bar short labels: `orchestrator · nodes · ops · intercept · logs ·
settings · help · quit`. Navigation hints and their click targets are hidden
while recon, a modal form, a selection popup, or the terminal captures those
keys. Close the pane to restore navigation. Other global hints are also
hidden when their keys are captured; the terminal keeps Help and Quit.

`Ctrl+W` is window-scoped: in Nodes it toggles the Active Sessions
overlay (or pauses the current chat session).

## Keybinding grammar

The TUI uses a consistent two-layer grammar:

| Layer | Keys | Use |
|-------|------|-----|
| **Navigate / view** | bare keys, arrows, `Tab`, `/`, `Enter`, `Esc` | Move around lists, filter, soft toggles (pause, body mode, expand) |
| **Change data / app** | always **Ctrl+** | Create (`^n`), edit (`^e`), delete (`^d`), run (`^r`), save (`^s`), clear-all (`^x`), windows, quit |

Further conventions:

- **`/`** opens a **filter** on list panes (local narrowing). Intercept Traffic also supports **server search** via `Ctrl+Enter` while the filter is focused.
- **Esc ladder:** leave filter typing → clear filter → unfocus detail → close overlay.
- **List + detail:** `Enter` / `→` focuses detail; `Esc` / `←` returns to the list (does not toggle).
- **`r`** refreshes/reloads live data; **`Ctrl+R`** runs/executes (Operations Library, Log Query).
- **Log Query exception:** `i` / `Esc` move between editor and results (editor-first window).
