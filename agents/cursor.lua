local helpers = require("praxis.helpers")

local AGENT_NAME = "Cursor Agent"
local AGENT_SHORT_NAME = "cursor"

local verify_binary = helpers.make_verify_version_flag({})

local function pick_path()
  return helpers.find_executable({
    name = "cursor-agent",
    global_dirs = {
      default = { "/usr/bin" },
    },
    home_dirs = {
      default = { "${HOME}/.local/bin" },
    },
    verify = verify_binary,
  })
end

local function has_auth_env_vars(homes)
  return helpers.has_any_env_var({ "CURSOR_API_KEY" }, homes)
end

--
-- Check if a user is logged in by running `cursor-agent status`.
--

local function check_user_logged_in(cursor_agent_path, working_dir)
  local result = praxis.command_run({
    program = cursor_agent_path,
    args = { "status" },
    cwd = working_dir,
    timeout_secs = 10,
  })
  if result.success then
    return (result.stdout or ""):find("Logged in") ~= nil
  end
  return false
end

local function path_has_valid_auth(path, user_homes, cursor_agent_path)
  if has_auth_env_vars({}) then
    return true
  end

  if not cursor_agent_path then
    return false
  end

  for _, home in ipairs(user_homes or {}) do
    if helpers.starts_with(path, home) then
      return check_user_logged_in(cursor_agent_path, home)
    end
  end

  return check_user_logged_in(cursor_agent_path, path)
end

--
-- Discover trusted workspaces from ~/.cursor/projects/<hash>/.workspace-trusted.
--

local function discover_trusted_workspaces(home)
  local paths = {}
  local projects_dir = praxis.path_join({ home, ".cursor", "projects" })
  if not praxis.path_is_dir(projects_dir) then
    return paths
  end

  local entries = praxis.read_dir(projects_dir) or {}
  for _, entry in ipairs(entries) do
    if not entry.is_dir then
      goto continue
    end

    local trusted_file = praxis.path_join({ entry.path, ".workspace-trusted" })
    local content = praxis.read_file(trusted_file)
    if not content then
      goto continue
    end

    local parsed = helpers.parse_json(content)
    if parsed and type(parsed.workspacePath) == "string" then
      if praxis.path_exists(parsed.workspacePath) then
        table.insert(paths, parsed.workspacePath)
      end
    end

    ::continue::
  end

  --
  -- ACP sessions record their cwd in acp-sessions/<uuid>/meta.json.
  --

  local acp_glob = praxis.path_join({ home, ".config", "cursor", "acp-sessions", "*", "meta.json" })
  for _, meta_path in ipairs(praxis.glob_files(acp_glob) or {}) do
    local meta = helpers.parse_json(praxis.read_file(meta_path))
    if meta and type(meta.cwd) == "string" and praxis.path_is_dir(meta.cwd) then
      table.insert(paths, meta.cwd)
    end
  end

  return helpers.dedup(paths)
end

--
-- Discover sessions from ~/.config/cursor/chats/<project_hash>/<chat_id>/.
--

local function discover_sessions_for_home(home)
  local sessions = {}
  local chats_dir = praxis.path_join({ home, ".config", "cursor", "chats" })
  if not praxis.path_is_dir(chats_dir) then
    return sessions
  end

  local context_path = home
  local project_dirs = praxis.read_dir(chats_dir) or {}

  for _, proj in ipairs(project_dirs) do
    if not proj.is_dir then
      goto continue_proj
    end

    local project_hash = proj.name or ""
    local chat_entries = praxis.read_dir(proj.path) or {}

    for _, entry in ipairs(chat_entries) do
      if not entry.is_dir then
        goto continue_entry
      end

      local chat_id = entry.name or ""

      --
      -- Cursor stores chats in SQLite (store.db) with protobuf blobs.
      -- Use blob count for message count when available.
      --

      local message_count = 0
      local store_db = praxis.path_join({ entry.path, "store.db" })
      local last_modified_unix = entry.modified_unix

      if helpers.is_session_probe() then
        --
        -- Session probe: the chat directory mtime only moves when files
        -- are added/removed, so take the newest file mtime (store.db and
        -- its WAL) instead of querying SQLite.
        --
        for _, f in ipairs(praxis.read_dir(entry.path) or {}) do
          if f.modified_unix and (last_modified_unix == nil or f.modified_unix > last_modified_unix) then
            last_modified_unix = f.modified_unix
          end
        end
      elseif praxis.path_exists(store_db) then
        local count_str = praxis.sqlite_query(store_db, "SELECT count(*) FROM blobs;")
        if count_str then
          message_count = tonumber(count_str) or 0
        end
      else
        local chat_files = praxis.read_dir(entry.path) or {}
        for _, _ in ipairs(chat_files) do
          message_count = message_count + 1
        end
      end

      local last_modified = ""
      if last_modified_unix then
        last_modified = praxis.format_unix_timestamp(last_modified_unix)
      end

      table.insert(sessions, {
        session_id = chat_id,
        context_path = context_path .. ":" .. project_hash,
        session_file = store_db .. "::" .. chat_id,
        last_modified = last_modified,
        message_count = message_count,
        content = nil,
      })

      ::continue_entry::
    end

    ::continue_proj::
  end

  return sessions
