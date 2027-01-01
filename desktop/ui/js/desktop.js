// Bridge to the Tauri shell (tray, notifications, downloads). Falls back to
// browser behaviour when the UI is opened in a normal browser (e.g. for testing).

import { session, freshToken } from "./api.js";
import { h, toast, toastError, fmtSize } from "./ui.js";

const T = window.__TAURI__;
export const isDesktop = !!T;
const invoke = (cmd, args) => T.core.invoke(cmd, args);

const K_NOTIFY = "pp24.notify";
export const prefs = {
  get notifications() { return localStorage.getItem(K_NOTIFY) !== "off"; },
  set notifications(v) { localStorage.setItem(K_NOTIFY, v ? "on" : "off"); },
};

let permission = null;
async function canNotify() {
  if (!prefs.notifications) return false;
  if (permission !== null) return permission;
  if (isDesktop) {
    const n = T.notification;
    permission = (await n.isPermissionGranted()) || (await n.requestPermission()) === "granted";
  } else if ("Notification" in window) {
    permission = Notification.permission === "granted" || (await Notification.requestPermission()) === "granted";
  } else {
    permission = false;
  }
  return permission;
}

/** Native desktop notification (Windows toast / Ubuntu notification). */
export async function notify(title, body, onClick) {
  try {
    if (isDesktop) invoke("request_attention").catch(() => {});
    if (!(await canNotify())) return;
    if (isDesktop) {
      T.notification.sendNotification({ title, body: body?.slice(0, 240) });
    } else {
      const n = new Notification(title, { body, icon: "img/icon.png" });
      n.onclick = () => { window.focus(); onClick?.(); n.close(); };
    }
  } catch (e) {
    console.warn("notification failed", e);
  }
}

export const windowFocused = () => document.hasFocus() && document.visibilityState === "visible";

export function setUnread(count) {
  if (isDesktop) invoke("set_unread", { count }).catch(() => {});
  else document.title = count ? `(${count}) PrimeProjects24` : "PrimeProjects24";
}

/** Start with the computer. On by default; the app re-registers itself on every launch. */
export async function autostart(enable) {
  if (!isDesktop) return false;
  if (enable === undefined) return invoke("get_autostart");
  return invoke("set_autostart", { enabled: !!enable });
}

// ---------- downloads with progress ----------
// Each running download shows a toast with a progress bar and Cancel, and any file card
// on screen for the same attachment (.file[data-att="…"]) shows a bar too.

const running = new Map();   // key → {received, total, cancel()}
let seq = 0;

const pct = (d) => (d.total > 0 ? Math.min(100, Math.floor((d.received / d.total) * 100)) : null);
const progressText = (d) => d.total > 0
  ? `${fmtSize(d.received)} of ${fmtSize(d.total)} · ${pct(d)}%`
  : `${fmtSize(d.received)} downloaded`;

/** Draws (or removes) the progress bar on every file card for this attachment. Safe to call any time. */
export function paintDownload(key) {
  const d = running.get(key);
  document.querySelectorAll(`[data-att="${CSS.escape(key)}"]`).forEach((card) => {
    // file cards keep the bar inside .grow; picture messages have no .grow, so it sits directly in the card
    let box = card.querySelector(":scope > .grow > .dl, :scope > .dl");
    if (!d) { box?.remove(); card.classList.remove("downloading"); return; }
    card.classList.add("downloading");
    if (!box) {
      box = h("div.dl", h("div.progress", h("div")), h("div.dl-text"));
      (card.querySelector(":scope > .grow") || card).append(box);
    }
    const p = pct(d);
    box.querySelector(".progress").classList.toggle("indeterminate", p === null);
    box.querySelector(".progress > div").style.width = (p ?? 30) + "%";
    box.querySelector(".dl-text").textContent = progressText(d);
  });
}
export const isDownloading = (key) => running.has(key);

