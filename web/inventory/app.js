const byId = (id) => document.getElementById(id);
const element = (tag, text, className) => {
  const node = document.createElement(tag);
  node.textContent = text;
  if (className) node.className = className;
  return node;
};

let inventory = null;
let sampledAt = 0;
let view = "Nodes";
let available = false;
let loading = false;
let selectedId = null;

function status(node) {
  const age = (sampledAt - Date.parse(node.updated)) / 1000;
  if (age < 60) return "Active";
  if (age < 120) return "Warning";
  return "Inactive";
}

function showDetails(node) {
  selectedId = node.id;
  byId("name").textContent = node.name || node.id;
  const fields = [
    ["Node ID", node.id], ["Platform", node.os], ["Health at refresh", status(node)],
    ["Last heartbeat", new Date(node.updated).toLocaleString()],
  ];
  byId("properties").replaceChildren(...fields.flatMap(([key, value]) => [
    element("dt", key), element("dd", value),
  ]));
  const agents = node.agents.map((agent) =>
    element("li", [agent.name, agent.version, agent.available ? null : "(unavailable)"].filter(Boolean).join(" "))
  );
  byId("agentList").replaceChildren(...(agents.length ? agents : [element("li", "No agents discovered.")]));
  if (!byId("details").open) byId("details").showModal();
}

function render() {
  const nodes = inventory ?? [];
  const term = byId("filter").value.trim().toLowerCase();
  const health = byId("health").value;
  const nodeView = view === "Nodes";
  const titles = nodeView ? ["Node", "Operating system", "Agents", "Health"] :
    ["Agent", "Version", "Availability", "Node"];
  const header = document.createElement("tr");
  header.append(...titles.map((title) => element("th", title)));
  byId("columns").replaceChildren(header);
  byId("nodesTab").setAttribute("aria-pressed", String(nodeView));
  byId("agentsTab").setAttribute("aria-pressed", String(!nodeView));
  const rows = [];
  for (const node of nodes) {
    const label = status(node);
    if (health !== "All statuses" && label !== health) continue;
    for (const agent of nodeView ? [null] : node.agents) {
      const searchable = [node.id, node.name, node.os, agent?.name, agent?.short_name, agent?.version];
      if (!searchable.some((value) => value?.toLowerCase().includes(term))) continue;
      const link = element("button", node.name || node.id, "link");
      link.onclick = () => showDetails(node);
      const row = document.createElement("tr");
      const cells = nodeView ? [link, node.os, String(node.agents.length), element("span", label, "status " + label)] :
        [agent.name, agent.version || "—", agent.available ? "Available" : "Unavailable", link];
      for (const value of cells) {
        const cell = document.createElement("td");
        cell.append(value);
        row.append(cell);
      }
      rows.push(row);
    }
  }
  byId("rows").replaceChildren(...rows);
  byId("empty").hidden = rows.length > 0;
  byId("empty").textContent = inventory === null ? (loading ? "Loading inventory…" : "Waiting for the Praxis service") :
    term || health !== "All statuses" ? "No matches for these filters." : nodeView ? "No nodes connected." : "No agents discovered.";
  byId("count").textContent = inventory === null ? "Awaiting inventory" : rows.length + (rows.length === 1 ? " result" : " results");
  byId("total").textContent = inventory?.length ?? "—";
  byId("active").textContent = inventory ? nodes.filter((node) => status(node) === "Active").length : "—";
  byId("agents").textContent = inventory ? nodes.reduce((sum, node) => sum + node.agents.length, 0) : "—";
  byId("sync").textContent = sampledAt ? (available ? "Updated " : "Last successful update ") + new Date(sampledAt).toLocaleTimeString() : "Waiting for first update";
}

async function refresh() {
  if (loading) return;
  loading = true;
  byId("refresh").disabled = true;
  try {
    const response = await fetch("/api/inventory");
    const data = await response.json();
    if (!response.ok) throw new Error(data.message);
    inventory = data;
    sampledAt = Date.now();
    available = true;
    byId("error").textContent = "";
    if (byId("details").open) {
      const selected = data.find((node) => node.id === selectedId);
      if (selected) showDetails(selected);
      else byId("details").close();
    }
  } catch (error) {
    available = false;
    byId("error").textContent = error.message;
  } finally {
    loading = false;
    byId("refresh").disabled = false;
    byId("connection").textContent = available ? "Service connected" : "Service unavailable";
    byId("connection").parentElement.classList.toggle("online", available);
    render();
  }
}

for (const tab of ["Nodes", "Agents"]) {
  byId(tab.toLowerCase() + "Tab").onclick = () => { view = tab; render(); };
}
byId("close").onclick = () => byId("details").close();
byId("filter").oninput = render;
byId("health").onchange = render;
byId("refresh").onclick = refresh;
document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });
setInterval(() => { if (!document.hidden) refresh(); }, 15000);
refresh();
render();
