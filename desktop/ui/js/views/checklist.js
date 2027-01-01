// Task checklists: the editor in the New / Edit task form, and the tickable list on the task page.

import { h, clear, icon, richText, userLink, fmtRelative, fmtDateTime } from "../ui.js";

const MAX_ITEMS = 100, MAX_TEXT = 500;

/** Editor. Enter adds a line, Backspace on an empty line removes it, pasting several lines adds them all. */
export function checklistEditor(items = []) {
  const rows = h("div.check-rows");
  const addBtn = h("button.link.small", { type: "button", onclick: () => addRow(null, null, true) }, "+ Add item");
  const el = h("div.check-editor", rows, addBtn);

  function addRow(item, after, focus) {
    if (rows.children.length >= MAX_ITEMS) return null;
    const input = h("input.input", { value: item?.text || "", maxLength: MAX_TEXT, placeholder: "Checklist item", "aria-label": "Checklist item" });
    const row = h("div.check-row", h("span.box"), input,
      h("button.btn.ghost.sm.icon", { type: "button", title: "Remove item", onclick: () => row.remove() }, "✕"));
    row.itemId = item?.id || null;
    input.addEventListener("keydown", (e) => {
      if (e.isComposing) return;
      if (e.key === "Enter") {
        e.preventDefault();
        if (input.value.trim()) addRow(null, row, true);
      } else if (e.key === "Backspace" && !input.value) {
        e.preventDefault();
        const next = row.previousElementSibling || row.nextElementSibling;
        row.remove();
        next?.querySelector("input").focus();
      }
    });
    input.addEventListener("paste", (e) => {
      const lines = (e.clipboardData?.getData("text") || "").split(/\r?\n/).map((l) => l.replace(/^\s*(?:[-*•☐☑]|\[[ xX]?\]|\d+[.)])\s+/, "").trim()).filter(Boolean);
      if (lines.length < 2) return;
      e.preventDefault();
      let at = row;
      if (!input.value.trim()) input.value = lines.shift().slice(0, MAX_TEXT);
      for (const l of lines) at = addRow({ text: l.slice(0, MAX_TEXT) }, at) || at;
      at.querySelector("input").focus();
    });
    after ? after.after(row) : rows.append(row);
    if (focus) input.focus();
    return row;
  }
  items.forEach((i) => addRow(i));

  return {
    el,
    value: () => [...rows.children].map((r) => ({ id: r.itemId, text: r.querySelector("input").value.trim() })).filter((i) => i.text),
  };
}

/** The list on the task page. onTick(item, done) saves it. */
export function checklistView(items, onTick) {
  const done = items.filter((i) => i.done).length;
  const bar = h("div");
  bar.style.width = (items.length ? (done / items.length) * 100 : 0) + "%";
  return h("div.checklist",
    h("div.progress", { class: done === items.length ? "full" : "" }, bar),
    items.map((i) => {
      const box = h("input", { type: "checkbox", checked: i.done });
      box.onchange = () => onTick(i, box.checked);
      return h("div.check-item", { class: i.done ? "done" : "" },
        h("label", box, h("span.text", richText(i.text))),
        i.done && i.done_by ? h("div.by", { title: fmtDateTime(i.done_at) }, userLink(i.done_by), " · " + fmtRelative(i.done_at)) : null);
    }));
}
