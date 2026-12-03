import { useMemo } from "react";
import { Link } from "react-router-dom";
import { ServerStackIcon, ShieldCheckIcon, BeakerIcon, LinkIcon } from "@heroicons/react/24/outline";
import { Page, Panel, Empty, StatusDot, RelTime, Badge } from "../ui.jsx";
import { usePolled } from "../api.js";
import { api } from "../api.js";

function Stat({ icon: Icon, label, value, to, tone }) {
  return (
    <Link to={to} className="panel px-5 py-4 flex items-center gap-4 hover:shadow transition-shadow" style={{ textDecoration: "none" }}>
      <div className="grid place-items-center w-10 h-10 rounded-lg shrink-0" style={{ background: tone === "green" ? "var(--green-soft)" : "var(--gray-fill)", color: tone === "green" ? "var(--green)" : "var(--muted)" }}>
        <Icon className="w-5 h-5" />
      </div>
      <div>
        <div style={{ fontSize: "var(--text-display)", lineHeight: "32px", fontWeight: 600 }}>{value}</div>
        <div style={{ fontSize: 12, color: "var(--muted)" }}>{label}</div>
      </div>
    </Link>
  );
}

export default function Dashboard({ state, status }) {
  const nodes = state?.nodes || [];
  const online = nodes.filter((n) => String(n.status).toLowerCase() === "online").length;
  const intercepting = nodes.filter((n) => n.intercept_active).length;
  const ops = usePolled(() => api("/operations"), 5000, []);
  const chains = usePolled(() => api("/chains"), 8000, []);
  const running = useMemo(() => (ops.data?.operations || []).filter((o) => typeof o.status === "string" ? o.status === "Running" : o.status && (o.status.Running !== undefined || o.status === "Running")), [ops.data]);

  return (
    <Page eyebrow="Overview" title="Dashboard" subtitle="Live view of the Praxis fleet and activity.">
      <div className="grid grid-cols-4 gap-4 mb-6">
        <Stat icon={ServerStackIcon} label="Nodes online" value={online + "/" + nodes.length} to="/nodes" tone="green" />
        <Stat icon={ShieldCheckIcon} label="Intercepting" value={intercepting} to="/intercept" />
        <Stat icon={BeakerIcon} label="Operation defs" value={(ops.data?.definitions || []).length} to="/operations" />
        <Stat icon={LinkIcon} label="Chains" value={(chains.data || []).length} to="/chains" />
      </div>

      <div className="grid grid-cols-3 gap-4">
        <Panel title="Fleet" className="col-span-2">
          {nodes.length === 0 ? (
            <Empty icon={ServerStackIcon} title="No nodes connected" hint="Start a node and point it at this service to see it here." />
          ) : (
            <table className="table">
              <thead><tr><th>Status</th><th>Node</th><th>Machine</th><th>OS</th><th>Agents</th><th>Seen</th></tr></thead>
              <tbody>
                {nodes.map((n) => (
                  <tr key={n.node_id}>
                    <td><span className="flex items-center gap-2"><StatusDot status={n.status} />{n.status}</span></td>
                    <td className="mono">{n.node_id.slice(0, 12)}</td>
                    <td>{n.machine_name}</td>
                    <td style={{ color: "var(--muted)" }}>{n.os_details}</td>
                    <td>{(n.discovered_agents || []).length}</td>
                    <td style={{ color: "var(--muted)" }}><RelTime value={n.last_update} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Panel>

        <Panel title="Running operations">
          {running.length === 0 ? (
            <Empty icon={BeakerIcon} title="Nothing running" />
          ) : (
            <ul className="divide-y" style={{ borderColor: "var(--line-soft)" }}>
              {running.map((o) => (
                <li key={o.operation_id} className="px-4 py-3">
                  <div style={{ fontWeight: 600 }}>{o.spec?.operation_name || o.operation_id.slice(0, 8)}</div>
                  <div style={{ fontSize: 12, color: "var(--muted)" }}>{o.node_id.slice(0, 10)} · {o.agent_short_name}</div>
                </li>
              ))}
            </ul>
          )}
        </Panel>
      </div>
    </Page>
  );
}
