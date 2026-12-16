// App shell: sign-in gate, navigation, routing, shared state and live events.

import { session, on, emit, get, post, loadMe, logout, clearSession, freshToken } from "./api.js";
import { plainMentions } from "./views/mentions.js";
import { h, clear, icon, avatar, ROLE_LABEL, debounce, toastError, configureAvatars, refreshAvatars, modal } from "./ui.js";
import { startLive, stopLive } from "./live.js";
import { notify, setUnread, windowFocused, showWindow, openLink } from "./desktop.js";
import { APP_BUILD } from "./config.js";
// This build's number ("pp24.devBuild" is only for automated tests).
const BUILD = APP_BUILD || Number(localStorage.getItem("pp24.devBuild") || 0);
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
  refreshAvatars();
  return state.users;
}

// Profile pictures: versions come from the user list; pictures are fetched with my sign-in token.
configureAvatars(
  (id) => (session.user?.id === id ? session.user.avatar_version : state.usersById.get(id)?.avatar_version) || null,
  async (id, v) => {
    const r = await fetch(`${session.server}/api/users/${id}/avatar?v=${v}`, { headers: { Authorization: "Bearer " + await freshToken() } });
    return r.ok ? r.blob() : null;
  },
);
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
    h("div.update-slot"),
    h("div.me", avatar(u), h("div.grow", h("div.name.ellipsis", u.full_name), h("div.role", ROLE_LABEL[u.role])),
      themeButton()));
  clear(document.getElementById("app"), h("div.shell", nav, h("main.main")));
  renderUpdateBox();
}

// ---------- "a new version is available" ----------
// The GitHub build reports each release to the server; compare with this build's number.
async function checkUpdate() {
  if (!BUILD) return; // development build
  try { showUpdate(await get("/app-version")); } catch { /* offline */ }
}
function showUpdate(r) {
  if (!BUILD || !r || !r.build || r.build <= BUILD) return;
  state.update = r;
  renderUpdateBox();
  if (localStorage.getItem("pp24.updateNotified") !== String(r.build)) {
    localStorage.setItem("pp24.updateNotified", String(r.build));
    notify(`PrimeProjects24 ${r.version} is available`, "Click to download the new version.", () => openLink(r.download_url));
  }
}
function renderUpdateBox() {
  const slot = document.querySelector(".nav .update-slot");
  if (!slot) return;
  const u = state.update;
  clear(slot, u ? h("button.update-box", { title: u.download_url, onclick: () => openLink(u.download_url) },
    icon("download"), h("div", h("div.b", "Update available"), h("div.sub", `Version ${u.version} — click to download`))) : null);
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
  checkUpdate();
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
          h("button.btn.primary", { onclick: boot }, "Try again"))));
      }
      clearSession();
    }
  }
  stopLive();
  renderAuth(document.getElementById("app"), startApp);
}

/** Profile card for a person: picture, name, role, email; "Message" opens a direct chat. */
export function showProfile(uid, fallbackName = "") {
  const u = isMe(uid) ? { ...state.usersById.get(uid), ...session.user } : state.usersById.get(uid);
  if (!u) {
    return modal(fallbackName || "Profile", h("div.muted", "This person is no longer in the user list."), [{ label: "Close" }], { width: 360 });
  }
  const row = (k, v) => h("div.row", { style: { gap: "10px" } }, h("span.small.muted", { style: { width: "70px" } }, k), h("span.grow", v));
  const buttons = [{ label: "Close" }];
  if (!isMe(uid) && u.is_active !== false) {
    buttons.push({ label: "Message", primary: true, onClick: async () => {
      const c = await post("/conversations/direct", { user_id: uid });
      go("chats/" + c.id);
    } });
  }
  return modal("Profile", h("div.profile-card",
    avatar(u, "xxl"),
    h("h2", u.full_name, isMe(uid) ? h("span.muted.small", " (you)") : null),
    h("div.role-pill", ROLE_LABEL[u.role] || u.role),
    h("div.col", { style: { gap: "6px", alignSelf: "stretch", marginTop: "8px" } },
      row("Email", h("a", { href: "mailto:" + u.email }, u.email)),
      u.is_active === false ? row("Status", "Deactivated") : null,
      u.last_login_at ? row("Last seen", new Date(u.last_login_at).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })) : null)),
    buttons, { width: 380 });
}
// A file dropped anywhere outside a chat must not replace the app with that file.
for (const ev of ["dragover", "drop"]) {
  window.addEventListener(ev, (e) => { if ([...(e.dataTransfer?.types || [])].includes("Files")) e.preventDefault(); });
}

// @mentions and any name/picture marked .profile-link open the profile card.
document.addEventListener("click", (e) => {
  const m = e.target.closest?.("a.mention, .profile-link");
  if (!m?.dataset.uid) return;
  e.preventDefault();
  e.stopPropagation();
  showProfile(m.dataset.uid, m.classList.contains("mention") ? m.textContent.replace(/^@/, "") : m.textContent);
}, true);

// Links in messages and descriptions open in the user's browser, never inside the app.
document.addEventListener("click", (e) => {
  const a = e.target.closest?.("a.ext-link");
  if (!a) return;
  e.preventDefault();
  e.stopPropagation();
  openLink(a.href);
}, true);

// ---------- live events → state + desktop notifications ----------
on("signed-out", () => { stopLive(); boot(); });

on("live:message_new", ({ message, muted }) => {
  const c = state.convs.find((x) => x.id === message.conversation_id);
  if (c && message.sender && !isMe(message.sender.id) && state.openConversation !== c.id) c.unread_count++;
  loadConvsSoon();
  if (isMe(message.sender?.id) || muted || message.kind === "system") return;
  if (state.openConversation === message.conversation_id && windowFocused()) return;
  const where = c && c.kind !== "direct" ? ` · ${c.name}` : "";
  const body = plainMentions(message.body) || `📎 ${message.attachments.map((a) => a.file_name).join(", ")}`;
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
// Someone joined or a user changed: refresh the list used by the pickers and the Users page.
let usersTimer = null;
function loadUsersSoon() {
  clearTimeout(usersTimer);
  usersTimer = setTimeout(async () => {
    try {
      await loadUsers();
      if ((location.hash || "").startsWith("#users")) route();
    } catch { /* offline or signed out */ }
  }, 300);
}
on("live:users_changed", loadUsersSoon);
on("live:app_update", showUpdate);
// someone came online / went offline: keep the user list current, chat headers redraw
on("live:presence", ({ user_id, online, last_seen_at }) => {
  const u = state.usersById.get(user_id);
  if (u) { u.online = online; if (last_seen_at) u.last_seen_at = last_seen_at; }
  emit("presence", { user_id });
});
on("live:notification_new", ({ notification: n }) => {
  state.notifUnread++;
  updateBadges();
  notify(n.title, n.body, () => { showWindow(); if (n.data.task_id) go("tasks/" + n.data.task_id); else if (n.kind === "user_signup") go("users"); });
});
on("live:status", ({ online }) => {
  document.body.classList.toggle("offline", !online);
  if (online) { loadConvsSoon(); loadUsersSoon(); checkUpdate(); loadNotifCount().catch(() => {}); }
});

boot();
