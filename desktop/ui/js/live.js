// Real-time connection to the server (WebSocket) with automatic reconnect.
// Every server event is re-emitted on the bus as "live:<type>".

import { session, freshToken, emit } from "./api.js";

let ws = null, stopped = true, retry = 0, timer = null;

export function startLive() {
  stopped = false;
  connect();
}

export function stopLive() {
  stopped = true;
  clearTimeout(timer);
  ws?.close();
  ws = null;
}

export function sendLive(obj) {
  if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify(obj));
}

async function connect() {
  if (stopped) return;
  let token;
  try {
    token = await freshToken();
  } catch {
    return schedule();
  }
  const url = session.server.replace(/^http/, "ws") + "/api/ws?token=" + encodeURIComponent(token);
  ws = new WebSocket(url);
  ws.onopen = () => { retry = 0; emit("live:status", { online: true }); };
  ws.onmessage = (e) => {
    try {
      const ev = JSON.parse(e.data);
      emit("live:" + ev.type, ev);
    } catch { /* ignore */ }
  };
  ws.onclose = () => { emit("live:status", { online: false }); schedule(); };
  ws.onerror = () => ws?.close();
}

function schedule() {
  if (stopped) return;
  clearTimeout(timer);
  const delay = Math.min(30_000, 1000 * 2 ** retry++);
  timer = setTimeout(connect, delay);
}

// Keep-alive ping from the app side as well (detects dead connections after sleep).
setInterval(() => sendLive({ type: "ping" }), 25_000);
// Wake from sleep / network back → reconnect right away.
window.addEventListener("online", () => { if (!stopped && ws?.readyState !== WebSocket.OPEN) { retry = 0; connect(); } });
