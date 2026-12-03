import { createContext, useContext, useEffect, useState } from "react";
import { XMarkIcon } from "@heroicons/react/24/outline";

//
// Shared presentational primitives, all token-driven so they match the
// Origin design language. Pages compose these rather than restyling.
//

export function Page({ eyebrow, title, subtitle, actions, children }) {
  return (
    <div className="flex flex-col h-full min-h-0">
      <header className="flex items-start justify-between gap-4 px-7 pt-6 pb-4 border-b" style={{ borderColor: "var(--line)" }}>
        <div>
          {eyebrow && <div className="eyebrow mb-1">{eyebrow}</div>}
          <h1 style={{ fontSize: "var(--text-title)", lineHeight: "28px", fontWeight: 600 }}>{title}</h1>
          {subtitle && <p className="mt-1" style={{ color: "var(--muted)" }}>{subtitle}</p>}
        </div>
        {actions && <div className="flex items-center gap-2 shrink-0">{actions}</div>}
      </header>
      <div className="flex-1 min-h-0 overflow-auto px-7 py-5">{children}</div>
    </div>
  );
}

export function Panel({ title, actions, className = "", bodyClass = "", children }) {
  return (
    <section className={"panel overflow-hidden " + className}>
      {(title || actions) && (
        <div className="flex items-center justify-between gap-3 px-4 py-3 border-b" style={{ borderColor: "var(--line)" }}>
          <h2 style={{ fontSize: "var(--text-lead)", fontWeight: 600 }}>{title}</h2>
          {actions && <div className="flex items-center gap-2">{actions}</div>}
        </div>
      )}
      <div className={bodyClass}>{children}</div>
    </section>
  );
}

export function Empty({ icon: Icon, title, hint, action }) {
  return (
    <div className="flex flex-col items-center justify-center text-center gap-2 py-16 px-6">
      {Icon && (
        <div className="grid place-items-center w-11 h-11 rounded-full mb-1" style={{ background: "var(--gray-fill)", color: "var(--muted)" }}>
          <Icon className="w-5 h-5" />
        </div>
      )}
      <div style={{ fontWeight: 600 }}>{title}</div>
      {hint && <div style={{ color: "var(--muted)", maxWidth: 420 }}>{hint}</div>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function Spinner({ label }) {
  return (
    <div className="flex items-center gap-2 py-10 justify-center" style={{ color: "var(--muted)" }}>
      <span className="inline-block w-4 h-4 rounded-full animate-spin" style={{ border: "2px solid var(--line-strong)", borderTopColor: "var(--green)" }} />
      {label || "Loading…"}
    </div>
  );
}

export function StatusDot({ status }) {
  const s = String(status || "").toLowerCase();
  const cls = s === "online" ? "dot-ok" : s === "offline" ? "dot-danger" : s === "degraded" ? "dot-warn" : "dot-muted";
  return <span className={"dot " + cls} />;
}

export function Badge({ kind = "", children }) {
  const cls = { ok: "badge-ok", warn: "badge-warn", danger: "badge-danger" }[kind] || "";
  return <span className={"badge " + cls}>{children}</span>;
}

export function RelTime({ value }) {
  if (!value) return <span style={{ color: "var(--muted)" }}>—</span>;
  const d = new Date(value);
  const secs = Math.floor((Date.now() - d.getTime()) / 1000);
  let txt;
  if (secs < 5) txt = "just now";
  else if (secs < 60) txt = secs + "s ago";
  else if (secs < 3600) txt = Math.floor(secs / 60) + "m ago";
  else if (secs < 86400) txt = Math.floor(secs / 3600) + "h ago";
  else txt = d.toLocaleDateString();
  return <span title={d.toLocaleString()}>{txt}</span>;
}

export function Field({ label, hint, children }) {
  return (
    <label className="block">
      <span className="label">{label}</span>
      {children}
      {hint && <span className="block mt-1" style={{ fontSize: 11, color: "var(--muted)" }}>{hint}</span>}
    </label>
  );
}

export function Modal({ open, onClose, title, children, footer, wide }) {
  useEffect(() => {
    function onKey(e) { if (e.key === "Escape") onClose(); }
    if (open) window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center p-6 overflow-auto" style={{ background: "rgba(27,24,19,0.38)" }} onMouseDown={onClose}>
      <div className="panel w-full mt-[6vh]" style={{ maxWidth: wide ? 820 : 520, boxShadow: "var(--node-shadow-lift)" }} onMouseDown={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between px-5 py-3.5 border-b" style={{ borderColor: "var(--line)" }}>
          <h3 style={{ fontSize: "var(--text-lead)", fontWeight: 600 }}>{title}</h3>
          <button className="btn btn-ghost btn-sm" onClick={onClose}><XMarkIcon className="w-4 h-4" /></button>
        </div>
        <div className="px-5 py-4">{children}</div>
        {footer && <div className="flex justify-end gap-2 px-5 py-3.5 border-t" style={{ borderColor: "var(--line)" }}>{footer}</div>}
      </div>
    </div>
  );
}

// ---- Toasts ----

const ToastCtx = createContext(() => {});
export const useToast = () => useContext(ToastCtx);

export function ToastProvider({ children }) {
  const [items, setItems] = useState([]);
  function push(message, kind = "info") {
    const id = Math.random().toString(36).slice(2);
    setItems((x) => [...x, { id, message, kind }]);
    setTimeout(() => setItems((x) => x.filter((i) => i.id !== id)), 4200);
  }
  return (
    <ToastCtx.Provider value={push}>
      {children}
      <div className="fixed bottom-5 right-5 z-[60] flex flex-col gap-2 w-80">
        {items.map((i) => (
          <div key={i.id} className="panel px-4 py-3 flex items-start gap-2" style={{ boxShadow: "var(--node-shadow-lift)", borderLeft: "3px solid " + (i.kind === "error" ? "var(--danger)" : i.kind === "ok" ? "var(--green)" : "var(--line-strong)") }}>
            <span style={{ fontSize: 13 }}>{i.message}</span>
          </div>
        ))}
      </div>
    </ToastCtx.Provider>
  );
}

export function Tabs({ tabs, active, onChange }) {
  return (
    <div className="flex items-center gap-1 border-b mb-4" style={{ borderColor: "var(--line)" }}>
      {tabs.map((t) => (
        <button
          key={t.key}
          onClick={() => onChange(t.key)}
          className="px-3.5 py-2 -mb-px"
          style={{
            fontSize: 13, fontWeight: 600,
            color: active === t.key ? "var(--ink)" : "var(--muted)",
            borderBottom: "2px solid " + (active === t.key ? "var(--green)" : "transparent"),
          }}
        >
          {t.label}{typeof t.count === "number" && <span className="ml-1.5" style={{ color: "var(--muted)", fontWeight: 500 }}>{t.count}</span>}
        </button>
      ))}
    </div>
  );
}
