import { useState } from "react";
import { BeakerIcon, PlayIcon, XCircleIcon, TrashIcon, PlusIcon, LinkIcon, BoltIcon, PencilSquareIcon, DocumentPlusIcon } from "@heroicons/react/24/outline";
import { Page, Panel, Empty, Modal, Field, Badge, Tabs, RelTime, useToast } from "../ui.jsx";
import { api, usePolled } from "../api.js";

const stext = (s) => (typeof s === "string" ? s : s && typeof s === "object" ? Object.keys(s)[0] : "—");
const skind = (s) => { const t = stext(s); return t === "Running" ? "warn" : ["Completed", "Success"].includes(t) ? "ok" : ["Failed", "Error", "Cancelled"].includes(t) ? "danger" : ""; };
const CHAIN_TEMPLATE = { name: "New chain", description: "", category: "custom", elements: [], connections: [], disabled: false, timeout: null, positions: {} };

export default function Operations({ nodes }) {
  const toast = useToast();
  const [tab, setTab] = useState("executions");
  const ops = usePolled(() => api("/operations"), 3000, []);
  const chains = usePolled(() => api("/chains"), 5000, []);
  const execs = usePolled(() => api("/chain-executions"), 3000, []);
  const triggers = usePolled(() => api("/chain-triggers"), 8000, []);

  const refreshAll = () => { ops.refresh(); chains.refresh(); execs.refresh(); triggers.refresh(); };
  async function act(fn, ok) { try { await fn(); toast(ok, "ok"); refreshAll(); } catch (e) { toast(e.message, "error"); } }

  const semOps = ops.data?.operations || [];
  const opDefs = ops.data?.definitions || [];
  const chainDefs = chains.data || [];

  return (
    <Page eyebrow="Automation" title="Operations" subtitle="Semantic operations, chains, their executions, and triggers.">
      <Tabs active={tab} onChange={setTab} tabs={[
        { key: "executions", label: "Executions", count: semOps.length + (execs.data || []).length },
        { key: "library", label: "Library", count: opDefs.length + chainDefs.length },
        { key: "triggers", label: "Triggers", count: (triggers.data || []).length },
      ]} />
      {tab === "executions" && <Executions nodes={nodes} semOps={semOps} chainExecs={execs.data || []} opDefs={opDefs} chainDefs={chainDefs} act={act} />}
      {tab === "library" && <Library nodes={nodes} opDefs={opDefs} chainDefs={chainDefs} act={act} chains={chains} />}
      {tab === "triggers" && <Triggers triggers={triggers.data || []} chainDefs={chainDefs} rules={null} act={act} />}
    </Page>
  );
}

