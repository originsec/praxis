import { useState } from "react";
import { ServerStackIcon, PlusIcon, ArrowPathIcon, TrashIcon, ArrowLeftIcon, CommandLineIcon, MagnifyingGlassIcon, CpuChipIcon } from "@heroicons/react/24/outline";
import { Page, Panel, Empty, Modal, Field, Badge, Tabs, StatusDot, RelTime, useToast } from "../ui.jsx";
import { api } from "../api.js";
import NodeTerminal from "../components/Terminal.jsx";
import Recon from "../components/Recon.jsx";

export default function Nodes({ nodes }) {
  const toast = useToast();
  const [selId, setSelId] = useState(null);
  const [addOpen, setAddOpen] = useState(false);
  const [remote, setRemote] = useState({ kind: "codex", url: "", token: "" });
  const sel = nodes.find((n) => n.node_id === selId);

  async function act(fn, ok) { try { await fn(); toast(ok, "ok"); } catch (e) { toast(e.message, "error"); } }

  if (sel) return <NodeDetail node={sel} onBack={() => setSelId(null)} act={act} />;

  return (
    <Page eyebrow="Fleet" title="Nodes" subtitle="Connected agents and remote endpoints."
      actions={<button className="btn btn-primary" onClick={() => setAddOpen(true)}><PlusIcon className="w-4 h-4" />Add remote node</button>}>
      {nodes.length === 0 ? (
        <Panel><Empty icon={ServerStackIcon} title="No nodes connected" hint="A node registers with the service over RabbitMQ; once it does it appears here in real time." /></Panel>
      ) : (
        <Panel bodyClass="overflow-x-auto">
          <table className="table">
            <thead><tr><th>Status</th><th>Node</th><th>Machine</th><th>OS</th><th>Agents</th><th>Intercept</th><th>Seen</th><th></th></tr></thead>
            <tbody>
              {nodes.map((n) => (
                <tr key={n.node_id} className="cursor-pointer" onClick={() => setSelId(n.node_id)}>
                  <td><span className="flex items-center gap-2"><StatusDot status={n.status} />{n.status}</span></td>
                  <td>{n.machine_name}<div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>{n.node_id.slice(0, 14)}</div></td>
                  <td>{n.node_type}{n.privileged && <Badge kind="warn">root</Badge>}</td>
                  <td style={{ color: "var(--muted)", maxWidth: 200 }} className="truncate">{n.os_details}</td>
                  <td>{(n.discovered_agents || []).filter((a) => a.available).length}/{(n.discovered_agents || []).length}</td>
                  <td>{n.intercept_active ? <Badge kind="ok">active</Badge> : n.intercept_supported ? <Badge>idle</Badge> : <span style={{ color: "var(--muted)" }}>—</span>}</td>
                  <td style={{ color: "var(--muted)" }}><RelTime value={n.last_update} /></td>
                  <td onClick={(e) => e.stopPropagation()}><div className="flex gap-1 justify-end">
                    <button className="btn btn-ghost btn-sm" title="Reset" onClick={() => act(() => api("/nodes/" + n.node_id + "/reset", { method: "POST" }), "Node reset")}><ArrowPathIcon className="w-4 h-4" /></button>
                    <button className="btn btn-ghost btn-sm btn-danger" title="Remove" onClick={() => act(() => api("/nodes/" + n.node_id, { method: "DELETE" }), "Node removed")}><TrashIcon className="w-4 h-4" /></button>
                  </div></td>
                </tr>
              ))}
            </tbody>
          </table>
        </Panel>
      )}

      <Modal open={addOpen} onClose={() => setAddOpen(false)} title="Add remote node"
        footer={<>
          <button className="btn" onClick={() => setAddOpen(false)}>Cancel</button>
          <button className="btn btn-primary" onClick={() => act(async () => { await api("/nodes/remote", { method: "POST", body: { kind: remote.kind, url: remote.url, token: remote.token || null } }); setAddOpen(false); }, "Remote node added")}>Add</button>
        </>}>
        <div className="flex flex-col gap-3">
          <Field label="Kind"><select className="select" value={remote.kind} onChange={(e) => setRemote({ ...remote, kind: e.target.value })}><option value="codex">codex</option></select></Field>
          <Field label="URL"><input className="input" value={remote.url} onChange={(e) => setRemote({ ...remote, url: e.target.value })} placeholder="https://host:port" /></Field>
          <Field label="Token (optional)"><input className="input" value={remote.token} onChange={(e) => setRemote({ ...remote, token: e.target.value })} /></Field>
        </div>
      </Modal>
    </Page>
  );
}

