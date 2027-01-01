// Tasks page: filtered list + task detail (info, people, files, history, task chat).

import { attachMentions } from "./mentions.js";
import { session, get, post, patch, put, del, upload, bus } from "../api.js";
import {
  h, clear, icon, avatar, avatarLink, person, userLink, fmtDateTime, fmtRelative, fmtSize, toLocalInput, statusBadge, prioTag,
  STATUS_LABEL, PRIORITY_LABEL, modal, confirmBox, popupMenu, toast, toastError, debounce, richText,
} from "../ui.js";
import { state, can, go, isMe, activeUsers } from "../app.js";
import { chatPanel } from "./chatpanel.js";
import { userPicker } from "./picker.js";
import { checklistEditor, checklistView } from "./checklist.js";
import { uploadTray, fileDrop } from "./uploads.js";
import { download } from "../desktop.js";

let listEl, detailEl, searchEl, tabsEl, chipsEl;
let scope = "mine", statusFilter = null, openId = null, panel = null, tasks = [];
const offs = [];
const listen = (type, fn) => { const f = (e) => fn(e.detail); bus.addEventListener(type, f); offs.push(() => bus.removeEventListener(type, f)); };

export function mount(main, params) {
  searchEl = h("input.input", { placeholder: "Search tasks…", oninput: debounce(loadList, 250) });
  tabsEl = h("div.tabs");
  chipsEl = h("div.chips");
  listEl = h("div.scroll.grow");
  detailEl = h("div.pane-detail");
  main.append(h("div.split",
    h("div.pane-list",
      h("div.row", { style: { padding: "14px 14px 0" } }, h("h1.grow", "Tasks"),
        can.createTasks() ? h("button.btn.primary.sm", { onclick: newTask }, icon("plus", 16), "New task") : null),
      tabsEl,
      h("div.col", { style: { padding: "10px 14px", borderBottom: "1px solid var(--border)", gap: "10px" } }, searchEl, chipsEl),
      listEl),
    detailEl));
  renderFilters();
  loadList();
  listen("live:task_updated", ({ task_id }) => {
    reloadListSoon();
    if (task_id === openId) reloadDetailSoon();
  });
  update(params);
}

export function update(params) {
  const id = params[0] || null;
  if (id === openId) return;
  openId = id;
  renderList();
  renderDetail();
}

export function leave() {
  panel?.destroy();
  panel = null;
  openId = null;
  offs.splice(0).forEach((f) => f());
}

// ---------- list ----------
function renderFilters() {
  const scopes = [["mine", "Mine"], ["assigned", "Assigned"], ["watching", "Viewing"], ["created", "Created"]];
  if (can.seeAllTasks()) scopes.push(["all", "All"]);
  clear(tabsEl, scopes.map(([k, label]) => h("button.tab", { class: k === scope ? "active" : "", onclick: () => { scope = k; renderFilters(); loadList(); } }, label)));
  clear(chipsEl, [null, "pending", "ongoing", "overdue", "completed"].map((s) =>
    h("button.chip", { class: s === statusFilter ? "active" : "", onclick: () => { statusFilter = s; renderFilters(); loadList(); } }, s ? STATUS_LABEL[s] : "All")));
}

async function loadList() {
  const q = new URLSearchParams({ scope });
  if (statusFilter) q.set("status", statusFilter);
  if (searchEl.value.trim()) q.set("q", searchEl.value.trim());
  try {
    tasks = await get("/tasks?" + q);
    renderList();
  } catch (e) {
    toastError(e);
  }
}
const reloadListSoon = debounce(loadList, 400);

function deadlineText(t) {
  if (t.status === "completed") return h("span.small.muted", "Completed " + fmtRelative(t.completed_at));
  const late = t.deadline < Date.now();
  return h("span.small", { class: late ? "late" : "muted", title: fmtDateTime(t.deadline) }, (late ? "Was due " : "Due ") + fmtRelative(t.deadline));
}

