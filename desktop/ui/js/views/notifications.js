// Notifications page: task assignments, status changes, file-expiry warnings.

import { get, post, bus } from "../api.js";
import { h, clear, icon, fmtShort, fmtDateTime, toastError } from "../ui.js";
import { state, go, updateBadges } from "../app.js";

let listEl, items = [], unreadOnly = false;
const offs = [];

const KIND_ICON = { user_signup: "users", task_assigned: "tasks", task_visibility: "tasks", task_status: "tasks", task_updated: "tasks", file_expiry: "clip" };

export function mount(main) {
  listEl = h("div.scroll.grow");
  const toggle = h("button.chip", { onclick: () => { unreadOnly = !unreadOnly; toggle.classList.toggle("active", unreadOnly); load(); } }, "Unread only");
  main.append(h("div.page-head", h("h1.grow", "Notifications"), toggle,
    h("button.btn.sm", { onclick: readAll }, "Mark all as read")), h("div.pane-detail", { style: { background: "var(--surface)" } }, listEl));
  const f = () => load();
  bus.addEventListener("live:notification_new", f);
  offs.push(() => bus.removeEventListener("live:notification_new", f));
  load();
}

export function leave() {
  offs.splice(0).forEach((f) => f());
}

async function load() {
  try {
    items = await get(`/notifications?limit=100${unreadOnly ? "&unread_only=true" : ""}`);
    render();
  } catch (e) {
    toastError(e);
  }
}

function render() {
  clear(listEl, items.length ? items.map((n) => h("div.list-item", {
    class: n.read_at ? "" : "unread",
    style: { display: "flex", gap: "12px", alignItems: "flex-start", maxWidth: "900px" },
    onclick: () => open(n),
  },
    h("span.avatar", { style: { background: n.read_at ? "var(--surface-3)" : "var(--brand)", color: n.read_at ? "var(--text-muted)" : "#fff" } }, icon(KIND_ICON[n.kind] || "bell", 15)),
    h("div.grow", h("div.title", n.title), h("div.small.muted", n.body)),
    h("span.small.muted", { title: fmtDateTime(n.created_at) }, fmtShort(n.created_at)),
    n.read_at ? null : h("span.badge", { style: { minWidth: "10px", width: "10px", height: "10px", padding: 0 } })))
    : h("div.empty", h("div.big", "🔔"), unreadOnly ? "You're all caught up." : "No notifications yet."));
}

async function open(n) {
  if (!n.read_at) {
    n.read_at = Date.now();
    state.notifUnread = Math.max(0, state.notifUnread - 1);
    updateBadges();
    post(`/notifications/${n.id}/read`).catch(() => {});
  }
  if (n.data.task_id) go("tasks/" + n.data.task_id);
  else if (n.kind === "user_signup") go("users");
  else if (n.data.conversation_id) go("chats/" + n.data.conversation_id);
  else render();
}

async function readAll() {
  await post("/notifications/read-all").catch(toastError);
  state.notifUnread = 0;
  updateBadges();
  load();
}
