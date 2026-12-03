import { useState, useEffect, useRef } from "react";
import { ShieldCheckIcon, PlusIcon, TrashIcon, PencilSquareIcon, MagnifyingGlassIcon, PowerIcon } from "@heroicons/react/24/outline";
import { Page, Panel, Empty, Modal, Field, Badge, Tabs, RelTime, useToast } from "../ui.jsx";
import { api, usePolled } from "../api.js";

const DIRECTIONS = ["Both", "Send", "Receive"];
const METHODS = ["Proxy", "Vpn", "Hosts", "Tproxy"];

function decodeBody(bytes) {
  if (!bytes || !bytes.length) return "";
  try { return new TextDecoder().decode(new Uint8Array(bytes)); } catch { return "<binary>"; }
}
function scopeText(s) {
  if (s === "All" || !s) return "All";
  if (s.Node) return "Node " + s.Node.node_id.slice(0, 8);
  if (s.Agent) return "Agent " + s.Agent.agent_short_name;
  return "All";
}

export default function Intercept({ nodes }) {
  const toast = useToast();
  const [tab, setTab] = useState("rules");
  const rules = usePolled(() => api("/intercept/rules"), 0, []);
  async function act(fn, ok, after) { try { await fn(); toast(ok, "ok"); after && after(); } catch (e) { toast(e.message, "error"); } }

  return (
    <Page eyebrow="Proxy" title="Intercept" subtitle="HTTP interception — control, rules, captured traffic, and matches.">
      <ControlBar nodes={nodes} act={act} />
      <Tabs active={tab} onChange={setTab} tabs={[
        { key: "rules", label: "Rules" },
        { key: "traffic", label: "Traffic" },
        { key: "matches", label: "Matches" },
        { key: "targets", label: "Targets" },
      ]} />
      {tab === "rules" && <RulesTab rules={rules} nodes={nodes} act={act} />}
      {tab === "traffic" && <TrafficTab nodes={nodes} />}
      {tab === "matches" && <MatchesTab rules={rules} />}
      {tab === "targets" && <TargetsTab act={act} />}
    </Page>
  );
}

function ControlBar({ nodes, act }) {
  const supported = nodes.filter((n) => n.intercept_supported || n.intercept_active);
  const [node, setNode] = useState("");
  const [method, setMethod] = useState("Proxy");
  const sel = nodes.find((n) => n.node_id === node);
  return (
    <div className="panel px-4 py-3 mb-5 flex items-center gap-3 flex-wrap">
      <PowerIcon className="w-5 h-5" style={{ color: "var(--muted)" }} />
      <span style={{ fontWeight: 600 }}>Interception</span>
      <select className="select" style={{ maxWidth: 260 }} value={node} onChange={(e) => setNode(e.target.value)}>
        <option value="">Select node…</option>
        {supported.map((n) => <option key={n.node_id} value={n.node_id}>{n.machine_name} ({n.node_id.slice(0, 8)}) {n.intercept_active ? "— active" : ""}</option>)}
      </select>
      <select className="select" style={{ maxWidth: 140 }} value={method} onChange={(e) => setMethod(e.target.value)}>{METHODS.map((m) => <option key={m} value={m}>{m}</option>)}</select>
      <button className="btn btn-primary" disabled={!node} onClick={() => act(() => api("/intercept/" + node + "/enable", { method: "POST", body: { method } }), "Interception enabled")}>Enable</button>
      <button className="btn btn-danger" disabled={!node} onClick={() => act(() => api("/intercept/" + node + "/disable", { method: "POST" }), "Interception disabled")}>Disable</button>
      {sel && sel.intercept_active && <Badge kind="ok">active on {sel.machine_name}</Badge>}
      {supported.length === 0 && <span style={{ color: "var(--muted)", fontSize: 12 }}>No intercept-capable nodes connected.</span>}
    </div>
  );
}

