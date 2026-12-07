// Reports page: task report with filters, summary, per-person breakdown and
// overdue reasons. Export to Excel / CSV, or print / save as PDF.

import { get } from "../api.js";
import { h, clear, fmtDateTime, fmtShort, statusBadge, prioTag, toastError } from "../ui.js";
import { state, activeUsers } from "../app.js";
import { downloadUrl } from "../desktop.js";

let filters, out, last = null;

const dateInput = (label) => h("label.field", label, h("input.input", { type: "date" }));
const userSelect = (label, users) => h("label.field", label,
  h("select.select", h("option", { value: "" }, "Anyone"), users.map((u) => h("option", { value: u.id }, u.full_name))));

export function mount(main) {
  const users = activeUsers();
  const from = dateInput("Deadline from"), to = dateInput("Deadline to");
  const person = userSelect("Assigned to", users), creator = userSelect("Created by", users);
  const status = h("label.field", "Status", h("select.select",
    [["", "Any"], ["pending", "Pending"], ["ongoing", "Ongoing"], ["overdue", "Overdue"], ["completed", "Completed"]].map(([v, l]) => h("option", { value: v }, l))));
  const overdue = h("input", { type: "checkbox" });
  // Default: this month
  const now = new Date();
  from.querySelector("input").value = new Date(now.getFullYear(), now.getMonth(), 1).toISOString().slice(0, 10);
  to.querySelector("input").value = new Date(now.getFullYear(), now.getMonth() + 1, 0).toISOString().slice(0, 10);

  filters = () => {
    const q = new URLSearchParams();
    const f = from.querySelector("input").value, t = to.querySelector("input").value;
    if (f) q.set("from", new Date(f + "T00:00:00").getTime());
    if (t) q.set("to", new Date(t + "T23:59:59").getTime());
    for (const [k, el] of [["user_id", person], ["creator_id", creator], ["status", status]]) {
      const v = el.querySelector("select").value;
      if (v) q.set(k, v);
    }
    if (overdue.checked) q.set("overdue_only", "true");
    return q;
  };
  out = h("div.report-out");
  main.append(
    h("div.page-head.no-print", h("h1.grow", "Reports"),
      h("button.btn.sm", { onclick: () => exportAs("xlsx") }, "Excel"),
      h("button.btn.sm", { onclick: () => exportAs("csv") }, "CSV"),
      h("button.btn.sm", { onclick: () => last ? window.print() : toastError("Run the report first") }, "Print / PDF")),
    h("div.scroll.grow",
      h("div.card.no-print", { style: { margin: "16px 20px" } },
        h("div.report-filters", from, to, person, creator, status,
          h("label.check", { style: { alignSelf: "end", height: "36px" } }, overdue, "Only overdue / completed late"),
          h("button.btn.primary", { style: { alignSelf: "end" }, onclick: run }, "Run report"))),
      out));
  run();
}

async function run() {
  clear(out, h("div.empty", "Loading…"));
  try {
    last = await get("/reports/tasks?" + filters());
    render(last);
  } catch (e) {
    clear(out, h("div.empty", e.message));
  }
}

function exportAs(fmt) {
  const q = filters();
  q.set("format", fmt);
  downloadUrl("/reports/tasks?" + q, `PrimeProjects24-task-report-${new Date().toISOString().slice(0, 10)}.${fmt}`);
}

const tile = (label, value, sub) => h("div.tile", h("div.tile-v", value), h("div.tile-l", label), sub ? h("div.small.muted", sub) : null);

const lateBy = (d) => (d == null ? "" : d < 1 ? " <1d" : ` ${d}d`);
function onTime(t) {
  if (t.status === "completed") return t.on_time ? h("span.pill.ok", "On time") : h("span.pill.late", `Late${lateBy(t.days_late)}`);
  return t.on_time === false ? h("span.pill.late", `Overdue${lateBy(t.days_late)}`) : h("span.muted.small", "—");
}

function render(r) {
  const s = r.summary;
  clear(out, h("div.report",
    h("div.print-only", h("img", { src: "img/logo.png", style: { width: "120px" } }), h("h1", "Task report")),
    h("div.small.muted", `${r.scope} · generated ${fmtDateTime(r.generated_at)} by ${r.generated_by}`,
      Object.keys(r.filters).length ? " · " + Object.entries(r.filters).map(([k, v]) => `${k}: ${v}`).join(" · ") : ""),
    h("div.tiles",
      tile("Tasks", s.total),
      tile("Completed", s.completed, `${s.completion_rate}% of tasks`),
      tile("On time", s.completed_on_time, `${s.on_time_rate}% of completed`),
      tile("Completed late", s.completed_late),
      tile("Overdue now", s.overdue),
      tile("Open", s.pending + s.ongoing, `${s.pending} pending · ${s.ongoing} ongoing`),
      tile("Avg. time to complete", s.avg_completion_hours >= 48 ? `${(s.avg_completion_hours / 24).toFixed(1)} d` : `${s.avg_completion_hours} h`)),
    h("h2.report-h", "People"),
    r.people.length ? h("table.grid", h("thead", h("tr", ["Person", "Assigned", "Completed", "On time", "Late", "Open", "Overdue now", "On-time rate"].map((x) => h("th", x)))),
      h("tbody", r.people.map((p) => h("tr", h("td", p.name), h("td", p.assigned), h("td", p.completed), h("td", p.on_time), h("td", p.late),
        h("td", p.open), h("td", p.overdue_open ? h("span.late", p.overdue_open) : 0),
        h("td", p.completed ? Math.round((p.on_time * 100) / p.completed) + "%" : "—"))))) : h("div.muted", "No assigned tasks in this report."),
    h("h2.report-h", `Tasks (${r.tasks.length})`),
    r.tasks.length ? h("table.grid", h("thead", h("tr", ["Task", "Status", "On time", "Assignees", "Deadline", "Completed", "Reason for delay"].map((x) => h("th", x)))),
      h("tbody", r.tasks.map((t) => h("tr",
        h("td", h("a", { href: "#/tasks/" + t.id }, t.title), h("div", prioTag(t.priority))),
        h("td", statusBadge(t.status)), h("td", onTime(t)),
        h("td.small", t.assignees.join(", ")),
        h("td.small", fmtDateTime(t.deadline)),
        h("td.small", t.completed_at ? `${fmtShort(t.completed_at)} · ${t.completed_by || ""}` : "—"),
        h("td.small", t.overdue_reason || ""))))) : h("div.muted", "No tasks match these filters.")));
}