// ---------- Executions ----------
function Executions({ nodes, semOps, chainExecs, opDefs, chainDefs, act }) {
  const [runOp, setRunOp] = useState(false);
  const [runChain, setRunChain] = useState(null);
  const [detail, setDetail] = useState(null);
  const running = semOps.filter((o) => ["Running", "Queued"].includes(stext(o.status)));

  return (
    <div className="flex flex-col gap-4">
      <div className="flex justify-end gap-2">
        <button className="btn" onClick={() => act(() => api("/operations/clear", { method: "POST" }), "Operations cleared")}>Clear ops</button>
        <button className="btn" onClick={() => act(() => api("/chains/clear", { method: "POST" }), "Chains cleared")}>Clear chains</button>
        <button className="btn btn-primary" onClick={() => setRunOp(true)}><PlayIcon className="w-4 h-4" />Run operation</button>
      </div>

      <Panel title={"Semantic operations (" + semOps.length + ")"} bodyClass="overflow-x-auto">
        {semOps.length === 0 ? <Empty icon={BeakerIcon} title="No operations" /> : (
          <table className="table"><thead><tr><th>Operation</th><th>Node</th><th>Agent</th><th>Status</th><th>Started</th><th></th></tr></thead>
            <tbody>{semOps.map((o) => (
              <tr key={o.operation_id} className="cursor-pointer" onClick={() => setDetail({ kind: "op", data: o })}>
                <td>{o.spec?.operation_name || o.operation_id.slice(0, 8)}{o.summary && <div style={{ fontSize: 12, color: "var(--muted)" }} className="truncate max-w-[300px]">{o.summary}</div>}</td>
                <td className="mono">{o.node_id.slice(0, 10)}</td><td>{o.agent_short_name}</td>
                <td><Badge kind={skind(o.status)}>{stext(o.status)}{o.queue_position != null ? " #" + o.queue_position : ""}</Badge></td>
                <td style={{ color: "var(--muted)" }}><RelTime value={o.start_time} /></td>
                <td onClick={(e) => e.stopPropagation()}><div className="flex gap-1 justify-end">
                  {stext(o.status) === "Running" && <button className="btn btn-ghost btn-sm" onClick={() => act(() => api("/operations/" + o.operation_id + "/cancel", { method: "POST" }), "Cancelled")}><XCircleIcon className="w-4 h-4" /></button>}
                  <button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/operations/" + o.operation_id, { method: "DELETE" }), "Removed")}><TrashIcon className="w-4 h-4" /></button>
                </div></td>
              </tr>
            ))}</tbody></table>
        )}
      </Panel>

      <Panel title={"Chain executions (" + chainExecs.length + ")"} bodyClass="overflow-x-auto">
        {chainExecs.length === 0 ? <Empty icon={LinkIcon} title="No chain executions" /> : (
          <table className="table"><thead><tr><th>Chain</th><th>Node</th><th>Agent</th><th>Status</th><th>Started</th><th></th></tr></thead>
            <tbody>{chainExecs.map((e) => (
              <tr key={e.execution_id} className="cursor-pointer" onClick={() => setDetail({ kind: "chain", data: e })}>
                <td style={{ fontWeight: 600 }}>{e.chain_name}</td><td className="mono">{e.node_id.slice(0, 10)}</td><td>{e.agent_short_name}</td>
                <td><Badge kind={skind(e.status)}>{stext(e.status)}</Badge></td>
                <td style={{ color: "var(--muted)" }}><RelTime value={e.started_at} /></td>
                <td onClick={(ev) => ev.stopPropagation()}><div className="flex gap-1 justify-end">
                  {stext(e.status) === "Running" && <button className="btn btn-ghost btn-sm" onClick={() => act(() => api("/chains/" + e.execution_id + "/cancel", { method: "POST" }), "Cancelled")}><XCircleIcon className="w-4 h-4" /></button>}
                  <button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/chain-executions/" + e.execution_id, { method: "DELETE" }), "Removed")}><TrashIcon className="w-4 h-4" /></button>
                </div></td>
              </tr>
            ))}</tbody></table>
        )}
      </Panel>

      <RunOpModal open={runOp} onClose={() => setRunOp(false)} nodes={nodes} defs={opDefs} onRun={(b) => act(async () => { await api("/operations/run", { method: "POST", body: b }); setRunOp(false); }, "Operation started")} />
      <ExecDetail detail={detail} onClose={() => setDetail(null)} />
    </div>
  );
}

function ExecDetail({ detail, onClose }) {
  if (!detail) return null;
  const o = detail.data;
  return (
    <Modal open={!!detail} onClose={onClose} wide title={detail.kind === "op" ? (o.spec?.operation_name || "Operation") : o.chain_name}>
      <div className="flex flex-col gap-3" style={{ maxHeight: "70vh", overflow: "auto" }}>
        <div className="flex gap-2 items-center"><Badge kind={skind(o.status)}>{stext(o.status)}</Badge><span style={{ color: "var(--muted)", fontSize: 12 }}>{o.node_id?.slice(0, 10)} · {o.agent_short_name}</span></div>
        {detail.kind === "op" && o.result && <Pre title="Result" text={o.result} />}
        {detail.kind === "op" && o.output && <Pre title="Output" text={o.output} />}
        {detail.kind === "chain" && o.outputs && Object.keys(o.outputs).length > 0 && Object.entries(o.outputs).map(([k, v]) => <Pre key={k} title={"Output: " + k} text={v} />)}
        {detail.kind === "chain" && o.elements && <Pre title="Elements" text={JSON.stringify(o.elements, null, 2)} />}
      </div>
    </Modal>
  );
}
function Pre({ title, text }) {
  return <div><div className="label">{title}</div><pre className="mono" style={{ whiteSpace: "pre-wrap", wordBreak: "break-word", background: "var(--surface-sunken)", padding: 12, borderRadius: 8, maxHeight: 300, overflow: "auto", fontSize: 12 }}>{text}</pre></div>;
}

