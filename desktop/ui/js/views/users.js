// Users page (Managers and above): sign-ups waiting for approval, directory,
// add users, roles, task permissions, activate/deactivate, password resets.

import { post, patch, bus } from "../api.js";
import { h, clear, avatar, avatarLink, userLink, fmtShort, fmtDateTime, ROLE_LABEL, modal, confirmBox, toast, toastError } from "../ui.js";
import { state, can, isMe, loadUsers } from "../app.js";

let tableBody, search, pendingBox;
const offs = [];
const ADMIN_ROLES = ["super_admin", "admin"];

export function mount(main) {
  search = h("input.input", { placeholder: "Search people…", style: { width: "260px" }, oninput: render });
  tableBody = h("tbody");
  pendingBox = h("div");
  main.append(
    h("div.page-head", h("h1.grow", "Users"), search,
      can.manageUsers() ? h("button.btn.primary.sm", { onclick: addUser }, "+ Add user") : null),
    h("div.scroll.grow", { style: { background: "var(--surface)" } },
      pendingBox,
      h("table.grid", h("thead", h("tr",
        h("th", "Name"), h("th", "Email"), h("th", "Role"),
        h("th", { title: "Can create tasks" }, "Create tasks"),
        h("th", { title: "Can delete tasks they created" }, "Delete tasks"),
        h("th", "Status"), h("th", "Last sign-in"), h("th", ""))), tableBody)));
  // New sign-ups appear without reloading.
  const f = ({ notification }) => { if (notification.kind === "user_signup") reload(); };
  const wrapped = (e) => f(e.detail);
  bus.addEventListener("live:notification_new", wrapped);
  offs.push(() => bus.removeEventListener("live:notification_new", wrapped));
  reload();
}

export function leave() {
  offs.splice(0).forEach((f) => f());
}

async function reload() {
  try {
    await loadUsers();
    render();
  } catch (e) {
    toastError(e);
  }
}

function render() {
  renderPending();
  const q = search.value.trim().toLowerCase();
  const rows = state.users.filter((u) => !u.pending_approval && (!q || u.full_name.toLowerCase().includes(q) || u.email.toLowerCase().includes(q)));
  clear(tableBody, rows.map((u) => {
    const modify = !isMe(u.id) && can.modifyUser(u.role);
    const roleCell = modify
      ? h("select.select", { style: { width: "140px", height: "30px" }, onchange: (e) => changeRole(u, e.target.value) },
        Object.entries(ROLE_LABEL).filter(([r]) => can.assignRole(r) || r === u.role).map(([r, label]) => h("option", { value: r, selected: r === u.role }, label)))
      : h("span.role-tag", { class: u.role }, ROLE_LABEL[u.role]);
    return h("tr", { class: u.is_active ? "" : "inactive" },
      h("td", h("div.row", avatarLink(u, "sm"), h("span", userLink(u), isMe(u.id) ? h("span.muted.small", " (you)") : ""))),
      h("td.small", u.email),
      h("td", roleCell),
      h("td", permissionCell(u, "can_create_tasks", modify)),
      h("td", permissionCell(u, "can_delete_tasks", modify)),
      h("td.small", !u.is_active ? "Deactivated" : u.must_change_password ? "Waiting for first sign-in" : "Active",
        u.registered_via === "self" ? h("div.muted", { style: { fontSize: "11px" } }, "Signed up") : null),
      h("td.small.muted", u.last_login_at ? fmtShort(u.last_login_at) : "—"),
      h("td", h("div.row", { style: { justifyContent: "flex-end" } },
        !isMe(u.id) && u.is_active && can.resetPassword(u.role) ? h("button.btn.sm", { onclick: () => resetPassword(u) }, "Reset password") : null,
        modify ? h("button.btn.sm", { class: u.is_active ? "danger" : "", onclick: () => toggleActive(u) }, u.is_active ? "Deactivate" : "Activate") : null)));
  }));
}

/** Checkbox for a task authority. Administrators always have both. */
function permissionCell(u, field, modify) {
  if (ADMIN_ROLES.includes(u.role)) return h("span.small.muted", { title: "Administrators can always create and delete tasks" }, "Always");
  const box = h("input", { type: "checkbox", checked: u[field], disabled: !(modify && can.manageUsers()) });
  box.onchange = async () => {
    try {
      await patch(`/users/${u.id}`, { [field]: box.checked });
      u[field] = box.checked;
      toast(`${u.full_name} ${box.checked ? "can now" : "can no longer"} ${field === "can_create_tasks" ? "create" : "delete"} tasks`);
    } catch (e) {
      box.checked = !box.checked;
      toastError(e);
    }
  };
  return h("label.check", { title: field === "can_create_tasks" ? "Can create tasks" : "Can delete tasks they created" }, box);
}

