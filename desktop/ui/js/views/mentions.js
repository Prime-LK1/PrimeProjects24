// @mentions: typing "@" in a textarea suggests people; the textarea shows "@Full Name",
// and encode() turns those into the stored form "@[Full Name](user-id)" when sending.

import { h, clear, avatar } from "../ui.js";

const TOKEN = /@\[([^\][\n]{1,120})\]\(([A-Za-z0-9-]{1,64})\)/g;

/** "@[Name](id)" → "@Name" (for previews and notifications). */
export const plainMentions = (text) => String(text ?? "").replace(TOKEN, "@$1");

/**
 * Adds mention suggestions to a textarea. `pool()` returns the people who can be mentioned.
 * Returns { encode(), setText(storedText), isOpen() }.
 */
export function attachMentions(textarea, pool) {
  const chosen = new Map(); // display name → user id
  const box = h("div.mention-box.hidden");
  let items = [], sel = 0, start = -1;

  // the list floats just above the textarea, positioned inside its parent
  // (set always: the parent may not be on screen yet, so its style can't be checked here)
  const host = textarea.parentNode;
  if (host) {
    if (!host.style.position) host.style.position = "relative";
    host.append(box);
  }

  function query() {
    const pos = textarea.selectionStart, before = textarea.value.slice(0, pos);
    const m = before.match(/(?:^|[\s(])@([^\s@][^@\n]{0,40}|)$/);
    if (!m) return null;
    const q = m[1];
    if (q.split(" ").length > 3) return null; // names have at most a few words
    return { q, at: pos - q.length - 1 };
  }
  function close() { box.classList.add("hidden"); items = []; start = -1; }
  function render() {
    clear(box, items.map((u, i) => h("div.opt", {
      class: i === sel ? "active" : "",
      onmousedown: (e) => { e.preventDefault(); pick(u); },
    }, avatar(u, "sm"), h("span.grow", u.full_name), u.email ? h("span.small.muted", u.email) : null)));
    box.classList.toggle("hidden", !items.length);
    box.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  }
  function update() {
    const r = query();
    if (!r) return close();
    const q = r.q.toLowerCase().trim();
    const seen = new Set();
    items = (pool() || []).filter((u) => u && !seen.has(u.id) && seen.add(u.id))
      .filter((u) => !q || u.full_name.toLowerCase().split(/\s+/).some((w) => w.startsWith(q)) || u.full_name.toLowerCase().startsWith(q))
      .slice(0, 8);
    start = r.at;
    sel = Math.min(sel, Math.max(0, items.length - 1));
    render();
  }
  function pick(u) {
    const pos = textarea.selectionStart;
    const insert = "@" + u.full_name + " ";
    textarea.value = textarea.value.slice(0, start) + insert + textarea.value.slice(pos);
    const caret = start + insert.length;
    textarea.setSelectionRange(caret, caret);
    chosen.set(u.full_name, u.id);
    close();
    textarea.dispatchEvent(new Event("input"));
    textarea.focus();
  }

  textarea.addEventListener("input", () => { sel = 0; update(); });
  textarea.addEventListener("click", update);
  textarea.addEventListener("blur", () => setTimeout(close, 150));
  // capture: runs before the composer's own Enter-to-send handler
  textarea.addEventListener("keydown", (e) => {
    if (box.classList.contains("hidden") || !items.length) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      sel = (sel + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length;
      render();
    } else if (e.key === "Enter" || e.key === "Tab") {
      pick(items[sel]);
    } else if (e.key === "Escape") {
      close();
    } else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);

  return {
    isOpen: () => !box.classList.contains("hidden") && items.length > 0,
    /** Text to store: "@Name" of people picked from the list → "@[Name](id)". */
    encode() {
      let out = textarea.value;
      for (const [name, id] of [...chosen].sort((a, b) => b[0].length - a[0].length)) {
        out = out.split("@" + name).join(`@[${name}](${id})`);
      }
      return out;
    },
    /** Shows stored text for editing ("@[Name](id)" → "@Name", remembered for encode). */
    setText(stored) {
      chosen.clear();
      textarea.value = String(stored ?? "").replace(TOKEN, (_, name, id) => { chosen.set(name, id); return "@" + name; });
    },
  };
}
