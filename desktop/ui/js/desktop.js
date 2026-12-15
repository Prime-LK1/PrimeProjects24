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

/** Saves an attachment to the Downloads folder (desktop) or opens it (browser). */
export async function download(att) {
  if (att.expired) return toast(`"${att.file_name}" has expired and was deleted from the server`, "error");
  const url = `${session.server}/api/files/${att.id}?download=1`;
  if (!isDesktop) {
    window.open(`${url}&token=${encodeURIComponent(await freshToken())}`, "_blank");
    return;
  }
  toast(`Downloading ${att.file_name} (${fmtSize(att.size_bytes)})…`);
  try {
    const path = await invoke("download_file", { url, token: await freshToken(), fileName: att.file_name });
    const t = h("div.toast", h("div", `Saved to Downloads: ${att.file_name}`),
      h("div.row", { style: { marginTop: "6px" } },
        h("button.btn.sm", { onclick: () => { invoke("open_file", { path }); t.remove(); } }, "Open"),
        h("button.btn.sm", { onclick: () => { invoke("show_in_folder", { path }); t.remove(); } }, "Show in folder")));
    document.getElementById("toasts").append(t);
    setTimeout(() => t.remove(), 9000);
  } catch (e) {
    toastError(e);
  }
}

/** Saves any server download (e.g. a report export) to Downloads (desktop) or opens it (browser). */
export async function downloadUrl(path, fileName) {
  const url = `${session.server}/api${path}`;
  if (!isDesktop) {
    window.open(`${url}${url.includes("?") ? "&" : "?"}token=${encodeURIComponent(await freshToken())}`, "_blank");
    return;
  }
  try {
    const saved = await invoke("download_file", { url, token: await freshToken(), fileName });
    const t = h("div.toast", h("div", `Saved to Downloads: ${fileName}`),
      h("div.row", { style: { marginTop: "6px" } },
        h("button.btn.sm", { onclick: () => { invoke("open_file", { path: saved }); t.remove(); } }, "Open"),
        h("button.btn.sm", { onclick: () => { invoke("show_in_folder", { path: saved }); t.remove(); } }, "Show in folder")));
    document.getElementById("toasts").append(t);
    setTimeout(() => t.remove(), 9000);
  } catch (e) {
    toastError(e);
  }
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

