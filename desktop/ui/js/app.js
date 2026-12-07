// App shell: sign-in gate, navigation, routing, shared state and live events.

import { session, on, emit, get, loadMe, logout, clearSession } from "./api.js";
import { h, clear, icon, avatar, ROLE_LABEL, debounce, toastError } from "./ui.js";
import { startLive, stopLive } from "./live.js";
import { notify, setUnread, windowFocused, showWindow } from "./desktop.js";
import { renderAuth } from "./views/auth.js";
import * as tasksView from "./views/tasks.js";
import * as chatsView from "./views/chats.js";
import * as notificationsView from "./views/notifications.js";
import * as usersView from "./views/users.js";
import * as settingsView from "./views/settings.js";
import * as reportsView from "./views/reports.js";
import { applyTheme } from "./views/settings.js";

// ---------- shared state ----------
export const state = {
  users: [],             // directory
  usersById: new Map(),
  convs: [],             // conversation summaries
  notifUnread: 0,
  openConversation: null, // conversation currently on screen (no notification for it)
  config: { members_can_create_tasks: false },
};

const RANK = { super_admin: 4, admin: 3, manager: 2, member: 1 };
export const can = {
  manageUsers: () => RANK[session.user.role] >= 3,
  seeAllTasks: () => RANK[session.user.role] >= 3,
  createTasks: () => !!session.user.can_create_tasks,
  assignRole: (r) => session.user.role === "super_admin" || (session.user.role === "admin" && r !== "super_admin"),
  modifyUser: (target) => session.user.role === "super_admin" || (RANK[session.user.role] >= 3 && RANK[target] < RANK[session.user.role]),
  resetPassword: (target) => session.user.role === "super_admin" || (RANK[session.user.role] >= 2 && RANK[target] < RANK[session.user.role]),
  viewUsers: () => RANK[session.user.role] >= 2,
  reports: () => RANK[session.user.role] >= (RANK[state.config.report_min_role] || 2),
};
export const isMe = (id) => id === session.user?.id;

export async function loadUsers() {
  state.users = await get("/users");
  state.usersById = new Map(state.users.map((u) => [u.id, u]));
  return state.users;
}
export const activeUsers = () => state.users.filter((u) => u.is_active);

export async function loadConvs() {
  state.convs = await get("/conversations");
  updateBadges();
  emit("convs-changed");
  return state.convs;
}
const loadConvsSoon = debounce(() => loadConvs().catch(() => {}), 300);

export async function loadNotifCount() {
  state.notifUnread = (await get("/notifications/unread-count")).unread;
  updateBadges();
}

export function updateBadges() {
  const chats = state.convs.filter((c) => !c.muted).reduce((n, c) => n + c.unread_count, 0);
  setBadge("chats", chats);
  setBadge("notifications", state.notifUnread);
  setUnread(chats + state.notifUnread);
}
function setBadge(route, n) {
  const el = document.querySelector(`.nav a[data-route="${route}"] .badge`);
  if (el) { el.textContent = n > 99 ? "99+" : n; el.classList.toggle("hidden", !n); }
}

// ---------- routing ----------
const ROUTES = {
  tasks: { view: tasksView, label: "Tasks", icon: "tasks" },
  chats: { view: chatsView, label: "Chats", icon: "chat" },
  notifications: { view: notificationsView, label: "Notifications", icon: "bell" },
  users: { view: usersView, label: "Users", icon: "users", show: () => can.viewUsers() },
  reports: { view: reportsView, label: "Reports", icon: "report", show: () => can.reports() },
  settings: { view: settingsView, label: "Settings", icon: "settings" },
};
let current = null;
export const go = (path) => { location.hash = "#/" + path; };