/** "☑ 2/5" for tasks with a checklist. */
function checkCount(t) {
  if (!t.checklist_total) return null;
  return h("span.small.check-count", { class: t.checklist_done === t.checklist_total ? "full" : "muted", title: `Checklist: ${t.checklist_done} of ${t.checklist_total} done` },
    icon("check", 13), `${t.checklist_done}/${t.checklist_total}`);
}

function renderList() {
  if (!listEl) return;
  clear(listEl, tasks.length ? tasks.map((t) => h("a.list-item", { href: "#/tasks/" + t.id, class: t.id === openId ? "active" : "" },
    h("div.row", h("span.title.grow.ellipsis", t.title), statusBadge(t.status)),
    h("div.row", { style: { marginTop: "6px" } }, prioTag(t.priority), deadlineText(t), checkCount(t), h("span.grow"),
      h("div.avatars", t.assignees.slice(0, 4).map((u) => avatarLink(u, "sm"))))))
    : h("div.empty", h("div.big", "✓"), statusFilter || searchEl.value ? "No tasks match these filters." : "No tasks here yet."));
}

// ---------- detail ----------
let detail = null;
async function renderDetail() {
  panel?.destroy();
  panel = null;
  if (!openId) return clear(detailEl, h("div.empty", h("div.big", "📋"), "Select a task to see the details and its chat."));
  try {
    detail = await get("/tasks/" + openId);
  } catch (e) {
    clear(detailEl, h("div.empty", e.message));
    return;
  }
  panel = chatPanel(detail.conversation_id, { header: false, mentionPool: () => [...detail.assignees, ...detail.watchers] });
  const chat = h("div.task-chat", h("div.chat-head", icon("chat"), h("h3.grow", "Task chat"), h("span.small.muted", "Assignees and viewers can chat here")), panel.el);
  const info = h("div.task-info.scroll");
  const head = h("div.task-head");
  clear(detailEl, head, h("div.task-body", info, chat));
  fillDetail(head, info);
}

async function refreshDetail() {
  if (!openId || !detail) return;
  try {
    detail = await get("/tasks/" + openId);
    redraw();
  } catch (e) {
    if (e.status === 404) { toast("This task is no longer available"); go("tasks"); }
  }
}
const reloadDetailSoon = debounce(refreshDetail, 250);

