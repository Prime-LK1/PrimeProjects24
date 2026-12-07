// One conversation on screen: messages, files, typing, read receipts, composer.
// Used by the Chats page and inside each task.

import { session, get, post, patch, del, upload, fileUrl, bus } from "../api.js";
import { h, clear, icon, avatar, fmtTime, fmtDay, fmtSize, fmtRelative, fmtDateTime, toastError, modal, confirmBox, debounce } from "../ui.js";
import { sendLive } from "../live.js";
import { download, windowFocused } from "../desktop.js";
import { state, isMe, can, loadConvs, activeUsers, updateBadges } from "../app.js";
import { userPicker } from "./picker.js";

const PAGE = 50;

/** Returns { el, destroy }. opts.header=false hides the header (task page has its own). */
export function chatPanel(convId, opts = {}) {
  const messagesEl = h("div.messages");
  const typingEl = h("div.typing");
  const headEl = h("div.chat-head");
  const el = h("div.chat", opts.header === false ? null : headEl, messagesEl, typingEl);
  const nodes = new Map();      // message id → element
  let messages = [];            // loaded messages (oldest first)
  let detail = null;
  let destroyed = false;
  const listeners = [];
  const listen = (type, fn) => { const f = (e) => !destroyed && fn(e.detail); bus.addEventListener(type, f); listeners.push([type, f]); };

  state.openConversation = convId;

  // ---------- composer ----------
  const pending = [];  // {file, att, progress, el}
  const pendingEl = h("div.pending-files");
  const text = h("textarea.textarea", { placeholder: "Write a message…", title: "Enter to send · Shift+Enter for a new line", rows: 1 });
  const fileInput = h("input", { type: "file", multiple: true, style: { display: "none" } });
  const sendBtn = h("button.btn.primary.icon", { title: "Send" }, icon("send"));
  const composer = h("div.composer", pendingEl,
    h("div.row", { style: { alignItems: "flex-end" } },
      h("button.btn.icon", { title: "Attach files (max 100 MB each)", onclick: () => fileInput.click() }, icon("clip")),
      text, sendBtn, fileInput));
  el.append(composer);

  let lastTyping = 0;
  text.addEventListener("input", () => {
    text.style.height = "38px";
    text.style.height = Math.min(160, text.scrollHeight) + "px";
    if (Date.now() - lastTyping > 3000) { lastTyping = Date.now(); sendLive({ type: "typing", conversation_id: convId }); }
  });
  text.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); }
  });
  sendBtn.onclick = send;
  fileInput.onchange = () => { addFiles([...fileInput.files]); fileInput.value = ""; };
  el.addEventListener("dragover", (e) => { e.preventDefault(); });
  el.addEventListener("drop", (e) => { e.preventDefault(); addFiles([...e.dataTransfer.files]); });
  text.addEventListener("paste", (e) => {
    const files = [...(e.clipboardData?.files || [])];
    if (files.length) { e.preventDefault(); addFiles(files); }
  });

  function addFiles(files) {
    for (const file of files) {
      const bar = h("div");
      const p = { file, att: null, failed: false };
      p.el = h("div.pending-file",
        h("div.row", h("span.grow.ellipsis", file.name), h("button.btn.ghost.sm.icon", { title: "Remove", onclick: () => { pending.splice(pending.indexOf(p), 1); p.el.remove(); } }, "✕")),
        h("div.small.muted", fmtSize(file.size)), h("div.progress", bar));
      pending.push(p);
      pendingEl.append(p.el);
      upload(file, (f) => (bar.style.width = Math.round(f * 100) + "%"))
        .then((att) => { p.att = att; bar.style.width = "100%"; })
        .catch((e) => { p.failed = true; p.el.style.borderColor = "var(--st-overdue)"; toastError(e); });
    }
  }

  async function send() {
    const body = text.value.trim();
    if (pending.some((p) => !p.att && !p.failed)) return toastError("Please wait for the uploads to finish");
    const ids = pending.filter((p) => p.att).map((p) => p.att.id);
    if (!body && !ids.length) return;
    sendBtn.disabled = true;
    try {
      const m = await post(`/conversations/${convId}/messages`, { body, attachment_ids: ids });
      text.value = "";
      text.style.height = "38px";
      pending.length = 0;
      clear(pendingEl);
      addMessage(m);
    } catch (e) {
      toastError(e);
    } finally {
      sendBtn.disabled = false;
      text.focus();
    }
  }

  // ---------- rendering ----------
  function fileView(a, mine) {
    const isImage = a.mime_type.startsWith("image/") && !a.expired;
    const ext = (a.file_name.split(".").pop() || "file").slice(0, 4);
    const expiry = a.expired
      ? h("div.warn", "Expired — deleted from server")
      : a.expires_at ? h("div.warn", `Auto-deletes ${fmtRelative(a.expires_at)}`) : null;
    if (isImage) {
      return h("div", h("img.thumb", { src: fileUrl(a.id), alt: a.file_name, loading: "lazy", title: "Click to download", onclick: () => download(a) }), expiry);
    }
    return h("div.file", { class: a.expired ? "expired" : "" },
      h("div.ico", ext),
      h("div.grow", h("div.ellipsis", { title: a.file_name }, a.file_name), h("div.small", { style: { opacity: .75 } }, fmtSize(a.size_bytes)), expiry),
      a.expired ? null : h("button.btn.ghost.sm.icon", { title: "Download", style: mine ? { color: "#fff" } : null, onclick: () => download(a) }, icon("download", 16)));
  }

  function messageNode(m, prev) {
    if (m.kind === "system") return h("div.sys", m.body);
    const mine = isMe(m.sender?.id);
    const cont = prev && prev.kind !== "system" && prev.sender?.id === m.sender?.id && m.created_at - prev.created_at < 5 * 60_000
      && fmtDay(prev.created_at) === fmtDay(m.created_at);
    const bubble = h("div.bubble", { class: m.deleted ? "deleted" : "" },
      !mine && !cont && detail?.summary?.kind !== "direct" ? h("div.who", m.sender?.full_name) : null,
      m.deleted ? h("span.body", "This message was deleted") : m.body ? h("span.body", m.body) : null,
      !m.deleted && m.attachments.length ? h("div.files", m.attachments.map((a) => fileView(a, mine))) : null,
      h("span.time", { class: !m.deleted && m.attachments.length ? "below" : "" }, (m.edited_at && !m.deleted ? "edited · " : "") + fmtTime(m.created_at),
        mine && !m.deleted ? ticks(m) : null));
    const canDelete = !m.deleted && (mine || can.manageUsers());
    const actions = !m.deleted && (mine || canDelete) ? h("div.msg-actions",
      mine ? h("button.btn.ghost.sm.icon", { title: "Seen by…", onclick: () => messageInfo(m) }, icon("eye", 14)) : null,
      mine ? h("button.btn.ghost.sm.icon", { title: "Edit", onclick: () => editMessage(m) }, icon("edit", 14)) : null,
      canDelete ? h("button.btn.ghost.sm.icon", { title: "Delete", onclick: () => deleteMessage(m) }, icon("trash", 14)) : null) : null;
    return h("div.msg", { class: (mine ? "mine " : "") + (cont ? "cont" : "") }, mine ? null : avatar(m.sender, "sm"), bubble, actions);
  }

  function renderAll(keepScroll) {
    const oldHeight = messagesEl.scrollHeight, oldTop = messagesEl.scrollTop;
    nodes.clear();
    const frag = [];
    if (messages.length >= PAGE && !allLoaded) frag.push(h("button.btn.sm", { style: { alignSelf: "center", marginBottom: "8px" }, onclick: loadOlder }, "Load older messages"));
    if (!messages.length) frag.push(h("div.empty", h("div.big", "💬"), "No messages yet. Say hello!"));
    let prev = null;
    for (const m of messages) {
      if (!prev || fmtDay(prev.created_at) !== fmtDay(m.created_at)) frag.push(h("div.day-sep", fmtDay(m.created_at)));
      const n = messageNode(m, prev);
      nodes.set(m.id, n);
      frag.push(n);
      prev = m;
    }
    frag.push(seenNode());
    clear(messagesEl, frag);
    messagesEl.scrollTop = keepScroll ? oldTop + (messagesEl.scrollHeight - oldHeight) : messagesEl.scrollHeight;
  }

  // ---------- read receipts ----------
  /** Members (other than me) who were in the chat when `m` was sent, and those of them who have seen it. */
  function readers(m) {
    const recipients = (detail?.members || []).filter((x) => !isMe(x.user.id) && (x.joined_at || 0) <= m.created_at);
    return { recipients, seen: recipients.filter((x) => x.last_read_at >= m.created_at) };
  }

  /** ✓ sent · ✓✓ seen by some · ✓✓ (highlighted) seen by everyone. Click for details. */
  function ticks(m) {
    const { recipients, seen } = readers(m);
    const all = recipients.length > 0 && seen.length === recipients.length;
    const label = !recipients.length ? "Sent" : all ? (recipients.length === 1 ? "Seen" : "Seen by everyone")
      : seen.length ? `Seen by ${seen.length} of ${recipients.length}` : "Sent — not seen yet";
    return h("button.ticks", { class: all ? "all" : seen.length ? "some" : "", title: label + " (click for details)", onclick: (e) => { e.stopPropagation(); messageInfo(m); } },
      seen.length ? "✓✓" : "✓");
  }

  /** "Seen" / "Seen by Kasun, Nimal +2" under my last message. */
  function seenNode() {
    const last = [...messages].reverse().find((m) => m.kind !== "system" && !m.deleted);
    if (!last || !isMe(last.sender?.id)) return null;
    const { recipients, seen } = readers(last);
    if (!seen.length) return null;
    let text;
    if (detail.summary.kind === "direct") text = "Seen";
    else if (seen.length === recipients.length) text = "Seen by everyone";
    else {
      const names = seen.map((x) => x.user.full_name.split(" ")[0]);
      text = "Seen by " + names.slice(0, 3).join(", ") + (names.length > 3 ? ` +${names.length - 3}` : "");
    }
    return h("button.seen", { title: "Who has seen this message", onclick: () => messageInfo(last) }, text);
  }

  /** Message info: who has seen my message and when, and who hasn't yet. */
  async function messageInfo(m) {
    let r;
    try {
      r = await get(`/messages/${m.id}/receipts`);
    } catch (e) {
      return toastError(e);
    }
    const preview = m.body ? (m.body.length > 120 ? m.body.slice(0, 120) + "…" : m.body) : "📎 " + m.attachments.map((a) => a.file_name).join(", ");
    await modal("Message info", h("div.col", { style: { gap: "14px" } },
      h("div.reason-box", { style: { borderLeftColor: "var(--brand)" } }, h("div.pre", preview), h("div.small.muted", "Sent " + fmtDateTime(m.created_at))),
      h("div", h("div.section-title", `Seen by (${r.seen.length})`),
        r.seen.length ? h("div.col", { style: { gap: "6px" } }, r.seen.map((s) => h("div.row", avatar(s.user, "sm"), h("span.grow", s.user.full_name), h("span.small.muted", fmtDateTime(s.seen_at)))))
          : h("div.small.muted", "Nobody has seen it yet.")),
      r.not_seen.length ? h("div", h("div.section-title", `Not seen yet (${r.not_seen.length})`),
        h("div.col", { style: { gap: "6px" } }, r.not_seen.map((u) => h("div.row", avatar(u, "sm"), h("span.grow.muted", u.full_name))))) : null),
      [{ label: "Close" }], { width: 440 });
  }
  const rerenderReceipts = debounce(() => renderAll(true), 250);

  function nearBottom() {
    return messagesEl.scrollHeight - messagesEl.scrollTop - messagesEl.clientHeight < 120;
  }

  function addMessage(m) {
    if (messages.some((x) => x.id === m.id)) return;
    const stick = nearBottom() || isMe(m.sender?.id);
    messages.push(m);
    renderAll(!stick);
    if (stick) messagesEl.scrollTop = messagesEl.scrollHeight;
  }

  let allLoaded = false;
  async function loadOlder() {
    const older = await get(`/conversations/${convId}/messages?limit=${PAGE}&before=${messages[0].created_at}`);
    if (older.length < PAGE) allLoaded = true;
    messages = older.concat(messages);
    renderAll(true);
  }

  async function editMessage(m) {
    const t = h("textarea.textarea", { value: m.body });
    await modal("Edit message", t, [
      { label: "Cancel" },
      { label: "Save", primary: true, onClick: async () => { await patch(`/messages/${m.id}`, { body: t.value }); } },
    ]);
  }
  async function deleteMessage(m) {
    if (await confirmBox("Delete message?", m.attachments.length ? "The message and its files will be deleted from the server." : "This can't be undone.", "Delete", true)) {
      await del(`/messages/${m.id}`).catch(toastError);
    }
  }

  // ---------- header ----------
  function renderHead() {
    if (opts.header === false || !detail) return;
    const s = detail.summary;
    const sub = s.kind === "direct" ? "Direct chat" : s.kind === "main" ? `Everyone · ${s.member_count} members`
      : s.kind === "task" ? "Task chat" : `${s.member_count} members`;
    clear(headEl,
      s.kind === "direct" ? avatar(s.other_user, "lg") : h("span.avatar.lg", { style: { background: "var(--brand)" } }, s.kind === "main" ? "P" : s.kind === "task" ? "T" : "#"),
      h("div.grow", h("h2.ellipsis", s.name), h("div.small.muted", sub)),
      s.kind === "task" && s.task_id ? h("a.btn.sm", { href: "#/tasks/" + s.task_id }, "Open task") : null,
      s.is_member ? h("button.btn.ghost.icon", { title: s.muted ? "Unmute notifications" : "Mute notifications", onclick: toggleMute }, icon(s.muted ? "bellOff" : "bell")) : null,
      s.kind === "group" || s.kind === "main" || s.kind === "task" ? h("button.btn.ghost.icon", { title: "Members", onclick: membersDialog }, icon("users")) : null);
  }

  async function toggleMute() {
    await post(`/conversations/${convId}/mute`, { muted: !detail.summary.muted }).catch(toastError);
    detail.summary.muted = !detail.summary.muted;
    renderHead();
    loadConvs();
  }

  async function membersDialog() {
    const d = detail;
    const manage = d.can_manage;
    const list = h("div.col", d.members.map((m) => {
      const row = h("div.row",
        avatar(m.user, "sm"), h("span.grow", m.user.full_name, m.is_admin && d.summary.kind === "group" ? h("span.muted.small", "  · group admin") : ""),
        manage && !isMe(m.user.id) ? h("button.btn.sm.danger", { onclick: async () => {
          try { await del(`/conversations/${convId}/members/${m.user.id}`); row.remove(); } catch (e) { toastError(e); }
        } }, "Remove") : null);
      return row;
    }));
    const body = h("div.col", list);
    let picker = null, nameInput = null;
    if (manage) {
      nameInput = h("input.input", { value: d.summary.name });
      picker = userPicker(activeUsers().filter((u) => !d.members.some((m) => m.user.id === u.id)), []);
      body.prepend(h("label.field", "Group name", nameInput));
      body.append(h("label.field", "Add members", picker.el));
    }
    const buttons = [];
    if (d.summary.kind === "group") buttons.push({ label: "Leave group", danger: true, onClick: async () => {
      if (!(await confirmBox("Leave group?", `You will no longer see "${d.summary.name}".`, "Leave", true))) return false;
      await del(`/conversations/${convId}/members/${session.user.id}`);
      location.hash = "#/chats";
    } });
    buttons.push({ label: manage ? "Cancel" : "Close" });
    if (manage) buttons.push({ label: "Save", primary: true, onClick: async () => {
      if (nameInput.value.trim() !== d.summary.name) await patch(`/conversations/${convId}`, { name: nameInput.value });
      if (picker.value().length) await post(`/conversations/${convId}/members`, { user_ids: picker.value() });
    } });
    await modal(d.summary.kind === "group" ? "Group members" : "Members", body, buttons);
  }

  // ---------- data & live updates ----------
  async function markRead() {
    if (!detail?.summary?.is_member || !windowFocused()) return;
    const c = state.convs.find((x) => x.id === convId);
    if (c?.unread_count) { c.unread_count = 0; updateBadges(); }
    post(`/conversations/${convId}/read`).catch(() => {});
  }

  async function reloadDetail() {
    detail = await get(`/conversations/${convId}`);
    detail.summary = detail;
    renderHead();
  }

  (async () => {
    try {
      const [d, msgs] = await Promise.all([get(`/conversations/${convId}`), get(`/conversations/${convId}/messages?limit=${PAGE}`)]);
      if (destroyed) return;
      detail = d;
      detail.summary = d; // the server sends summary fields flattened into the detail
      messages = msgs;
      allLoaded = msgs.length < PAGE;
      renderHead();
      renderAll();
      markRead();
      text.focus();
    } catch (e) {
      clear(messagesEl, h("div.empty", e.message));
      composer.remove();
    }
  })();

  listen("live:message_new", ({ message }) => {
    if (message.conversation_id !== convId) return;
    addMessage(message);
    typingEl.textContent = "";
    markRead();
  });
  listen("live:message_updated", ({ message }) => {
    const i = messages.findIndex((x) => x.id === message.id);
    if (i >= 0) { messages[i] = message; renderAll(true); }
  });
  let typingTimer;
  listen("live:typing", ({ conversation_id, user }) => {
    if (conversation_id !== convId) return;
    typingEl.textContent = `${user.full_name} is typing…`;
    clearTimeout(typingTimer);
    typingTimer = setTimeout(() => (typingEl.textContent = ""), 4000);
  });
  listen("live:read", ({ conversation_id, user_id, last_read_at }) => {
    if (conversation_id !== convId || !detail) return;
    const m = detail.members.find((x) => x.user.id === user_id);
    if (m) { m.last_read_at = last_read_at; rerenderReceipts(); }
  });
  listen("live:conversation_updated", ({ conversation_id }) => { if (conversation_id === convId) reloadDetail().catch(() => {}); });
  const onFocus = () => markRead();
  window.addEventListener("focus", onFocus);

  return {
    el,
    destroy() {
      destroyed = true;
      listeners.forEach(([t, f]) => bus.removeEventListener(t, f));
      window.removeEventListener("focus", onFocus);
      if (state.openConversation === convId) state.openConversation = null;
    },
  };
}

