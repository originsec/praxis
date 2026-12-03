import { useState } from "react";
import { TableCellsIcon, PlayIcon } from "@heroicons/react/24/outline";
import { Page, Panel, Empty, useToast } from "../ui.jsx";
import { api } from "../api.js";

const SAMPLES = [
  "event_log | take 100",
  "traffic | where host contains \"api\" | take 50",
  "operations | summarize count() by status",
];

export default function LogQuery() {
  const toast = useToast();
  const [query, setQuery] = useState("event_log | take 100");
  const [res, setRes] = useState(null);
  const [busy, setBusy] = useState(false);

  async function run() {
    setBusy(true);
    try { setRes(await api("/log-query", { method: "POST", body: { query } })); }
    catch (e) { toast(e.message, "error"); setRes(null); }
    finally { setBusy(false); }
  }

  return (
    <Page eyebrow="Analysis" title="Log Query" subtitle="Run KQL-style queries across Praxis log tables.">
      <Panel className="mb-4" bodyClass="p-4">
        <textarea className="textarea" rows={4} value={query} onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => { if ((e.metaKey || e.ctrlKey) && e.key === "Enter") run(); }} placeholder="table | where … | take …" />
        <div className="flex items-center justify-between mt-3">
          <div className="flex gap-2 flex-wrap">{SAMPLES.map((s) => <button key={s} className="btn btn-sm btn-ghost mono" style={{ fontSize: 11 }} onClick={() => setQuery(s)}>{s}</button>)}</div>
          <button className="btn btn-primary" onClick={run} disabled={busy}><PlayIcon className="w-4 h-4" />{busy ? "Running…" : "Run (⌘⏎)"}</button>
        </div>
      </Panel>

      <Panel title={res ? res.total_count + " rows" : "Results"} bodyClass="overflow-auto" className="min-h-0">
        {!res ? <Empty icon={TableCellsIcon} title="No results yet" hint="Write a query and run it." /> : res.rows.length === 0 ? <Empty icon={TableCellsIcon} title="Query returned no rows" /> : (
          <table className="table"><thead><tr>{res.columns.map((c) => <th key={c}>{c}</th>)}</tr></thead>
            <tbody>{res.rows.map((row, i) => (
              <tr key={i}>{row.map((cell, j) => <td key={j} className="mono" style={{ maxWidth: 360 }}><div className="truncate">{cell === null ? "" : typeof cell === "object" ? JSON.stringify(cell) : String(cell)}</div></td>)}</tr>
            ))}</tbody></table>
        )}
      </Panel>
    </Page>
  );
}