/** Runs one download: progress toast + bars, Cancel, then Open / Show in folder. */
async function runDownload({ key, url, fileName, size = 0 }) {
  if (running.has(key)) return toast(`"${fileName}" is already downloading`);
  const d = { received: 0, total: size, cancelled: false, cancel: () => {} };
  running.set(key, d);
  const bar = h("div");
  const line = h("div.small.dl-text", "Starting…");
  const cancelBtn = h("button.btn.sm", { onclick: () => { d.cancelled = true; d.cancel(); } }, "Cancel");
  const t = h("div.toast.download", { "data-dl": key },
    h("div.ellipsis", { title: fileName }, "Downloading ", h("b", fileName)),
    h("div.progress", bar), h("div.row", line, h("span.grow"), cancelBtn));
  document.getElementById("toasts").append(t);
  const update = (received, total) => {
    d.received = received;
    if (total) d.total = total;
    const p = pct(d);
    t.querySelector(".progress").classList.toggle("indeterminate", p === null);
    bar.style.width = (p ?? 30) + "%";
    line.textContent = progressText(d);
    paintDownload(key);
  };
  paintDownload(key);
  try {
    let savedPath = null;
    if (isDesktop) {
      const id = `dl-${Date.now()}-${++seq}`;
      d.cancel = () => invoke("cancel_download", { id }).catch(() => {});
      const ch = new T.core.Channel();
      ch.onmessage = (p) => update(p.received, p.total);
      savedPath = await invoke("download_file", { url, token: await freshToken(), fileName, id, onProgress: ch });
    } else {
      // browser (testing): stream with fetch so we can count bytes, then hand the file to the browser
      const ctl = new AbortController();
      d.cancel = () => ctl.abort();
      const r = await fetch(url, { headers: { Authorization: `Bearer ${await freshToken()}` }, signal: ctl.signal });
      if (!r.ok) throw new Error((await r.json().catch(() => ({}))).message || `Download failed (${r.status})`);
      const total = Number(r.headers.get("content-length")) || d.total;
      const reader = r.body.getReader();
      const parts = [];
      let got = 0, last = 0;
      update(0, total);
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        parts.push(value);
        got += value.length;
        if (performance.now() - last > 100) { last = performance.now(); update(got, total); }
      }
      update(got, total || got);
      const a = h("a", { href: URL.createObjectURL(new Blob(parts)), download: fileName });
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
    }
    t.remove();
    const done = h("div.toast", { "data-dl-done": key }, h("div", savedPath ? `Saved to Downloads: ${fileName}` : `Downloaded ${fileName}`),
      savedPath ? h("div.row", { style: { marginTop: "6px" } },
        h("button.btn.sm", { onclick: () => { invoke("open_file", { path: savedPath }); done.remove(); } }, "Open"),
        h("button.btn.sm", { onclick: () => { invoke("show_in_folder", { path: savedPath }); done.remove(); } }, "Show in folder")) : null);
    document.getElementById("toasts").append(done);
    setTimeout(() => done.remove(), 9000);
  } catch (e) {
    t.remove();
    if (d.cancelled || e?.name === "AbortError" || e === "cancelled") toast(`Download of "${fileName}" cancelled`);
    else toastError(e);
  } finally {
    running.delete(key);
    paintDownload(key);
  }
}

/** Saves an attachment to the Downloads folder (desktop) or the browser's downloads. */
export function download(att) {
  if (att.expired) return toast(`"${att.file_name}" has expired and was deleted from the server`, "error");
  return runDownload({ key: att.id, url: `${session.server}/api/files/${att.id}?download=1`, fileName: att.file_name, size: att.size_bytes });
}

/** Saves any server download (e.g. a report export) the same way. */
export function downloadUrl(path, fileName) {
  return runDownload({ key: "url:" + path, url: `${session.server}/api${path}`, fileName });
}

/** Opens a web page in the user's normal browser. */
export function openLink(url) {
  if (isDesktop && T.opener?.openUrl) T.opener.openUrl(url).catch(() => window.open(url, "_blank"));
  else window.open(url, "_blank");
}

export function showWindow() {
  if (isDesktop) invoke("show_window").catch(() => {});
  else window.focus();
}

