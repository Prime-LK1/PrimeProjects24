// Chats page: conversation list (main, groups, direct, tasks) + open conversation.

import { plainMentions } from "./mentions.js";
import { on, post, bus } from "../api.js";
import { h, clear, icon, avatar, fmtShort, modal, popupMenu, toastError } from "../ui.js";
import { state, isMe, go, loadConvs, activeUsers } from "../app.js";
import { chatPanel } from "./chatpanel.js";
import { userPicker } from "./picker.js";

let root, listEl, detailEl, search, panel = null, openId = null, filter = "all";
const offs = [];

export function mount(main, params) {
  search = h("input.input", { placeholder: "Search chats…", oninput: renderList });
  listEl = h("div.scroll.grow");
  detailEl = h("div.pane-detail");
  const newBtn = h("button.btn.primary.sm", icon("plus", 16), "New");
  newBtn.onclick = () => popupMenu(newBtn, [
    { label: "New direct chat", onClick: newDirect },
    { label: "New group chat", onClick: newGroup },
  ]);
  const chips = h("div.chips", ["all", "direct", "group", "task"].map((f) =>
    h("button.chip", { class: f === filter ? "active" : "", onclick: (e) => { filter = f; chips.querySelectorAll(".chip").forEach((c) => c.classList.remove("active")); e.target.classList.add("active"); renderList(); } },
      { all: "All", direct: "Direct", group: "Groups", task: "Tasks" }[f])));
  root = h("div.split",
    h("div.pane-list",
      h("div.col", { style: { padding: "14px 14px 10px", gap: "10px", borderBottom: "1px solid var(--border)" } },
        h("div.row", h("h1.grow", "Chats"), newBtn), search, chips),
      listEl),
    detailEl);
  main.append(root);
  const f = () => renderList();
  bus.addEventListener("convs-changed", f);
  offs.push(() => bus.removeEventListener("convs-changed", f));
  bus.addEventListener("presence", f);                      // online dots
  offs.push(() => bus.removeEventListener("presence", f));
  loadConvs().catch(toastError);
  update(params);
}

export function update(params) {
  const id = params[0] || null;
  if (id === openId && panel) return;
  panel?.destroy();
  panel = null;
  openId = id;
  if (id) {
    panel = chatPanel(id);
    clear(detailEl, panel.el);
  } else {
    clear(detailEl, h("div.empty", h("div.big", "💬"), "Select a chat, or start a new one."));
  }
  renderList();
}

export function leave() {
  panel?.destroy();
  panel = null;
  openId = null;
  offs.splice(0).forEach((f) => f());
}

function preview(c) {
  const m = c.last_message;
  if (!m) return "No messages yet";
  if (m.deleted) return "Message deleted";
  const text = plainMentions(m.body) || "📎 " + m.attachments.map((a) => a.file_name).join(", ");
  if (m.kind === "system") return text;
  const who = isMe(m.sender?.id) ? "You" : c.kind === "direct" ? "" : m.sender?.full_name.split(" ")[0];
  return (who ? who + ": " : "") + text;
}

function renderList() {
  if (!listEl) return;
  const q = search.value.trim().toLowerCase();
  const items = state.convs.filter((c) => (filter === "all" || c.kind === filter || (filter === "group" && c.kind === "main")) && (!q || c.name.toLowerCase().includes(q)));
  clear(listEl, items.length ? items.map((c) => h("a.list-item.conv", {
    href: "#/chats/" + c.id,
    class: (c.id === openId ? "active " : "") + (c.unread_count ? "unread" : ""),
  }, h("div.row", { style: { gap: "10px" } },
    c.kind === "direct" ? h("span.av-wrap", avatar(c.other_user, "cv"), state.usersById.get(c.other_user?.id)?.online ? h("span.online-dot", { title: "Active now" }) : null)
      : h("span.avatar.cv", { style: { background: c.kind === "task" ? "#555" : "var(--brand)" } }, c.kind === "main" ? "P" : c.kind === "task" ? "T" : "#"),
    h("div.grow",
      h("div.row", h("span.title.grow.ellipsis", c.name), h("span.small.muted", fmtShort(c.last_activity_at))),
      h("div.row", h("span.preview.muted.grow.ellipsis", preview(c)),
        c.muted ? h("span.muted", { title: "Muted" }, icon("bellOff", 14)) : null,
        c.unread_count && c.id !== openId ? h("span.badge", c.unread_count) : null)))))
    : h("div.empty", q ? "No chats match your search." : "No chats yet."));
}

async function newDirect() {
  const picker = h("div.col");
  const q = h("input.input", { placeholder: "Search people…" });
  const list = h("div.col", { style: { maxHeight: "340px", overflowY: "auto", gap: "2px" } });
  const render = () => clear(list, activeUsers().filter((u) => !isMe(u.id) && u.full_name.toLowerCase().includes(q.value.toLowerCase())).map((u) =>
    h("div.opt.row.list-item", { style: { padding: "8px 10px", border: "none", borderRadius: "6px" }, onclick: async () => {
      document.querySelector(".overlay")?.remove();
      try {
        const c = await post("/conversations/direct", { user_id: u.id });
        await loadConvs();
        go("chats/" + c.id);
      } catch (e) { toastError(e); }
    } }, avatar(u), h("div.grow", h("div", u.full_name), h("div.small.muted", u.email)))));
  q.oninput = render;
  render();
  picker.append(q, list);
  await modal("New direct chat", picker, [], { width: 440 });
}

async function newGroup() {
  const name = h("input.input", { placeholder: "e.g. Site team" });
  const picker = userPicker(activeUsers().filter((u) => !isMe(u.id)), []);
  const c = await modal("New group chat", h("div.col", { style: { gap: "14px" } }, h("label.field", "Group name", name), h("label.field", "Members", picker.el)), [
    { label: "Cancel" },
    { label: "Create group", primary: true, onClick: () => post("/conversations/group", { name: name.value, member_ids: picker.value() }) },
  ]);
  if (c?.id) { await loadConvs(); go("chats/" + c.id); }
}

on("live:conversation_removed", ({ conversation_id }) => { if (conversation_id === openId) go("chats"); });
