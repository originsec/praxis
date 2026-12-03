import http from "node:http";
import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";

const port = Number(process.env.PORT ?? 4317);
const authority = `127.0.0.1:${port}`;
const cli = process.env.PRAXIS_CLI ?? fileURLToPath(new URL("../../target/debug/praxis_cli", import.meta.url));
const run = promisify(execFile);
const assets = new Map([
  ["/", ["index.html", "text/html"]],
  ["/app.js", ["app.js", "text/javascript"]],
  ["/app.css", ["app.css", "text/css"]],
  ["/origin.svg", ["origin.svg", "image/svg+xml"]],
]);

const server = http.createServer(async (req, res) => {
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.setHeader("Content-Security-Policy", "default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'");
  if (req.headers.host !== authority || req.method !== "GET") {
    res.writeHead(403).end();
    return;
  }

  if (req.url === "/api/inventory") {
    const controller = new AbortController();
    res.once("close", () => controller.abort());
    try {
      const { stdout } = await run(cli, ["--timeout", "5", "node", "list", "--json"], {
        signal: controller.signal, timeout: 8500, maxBuffer: 8 * 1024 * 1024,
      });
      const nodes = JSON.parse(stdout);
      if (!Array.isArray(nodes)) throw new Error("Invalid inventory");
      res.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(nodes));
    } catch (error) {
      if (res.destroyed) return;
      const message = error.code === "ENOENT" ? "Build the Praxis CLI to load inventory." :
        "Inventory unavailable. Check that the Praxis service and RabbitMQ are running.";
      res.writeHead(503, { "Content-Type": "application/json" }).end(JSON.stringify({ message }));
    }
    return;
  }

  const asset = assets.get(req.url);
  if (!asset) return res.writeHead(404).end();
  try {
    const contents = await readFile(new URL(asset[0], import.meta.url));
    res.writeHead(200, { "Content-Type": asset[1] }).end(contents);
  } catch {
    res.writeHead(500).end();
  }
});
server.listen(port, "127.0.0.1", () => console.log(`Praxis inventory at http://${authority}`));
