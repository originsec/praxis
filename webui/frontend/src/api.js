//
// Thin API layer over the bridge backend. Every call returns parsed JSON
// or throws an Error carrying the backend's { error } message.
//

import { useCallback, useEffect, useRef, useState } from "react";

export async function api(path, { method = "GET", body } = {}) {
  const res = await fetch("/api" + path, {
    method,
    headers: body !== undefined ? { "Content-Type": "application/json" } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  let data = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = text;
  }
  if (!res.ok) throw new Error((data && data.error) || res.statusText || "Request failed");
  return data;
}

//
// Live system state over the WebSocket. Reconnects with a short backoff and
// exposes a coarse connection status for the header indicator.
//

export function useLiveState() {
  const [state, setState] = useState(null);
  const [status, setStatus] = useState("connecting");
  const ref = useRef(null);

  useEffect(() => {
    let closed = false;
    let retry;
    function connect() {
      const proto = location.protocol === "https:" ? "wss" : "ws";
      const ws = new WebSocket(proto + "://" + location.host + "/ws");
      ref.current = ws;
      ws.onopen = () => setStatus("online");
      ws.onmessage = (ev) => {
        try {
          const msg = JSON.parse(ev.data);
          if (msg.type === "state") setState(msg.data);
        } catch {}
      };
      ws.onclose = () => {
        if (closed) return;
        setStatus("offline");
        retry = setTimeout(connect, 1500);
      };
      ws.onerror = () => ws.close();
    }
    connect();
    return () => {
      closed = true;
      clearTimeout(retry);
      ref.current && ref.current.close();
    };
  }, []);

  return { state, status };
}

//
// Poll an async loader on an interval, with manual refresh and loading /
// error flags. The loader identity is kept in a ref so callers can pass an
// inline function without re-subscribing every render.
//

export function usePolled(loader, intervalMs = 4000, deps = []) {
  const [data, setData] = useState(null);
  const [error, setError] = useState(null);
  const [loading, setLoading] = useState(true);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;

  const refresh = useCallback(async () => {
    try {
      const d = await loaderRef.current();
      setData(d);
      setError(null);
    } catch (e) {
      setError(e.message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let active = true;
    setLoading(true);
    refresh();
    const id = intervalMs ? setInterval(() => active && refresh(), intervalMs) : null;
    return () => {
      active = false;
      id && clearInterval(id);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);

  return { data, error, loading, refresh, setData };
}