function NodeDetail({ node, onBack, act }) {
  const agents = (node.discovered_agents || []);
  const [tab, setTab] = useState("overview");
  const [reconAgent, setReconAgent] = useState(agents.find((a) => a.available)?.short_name || agents[0]?.short_name || "");

  return (
    <Page eyebrow={<button className="flex items-center gap-1 hover:underline" onClick={onBack}><ArrowLeftIcon className="w-3.5 h-3.5" />Nodes</button>}
      title={node.machine_name}
      subtitle={<span className="mono" style={{ fontSize: 12 }}>{node.node_id}</span>}
      actions={<span className="flex items-center gap-2"><StatusDot status={node.status} />{node.status}{node.privileged && <Badge kind="warn">root</Badge>}</span>}>
      <Tabs active={tab} onChange={setTab} tabs={[
        { key: "overview", label: "Overview" },
        { key: "terminal", label: "Terminal" },
        { key: "recon", label: "Recon" },
      ]} />

      {tab === "overview" && (
        <div className="grid grid-cols-2 gap-4">
          <Panel title="System" bodyClass="p-4">
            <dl className="grid grid-cols-[120px_1fr] gap-y-2" style={{ fontSize: 13 }}>
              <dt style={{ color: "var(--muted)" }}>Type</dt><dd>{node.node_type}</dd>
              <dt style={{ color: "var(--muted)" }}>OS</dt><dd>{node.os_details}</dd>
              <dt style={{ color: "var(--muted)" }}>Capabilities</dt><dd className="flex gap-1 flex-wrap">{(node.capabilities || []).map((c) => <Badge key={c}>{c}</Badge>)}</dd>
              <dt style={{ color: "var(--muted)" }}>Intercept</dt><dd>{node.intercept_active ? <Badge kind="ok">active</Badge> : node.intercept_supported ? <Badge>supported</Badge> : "unsupported"}</dd>
              <dt style={{ color: "var(--muted)" }}>Privileged</dt><dd>{node.privileged ? "yes (root/admin)" : "no"}</dd>
            </dl>
          </Panel>
          <Panel title={"Agents (" + agents.length + ")"} bodyClass="overflow-x-auto">
            <table className="table"><thead><tr><th>Name</th><th>Short</th><th>Version</th><th>Available</th></tr></thead>
              <tbody>{agents.map((a) => (
                <tr key={a.short_name}><td>{a.name}</td><td className="mono">{a.short_name}</td><td className="mono" style={{ color: "var(--muted)" }}>{a.version || "—"}</td>
                  <td>{a.available ? <Badge kind="ok">yes</Badge> : <Badge>no</Badge>}</td></tr>
              ))}</tbody></table>
          </Panel>
        </div>
      )}

      {tab === "terminal" && (
        <div style={{ height: "calc(100vh - 230px)" }}>
          <NodeTerminal nodeId={node.node_id} />
        </div>
      )}

      {tab === "recon" && (
        <div>
          <div className="flex items-center gap-2 mb-4">
            <span className="label" style={{ marginBottom: 0 }}>Agent</span>
            <select className="select" style={{ maxWidth: 220 }} value={reconAgent} onChange={(e) => setReconAgent(e.target.value)}>
              {agents.map((a) => <option key={a.short_name} value={a.short_name}>{a.name}</option>)}
            </select>
          </div>
          {reconAgent ? <Recon key={node.node_id + reconAgent} nodeId={node.node_id} agent={reconAgent} /> : <Empty icon={MagnifyingGlassIcon} title="No agents to scan" />}
        </div>
      )}
    </Page>
  );
}
