// Small DOM + formatting helpers shared by all screens.

/** h("div.cls#id", {attrs/on*}, ...children) — tiny element builder. */
export function h(tag, attrs, ...children) {
  const [name, ...rest] = tag.split(/(?=[.#])/);
  const el = document.createElement(name || "div");
  for (const part of rest) {
    if (part[0] === ".") el.classList.add(part.slice(1));
    else el.id = part.slice(1);
  }
  // A non-object second argument is the first child (including 0 and "").
  if (attrs != null && attrs !== false && (typeof attrs !== "object" || attrs instanceof Node || Array.isArray(attrs))) {
    children.unshift(attrs);
    attrs = null;
  }
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2).toLowerCase(), v);
    else if (k === "class") el.className += " " + v;
    else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
    else if (k === "html") el.innerHTML = v;
    else if (k in el && k !== "list" && k !== "type") el[k] = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  append(el, children);
  return el;
}

function append(el, children) {
  for (const c of children.flat(Infinity)) {
    if (c == null || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
}

export function clear(el, ...children) {
  el.replaceChildren();
  append(el, children);
  return el;
}

// ---------- toasts ----------
export function toast(message, type = "info") {
  const t = h("div.toast", { class: type }, message);
  document.getElementById("toasts").append(t);
  setTimeout(() => t.remove(), type === "error" ? 6000 : 3500);
}
export const toastError = (e) => toast(e?.message || String(e), "error");

// ---------- modal ----------
/** Opens a modal. `body` is a node; buttons: [{label, primary, danger, onClick(close) → false keeps it open}] */
export function modal(title, body, buttons = [], { width } = {}) {
  return new Promise((resolve) => {
    const close = (v) => { overlay.remove(); document.removeEventListener("keydown", onKey); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") close(null); };
    const foot = h("div.modal-foot");
    for (const b of buttons) {
      const btn = h("button.btn", { class: b.primary ? "primary" : b.danger ? "danger" : "" }, b.label);
      btn.onclick = async () => {
        if (!b.onClick) return close(b.value ?? null);
        btn.disabled = true;
        try {
          const r = await b.onClick(close);
          if (r !== false) close(r ?? b.value ?? true);
        } catch (e) {
          toastError(e);
        } finally {
          btn.disabled = false;
        }
      };
      foot.append(btn);
    }
    const box = h("div.modal", { style: width ? { width: width + "px" } : null },
      h("div.modal-head", h("h2.grow", title), h("button.btn.ghost.icon", { onclick: () => close(null), title: "Close" }, "✕")),
      h("div.modal-body", body),
      buttons.length ? foot : null);
    const overlay = h("div.overlay", { onmousedown: (e) => { if (e.target === overlay) close(null); } }, box);
    document.body.append(overlay);
    document.addEventListener("keydown", onKey);
    // Focus the first field — unless the user is already typing somewhere in the dialog.
    setTimeout(() => { if (!box.contains(document.activeElement)) box.querySelector("input:not([type=checkbox]),textarea,select")?.focus(); }, 30);
  });
}

export function confirmBox(title, text, okLabel = "OK", danger = false) {
  return modal(title, h("p", { style: { margin: 0 } }, text), [
    { label: "Cancel", value: false },
    { label: okLabel, primary: !danger, danger, value: true },
  ]).then((v) => v === true);
}

/** Small popup menu at the mouse/element position. items: [{label, onClick}] */
export function popupMenu(anchor, items) {
  document.querySelectorAll(".menu").forEach((m) => m.remove());
  const r = anchor.getBoundingClientRect();
  const menu = h("div.menu", { style: { top: r.bottom + 4 + "px", left: Math.min(r.left, innerWidth - 200) + "px" } },
    items.map((it) => h("button", { onclick: () => { menu.remove(); it.onClick(); } }, it.label)));
  document.body.append(menu);
  setTimeout(() => document.addEventListener("mousedown", function off(e) {
    if (!menu.contains(e.target)) { menu.remove(); document.removeEventListener("mousedown", off); }
  }), 0);
}

// ---------- formatting ----------
export function initials(name = "") {
  const p = name.trim().split(/\s+/);
  return ((p[0]?.[0] || "") + (p.length > 1 ? p[p.length - 1][0] : "")).toUpperCase() || "?";
}
const AVATAR_COLORS = ["#8a2a2b", "#6f3a3a", "#9a5544", "#7a4a5a", "#5d4a7a", "#3f6178", "#4a6e55", "#8a6a3a", "#6a5a52", "#5a5a5a"];
export function avatar(user, size = "") {
  let hash = 0;
  for (const c of user?.id || user?.full_name || "") hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  return h("span.avatar", { class: size, title: user?.full_name, style: { background: AVATAR_COLORS[hash % AVATAR_COLORS.length] } }, initials(user?.full_name));
}
export const person = (u) => h("span.person", avatar(u, "sm"), u.full_name);

export function fmtDateTime(ms) {
  return new Date(ms).toLocaleString(undefined, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
}
export function fmtTime(ms) {
  return new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}
export function fmtDay(ms) {
  const d = new Date(ms), today = new Date();
  const y = new Date(); y.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === y.toDateString()) return "Yesterday";
  return d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}
export function fmtShort(ms) {
  const d = new Date(ms);
  return d.toDateString() === new Date().toDateString() ? fmtTime(ms) : d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
/** "in 3 days", "2 hours ago" */
export function fmtRelative(ms) {
  const diff = ms - Date.now(), abs = Math.abs(diff);
  const units = [["day", 86400000], ["hour", 3600000], ["minute", 60000]];
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  for (const [u, size] of units) if (abs >= size || u === "minute") return rtf.format(Math.round(diff / size), u);
}
export function fmtSize(bytes) {
  if (bytes < 1024) return bytes + " B";
  if (bytes < 1048576) return (bytes / 1024).toFixed(0) + " KB";
  return (bytes / 1048576).toFixed(bytes < 10485760 ? 1 : 0) + " MB";
}
/** For <input type=datetime-local> */
export function toLocalInput(ms) {
  const d = new Date(ms - new Date(ms).getTimezoneOffset() * 60000);
  return d.toISOString().slice(0, 16);
}

export const STATUS_LABEL = { pending: "Pending", ongoing: "Ongoing", overdue: "Overdue", completed: "Completed" };
export const statusBadge = (s) => h("span.status", { class: s }, STATUS_LABEL[s] || s);
export const PRIORITY_LABEL = { low: "Low", normal: "Normal", high: "High", urgent: "Urgent" };
export const prioTag = (p) => h("span.prio", { class: p }, PRIORITY_LABEL[p]);
export const ROLE_LABEL = { super_admin: "Super Admin", admin: "Admin", manager: "Manager", member: "Member" };

export function debounce(fn, ms = 250) {
  let t;
  return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); };
}

// Inline SVG icons (stroke style).
const ICONS = {
  tasks: '<path d="M9 11l3 3 8-8"/><path d="M20 12v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11"/>',
  chat: '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>',
  bell: '<path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.7 21a2 2 0 0 1-3.4 0"/>',
  users: '<path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  report: '<path d="M3 3v18h18"/><path d="M7 15l4-4 3 3 5-6"/>',
  clip: '<path d="M21.4 11.1l-9.2 9.2a6 6 0 0 1-8.5-8.5l9.2-9.2a4 4 0 0 1 5.7 5.7l-9.2 9.2a2 2 0 0 1-2.8-2.8l8.5-8.5"/>',
  send: '<path d="M22 2L11 13"/><path d="M22 2l-7 20-4-9-9-4 20-7z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  more: '<circle cx="12" cy="5" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="12" cy="19" r="1"/>',
  moon: '<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/>',
  sun: '<circle cx="12" cy="12" r="5"/><path d="M12 1v2M12 21v2M4.2 4.2l1.4 1.4M18.4 18.4l1.4 1.4M1 12h2M21 12h2M4.2 19.8l1.4-1.4M18.4 5.6l1.4-1.4"/>',
  bellOff: '<path d="M13.7 21a2 2 0 0 1-3.4 0M18.6 13A17.9 17.9 0 0 1 18 8M6.3 6.3A5.9 5.9 0 0 0 6 8c0 7-3 9-3 9h14M18 8a6 6 0 0 0-9.3-5M1 1l22 22"/>',
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M7 10l5 5 5-5M12 15V3"/>',
  edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>',
  eye: '<path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/>',
  trash: '<path d="M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/>',
};
export function icon(name, size = 18) {
  const span = document.createElement("span");
  span.style.display = "inline-flex";
  span.innerHTML = `<svg viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${ICONS[name] || ""}</svg>`;
  return span;
}