function RulesTab({ rules, nodes, act }) {
  const [edit, setEdit] = useState(null);
  function blank() { return { name: "", regex_pattern: "", target_direction: "Both", scopeKind: "All", scopeNode: "", scopeAgent: "", summarization_prompt: "" }; }
  function buildScope(e) {
    if (e.scopeKind === "Node") return { Node: { node_id: e.scopeNode } };
    if (e.scopeKind === "Agent") return { Agent: { node_id: e.scopeNode, agent_short_name: e.scopeAgent } };
    return "All";
  }
  function save() {
    const body = { name: edit.name, regex_pattern: edit.regex_pattern, target_direction: edit.target_direction, scope: buildScope(edit), summarization_prompt: edit.summarization_prompt || null };
    if (edit.id) {
      act(async () => { await api("/intercept/rules/" + edit.id, { method: "PUT", body: { ...body, enabled: edit.enabled } }); setEdit(null); }, "Rule saved", rules.refresh);
    } else {
      act(async () => { await api("/intercept/rules", { method: "POST", body }); setEdit(null); }, "Rule created", rules.refresh);
    }
  }
  const data = rules.data || [];
  return (
    <>
      <div className="flex justify-end mb-3"><button className="btn btn-primary" onClick={() => setEdit(blank())}><PlusIcon className="w-4 h-4" />New rule</button></div>
      <Panel bodyClass="overflow-x-auto">
        {data.length === 0 ? <Empty icon={ShieldCheckIcon} title="No intercept rules" hint="Rules match captured traffic by regex and optionally summarize it with an LLM." /> : (
          <table className="table"><thead><tr><th>Name</th><th>Pattern</th><th>Direction</th><th>Scope</th><th>State</th><th></th></tr></thead>
            <tbody>{data.map((r) => (
              <tr key={r.id}>
                <td style={{ fontWeight: 600 }}>{r.name}</td>
                <td className="mono" style={{ maxWidth: 260 }}><div className="truncate">{r.regex_pattern}</div></td>
                <td>{typeof r.target_direction === "string" ? r.target_direction : Object.keys(r.target_direction)[0]}</td>
                <td>{scopeText(r.scope)}</td>
                <td>{r.enabled ? <Badge kind="ok">enabled</Badge> : <Badge>disabled</Badge>}</td>
                <td><div className="flex gap-1 justify-end">
                  <button className="btn btn-ghost btn-sm" onClick={() => act(() => api("/intercept/rules/" + r.id, { method: "PUT", body: { enabled: !r.enabled } }), r.enabled ? "Disabled" : "Enabled", rules.refresh)}>{r.enabled ? "Disable" : "Enable"}</button>
                  <button className="btn btn-ghost btn-sm" onClick={() => setEdit({ id: r.id, name: r.name, regex_pattern: r.regex_pattern, target_direction: typeof r.target_direction === "string" ? r.target_direction : Object.keys(r.target_direction)[0], scopeKind: r.scope === "All" ? "All" : Object.keys(r.scope)[0], scopeNode: r.scope?.Node?.node_id || r.scope?.Agent?.node_id || "", scopeAgent: r.scope?.Agent?.agent_short_name || "", summarization_prompt: r.summarization_prompt || "", enabled: r.enabled })}><PencilSquareIcon className="w-4 h-4" /></button>
                  <button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/intercept/rules/" + r.id, { method: "DELETE" }), "Deleted", rules.refresh)}><TrashIcon className="w-4 h-4" /></button>
                </div></td>
              </tr>
            ))}</tbody></table>
        )}
      </Panel>
      <Modal open={!!edit} onClose={() => setEdit(null)} wide title={edit?.id ? "Edit rule" : "New rule"}
        footer={<><button className="btn" onClick={() => setEdit(null)}>Cancel</button><button className="btn btn-primary" disabled={!edit?.name || !edit?.regex_pattern} onClick={save}>Save</button></>}>
        {edit && <div className="flex flex-col gap-3">
          <Field label="Name"><input className="input" value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} /></Field>
          <Field label="Regex pattern" hint="Matched against URL, host, method, headers and UTF-8 bodies."><input className="input mono" value={edit.regex_pattern} onChange={(e) => setEdit({ ...edit, regex_pattern: e.target.value })} /></Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label="Direction"><select className="select" value={edit.target_direction} onChange={(e) => setEdit({ ...edit, target_direction: e.target.value })}>{DIRECTIONS.map((d) => <option key={d}>{d}</option>)}</select></Field>
            <Field label="Scope"><select className="select" value={edit.scopeKind} onChange={(e) => setEdit({ ...edit, scopeKind: e.target.value })}><option value="All">All nodes</option><option value="Node">Specific node</option><option value="Agent">Specific agent</option></select></Field>
          </div>
          {edit.scopeKind !== "All" && <Field label="Node"><select className="select" value={edit.scopeNode} onChange={(e) => setEdit({ ...edit, scopeNode: e.target.value })}><option value="">Select…</option>{nodes.map((n) => <option key={n.node_id} value={n.node_id}>{n.machine_name}</option>)}</select></Field>}
          {edit.scopeKind === "Agent" && <Field label="Agent short name"><input className="input" value={edit.scopeAgent} onChange={(e) => setEdit({ ...edit, scopeAgent: e.target.value })} /></Field>}
          <Field label="Summarization prompt (optional)" hint="If set, matched traffic is summarized by the LLM."><textarea className="textarea" rows={3} value={edit.summarization_prompt} onChange={(e) => setEdit({ ...edit, summarization_prompt: e.target.value })} /></Field>
        </div>}
      </Modal>
    </>
  );
}