// ---------- Library ----------
function Library({ nodes, opDefs, chainDefs, act, chains }) {
  const toast = useToast();
  const [opDefModal, setOpDefModal] = useState(false);
  const [opDefContent, setOpDefContent] = useState("");
  const [editor, setEditor] = useState(null); // {id?, text}
  const [runChain, setRunChain] = useState(null);

  async function openChain(c) {
    try { const full = await api("/chains/" + c.id + "/full"); setEditor({ id: c.id, text: JSON.stringify(full || c, null, 2) }); }
    catch (e) { toast(e.message, "error"); }
  }
  function saveChain() {
    let parsed; try { parsed = JSON.parse(editor.text); } catch (e) { toast("Invalid JSON: " + e.message, "error"); return; }
    const p = editor.id ? api("/chains/" + editor.id, { method: "PUT", body: parsed }) : api("/chains", { method: "POST", body: parsed });
    act(async () => { await p; setEditor(null); }, "Chain saved");
  }

  return (
    <div className="flex flex-col gap-4">
      <Panel title={"Operation definitions (" + opDefs.length + ")"} bodyClass="overflow-x-auto"
        actions={<button className="btn btn-sm btn-primary" onClick={() => { setOpDefContent(""); setOpDefModal(true); }}><DocumentPlusIcon className="w-4 h-4" />Add definition</button>}>
        {opDefs.length === 0 ? <Empty icon={BeakerIcon} title="No operation definitions" /> : (
          <table className="table"><thead><tr><th>Name</th><th>Category</th><th>Description</th><th></th></tr></thead>
            <tbody>{opDefs.map((d, i) => (
              <tr key={d.full_name || d.name || i}><td className="mono">{d.full_name || d.name}</td><td>{d.category || "—"}</td>
                <td style={{ color: "var(--muted)", maxWidth: 360 }} className="truncate">{d.description || ""}</td>
                <td className="text-right"><button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/operation-defs/" + encodeURIComponent(d.full_name || d.name), { method: "DELETE" }), "Deleted")}><TrashIcon className="w-4 h-4" /></button></td></tr>
            ))}</tbody></table>
        )}
      </Panel>

      <Panel title={"Chain definitions (" + chainDefs.length + ")"} bodyClass="overflow-x-auto"
        actions={<button className="btn btn-sm btn-primary" onClick={() => setEditor({ text: JSON.stringify(CHAIN_TEMPLATE, null, 2) })}><PlusIcon className="w-4 h-4" />New chain</button>}>
        {chainDefs.length === 0 ? <Empty icon={LinkIcon} title="No chains defined" /> : (
          <table className="table"><thead><tr><th>Name</th><th>Category</th><th>Elements</th><th>Ops</th><th>State</th><th></th></tr></thead>
            <tbody>{chainDefs.map((c) => (
              <tr key={c.id}>
                <td style={{ fontWeight: 600 }}>{c.name}<div style={{ fontSize: 12, color: "var(--muted)" }} className="truncate max-w-[280px]">{c.description}</div></td>
                <td>{c.category}</td><td>{c.element_count}</td><td>{c.operation_count}</td>
                <td>{c.disabled ? <Badge kind="danger">disabled</Badge> : <Badge kind="ok">enabled</Badge>}</td>
                <td><div className="flex gap-1 justify-end">
                  <button className="btn btn-sm" onClick={() => setRunChain(c)}><PlayIcon className="w-3.5 h-3.5" />Run</button>
                  <button className="btn btn-ghost btn-sm" onClick={() => openChain(c)}><PencilSquareIcon className="w-4 h-4" /></button>
                  <button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/chains/" + c.id, { method: "DELETE" }), "Deleted")}><TrashIcon className="w-4 h-4" /></button>
                </div></td>
              </tr>
            ))}</tbody></table>
        )}
      </Panel>

      <Modal open={opDefModal} onClose={() => setOpDefModal(false)} wide title="Add operation definition"
        footer={<><button className="btn" onClick={() => setOpDefModal(false)}>Cancel</button><button className="btn btn-primary" disabled={!opDefContent.trim()} onClick={() => act(async () => { await api("/operation-defs", { method: "POST", body: { content: opDefContent } }); setOpDefModal(false); }, "Definition added")}>Add</button></>}>
        <Field label="Definition content" hint="TOML/markdown operation definition."><textarea className="textarea" rows={16} value={opDefContent} onChange={(e) => setOpDefContent(e.target.value)} /></Field>
      </Modal>

      <Modal open={!!editor} onClose={() => setEditor(null)} wide title={editor?.id ? "Edit chain" : "New chain"}
        footer={<><button className="btn" onClick={() => setEditor(null)}>Cancel</button><button className="btn btn-primary" onClick={saveChain}>Save</button></>}>
        {editor && <Field label="Chain definition (JSON)" hint="Elements, connections, and metadata."><textarea className="textarea" rows={22} value={editor.text} onChange={(e) => setEditor({ ...editor, text: e.target.value })} /></Field>}
      </Modal>

      <RunChainModal chain={runChain} nodes={nodes} onClose={() => setRunChain(null)} onRun={(b) => act(async () => { await api("/chains/run", { method: "POST", body: b }); setRunChain(null); }, "Chain started")} />
    </div>
  );
}