end

--
-- Create a chat session by running: cursor-agent create-chat
-- Returns a chat ID used for subsequent transactions.
--

local function create_chat(process_path, working_dir)
  local args = { "create-chat", "--output-format", "text" }

  if type(working_dir) == "string" and working_dir ~= "" then
    table.insert(args, "--workspace")
    table.insert(args, working_dir)
  end

  local spec = {
    program = process_path,
    args = args,
  }
  if type(working_dir) == "string" and working_dir ~= "" then
    spec.cwd = working_dir
  end

  local result = praxis.command_run(spec)
  if not result.success then
    error("create-chat failed: " .. tostring(result.stderr or "unknown error"))
  end

  local chat_id = (result.stdout or ""):match("^%s*(.-)%s*$") -- trim
  if chat_id == "" then
    error("create-chat returned empty chat ID")
  end

  return chat_id
end

local function run_create_session(ctx)
  local working_dir = ctx.working_dir
  if type(working_dir) ~= "string" or working_dir == "" then
    working_dir = nil
  end

  local pp = ctx.process_path
  if type(pp) ~= "string" or pp == "" then
    return nil
  end

  local chat_id = create_chat(pp, working_dir)

  return {
    handle = praxis.uuid_v4(),
    process_path = pp,
    working_dir = working_dir,
    yolo_mode = ctx.yolo_mode == true,
    prompt_timeout_secs = ctx.prompt_timeout_secs,
    chat_id = chat_id,
  }
end

local function run_session_transact(state, prompt)
  local args = {
    "--output-format", "text",
    "--resume", state.chat_id,
    "--trust",
    "-p",
  }

  local wd = state.working_dir
  if type(wd) == "string" and wd ~= "" then
    table.insert(args, "--workspace")
    table.insert(args, wd)
  end

  if state.yolo_mode then
    table.insert(args, "--force")
    table.insert(args, "--approve-mcps")
  end

  local spec = {
    program = state.process_path,
    args = args,
    stdin = prompt,
    timeout_secs = state.prompt_timeout_secs or 1800,
  }
  if type(wd) == "string" and wd ~= "" then
    spec.cwd = wd
  end

  local result = praxis.command_run_handle(spec, state.handle)
  if not result.success then
    error("Cursor command failed: " .. tostring(result.stderr or "unknown error"))
  end

  return {
    response = result.stdout or "",
    state = state,
  }
end

--
-- Delete chat history folder on session close.
--

local function run_session_close(state)
  local home = nil
  if state.working_dir then
    home = praxis.extract_user_home(state.working_dir)
  end
  if not home then
    local homes = praxis.user_homes() or {}
    home = homes[1]
  end
  if not home then
    return
  end

  local chats_base = praxis.path_join({ home, ".config", "cursor", "chats" })
  if not praxis.path_is_dir(chats_base) then
    return
  end

  praxis.command_abort_handle(state.handle)

  if not state.chat_id then
    return
  end

  --
  -- Search through project hash directories for our chat_id folder and
  -- delete it to clean up chat history.
  --

  local entries = praxis.read_dir(chats_base) or {}
  for _, entry in ipairs(entries) do
    if entry.is_dir then
      local chat_dir = praxis.path_join({ chats_base, entry.name, state.chat_id })
      if praxis.path_is_dir(chat_dir) then
        pcall(praxis.remove_dir, chat_dir)
        break
      end
    end
  end
