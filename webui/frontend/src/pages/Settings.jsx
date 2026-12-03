import { useEffect, useState } from "react";
import { PlusIcon, TrashIcon, PencilSquareIcon, ArrowUturnLeftIcon, CommandLineIcon } from "@heroicons/react/24/outline";
import { Page, Panel, Empty, Modal, Field, Badge, Tabs, useToast } from "../ui.jsx";
import { api, usePolled } from "../api.js";

const KNOWN = ["llm_provider", "llm_api_key", "llm_model", "llm_base_url", "orchestrator_model", "event_logging_enabled"];

export default function Settings() {
  const [tab, setTab] = useState("config");
  return (
    <Page eyebrow="Configuration" title="Settings" subtitle="Service configuration and agent scripts.">
      <Tabs active={tab} onChange={setTab} tabs={[{ key: "config", label: "Configuration" }, { key: "scripts", label: "Agent Scripts" }]} />
      {tab === "config" ? <ConfigTab /> : <ScriptsTab />}
    </Page>
  );
}

function ConfigTab() {
  const toast = useToast();
  const [rows, setRows] = useState([]);
  useEffect(() => { load(); }, []);
  async function load() {
    try { const cfg = await api("/config?keys=" + KNOWN.join(",")); setRows(KNOWN.map((k) => ({ key: k, value: cfg[k] ?? "" }))); }
    catch (e) { toast(e.message, "error"); }
  }
  async function save() {
    const map = {}; rows.forEach((r) => { if (r.key) map[r.key] = r.value; });
    try { await api("/config", { method: "POST", body: map }); toast("Settings saved", "ok"); } catch (e) { toast(e.message, "error"); }
  }
  return (
    <Panel title="Service configuration" bodyClass="p-4"
      actions={<button className="btn btn-sm btn-primary" onClick={save}>Save changes</button>}>
      <div className="flex flex-col gap-2">
        {rows.map((r, i) => (
          <div key={i} className="flex gap-2 items-center">
            <input className="input mono" style={{ maxWidth: 240 }} value={r.key} onChange={(e) => setRows(rows.map((x, j) => j === i ? { ...x, key: e.target.value } : x))} placeholder="key" />
            <input className="input" type={r.key.includes("key") ? "password" : "text"} value={r.value} onChange={(e) => setRows(rows.map((x, j) => j === i ? { ...x, value: e.target.value } : x))} placeholder="value" />
            <button className="btn btn-ghost btn-sm btn-danger" onClick={() => setRows(rows.filter((_, j) => j !== i))}><TrashIcon className="w-4 h-4" /></button>
          </div>
        ))}
        <button className="btn btn-sm" style={{ alignSelf: "flex-start" }} onClick={() => setRows([...rows, { key: "", value: "" }])}><PlusIcon className="w-4 h-4" />Add key</button>
      </div>
    </Panel>
  );
}

function ScriptsTab() {
  const toast = useToast();
  const { data, refresh } = usePolled(() => api("/scripts"), 0, []);
  const scripts = data || [];
  const [edit, setEdit] = useState(null);
  async function act(fn, ok) { try { await fn(); toast(ok, "ok"); refresh(); } catch (e) { toast(e.message, "error"); } }
  function save() {
    const body = { name: edit.name, script: edit.script };
    const p = edit.id ? api("/scripts/" + edit.id, { method: "PUT", body }) : api("/scripts", { method: "POST", body });
    act(async () => { await p; setEdit(null); }, "Saved");
  }
  return (
    <>
      <div className="flex justify-end gap-2 mb-3">
        <button className="btn" onClick={() => act(() => api("/scripts/reset", { method: "POST" }), "Defaults restored")}><ArrowUturnLeftIcon className="w-4 h-4" />Reset defaults</button>
        <button className="btn btn-primary" onClick={() => setEdit({ name: "", script: "" })}><PlusIcon className="w-4 h-4" />New script</button>
      </div>
      <Panel bodyClass="overflow-x-auto">
        {scripts.length === 0 ? <Empty icon={CommandLineIcon} title="No scripts" hint="Built-in and custom Lua agent scripts appear here." /> : (
          <table className="table"><thead><tr><th>Name</th><th>Kind</th><th>Version</th><th>State</th><th></th></tr></thead>
            <tbody>{scripts.map((s) => (
              <tr key={s.id}>
                <td style={{ fontWeight: 600 }}>{s.name}</td>
                <td>{s.is_builtin ? <Badge>built-in</Badge> : <Badge kind="ok">custom</Badge>}</td>
                <td className="mono" style={{ color: "var(--muted)" }}>{s.version || "—"}</td>
                <td>{s.disabled ? <Badge kind="danger">disabled</Badge> : <Badge kind="ok">enabled</Badge>}</td>
                <td><div className="flex gap-1 justify-end">
                  <button className="btn btn-ghost btn-sm" onClick={() => act(() => api("/scripts/" + s.id + "/toggle", { method: "POST", body: { disabled: !s.disabled } }), s.disabled ? "Enabled" : "Disabled")}>{s.disabled ? "Enable" : "Disable"}</button>
                  <button className="btn btn-ghost btn-sm" onClick={() => setEdit({ id: s.id, name: s.name, script: s.script })}><PencilSquareIcon className="w-4 h-4" /></button>
                  {!s.is_builtin && <button className="btn btn-ghost btn-sm btn-danger" onClick={() => act(() => api("/scripts/" + s.id, { method: "DELETE" }), "Deleted")}><TrashIcon className="w-4 h-4" /></button>}
                </div></td>
              </tr>
            ))}</tbody></table>
        )}
      </Panel>
      <Modal open={!!edit} onClose={() => setEdit(null)} wide title={edit?.id ? "Edit script" : "New script"}
        footer={<><button className="btn" onClick={() => setEdit(null)}>Cancel</button><button className="btn btn-primary" disabled={!edit?.name} onClick={save}>Save</button></>}>
        {edit && <div className="flex flex-col gap-3">
          <Field label="Name"><input className="input" value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} /></Field>
          <Field label="Lua source"><textarea className="textarea" rows={16} value={edit.script} onChange={(e) => setEdit({ ...edit, script: e.target.value })} /></Field>
        </div>}
      </Modal>
    </>
  );
}