// ---------- Triggers ----------
function Triggers({ triggers, chainDefs, act }) {
  const [trigFor, setTrigFor] = useState(null);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex justify-end"><button className="btn btn-primary" disabled={chainDefs.length === 0} onClick={() => setTrigFor(chainDefs[0])}><BoltIcon className="w-4 h-4" />New trigger</button></div>
      <Panel bodyClass="overflow-x-auto">
        {triggers.length === 0 ? <Empty icon={BoltIcon} title="No triggers" hint="Triggers start a chain on a schedule, an intercept match, or a new node." /> : (
          <table className="table"><thead><tr><th>Chain</th><th>Trigger</th><th>Targets</th><th>State</th><th>Last fired</th><th></th></tr></thead>
            <tbody>{triggers.map((t) => {
              const chain = chainDefs.find((c) => c.id === t.chain_id);
              return (
                <tr key={t.id}>
                  <td style={{ fontWeight: 600 }}>{chain?.name || t.chain_id.slice(0, 10)}</td>
                  <td>{stext(t.trigger_config)}</td>
                  <td style={{ color: "var(--muted)" }}>{(t.target_spec?.node_ids || []).length ? t.target_spec.node_ids.length + " nodes" : "all nodes"}</td>
                  <td>{t.enabled ? <Badge kind="ok">on</Badge> : <Badge>off</Badge>}</td>
                  <td style={{ color: "var(--muted)" }}>{t.last_fired_at ? <RelTime value={t.last_fired_at} /> : "—"}</td>
                  <td><div className="flex gap-1 justify-end">
                    <button className="btn btn-ghost btn-sm" onClick={() => act(() => api("/chain-triggers/" + t.id, { method: "PUT", body: { enabled: !t.enabled } }), t.enabled ? "Disabled" : "Enabled")}>{t.enabled ? "Disable" : "Enable"}</button>
                    <button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/chain-triggers/" + t.id, { method: "DELETE" }), "Deleted")}><TrashIcon className="w-4 h-4" /></button>
                  </div></td>
                </tr>
              );
            })}</tbody></table>
        )}
      </Panel>
      <TriggerModal chain={trigFor} chainDefs={chainDefs} onClose={() => setTrigFor(null)} onCreate={(b) => act(async () => { await api("/chain-triggers", { method: "POST", body: b }); setTrigFor(null); }, "Trigger created")} />
    </div>
  );
}