function route() {
  if (!session.user) return;
  const [name = "tasks", ...params] = location.hash.replace(/^#\/?/, "").split("/");
  const r = ROUTES[name] && (!ROUTES[name].show || ROUTES[name].show()) ? name : "tasks";
  document.querySelectorAll(".nav a.item").forEach((a) => a.classList.toggle("active", a.dataset.route === r));
  const main = document.querySelector(".main");
  if (current?.name !== r) {
    current?.view.leave?.();
    state.openConversation = null;
    clear(main);
    current = { name: r, view: ROUTES[r].view };
    current.view.mount(main, params);
  } else {
    current.view.update?.(params);
  }
}
window.addEventListener("hashchange", route);

// ---------- shell ----------
function renderShell() {
  const u = session.user;
  const nav = h("nav.nav",
    h("img.logo", { src: "img/logo.png", alt: "PELa" }),
    Object.entries(ROUTES).filter(([, r]) => !r.show || r.show()).map(([key, r]) =>
      h("a.item", { href: "#/" + key, "data-route": key }, icon(r.icon), r.label, h("span.badge.hidden", "0"))),
    h("div.spacer"),
    h("div.me", avatar(u), h("div.grow", h("div.name.ellipsis", u.full_name), h("div.role", ROLE_LABEL[u.role])),
      themeButton()));
  clear(document.getElementById("app"), h("div.shell", nav, h("main.main")));
}

function themeButton() {
  const dark = () => document.documentElement.dataset.theme === "dark";
  const btn = h("button.btn.ghost.icon", { title: "Switch light / dark", style: { color: "#fff" } }, icon(dark() ? "sun" : "moon"));
  btn.onclick = () => { applyTheme(dark() ? "light" : "dark"); clear(btn, icon(dark() ? "sun" : "moon")); };
  return btn;
}

async function startApp() {
  state.config = await get("/config").catch(() => state.config);
  renderShell();
  current = null;
  await Promise.all([loadUsers(), loadConvs(), loadNotifCount()]).catch(toastError);
  startLive();
  route();
}

export async function signOut() {
  stopLive();
  await logout();
  location.hash = "";
  boot();
}

async function boot() {
  current = null;
  if (session.auth) {
    try {
      await loadMe();
      if (!session.user.must_change_password) return startApp();
    } catch (e) {
      if (e.status === 0) {
        // Server unreachable: show a retry screen instead of signing out.
        return clear(document.getElementById("app"), h("div.auth", h("div.auth-card",
          h("img.logo", { src: "img/logo.png" }), h("p.title", e.message),
          h("button.btn.primary", { onclick: boot }, "Try again"),
          h("button.link", { onclick: () => { clearSession(); boot(); } }, "Sign in to a different server"))));
      }
      clearSession();
    }
  }
  stopLive();
  renderAuth(document.getElementById("app"), startApp);
}

// ---------- live events → state + desktop notifications ----------
on("signed-out", () => { stopLive(); boot(); });

on("live:message_new", ({ message, muted }) => {
  const c = state.convs.find((x) => x.id === message.conversation_id);
  if (c && message.sender && !isMe(message.sender.id) && state.openConversation !== c.id) c.unread_count++;
  loadConvsSoon();
  if (isMe(message.sender?.id) || muted || message.kind === "system") return;
  if (state.openConversation === message.conversation_id && windowFocused()) return;
  const where = c && c.kind !== "direct" ? ` · ${c.name}` : "";
  const body = message.body || `📎 ${message.attachments.map((a) => a.file_name).join(", ")}`;
  notify(`${message.sender?.full_name || "New message"}${where}`, body, () => { showWindow(); go("chats/" + message.conversation_id); });
});
on("live:conversation_updated", loadConvsSoon);
// An administrator changed my role or permissions: reload my profile and redraw.
on("live:account_updated", async () => {
  try {
    await loadMe();
    const hash = location.hash;
    current?.view.leave?.();
    renderShell();
    current = null;
    updateBadges();
    location.hash = hash;
    route();
  } catch { /* signed out elsewhere */ }
});
on("live:conversation_removed", loadConvsSoon);
on("live:notification_new", ({ notification: n }) => {
  state.notifUnread++;
  updateBadges();
  notify(n.title, n.body, () => { showWindow(); if (n.data.task_id) go("tasks/" + n.data.task_id); else if (n.kind === "user_signup") go("users"); });
});
on("live:status", ({ online }) => {
  document.body.classList.toggle("offline", !online);
  if (online) { loadConvsSoon(); loadNotifCount().catch(() => {}); }
});

boot();