function fillDetail(head, info) {
  const t = detail;
  const actions = [];
  if (t.can_change_status) {
    if (t.status === "pending") actions.push(h("button.btn.primary", { onclick: () => setStatus("ongoing") }, "Start task"));
    if (t.status !== "completed") actions.push(h("button.btn" + (t.status === "pending" ? "" : ".primary"), { onclick: complete }, "Mark completed"));
    if (t.status === "ongoing" && t.deadline > Date.now()) actions.push(h("button.btn", { onclick: () => setStatus("pending") }, "Back to pending"));
    if (t.status === "completed" && t.can_edit) actions.push(h("button.btn", { onclick: () => setStatus("ongoing") }, "Reopen"));
  }
  if (t.can_edit || t.can_delete) {
    const more = h("button.btn.icon", { title: "More" }, icon("more"));
    more.onclick = () => popupMenu(more, [
      t.can_edit ? { label: "Edit task", onClick: editTask } : null,
      t.can_delete ? { label: "Delete task", onClick: deleteTask } : null,
    ].filter(Boolean));
    actions.push(more);
  }
  clear(head, h("div.row", { style: { alignItems: "flex-start" } },
    h("div.grow", h("h1", t.title), h("div.row", { style: { marginTop: "8px" } }, statusBadge(t.status), prioTag(t.priority), deadlineText(t))),
    h("div.row", actions)));

  const late = t.status !== "completed" && t.deadline < Date.now();
  const canAttach = t.can_change_status || t.can_edit;
  const fileInput = h("input", { type: "file", multiple: true, style: { display: "none" }, onchange: () => attach([...fileInput.files]) });
  clear(info,
    h("div.meta",
      h("span.k", "Deadline"), h("span", { class: late ? "late" : "" }, fmtDateTime(t.deadline), h("span.muted.small", "  (" + fmtRelative(t.deadline) + ")")),
      h("span.k", "Priority"), prioTag(t.priority),
      h("span.k", "Created by"), h("span", person(t.created_by)),
      h("span.k", "Created"), h("span.small", fmtDateTime(t.created_at)),
      t.completed_by ? [h("span.k", "Completed by"), h("span", person(t.completed_by), h("span.small.muted", "  " + fmtDateTime(t.completed_at)))] : null),
    t.overdue_reason ? h("div.reason-box", h("div.section-title", { style: { margin: 0 } }, "Reason for overdue completion"), h("div.pre", t.overdue_reason)) : null,
    t.description ? h("div", h("div.section-title", "Description"), h("div.pre", richText(t.description))) : null,
    t.checklist.length ? h("div", h("div.section-title", `Checklist (${t.checklist_done}/${t.checklist_total})`), checklistView(t.checklist, tick)) : null,
    h("div", h("div.row", h("div.section-title.grow", "Assignees"), t.can_edit ? h("button.link.small", { onclick: () => editPeople(true) }, "Change") : null),
      h("div.people", t.assignees.map(person))),
    h("div", h("div.row", h("div.section-title.grow", "Viewers"), t.can_edit ? h("button.link.small", { onclick: () => editPeople(false) }, "Change") : null),
      t.watchers.length ? h("div.people", t.watchers.map(person)) : h("div.small.muted", "No viewers. Viewers can follow the task, chat and get status updates.")),
    h("div", h("div.row", h("div.section-title.grow", `Files (${t.attachments.filter((a) => !a.expired).length})`),
      canAttach ? h("button.link.small", { onclick: () => fileInput.click() }, "Attach files") : null, fileInput),
      h("div.files.task-files", t.attachments.length ? t.attachments.map((a) => taskFile(a)) : h("div.small.muted", "No files yet."))),
    h("div", h("div.section-title", "History"), h("div.history", [...t.history].reverse().map((c) => h("div.h",
      h("span.dot", { style: { background: `var(--st-${c.to_status})` } }),
      h("div.grow",
        h("div", c.from_status ? `${STATUS_LABEL[c.from_status]} → ` : "Created as ", h("b", STATUS_LABEL[c.to_status])),
        h("div.small.muted", c.changed_by ? userLink(c.changed_by) : "System (deadline passed)", " · " + fmtDateTime(c.created_at)),
        c.reason ? h("div.small.pre", "“" + c.reason + "”") : null))))));
}

/** Ticks / unticks a checklist item: shown at once, then saved. */
async function tick(item, done) {
  const id = detail.id;
  item.done = done;
  item.done_by = done ? { id: session.user.id, full_name: session.user.full_name } : null;
  item.done_at = done ? Date.now() : null;
  detail.checklist_done = detail.checklist.filter((i) => i.done).length;
  redraw();
  try {
    await post(`/tasks/${id}/checklist/${item.id}`, { done });
    reloadListSoon();
  } catch (e) {
    toastError(e);
  }
  reloadDetailSoon();   // the server's version, once the clicking stops
}
function redraw() {
  const head = detailEl.querySelector(".task-head"), info = detailEl.querySelector(".task-info");
  if (head && info) fillDetail(head, info);
}

function taskFile(a) {
  const canRemove = !a.expired && (detail.can_edit || isMe(a.uploader.id));
  return h("div.file", { class: a.expired ? "expired" : "", style: { maxWidth: "100%" }, "data-att": a.id },
    h("div.ico", (a.file_name.split(".").pop() || "file").slice(0, 4)),
    h("div.grow", h("div.ellipsis", { title: a.file_name }, a.file_name),
      h("div.small.muted", `${fmtSize(a.size_bytes)} · `, userLink(a.uploader)),
      a.expired ? h("div.warn", "Expired — deleted from server") : a.expires_at ? h("div.warn", "Auto-deletes " + fmtRelative(a.expires_at)) : null),
    a.expired ? null : h("button.btn.ghost.sm.icon", { title: "Download", onclick: () => download(a) }, icon("download", 16)),
    canRemove ? h("button.btn.ghost.sm.icon", { title: "Remove", onclick: async () => {
      if (await confirmBox("Remove file?", `"${a.file_name}" will be deleted from the server.`, "Remove", true)) {
        detail = await del(`/tasks/${detail.id}/attachments/${a.id}`).catch(toastError) || detail;
        refreshDetail();
      }
    } }, icon("trash", 16)) : null);
}

