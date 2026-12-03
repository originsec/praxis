import { useEffect, useRef, useState, useCallback } from "react";
import { PaperAirplaneIcon, StopIcon, ArrowPathIcon, WrenchScrewdriverIcon, ChatBubbleLeftRightIcon, CpuChipIcon } from "@heroicons/react/24/outline";
import { Page, Empty, Badge } from "../ui.jsx";
import { api } from "../api.js";

//
// Orchestrator agent chat. Opens a WebSocket to the bridge's ACP stream,
// creates a session, and streams the model turn: text deltas, tool calls,
// plan updates, token usage, and agent-initiated permission requests.
//

export default function Orchestrator() {
  const [messages, setMessages] = useState([]); // {role, text, tools?, id}
  const [streaming, setStreaming] = useState(null); // current assistant text
  const [session, setSession] = useState(null); // {id, provider, model}
  const [waiting, setWaiting] = useState(false);
  const [permission, setPermission] = useState(null);
  const [tokens, setTokens] = useState(null);
  const [plan, setPlan] = useState(null);
  const [connected, setConnected] = useState(false);
  const [input, setInput] = useState("");
  const wsRef = useRef(null);
  const scrollRef = useRef(null);
  const streamRef = useRef("");
  const liveTools = useRef([]);

  const scrollDown = useCallback(() => {
    requestAnimationFrame(() => { if (scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight; });
  }, []);

  useEffect(() => {
    let closed = false, retry;
    function connect() {
      const proto = location.protocol === "https:" ? "wss" : "ws";
      const ws = new WebSocket(proto + "://" + location.host + "/ws/orchestrator");
      wsRef.current = ws;
      ws.onopen = () => { setConnected(true); createSession(); };
      ws.onmessage = (ev) => handle(JSON.parse(ev.data));
      ws.onclose = () => { if (closed) return; setConnected(false); retry = setTimeout(connect, 1500); };
      ws.onerror = () => ws.close();
    }
    connect();
    return () => { closed = true; clearTimeout(retry); wsRef.current && wsRef.current.close(); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function flushStream() {
    const text = streamRef.current;
    const tools = liveTools.current;
    if (text || tools.length) {
      setMessages((m) => [...m, { role: "agent", text, tools: [...tools], id: Math.random().toString(36).slice(2) }]);
    }
    streamRef.current = ""; liveTools.current = [];
    setStreaming(null);
  }

  function handle(msg) {
    switch (msg.type) {
      case "session_created":
        setSession({ id: msg.session_id, provider: msg.provider, model: msg.model });
        break;
      case "user_prompt":
        break; // we add the user message locally on send
      case "text":
        streamRef.current += msg.text;
        setStreaming(streamRef.current);
        scrollDown();
        break;
      case "tool_call":
        liveTools.current = [...liveTools.current, { tool_id: msg.tool_id, name: msg.name, input: msg.input, output: null, error: false }];
        setStreaming(streamRef.current + "​");
        scrollDown();
        break;
      case "tool_result":
        liveTools.current = liveTools.current.map((t) => t.tool_id === msg.tool_id ? { ...t, output: msg.result, error: !msg.success } : t);
        setStreaming(streamRef.current + "​");
        break;
      case "plan":
        setPlan(msg.plan);
        break;
      case "tokens":
        setTokens({ prompt: msg.prompt_tokens, completion: msg.completion_tokens, total: msg.total_tokens });
        break;
      case "permission_request":
        setPermission(msg);
        break;
      case "prompt_complete":
        flushStream();
        setWaiting(false);
        break;
      case "session_lost":
        setMessages((m) => [...m, { role: "system", text: "Session was lost; recreating…", id: Math.random().toString(36).slice(2) }]);
        break;
      case "error":
        flushStream();
        setWaiting(false);
        setMessages((m) => [...m, { role: "system", text: "Error: " + msg.message, id: Math.random().toString(36).slice(2) }]);
        break;
      default: break;
    }
  }

  async function createSession() {
    try { await api("/orchestrator/session", { method: "POST", body: { cwd: ".", history: [] } }); } catch {}
  }

  async function send() {
    const text = input.trim();
    if (!text || !session || waiting) return;
    setMessages((m) => [...m, { role: "user", text, id: Math.random().toString(36).slice(2) }]);
    setInput(""); setWaiting(true); setPlan(null);
    streamRef.current = ""; liveTools.current = [];
    scrollDown();
    try { await api("/orchestrator/prompt", { method: "POST", body: { session_id: session.id, text } }); }
    catch (e) { setWaiting(false); setMessages((m) => [...m, { role: "system", text: "Error: " + e.message, id: "e" }]); }
  }

  async function cancel() {
    if (session) { try { await api("/orchestrator/cancel", { method: "POST", body: { session_id: session.id } }); } catch {} }
    flushStream(); setWaiting(false);
  }

  async function resolvePermission(option_id) {
    if (!permission) return;
    try { await api("/orchestrator/permission", { method: "POST", body: { permission_id: permission.permission_id, option_id } }); } catch {}
    setPermission(null);
  }

  async function newSession() {
    if (session) { try { await api("/orchestrator/close", { method: "POST", body: { session_id: session.id } }); } catch {} }
    setMessages([]); setStreaming(null); setPlan(null); setTokens(null); setWaiting(false);
    streamRef.current = ""; liveTools.current = [];
    await createSession();
  }

  const header = (
    <div className="flex items-center gap-2">
      {session && <Badge kind="ok"><CpuChipIcon className="w-3.5 h-3.5" />{session.model || session.provider || "agent"}</Badge>}
      {tokens && <Badge>{tokens.total.toLocaleString()} tok</Badge>}
      <button className="btn btn-sm" onClick={newSession}><ArrowPathIcon className="w-4 h-4" />New chat</button>
    </div>
  );

  return (
    <Page eyebrow="Agent" title="Orchestrator" subtitle="Drive the Praxis orchestrator agent — streaming replies, tools, and plans." actions={header}>
      <div className="flex gap-4 h-full min-h-0">
        <div className="flex-1 min-w-0 flex flex-col panel overflow-hidden">
          <div ref={scrollRef} className="flex-1 overflow-auto px-5 py-4">
            {messages.length === 0 && !streaming ? (
              <Empty icon={ChatBubbleLeftRightIcon} title={connected ? "Start a conversation" : "Connecting…"} hint="Ask the orchestrator to investigate, run operations, or coordinate across nodes." />
            ) : (
              <div className="flex flex-col gap-4 max-w-[820px] mx-auto">
                {messages.map((m) => <MessageBubble key={m.id} m={m} />)}
                {streaming !== null && <MessageBubble m={{ role: "agent", text: streaming, tools: liveTools.current }} live />}
                {waiting && streaming === null && <div className="flex items-center gap-2" style={{ color: "var(--muted)" }}><span className="inline-block w-3 h-3 rounded-full animate-spin" style={{ border: "2px solid var(--line-strong)", borderTopColor: "var(--green)" }} /> thinking…</div>}
              </div>
            )}
          </div>

          {permission && (
            <div className="mx-5 mb-3 panel px-4 py-3" style={{ borderLeft: "3px solid var(--amber)" }}>
              <div style={{ fontWeight: 600, marginBottom: 2 }}>Permission requested</div>
              <div style={{ fontSize: 12, color: "var(--muted)", marginBottom: 8 }} className="mono truncate">{permission.tool_name}: {permission.tool_input}</div>
              <div className="flex gap-2 flex-wrap">
                {permission.options.map((o) => (
                  <button key={o.option_id} className={"btn btn-sm " + (o.kind.startsWith("allow") ? "btn-primary" : o.kind.startsWith("reject") ? "btn-danger" : "")} onClick={() => resolvePermission(o.option_id)}>
                    {o.kind.replace(/_/g, " ")}
                  </button>
                ))}
                <button className="btn btn-sm" onClick={() => resolvePermission(null)}>Cancel</button>
              </div>
            </div>
          )}

          <div className="border-t p-3" style={{ borderColor: "var(--line)" }}>
            <div className="flex items-end gap-2 max-w-[820px] mx-auto">
              <textarea className="textarea flex-1" rows={1} value={input} placeholder={session ? "Message the orchestrator…  (⌘⏎ to send)" : "Creating session…"} disabled={!session}
                style={{ fontFamily: "inherit", minHeight: 42, maxHeight: 180 }}
                onChange={(e) => setInput(e.target.value)}
                onKeyDown={(e) => { if ((e.metaKey || e.ctrlKey) && e.key === "Enter") { e.preventDefault(); send(); } }} />
              {waiting ? (
                <button className="btn btn-danger" style={{ height: 42 }} onClick={cancel}><StopIcon className="w-4 h-4" />Stop</button>
              ) : (
                <button className="btn btn-primary" style={{ height: 42 }} onClick={send} disabled={!session || !input.trim()}><PaperAirplaneIcon className="w-4 h-4" />Send</button>
              )}
            </div>
          </div>
        </div>

        {plan && plan.steps && plan.steps.length > 0 && (
          <div className="w-[300px] shrink-0 panel overflow-hidden flex flex-col">
            <div className="px-4 py-3 border-b" style={{ borderColor: "var(--line)", fontWeight: 600 }}>Plan</div>
            <div className="overflow-auto p-3 flex flex-col gap-2">
              {plan.steps.map((s, i) => (
                <div key={i} className="flex items-start gap-2" style={{ fontSize: 13 }}>
                  <span className={"dot mt-1.5 " + (s.status === "completed" ? "dot-ok" : s.status === "in_progress" ? "dot-warn" : "dot-muted")} />
                  <span style={{ color: s.status === "completed" ? "var(--muted)" : "var(--ink)", textDecoration: s.status === "completed" ? "line-through" : "none" }}>{s.title || s.content || s.description}</span>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </Page>
  );
}

function MessageBubble({ m, live }) {
  if (m.role === "system") return <div className="text-center" style={{ fontSize: 12, color: "var(--muted)" }}>{m.text}</div>;
  const isUser = m.role === "user";
  return (
    <div className={"flex " + (isUser ? "justify-end" : "justify-start")}>
      <div className="max-w-[85%]" style={{
        background: isUser ? "var(--green-soft)" : "var(--panel)",
        border: "1px solid " + (isUser ? "color-mix(in srgb, var(--green) 25%, transparent)" : "var(--line)"),
        borderRadius: 12, padding: "10px 14px",
      }}>
        {m.tools && m.tools.map((t) => <ToolChip key={t.tool_id} t={t} />)}
        {m.text && <div style={{ whiteSpace: "pre-wrap", wordBreak: "break-word" }}>{m.text}{live && <span className="inline-block w-1.5 h-4 ml-0.5 align-text-bottom" style={{ background: "var(--green)", animation: "boot-spin 1s steps(2) infinite" }} />}</div>}
      </div>
    </div>
  );
}

function ToolChip({ t }) {
  return (
    <details className="mb-2" style={{ background: "var(--surface-sunken)", borderRadius: 8, padding: "6px 10px" }}>
      <summary className="flex items-center gap-2 cursor-pointer" style={{ fontSize: 12, fontWeight: 600 }}>
        <WrenchScrewdriverIcon className="w-3.5 h-3.5" style={{ color: t.error ? "var(--danger)" : t.output ? "var(--green)" : "var(--muted)" }} />
        <span className="mono">{t.name}</span>
        {!t.output && <span style={{ color: "var(--muted)", fontWeight: 400 }}>running…</span>}
      </summary>
      {t.input && <pre className="mono mt-2" style={{ fontSize: 11, whiteSpace: "pre-wrap", color: "var(--muted)" }}>{t.input}</pre>}
      {t.output && <pre className="mono mt-1" style={{ fontSize: 11, whiteSpace: "pre-wrap", maxHeight: 200, overflow: "auto" }}>{t.output}</pre>}
    </details>
  );
}