function TrafficTab({ nodes }) {
  const toast = useToast();
  const [filters, setFilters] = useState({ node_id: "", agent_short_name: "", url_pattern: "", limit: 100 });
  const [res, setRes] = useState(null);
  const [busy, setBusy] = useState(false);
  const [detail, setDetail] = useState(null);
  const [live, setLive] = useState(false);
  const [liveEntries, setLiveEntries] = useState([]);
  const wsRef = useRef(null);

  useEffect(() => {
    if (!live) { wsRef.current && wsRef.current.close(); return; }
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const ws = new WebSocket(proto + "://" + location.host + "/ws/traffic");
    wsRef.current = ws;
    ws.onmessage = (ev) => {
      try { const m = JSON.parse(ev.data); if (m.type === "traffic") setLiveEntries((cur) => [...m.entries.reverse(), ...cur].slice(0, 200)); } catch {}
    };
    return () => ws.close();
  }, [live]);

  async function run() {
    setBusy(true);
    try {
      const body = { node_id: filters.node_id || null, agent_short_name: filters.agent_short_name || null, start_time: null, end_time: null, url_pattern: filters.url_pattern || null, direction: null, limit: Number(filters.limit) || 100, offset: 0 };
      setRes(await api("/traffic/log", { method: "POST", body }));
    } catch (e) { toast(e.message, "error"); } finally { setBusy(false); }
  }
  async function openEntry(id) { try { setDetail(await api("/traffic/" + id)); } catch (e) { toast(e.message, "error"); } }

  return (
    <>
      <div className="panel px-4 py-3 mb-4 flex items-end gap-3 flex-wrap">
        <Field label="Node"><select className="select" style={{ minWidth: 180 }} value={filters.node_id} onChange={(e) => setFilters({ ...filters, node_id: e.target.value })}><option value="">Any</option>{nodes.map((n) => <option key={n.node_id} value={n.node_id}>{n.machine_name}</option>)}</select></Field>
        <Field label="URL contains"><input className="input" value={filters.url_pattern} onChange={(e) => setFilters({ ...filters, url_pattern: e.target.value })} /></Field>
        <Field label="Limit"><input className="input" style={{ maxWidth: 90 }} value={filters.limit} onChange={(e) => setFilters({ ...filters, limit: e.target.value })} /></Field>
        <button className="btn btn-primary" onClick={run} disabled={busy}><MagnifyingGlassIcon className="w-4 h-4" />{busy ? "Loading…" : "Query"}</button>
        <button className={"btn " + (live ? "btn-primary" : "")} onClick={() => { setLiveEntries([]); setLive(!live); }}><span className={"dot " + (live ? "dot-ok" : "dot-muted")} />{live ? "Live" : "Go live"}</button>
        <div className="ml-auto"><button className="btn btn-danger" onClick={async () => { try { const r = await api("/traffic", { method: "DELETE" }); toast("Cleared " + r.deleted + " entries", "ok"); setRes(null); } catch (e) { toast(e.message, "error"); } }}>Clear all traffic</button></div>
      </div>
      {live && (
        <Panel title={"Live feed (" + liveEntries.length + ")"} className="mb-4" bodyClass="overflow-auto max-h-[280px]">
          {liveEntries.length === 0 ? <div className="px-4 py-6 text-center" style={{ color: "var(--muted)" }}>Waiting for intercepted traffic…</div> : (
            <table className="table"><thead><tr><th>Time</th><th>Node</th><th>Method</th><th>Host</th><th>URL</th><th>Status</th></tr></thead>
              <tbody>{liveEntries.map((e, i) => (
                <tr key={(e.id || "x") + "-" + i} className="cursor-pointer" onClick={() => openEntry(e.id)}>
                  <td style={{ color: "var(--muted)" }}><RelTime value={e.timestamp} /></td>
                  <td className="mono">{e.node_id.slice(0, 8)}</td><td><Badge>{e.method || "—"}</Badge></td><td>{e.host}</td>
                  <td className="mono" style={{ maxWidth: 260 }}><div className="truncate">{e.url}</div></td>
                  <td>{e.response_status ? <Badge kind={e.response_status < 400 ? "ok" : "danger"}>{e.response_status}</Badge> : "—"}</td>
                </tr>
              ))}</tbody></table>
          )}
        </Panel>
      )}
      <Panel title={res ? res.total + " entries" : "Traffic"} bodyClass="overflow-auto">
        {!res ? <Empty icon={ShieldCheckIcon} title="No query run" hint="Query captured HTTP traffic from intercepting nodes." /> : res.entries.length === 0 ? <Empty icon={ShieldCheckIcon} title="No traffic matched" /> : (
          <table className="table"><thead><tr><th>Time</th><th>Node</th><th>Agent</th><th>Method</th><th>Host</th><th>URL</th><th>Status</th></tr></thead>
            <tbody>{res.entries.map((e) => (
              <tr key={e.id} className="cursor-pointer" onClick={() => openEntry(e.id)}>
                <td style={{ color: "var(--muted)" }}><RelTime value={e.timestamp} /></td>
                <td className="mono">{e.node_id.slice(0, 8)}</td><td>{e.agent_short_name}</td>
                <td><Badge>{e.method || "—"}</Badge></td><td>{e.host}</td>
                <td className="mono" style={{ maxWidth: 280 }}><div className="truncate">{e.url}</div></td>
                <td>{e.response_status ? <Badge kind={e.response_status < 400 ? "ok" : "danger"}>{e.response_status}</Badge> : "—"}</td>
              </tr>
            ))}</tbody></table>
        )}
      </Panel>
      <Modal open={!!detail} onClose={() => setDetail(null)} wide title={detail ? detail.method + " " + detail.host : ""}>
        {detail && <div className="flex flex-col gap-3" style={{ maxHeight: "70vh", overflow: "auto" }}>
          <div className="mono" style={{ fontSize: 12, wordBreak: "break-all" }}>{detail.url}</div>
          <Section title="Request headers" obj={detail.request_headers} />
          {detail.request_body && <Pre title="Request body" text={decodeBody(detail.request_body)} />}
          <div><span className="label">Response</span>{detail.response_status ? <Badge kind={detail.response_status < 400 ? "ok" : "danger"}>{detail.response_status}</Badge> : "—"}</div>
          <Section title="Response headers" obj={detail.response_headers} />
          {detail.response_body && <Pre title="Response body" text={decodeBody(detail.response_body)} />}
        </div>}
      </Modal>
    </>
  );
}

