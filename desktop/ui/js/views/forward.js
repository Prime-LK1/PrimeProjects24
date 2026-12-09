// Forward a message: pick chats (and people without a chat yet), then send copies.

import { post } from "../api.js";
import { h, clear, avatar, toast, modal } from "../ui.js";
import { state, isMe, activeUsers, loadConvs } from "../app.js";
import { plainMentions } from "./mentions.js";

const KIND = { main: "Everyone", group: "Group", task: "Task chat", direct: "Direct chat" };

export function forwardDialog(m) {
  const picked = new Set(); // "c:<conversation id>" or "u:<user id>" (direct chat created on send)
  const q = h("input.input", { placeholder: "Search chats and people…", autofocus: true });
  const list = h("div.fwd-list");
  const count = h("span.small.muted");

  const directWith = new Set(state.convs.filter((c) => c.kind === "direct" && c.other_user).map((c) => c.other_user.id));
  const chatIcon = (c) => c.kind === "direct" ? avatar(c.other_user)
    : h("span.avatar", { style: { background: c.kind === "task" ? "#555" : "var(--brand)" } }, c.kind === "main" ? "P" : c.kind === "task" ? "T" : "#");

  function row(key, icn, title, sub) {
    const on = picked.has(key);
    return h("label.fwd-row", { class: on ? "on" : "" },
      h("input", { type: "checkbox", checked: on, onchange: (e) => { e.target.checked ? picked.add(key) : picked.delete(key); render(); } }),
      icn, h("div.grow", h("div.ellipsis", title), h("div.small.muted", sub)));
  }
  function render() {
    const s = q.value.trim().toLowerCase();
    const chats = state.convs.filter((c) => !s || c.name.toLowerCase().includes(s));
    const people = activeUsers().filter((u) => !isMe(u.id) && !directWith.has(u.id) && (!s || u.full_name.toLowerCase().includes(s)));
    clear(list,
      chats.length ? h("div.fwd-head", "Chats") : null,
      chats.map((c) => row("c:" + c.id, chatIcon(c), c.name, KIND[c.kind] || "")),
      people.length ? h("div.fwd-head", "People") : null,
      people.map((u) => row("u:" + u.id, avatar(u), u.full_name, "New direct chat")),
      !chats.length && !people.length ? h("div.empty", "Nothing matches your search.") : null);
    count.textContent = picked.size ? `${picked.size} selected` : "";
  }
  q.addEventListener("input", render);
  render();

  const preview = plainMentions(m.body) || "📎 " + m.attachments.map((a) => a.file_name).join(", ");
  return modal("Forward message", h("div.col", { style: { gap: "10px" } },
    h("div.fwd-preview", preview.length > 160 ? preview.slice(0, 160) + "…" : preview),
    q, list, count), [
    { label: "Cancel" },
    { label: "Forward", primary: true, onClick: async () => {
      if (!picked.size) { toast("Choose at least one chat"); return false; }
      if (picked.size > 20) { toast("You can forward to at most 20 chats at once"); return false; }
      const ids = [];
      for (const k of picked) {
        ids.push(k.startsWith("c:") ? k.slice(2) : (await post("/conversations/direct", { user_id: k.slice(2) })).id);
      }
      const r = await post(`/messages/${m.id}/forward`, { conversation_ids: ids });
      toast(`Forwarded to ${r.forwarded} chat${r.forwarded === 1 ? "" : "s"}`);
      loadConvs().catch(() => {});
    } },
  ], { width: 460 });
}
