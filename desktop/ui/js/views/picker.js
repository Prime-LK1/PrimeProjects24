// Multi-select user picker with search.

import { h, clear, avatar } from "../ui.js";

export function userPicker(users, selectedIds = [], { placeholder = "Type a name to add…" } = {}) {
  const selected = new Set(selectedIds);
  const chosen = h("div.chosen");
  const input = h("input.input", { placeholder });
  const options = h("div.options");
  const el = h("div.picker", chosen, input, options);
  const byId = new Map(users.map((u) => [u.id, u]));

  function renderChosen() {
    clear(chosen, [...selected].filter((id) => byId.has(id)).map((id) => h("span.person", avatar(byId.get(id), "sm"), byId.get(id).full_name,
      h("button", { type: "button", title: "Remove", onclick: () => { selected.delete(id); renderChosen(); renderOptions(); } }, "×"))));
  }
  function renderOptions() {
    if (document.activeElement !== input && !input.value) return clear(options);
    const q = input.value.trim().toLowerCase();
    const list = users.filter((u) => !selected.has(u.id) && (!q || u.full_name.toLowerCase().includes(q) || u.email.toLowerCase().includes(q))).slice(0, 30);
    clear(options, list.map((u) => h("div.opt", { onmousedown: (e) => { e.preventDefault(); selected.add(u.id); input.value = ""; renderChosen(); renderOptions(); } },
      avatar(u, "sm"), h("span.grow", u.full_name), h("span.small.muted", u.email))));
  }
  input.addEventListener("input", renderOptions);
  input.addEventListener("focus", renderOptions);
  input.addEventListener("blur", () => setTimeout(() => clear(options), 100));
  renderChosen();
  return { el, value: () => [...selected] };
}