async function attach(files) {
  if (!files.length) return;
  const box = detailEl.querySelector(".task-files");
  const ids = [];
  for (const f of files) {
    const bar = h("div");
    const row = h("div.pending-file", { style: { width: "100%" } }, h("div.ellipsis", f.name), h("div.progress", bar));
    box.prepend(row);
    try {
      ids.push((await upload(f, (p) => (bar.style.width = Math.round(p * 100) + "%"))).id);
    } catch (e) {
      toastError(e);
    }
    row.remove();
  }
  if (ids.length) {
    try {
      await post(`/tasks/${detail.id}/attachments`, { attachment_ids: ids });
      toast(ids.length === 1 ? "File attached" : `${ids.length} files attached`);
    } catch (e) {
      toastError(e);
    }
    refreshDetail();
  }
}

async function setStatus(status, reason) {
  try {
    detail = await post(`/tasks/${detail.id}/status`, { status, reason });
    refreshDetail();
    reloadListSoon();
  } catch (e) {
    toastError(e);
  }
}

async function complete() {
  const overdue = detail.status === "overdue" || detail.deadline < Date.now();
  if (!overdue) {
    if (await confirmBox("Mark as completed?", `"${detail.title}" will be marked Completed. Everyone involved is notified.`, "Mark completed")) setStatus("completed");
    return;
  }
  const reason = h("textarea.textarea", { placeholder: "Why was this task completed after the deadline?" });
  await modal("Overdue task — reason required", h("div.col", { style: { gap: "12px" } },
    h("div.reason-box", `The deadline was ${fmtDateTime(detail.deadline)}. A reason is required to complete an overdue task.`),
    h("label.field", "Reason for the delay", reason)), [
    { label: "Cancel" },
    { label: "Complete task", primary: true, onClick: async () => {
      if (reason.value.trim().length < 5) { toastError("Please write a reason (at least 5 characters)"); return false; }
      detail = await post(`/tasks/${detail.id}/status`, { status: "completed", reason: reason.value.trim() });
      refreshDetail();
      reloadListSoon();
    } },
  ]);
}

function taskForm(t, pool) {
  const title = h("input.input", { value: t?.title || "", maxLength: 200 });
  const desc = h("textarea.textarea", { rows: 4, placeholder: "Type @ to mention an assignee or viewer" });
  const descWrap = h("div", desc);
  const mentions = attachMentions(desc, () => (pool ? pool() : []).filter((u) => !isMe(u.id)));
  mentions.setText(t?.description || "");
  const prio = h("select.select", Object.entries(PRIORITY_LABEL).map(([k, v]) => h("option", { value: k, selected: (t?.priority || "normal") === k }, v)));
  const tomorrow = new Date(); tomorrow.setDate(tomorrow.getDate() + 1); tomorrow.setHours(17, 0, 0, 0);
  const deadline = h("input.input", { type: "datetime-local", value: toLocalInput(t?.deadline || tomorrow.getTime()) });
  const checklist = checklistEditor(t?.checklist || []);
  const checkField = h("div.field", h("span", "Checklist"), h("div.small.muted", "Optional — everyone on the task can tick items off"), checklist.el);
  return { title, desc: descWrap, prio, deadline, checkField, checklist, value: () => ({ title: title.value, description: mentions.encode(), priority: prio.value, deadline: new Date(deadline.value).getTime() }) };
}