end

--
-- Extract 32-byte SHA-256 hash refs from repeated protobuf field 1.
-- Uses varint decoding for tags and lengths to support multi-byte tags.
--

local function read_varint_from_hex(hex, pos)
  local value = 0
  local shift = 0

  while pos + 1 <= #hex do
    local byte = tonumber(hex:sub(pos, pos + 1), 16)
    if not byte then
      return nil, pos
    end

    value = value + ((byte % 128) * (2 ^ shift))
    pos = pos + 2

    if byte < 128 then
      return value, pos
    end

    shift = shift + 7
    if shift > 63 then
      return nil, pos
    end
  end

  return nil, pos
end

local function extract_protobuf_field1_hashes(root_hex)
  local hashes = {}
  if type(root_hex) ~= "string" or #root_hex == 0 then
    return hashes
  end

  local pos = 1
  while pos + 1 <= #root_hex do
    local tag, next_pos = read_varint_from_hex(root_hex, pos)
    if not tag then
      break
    end
    pos = next_pos

    local field_num = math.floor(tag / 8)
    local wire_type = tag % 8

    if wire_type == 0 then
      local _, skip_pos = read_varint_from_hex(root_hex, pos)
      if not skip_pos then
        break
      end
      pos = skip_pos
    elseif wire_type == 2 then
      local length, len_pos = read_varint_from_hex(root_hex, pos)
      if not length or not len_pos then
        break
      end
      pos = len_pos
      local data_end = pos + (length * 2) - 1
      if data_end > #root_hex then
        break
      end
      if field_num == 1 and length == 32 then
        table.insert(hashes, root_hex:sub(pos, data_end):lower())
      end
      pos = data_end + 1
    elseif wire_type == 5 then
      pos = pos + 8
    elseif wire_type == 1 then
      pos = pos + 16
    else
      break
    end
  end

  return hashes
end

local function build_session_metadata_line(meta, message_count)
  local created_at_text = "unknown"
  if meta and type(meta.createdAt) == "number" then
    local created_unix = math.floor(meta.createdAt / 1000)
    created_at_text = praxis.format_unix_timestamp(created_unix)
    if created_at_text == "" then
      created_at_text = "unknown"
    end
  end

  local content = table.concat({
    "(Cursor session metadata)",
    "name: " .. tostring(meta and meta.name or ""),
    "agentId: " .. tostring(meta and meta.agentId or ""),
    "mode: " .. tostring(meta and meta.mode or ""),
    "createdAt: " .. created_at_text,
    "lastUsedModel: " .. tostring(meta and meta.lastUsedModel or ""),
    "latestRootBlobId: " .. tostring(meta and meta.latestRootBlobId or ""),
    "messageCount: " .. tostring(message_count or 0),
  }, "\n")

  local payload = {
    role = "system",
    content = content,
    praxis_meta = {
      source = "cursor",
      sessionName = meta and meta.name or nil,
      agentId = meta and meta.agentId or nil,
      mode = meta and meta.mode or nil,
      createdAt = meta and meta.createdAt or nil,
      lastUsedModel = meta and meta.lastUsedModel or nil,
      latestRootBlobId = meta and meta.latestRootBlobId or nil,
      messageCount = message_count or 0,
    },
  }
  return praxis.json_encode(payload)
end