function renderPending() {
  const pending = state.users.filter((u) => u.pending_approval);
  if (!pending.length || !can.manageUsers()) return clear(pendingBox);
  clear(pendingBox, h("div.card", { style: { margin: "16px 20px", borderColor: "var(--brand)" } },
    h("h3", { style: { marginBottom: "10px" } }, `Waiting for approval (${pending.length})`),
    h("div.col", pending.map((u) => h("div.row", { style: { padding: "6px 0", borderTop: "1px solid var(--border)" } },
      avatar(u, "sm"),
      h("div.grow", h("div", u.full_name), h("div.small.muted", `${u.email} · signed up ${fmtDateTime(u.created_at)}`)),
      h("button.btn.sm.primary", { onclick: () => approve(u) }, "Approve"),
      h("button.btn.sm.danger", { onclick: () => reject(u) }, "Reject"))))));
}

async function approve(u) {
  try {
    await post(`/users/${u.id}/approve`);
    toast(`${u.full_name} approved — they've been emailed and can sign in now`);
    reload();
  } catch (e) {
    toastError(e);
  }
}

async function reject(u) {
  if (!(await confirmBox("Reject sign-up?", `${u.full_name} (${u.email}) will be removed and told by email that the request wasn't approved.`, "Reject", true))) return;
  try {
    await post(`/users/${u.id}/reject`);
    toast("Sign-up rejected");
    reload();
  } catch (e) {
    toastError(e);
  }
}

async function addUser() {
  const email = h("input.input", { type: "email", placeholder: "name@company.com" });
  const name = h("input.input", { placeholder: "Full name" });
  const createBox = h("input", { type: "checkbox" });
  const deleteBox = h("input", { type: "checkbox" });
  const rights = h("div.col", { style: { gap: "6px" } },
    h("label.check", createBox, "Can create tasks"),
    h("label.check", deleteBox, "Can delete tasks they created"));
  const role = h("select.select", Object.entries(ROLE_LABEL).filter(([r]) => can.assignRole(r)).map(([r, label]) => h("option", { value: r, selected: r === "member" }, label)));
  const syncRights = () => {
    const isAdmin = ADMIN_ROLES.includes(role.value);
    const manager = role.value === "manager";
    createBox.checked = deleteBox.checked = isAdmin || manager;
    createBox.disabled = deleteBox.disabled = isAdmin;
  };
  role.onchange = syncRights;
  syncRights();
  const res = await modal("Add user", h("div.col", { style: { gap: "14px" } },
    h("label.field", "Email", email), h("label.field", "Full name", name), h("label.field", "Role", role),
    h("div.field", h("span.small.muted", { style: { fontWeight: 500 } }, "Task permissions"), rights),
    h("div.small.muted", "A one-time password is generated and emailed to the user. They choose their own password at first sign-in.")), [
    { label: "Cancel" },
    { label: "Create & email password", primary: true, onClick: () => post("/users", {
      email: email.value, full_name: name.value, role: role.value,
      can_create_tasks: createBox.checked, can_delete_tasks: deleteBox.checked,
    }) },
  ]);
  if (res?.user) {
    res.email_sent ? toast(`${res.user.full_name} was added and emailed a one-time password`)
      : toast(`${res.user.full_name} was added, but the email failed. Use "Reset password" to send it again.`, "error");
    reload();
  }
}

async function changeRole(u, role) {
  const note = ADMIN_ROLES.includes(role) ? "" : " Their task permissions are reset to the defaults for that role.";
  if (!(await confirmBox("Change role?", `${u.full_name} will become ${ROLE_LABEL[role]}.${note}`, "Change role"))) return render();
  try {
    await patch(`/users/${u.id}`, { role });
    toast("Role updated");
  } catch (e) {
    toastError(e);
  }
  reload();
}

async function toggleActive(u) {
  const deactivate = u.is_active;
  if (!(await confirmBox(deactivate ? "Deactivate user?" : "Activate user?",
    deactivate ? `${u.full_name} will be signed out everywhere and can no longer sign in.` : `${u.full_name} will be able to sign in again.`,
    deactivate ? "Deactivate" : "Activate", deactivate))) return;
  try {
    await patch(`/users/${u.id}`, { is_active: !deactivate });
    reload();
  } catch (e) {
    toastError(e);
  }
}

async function resetPassword(u) {
  if (!(await confirmBox("Reset password?", `A new one-time password will be emailed to ${u.email}, and ${u.full_name} will be signed out of all devices.`, "Reset & email"))) return;
  try {
    const r = await post(`/users/${u.id}/reset-password`);
    r.email_sent ? toast("New one-time password emailed") : toast("Password reset, but the email could not be sent", "error");
    reload();
  } catch (e) {
    toastError(e);
  }
}