async function newTask() {
  const users = activeUsers();
  const assignees = userPicker(users, []);
  const watchers = userPicker(users, [], { placeholder: "Optional — people who can follow the task" });
  // mentions in the description: only the people chosen as assignees / viewers
  const f = taskForm(null, () => [...assignees.value(), ...watchers.value()].map((id) => state.usersById.get(id)).filter(Boolean));
  const tray = uploadTray();
  const fileInput = h("input", { type: "file", multiple: true, style: { display: "none" }, onchange: () => { tray.add([...fileInput.files]); fileInput.value = ""; } });
  const body = h("div.col", { style: { gap: "14px" } },
    h("label.field", "Title", f.title),
    h("label.field", "Description", f.desc),
    h("div.row", { style: { gap: "12px" } }, h("label.field.grow", "Deadline", f.deadline), h("label.field", { style: { width: "160px" } }, "Priority", f.prio)),
    h("label.field", "Assign to (one or more)", assignees.el),
    h("label.field", "Viewers", watchers.el),
    f.checkField,
    h("div.field.task-form-files", h("span", "Files"), tray.el,
      h("div.row", h("button.btn.sm", { type: "button", onclick: () => fileInput.click() }, icon("clip", 14), "Attach files"),
        h("span.small.muted", "or drop them here · max 100 MB each"), fileInput)));
  fileDrop(body, "They'll be attached to the new task", tray.add);
  const t = await modal("New task", body, [
    { label: "Cancel" },
    { label: "Create task", primary: true, onClick: () => {
      const v = f.value();
      if (!v.title.trim()) throw new Error("Please enter a title");
      if (!assignees.value().length) throw new Error("Assign the task to at least one person");
      if (!(v.deadline > Date.now())) throw new Error("The deadline must be in the future");
      if (tray.busy()) throw new Error("Please wait for the uploads to finish");
      if (tray.failed().length) throw new Error(`"${tray.failed()[0]}" didn't upload. Remove it, or attach it again.`);
      return post("/tasks", { ...v, checklist: f.checklist.value().map((i) => i.text), attachment_ids: tray.ids(),
        assignee_ids: assignees.value(), watcher_ids: watchers.value() });
    } },
  ], { width: 600 });
  if (t?.id) { toast("Task created — assignees have been notified"); await loadList(); go("tasks/" + t.id); }
}

async function editTask() {
  const f = taskForm(detail, () => [...detail.assignees, ...detail.watchers].map((u) => state.usersById.get(u.id) || u));
  const listBefore = JSON.stringify(detail.checklist.map((i) => [i.id, i.text]));
  await modal("Edit task", h("div.col", { style: { gap: "14px" } },
    h("label.field", "Title", f.title), h("label.field", "Description", f.desc),
    h("div.row", { style: { gap: "12px" } }, h("label.field.grow", "Deadline", f.deadline), h("label.field", { style: { width: "160px" } }, "Priority", f.prio)), f.checkField), [
    { label: "Cancel" },
    { label: "Save", primary: true, onClick: async () => {
      const v = f.value();
      const changes = {};
      for (const k of ["title", "description", "priority", "deadline"]) if (v[k] !== detail[k]) changes[k] = v[k];
      const list = f.checklist.value(), key = (l) => JSON.stringify(l.map((i) => [i.id, i.text]));
      if (key(list) !== listBefore) changes.checklist = list;
      if (Object.keys(changes).length) detail = await patch(`/tasks/${detail.id}`, changes);
      refreshDetail();
      reloadListSoon();
    } },
  ], { width: 600 });
}

async function editPeople(assignees) {
  const current = (assignees ? detail.assignees : detail.watchers).map((u) => u.id);
  const pool = activeUsers().filter((u) => assignees || !detail.assignees.some((a) => a.id === u.id));
  const picker = userPicker(pool, current);
  await modal(assignees ? "Assignees" : "Viewers", h("div.col",
    h("div.small.muted", assignees ? "People responsible for the task. They can change its status." : "Viewers can see the task, use its chat and are notified of every status change, but can't change the status."),
    picker.el), [
    { label: "Cancel" },
    { label: "Save", primary: true, onClick: async () => {
      detail = await put(`/tasks/${detail.id}/${assignees ? "assignees" : "watchers"}`, { user_ids: picker.value() });
      refreshDetail();
      reloadListSoon();
    } },
  ]);
}

async function deleteTask() {
  if (!(await confirmBox("Delete task?", `"${detail.title}" and its chat will be removed for everyone.`, "Delete", true))) return;
  try {
    await del("/tasks/" + detail.id);
    toast("Task deleted");
    await loadList();
    go("tasks");
  } catch (e) {
    toastError(e);
  }
}