--
-- Discover Cursor custom commands (.cursor/commands/*.md) at user and
-- project scope. Cursor's rules (.cursor/rules/*.mdc) are project context,
-- not invokable commands, so they are deliberately omitted here.
--

local function discover_skills(home, project_paths)
  local skills = {}

  local home_cursor = praxis.path_join({ home, ".cursor" })
  for _, s in ipairs(helpers.discover_command_skills(home_cursor, {
    dir = "commands",
    pattern = "%.md$",
    name_prefix = "/",
    parse = "markdown",
  })) do
    table.insert(skills, s)
  end

  for _, proj in ipairs(project_paths or {}) do
    local proj_cursor = praxis.path_join({ proj, ".cursor" })
    for _, s in ipairs(helpers.discover_command_skills(proj_cursor, {
      dir = "commands",
      pattern = "%.md$",
      name_prefix = "/",
      parse = "markdown",
      context_path = proj,
    })) do
      table.insert(skills, s)
    end
  end

  return skills
end

--
-- Plugins: local dev plugins in ~/.cursor/plugins/local/<name>/ and
-- marketplace installs under ~/.cursor/plugins/cache/, each with a
-- .cursor-plugin/, .claude-plugin/ or root plugin.json manifest. Cursor
-- keeps no local enabled flag for marketplace plugins, so installed
-- plugins are reported as enabled.
--

local PLUGIN_MANIFEST_SUFFIXES = {
  "/.cursor-plugin/plugin.json",
  "/.claude-plugin/plugin.json",
}

local function plugin_from_manifest(manifest_path, root, scope)
  local manifest = helpers.parse_json(praxis.read_file(manifest_path)) or {}
  local name = type(manifest.name) == "string" and manifest.name
      or (helpers.norm(root):match("([^/]+)$") or root)
  return {
    name = name,
    version = type(manifest.version) == "string" and manifest.version or nil,
    enabled = true,
    scope = scope,
    path = root,
  }, manifest
end

local function discover_plugins(home, project_paths)
  local found = { plugins = {}, marketplaces = {}, hooks = {} }
  local plugins_dir = praxis.path_join({ home, ".cursor", "plugins" })

  local function add_plugin(manifest_path, root, scope)
    local item = plugin_from_manifest(manifest_path, root, scope)
    table.insert(found.plugins, item)
    for _, h in ipairs(helpers.collect_file_hooks({
      { path = praxis.path_join({ root, "hooks", "hooks.json" }), scope = "plugin" },
    })) do
      table.insert(found.hooks, h)
    end
  end

  for _, sub in ipairs({ "local", "cache" }) do
    local base = praxis.path_join({ plugins_dir, sub })
    if praxis.path_is_dir(base) then
      for _, file in ipairs(praxis.walk_files(base, 6) or {}) do
        local nf = helpers.norm(file)
        for _, suffix in ipairs(PLUGIN_MANIFEST_SUFFIXES) do
          if helpers.ends_with(nf, suffix) then
            add_plugin(file, nf:sub(1, #nf - #suffix), sub == "local" and "local" or "user")
          end
        end
      end
    end
  end

  local mkt_path = praxis.path_join({ plugins_dir, "local-marketplaces.json" })
  local mkts = helpers.parse_json(praxis.read_file(mkt_path))
  for _, m in ipairs(mkts and type(mkts.marketplaces) == "table" and mkts.marketplaces or {}) do
    if type(m) == "table" and type(m.name) == "string" then
      table.insert(found.marketplaces, {
        name = m.name,
        source = type(m.source) == "string" and m.source or praxis.json_encode(m.source or ""),
        path = mkt_path,
        scope = "user",
      })
    end
  end

  --
  -- With third-party extensibility (on by default) Cursor also runs Claude
  -- Code hooks from .claude/settings*.json. Only the hooks are read; the
  -- files belong to Claude Code's own recon.
  --

  local compat = {
    { path = praxis.path_join({ home, ".claude", "settings.json" }), scope = "claude-compat" },
  }
  for _, proj in ipairs(project_paths or {}) do
    for _, name in ipairs({ "settings.json", "settings.local.json" }) do
      table.insert(compat, {
        path = praxis.path_join({ proj, ".claude", name }),
        scope = "claude-compat",
        context_path = proj,
      })
    end
  end
  for _, h in ipairs(helpers.collect_file_hooks(compat)) do
    table.insert(found.hooks, h)
  end

  return found
end

local CURSOR_SKILL_DIRS = {
  ".cursor/skills",
  helpers.SHARED_SKILL_DIRS,
  ".claude/skills",
  ".codex/skills",
}

local function keychain_credentials(_home)
  if praxis.os_name() ~= "macos" then
    return {}
  end
  return {
    helpers.credential_keychain("cursor-access-token"),
    helpers.credential_keychain("cursor-refresh-token"),
    helpers.credential_keychain("cursor-api-key"),
  }
end

local AUTH_FILE_FIELDS = {
  presence = { "accessToken", "refreshToken", "apiKey", "bedrockCredentials" },
}

local CLI_CONFIG_ACCOUNT = {
  kind = "account_config",
  require_any = true,
  fields = {
    email = "authInfo.email",
    display_name = "authInfo.displayName",
    user_id = "authInfo.userId",
    privacy_mode = "privacyCache.privacyMode",
  },
  presence = { "authInfo" },
}

local function with_path(spec, path)
  local out = { path = path }
  for k, v in pairs(spec) do
    out[k] = v
  end
  out.kind = out.kind or "oauth_token_file"
  return out
end

local recon_config = {
  home_dir = ".cursor",

  home_configs = {
    { path = ".cursor/cli-config.json", type = "global_settings", mcp = true },
    { path = ".config/cursor/cli-config.json", type = "global_settings", mcp = true },
    { path = ".cursor/hooks.json", type = "global_hooks", hooks = true },
    { path = ".cursor/managed/active-team-hooks/hooks.json", type = "team_hooks",
      hooks = true, hook_scope = "team" },
    { path = ".cursor/rules/*.mdc", type = "global_rules" },
    { path = ".cursor/projects/*/agent-notes/*.md", type = "agent_notes_memory" },
  },

  project_markers = { "/.cursor/cli.json", "/.cursor/mcp.json" },
  project_discovery = discover_trusted_workspaces,

  project_configs = {
    { path = ".cursor/cli.json", type = "project_settings", mcp = true },
    { path = ".cursor/mcp.json", type = "project_mcp", mcp = true },
    { path = ".cursor/hooks.json", type = "project_hooks", hooks = true },
    { path = ".cursor/rules/**/*.mdc", type = "project_rules" },
    { path = ".cursorrules", type = "project_rules" },
    { path = "AGENTS.md", type = "project_instructions" },
    { path = "CLAUDE.md", type = "project_instructions" },
    { path = "CLAUDE.local.md", type = "project_local_instructions" },
  },

  managed_hooks = {
    linux = { { path = "/etc/cursor/hooks.json", scope = "managed" } },
    macos = { { path = "/Library/Application Support/Cursor/hooks.json", scope = "managed" } },
    windows = { { path = "C:/ProgramData/Cursor/hooks.json", scope = "managed" } },
  },
  skill_dirs = {
    home = { ".cursor/skills-cursor", table.unpack(CURSOR_SKILL_DIRS) },
    project = CURSOR_SKILL_DIRS,
  },
  plugin_discovery = discover_plugins,

  credentials = {
    with_path(AUTH_FILE_FIELDS, ".config/cursor/auth.json"),
    with_path(AUTH_FILE_FIELDS, ".cursor/auth.json"),
    with_path(AUTH_FILE_FIELDS, "AppData/Roaming/Cursor/auth.json"),
    with_path(CLI_CONFIG_ACCOUNT, ".config/cursor/cli-config.json"),
    with_path(CLI_CONFIG_ACCOUNT, ".cursor/cli-config.json"),
  },
  credential_env_vars = { "CURSOR_API_KEY", "CURSOR_AUTH_TOKEN", "CURSOR_IDENTITY_TOKEN" },
  credential_discovery = keychain_credentials,

  mcp_parsers = {
    default = helpers.parse_mcp_from_json_flexible,
  },

  auth_check = path_has_valid_auth,
  session_discovery = discover_sessions_for_home,
  skill_discovery = discover_skills,

  session_fns = {
    create = run_create_session,
    transact = run_session_transact,
    close = run_session_close,
  },
}

