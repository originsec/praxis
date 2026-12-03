import { useEffect, useState } from "react";
import { MagnifyingGlassIcon, ChevronRightIcon } from "@heroicons/react/24/outline";
import { api } from "../api.js";
import { Spinner, Empty } from "../ui.jsx";

//
// Recon viewer: shows the cached reconnaissance result for a node/agent —
// config, tools (MCP servers, skills, internal), and sessions. Requests a
// fresh scan when none is cached yet and polls until it lands.
//

export default function Recon({ nodeId, agent }) {
  const [data, setData] = useState(null);
  const [loading, setLoading] = useState(true);
  const [requested, setRequested] = useState(false);

  useEffect(() => {
    let active = true, poll;
    async function load() {
      try {
        const r = await api("/nodes/" + nodeId + "/recon/" + agent);
        if (!active) return;
        if (r) { setData(r); setLoading(false); clearInterval(poll); }
        else if (!requested) { await api("/nodes/" + nodeId + "/recon/" + agent, { method: "POST" }); setRequested(true); }
      } catch { if (active) setLoading(false); }
    }
    setLoading(true); load();
    poll = setInterval(load, 2500);
    return () => { active = false; clearInterval(poll); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [nodeId, agent]);

  if (loading && !data) return <Spinner label="Running reconnaissance…" />;
  if (!data) return <Empty icon={MagnifyingGlassIcon} title="No recon data" hint="Trigger a scan from the agent row." />;

  return (
    <div className="flex flex-col gap-3">
      <Section title="Configuration" obj={data.config} />
      <Section title="Tools" obj={data.tools} />
      <Section title="Sessions" obj={data.sessions} />
    </div>
  );
}

function Section({ title, obj }) {
  const [open, setOpen] = useState(true);
  if (obj === null || obj === undefined) return null;
  return (
    <div className="panel overflow-hidden">
      <button className="w-full flex items-center gap-2 px-4 py-2.5" style={{ fontWeight: 600 }} onClick={() => setOpen(!open)}>
        <ChevronRightIcon className="w-4 h-4 transition-transform" style={{ transform: open ? "rotate(90deg)" : "none", color: "var(--muted)" }} />
        {title}
      </button>
      {open && <div className="px-4 pb-3"><Tree value={obj} /></div>}
    </div>
  );
}

function Tree({ value, depth = 0 }) {
  if (value === null || value === undefined) return <span style={{ color: "var(--muted)" }}>—</span>;
  if (Array.isArray(value)) {
    if (value.length === 0) return <span style={{ color: "var(--muted)" }}>empty</span>;
    return (
      <ul className="flex flex-col gap-1" style={{ marginLeft: depth ? 12 : 0 }}>
        {value.map((v, i) => <li key={i} className="border-l pl-3" style={{ borderColor: "var(--line)" }}><Tree value={v} depth={depth + 1} /></li>)}
      </ul>
    );
  }
  if (typeof value === "object") {
    return (
      <div className="flex flex-col gap-1" style={{ marginLeft: depth ? 12 : 0 }}>
        {Object.entries(value).map(([k, v]) => (
          <div key={k} className="flex gap-2" style={{ fontSize: 13 }}>
            <span className="mono shrink-0" style={{ color: "var(--green)", minWidth: 110 }}>{k}</span>
            <div className="min-w-0"><Tree value={v} depth={depth + 1} /></div>
          </div>
        ))}
      </div>
    );
  }
  return <span className="mono" style={{ fontSize: 12, wordBreak: "break-word" }}>{String(value)}</span>;
}
