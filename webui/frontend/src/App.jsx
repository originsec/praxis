import { NavLink, Navigate, Route, Routes } from "react-router-dom";
import {
  Squares2X2Icon, CommandLineIcon, ServerStackIcon, BeakerIcon,
  ShieldCheckIcon, TableCellsIcon, Cog6ToothIcon, ChatBubbleLeftRightIcon,
} from "@heroicons/react/24/outline";
import { useLiveState } from "./api.js";
import { ToastProvider } from "./ui.jsx";
import Dashboard from "./pages/Dashboard.jsx";
import Orchestrator from "./pages/Orchestrator.jsx";
import Nodes from "./pages/Nodes.jsx";
import Operations from "./pages/Operations.jsx";
import Intercept from "./pages/Intercept.jsx";
import LogQuery from "./pages/LogQuery.jsx";
import Settings from "./pages/Settings.jsx";

//
// Navigation mirrors the TUI's top-level windows (Orchestrator, Nodes,
// Operations, Intercept, Log Query, Settings) with a web-first Overview on
// top. Operations carries Executions / Library / Triggers; Nodes carries
// Sessions / Terminal / Recon — same shape as the terminal client.
//

const NAV = [
  { to: "/dashboard", label: "Overview", icon: Squares2X2Icon },
  { to: "/orchestrator", label: "Orchestrator", icon: ChatBubbleLeftRightIcon },
  { to: "/nodes", label: "Nodes", icon: ServerStackIcon },
  { to: "/operations", label: "Operations", icon: BeakerIcon },
  { to: "/intercept", label: "Intercept", icon: ShieldCheckIcon },
  { to: "/log-query", label: "Log Query", icon: TableCellsIcon },
  { to: "/settings", label: "Settings", icon: Cog6ToothIcon },
];

function Sidebar({ status, nodeCount }) {
  const online = status === "online";
  return (
    <aside className="flex flex-col shrink-0 w-[232px] border-r" style={{ background: "var(--panel)", borderColor: "var(--line)" }}>
      <div className="flex items-center gap-2.5 px-5 h-[60px] border-b" style={{ borderColor: "var(--line)" }}>
        <img src="/praxis.svg" className="w-7 h-7" alt="Praxis" />
        <div className="leading-tight">
          <div style={{ fontWeight: 700, letterSpacing: "-0.01em" }}>Praxis</div>
          <div style={{ fontSize: 11, color: "var(--muted)" }}>Control</div>
        </div>
      </div>
      <nav className="flex-1 overflow-auto px-3 py-3 flex flex-col gap-0.5">
        {NAV.map((n) => (
          <NavLink key={n.to} to={n.to}
            className="flex items-center gap-2.5 px-3 py-2 rounded-md transition-colors"
            style={({ isActive }) => ({
              color: isActive ? "var(--ink)" : "var(--muted)",
              background: isActive ? "var(--green-soft)" : "transparent",
              fontWeight: isActive ? 600 : 500,
            })}>
            <n.icon className="w-[18px] h-[18px]" />
            <span>{n.label}</span>
          </NavLink>
        ))}
      </nav>
      <div className="px-4 py-3 border-t flex items-center justify-between" style={{ borderColor: "var(--line)" }}>
        <span className="flex items-center gap-2" style={{ fontSize: 12, color: "var(--muted)" }}>
          <span className={"dot " + (online ? "dot-ok" : "dot-danger")} />
          {online ? "Service online" : "Reconnecting…"}
        </span>
        <span style={{ fontSize: 12, color: "var(--muted)" }}>{nodeCount} node{nodeCount === 1 ? "" : "s"}</span>
      </div>
    </aside>
  );
}

export default function App() {
  const { state, status } = useLiveState();
  const nodes = state?.nodes || [];
  return (
    <ToastProvider>
      <div className="flex h-full" style={{ background: "var(--bg)" }}>
        <Sidebar status={status} nodeCount={nodes.length} />
        <main className="flex-1 min-w-0 h-full">
          <Routes>
            <Route path="/" element={<Navigate to="/dashboard" replace />} />
            <Route path="/dashboard" element={<Dashboard state={state} status={status} />} />
            <Route path="/orchestrator" element={<Orchestrator />} />
            <Route path="/nodes" element={<Nodes nodes={nodes} />} />
            <Route path="/operations" element={<Operations nodes={nodes} />} />
            <Route path="/intercept" element={<Intercept nodes={nodes} />} />
            <Route path="/log-query" element={<LogQuery />} />
            <Route path="/settings" element={<Settings />} />
            <Route path="*" element={<Navigate to="/dashboard" replace />} />
          </Routes>
        </main>
      </div>
    </ToastProvider>
  );
}
