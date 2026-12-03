import { useEffect, useRef } from "react";
import { Terminal as Xterm } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { api } from "../api.js";

//
// Interactive node terminal. Creates a PTY on the node via the bridge, then
// pipes raw bytes both ways over a dedicated WebSocket. Input is sent as
// {kind:"input"}; viewport changes as {kind:"resize"}.
//

export default function NodeTerminal({ nodeId }) {
  const hostRef = useRef(null);
  const termRef = useRef(null);
  const wsRef = useRef(null);

  useEffect(() => {
    const term = new Xterm({
      fontSize: 12,
      fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace",
      theme: {
        background: "#171411", foreground: "#f1eae0", cursor: "#a4c582",
        selectionBackground: "rgba(164,197,130,0.3)",
      },
      cursorBlink: true,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(hostRef.current);
    try { fit.fit(); } catch {}
    termRef.current = term;

    let closed = false;
    const enc = new TextEncoder();

    async function start() {
      try { await api("/nodes/" + nodeId + "/terminal", { method: "POST" }); } catch (e) { term.writeln("\x1b[31mFailed to create terminal: " + e.message + "\x1b[0m"); return; }
      const proto = location.protocol === "https:" ? "wss" : "ws";
      const ws = new WebSocket(proto + "://" + location.host + "/ws/terminal/" + nodeId);
      wsRef.current = ws;
      ws.onopen = () => {
        const { rows, cols } = term;
        ws.send(JSON.stringify({ kind: "resize", rows, cols }));
      };
      ws.onmessage = (ev) => {
        try {
          const msg = JSON.parse(ev.data);
          if (msg.data) {
            const bytes = Uint8Array.from(atob(msg.data), (c) => c.charCodeAt(0));
            term.write(bytes);
          }
        } catch {}
      };
      ws.onclose = () => { if (!closed) term.writeln("\r\n\x1b[90m[disconnected]\x1b[0m"); };
    }
    start();

    const onData = term.onData((d) => {
      if (wsRef.current && wsRef.current.readyState === 1) wsRef.current.send(JSON.stringify({ kind: "input", data: d }));
    });
    const onResize = term.onResize(({ rows, cols }) => {
      if (wsRef.current && wsRef.current.readyState === 1) wsRef.current.send(JSON.stringify({ kind: "resize", rows, cols }));
    });
    const ro = new ResizeObserver(() => { try { fit.fit(); } catch {} });
    ro.observe(hostRef.current);

    return () => {
      closed = true;
      onData.dispose(); onResize.dispose(); ro.disconnect();
      wsRef.current && wsRef.current.close();
      term.dispose();
    };
  }, [nodeId]);

  return <div ref={hostRef} style={{ height: "100%", width: "100%", background: "#171411", borderRadius: 8, padding: 8, overflow: "hidden" }} />;
}