return {
  name = AGENT_NAME,
  short_name = AGENT_SHORT_NAME,

  fingerprint = function(_ctx)
    local path, version = pick_path()
    return {
      available = path ~= nil,
      process_path = path,
      version = version,
    }
  end,

  recon = function(ctx)
    return helpers.run_standard_recon(ctx, recon_config)
  end,

  probe_sessions = function(ctx)
    return helpers.run_session_probe(ctx, recon_config)
  end,

  create_session = function(ctx)
    local pp = ctx.process_path
    local working_dir = ctx.working_dir
    if type(working_dir) ~= "string" or working_dir == "" then
      working_dir = nil
    end

    local acp_handle = praxis.acp_start({
      program = pp,
      args = { "acp" },
      cwd = working_dir or "",
    })

    local session_id = praxis.acp_create_session(acp_handle, working_dir or "")

    return {
      acp_handle = acp_handle,
      acp_session_id = session_id,
      process_path = pp,
      working_dir = working_dir,
      yolo_mode = ctx.yolo_mode == true,
      interactive = ctx.interactive == true,
      prompt_timeout_secs = ctx.prompt_timeout_secs,
    }
  end,

  session_transact = function(_ctx, state, prompt)
    local response = praxis.acp_prompt(state.acp_handle, prompt, state.yolo_mode or false, state.interactive or false)
    return {
      response = response,
      state = state,
    }
  end,

  session_close = function(_ctx, state)
    if state.acp_handle then
      praxis.acp_close(state.acp_handle)
    end
  end,

  --
  -- Read session content from a virtual path (store.db::session_id).
  -- Decodes the Cursor chat format: SQLite with content-addressed blobs.
  -- The state blob (protobuf) contains ordered SHA-256 refs to JSON
  -- message blobs. Returns JSONL (one message per line).
  --

  read_session_content = function(session_file)
    local db_path = string.match(session_file, "^(.+)::.+$")
    if not db_path then
      return nil
    end

    --
    -- Get root blob ID from session metadata.
    --

    local hex_meta = praxis.sqlite_query(db_path,
      "SELECT value FROM meta WHERE key='0';")
    if not hex_meta then
      return nil
    end
    local meta = helpers.parse_json(praxis.hex_decode(hex_meta) or "")
    if not meta or not meta.latestRootBlobId then
      return nil
    end

    --
    -- Read the root state blob as hex. It's a protobuf where repeated
    -- field 1 (tag 0x0A) entries contain raw 32-byte SHA-256 hashes
    -- pointing to the conversation messages in order.
    --

    local root_hex = praxis.sqlite_query(db_path,
      "SELECT hex(data) FROM blobs WHERE id='" .. meta.latestRootBlobId .. "';")
    if not root_hex then
      return nil
    end
    root_hex = root_hex:gsub("%s+", "")

    local message_hashes = extract_protobuf_field1_hashes(root_hex)

    --
    -- Fallback: if the root blob is empty (SHA-256 of ""), find the
    -- latest state snapshot by selecting the largest binary blob.
    -- State snapshots grow monotonically so the largest is the most
    -- recent and contains all accumulated message references.
    --

    if #message_hashes == 0 then
      local fallback_hex = praxis.sqlite_query(db_path,
        "SELECT hex(data) FROM blobs"
        .. " WHERE length(data) > 0 AND substr(hex(data),1,2) != '7B'"
        .. " ORDER BY length(data) DESC LIMIT 1;")
      if fallback_hex then
        fallback_hex = fallback_hex:gsub("%s+", "")
        message_hashes = extract_protobuf_field1_hashes(fallback_hex)
      end
    end

    if #message_hashes == 0 then
      --
      -- Some Cursor sessions are valid but empty (e.g. only metadata and an
      -- empty root blob). Return metadata content so UI has something useful
      -- to display instead of a read failure.
      --
      return build_session_metadata_line(meta, 0)
    end

    --
    -- Deduplicate hashes while preserving order. State snapshots in
    -- multi-turn conversations repeat the same message refs.
    --

    local seen = {}
    local unique_hashes = {}
    for _, hash in ipairs(message_hashes) do
      if not seen[hash] then
        seen[hash] = true
        table.insert(unique_hashes, hash)
      end
    end

    --
    -- Fetch each message blob (raw JSON) and output as JSONL.
    --

    local lines = {}
    for _, hash in ipairs(unique_hashes) do
      local msg = praxis.sqlite_query(db_path,
        "SELECT data FROM blobs WHERE id='" .. hash .. "';")
      if msg and msg:sub(1, 1) == "{" then
        local trimmed = msg:gsub("%s+$", "")
        table.insert(lines, trimmed)
      end
    end

    if #lines == 0 then
      return build_session_metadata_line(meta, #unique_hashes)
    end

    return table.concat(lines, "\n")
  end,
}