function Section({ title, obj }) {
  if (!obj || !Object.keys(obj).length) return null;
  return <div><div className="label">{title}</div><div className="mono" style={{ fontSize: 12, background: "var(--surface-sunken)", borderRadius: 8, padding: 10 }}>{Object.entries(obj).map(([k, v]) => <div key={k}><span style={{ color: "var(--green)" }}>{k}</span>: {v}</div>)}</div></div>;
}
function Pre({ title, text }) {
  return <div><div className="label">{title}</div><pre className="mono" style={{ whiteSpace: "pre-wrap", wordBreak: "break-all", fontSize: 12, background: "var(--surface-sunken)", borderRadius: 8, padding: 10, maxHeight: 240, overflow: "auto" }}>{text}</pre></div>;
}

function MatchesTab({ rules }) {
  const toast = useToast();
  const [ruleId, setRuleId] = useState("");
  const [res, setRes] = useState(null);
  async function run() {
    try { setRes(await api("/traffic/matches", { method: "POST", body: { rule_id: ruleId ? Number(ruleId) : null, limit: 100, offset: 0 } })); }
    catch (e) { toast(e.message, "error"); }
  }
  return (
    <>
      <div className="panel px-4 py-3 mb-4 flex items-end gap-3">
        <Field label="Rule"><select className="select" style={{ minWidth: 220 }} value={ruleId} onChange={(e) => setRuleId(e.target.value)}><option value="">All rules</option>{(rules.data || []).map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}</select></Field>
        <button className="btn btn-primary" onClick={run}><MagnifyingGlassIcon className="w-4 h-4" />Query</button>
      </div>
      <Panel title={res ? res.total + " matches" : "Matches"} bodyClass="overflow-auto">
        {!res ? <Empty icon={ShieldCheckIcon} title="No query run" /> : res.matches.length === 0 ? <Empty icon={ShieldCheckIcon} title="No matches" /> : (
          <table className="table"><thead><tr><th>Time</th><th>Host</th><th>URL</th><th>Status</th></tr></thead>
            <tbody>{res.matches.map((m, i) => (
              <tr key={i}><td style={{ color: "var(--muted)" }}><RelTime value={m.traffic?.timestamp} /></td><td>{m.traffic?.host}</td>
                <td className="mono" style={{ maxWidth: 360 }}><div className="truncate">{m.traffic?.url}</div></td>
                <td>{m.traffic?.response_status || "—"}</td></tr>
            ))}</tbody></table>
        )}
      </Panel>
    </>
  );
}

function TargetsTab({ act }) {
  const targets = usePolled(() => api("/intercept/targets"), 0, []);
  const [text, setText] = useState(null);
  const current = text !== null ? text : targets.data?.text || "";
  return (
    <Panel title="Intercept targets" bodyClass="p-4"
      actions={<>
        <button className="btn btn-sm" onClick={() => act(() => api("/intercept/targets/reset", { method: "POST" }), "Defaults restored", () => { setText(null); targets.refresh(); })}>Reset defaults</button>
        <button className="btn btn-sm btn-primary" onClick={() => act(() => api("/intercept/targets", { method: "PUT", body: { text: current } }), "Targets saved", () => { setText(null); targets.refresh(); })}>Save</button>
      </>}>
      {targets.data?.error && <div className="badge badge-danger mb-2">{targets.data.error}</div>}
      <textarea className="textarea" rows={18} value={current} onChange={(e) => setText(e.target.value)} placeholder="# TOML intercept target configuration" />
    </Panel>
  );
}
