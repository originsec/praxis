# Web inventory

The local browser client displays node health and discovered agents from the Praxis service. It requires a running RabbitMQ broker and Praxis service. Connected nodes supply the inventory. See [Local development](../deployment/local.md) for the service setup.

From the repository root, build the CLI and start the inventory server with Node.js 20 or later.

```sh
cargo build -p praxis_cli
node web/inventory/server.mjs
```

Open <http://127.0.0.1:4317>. Set `PORT` to choose a different port or `PRAXIS_CLI` to use a different CLI binary with support for `node list --json`. The CLI uses its usual RabbitMQ connection settings. Stop the web server with Ctrl+C.

Use **Nodes** to inspect a machine and its last heartbeat, or **Agents** to compare availability and versions across machines. Search by machine, operating system or ID in either view, and by agent name or version in the Agents view. The health selector filters both views.

The visible page refreshes every 15 seconds. **Refresh** requests a new snapshot immediately. If a refresh fails, the page shows the last successful snapshot and its timestamp. Health labels describe the snapshot at that time.