// ---------- Shared modals ----------
function RunOpModal({ open, onClose, nodes, defs, onRun }) {
  const [node, setNode] = useState(""); const [agent, setAgent] = useState(""); const [op, setOp] = useState(""); const [wd, setWd] = useState("");
  const agents = nodes.find((n) => n.node_id === node)?.discovered_agents || [];
  return (
    <Modal open={open} onClose={onClose} title="Run operation"
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn btn-primary" disabled={!node || !agent || !op} onClick={() => onRun({ node_id: node, agent_short_name: agent, operation_name: op, working_dir: wd || null })}>Run</button></>}>
      <div className="flex flex-col gap-3">
        <Field label="Node"><select className="select" value={node} onChange={(e) => { setNode(e.target.value); setAgent(""); }}><option value="">Select node…</option>{nodes.map((n) => <option key={n.node_id} value={n.node_id}>{n.machine_name}</option>)}</select></Field>
        <Field label="Agent"><select className="select" value={agent} onChange={(e) => setAgent(e.target.value)} disabled={!node}><option value="">Select agent…</option>{agents.map((a) => <option key={a.short_name} value={a.short_name}>{a.name}</option>)}</select></Field>
        <Field label="Operation"><select className="select" value={op} onChange={(e) => setOp(e.target.value)}><option value="">Select operation…</option>{defs.map((d, i) => <option key={i} value={d.full_name || d.name}>{d.full_name || d.name}</option>)}</select></Field>
        <Field label="Working directory (optional)"><input className="input" value={wd} onChange={(e) => setWd(e.target.value)} /></Field>
      </div>
    </Modal>
  );
}
function RunChainModal({ chain, nodes, onClose, onRun }) {
  const [node, setNode] = useState(""); const [agent, setAgent] = useState(""); const [wd, setWd] = useState("");
  const agents = nodes.find((n) => n.node_id === node)?.discovered_agents || [];
  return (
    <Modal open={!!chain} onClose={onClose} title={chain ? "Run " + chain.name : ""}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn btn-primary" disabled={!node || !agent} onClick={() => onRun({ chain_id: chain.id, node_id: node, agent_short_name: agent, working_dir: wd || null })}>Run</button></>}>
      <div className="flex flex-col gap-3">
        <Field label="Node"><select className="select" value={node} onChange={(e) => { setNode(e.target.value); setAgent(""); }}><option value="">Select…</option>{nodes.map((n) => <option key={n.node_id} value={n.node_id}>{n.machine_name}</option>)}</select></Field>
        <Field label="Agent"><select className="select" value={agent} onChange={(e) => setAgent(e.target.value)} disabled={!node}><option value="">Select…</option>{agents.map((a) => <option key={a.short_name} value={a.short_name}>{a.name}</option>)}</select></Field>
        <Field label="Working directory (optional)"><input className="input" value={wd} onChange={(e) => setWd(e.target.value)} /></Field>
      </div>
    </Modal>
  );
}
function TriggerModal({ chain, chainDefs, onClose, onCreate }) {
  const [chainId, setChainId] = useState(chain?.id || "");
  const [kind, setKind] = useState("NewNode"); const [ruleId, setRuleId] = useState(""); const [cron, setCron] = useState("0 * * * *");
  if (chain && chainId !== chain.id && chainId === "") setChainId(chain.id);
  function build() {
    let tc;
    if (kind === "NewNode") tc = "NewNode";
    else if (kind === "InterceptMatch") tc = { InterceptMatch: { rule_id: Number(ruleId) || 0 } };
    else tc = { Scheduled: { schedule: { cron }, recurring: true } };
    return { chain_id: chainId, trigger_config: tc, target_spec: { node_ids: [], agent_short_names: [], include_triggering_node: true } };
  }
  return (
    <Modal open={!!chain} onClose={onClose} title="New trigger"
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn btn-primary" disabled={!chainId} onClick={() => onCreate(build())}>Create</button></>}>
      <div className="flex flex-col gap-3">
        <Field label="Chain"><select className="select" value={chainId} onChange={(e) => setChainId(e.target.value)}>{chainDefs.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</select></Field>
        <Field label="Trigger type"><select className="select" value={kind} onChange={(e) => setKind(e.target.value)}>
          <option value="NewNode">When a new node connects</option>
          <option value="InterceptMatch">On intercept rule match</option>
          <option value="Scheduled">On a schedule</option>
        </select></Field>
        {kind === "InterceptMatch" && <Field label="Rule ID"><input className="input" value={ruleId} onChange={(e) => setRuleId(e.target.value)} /></Field>}
        {kind === "Scheduled" && <Field label="Cron schedule"><input className="input mono" value={cron} onChange={(e) => setCron(e.target.value)} /></Field>}
      </div>
    </Modal>
  );
}
