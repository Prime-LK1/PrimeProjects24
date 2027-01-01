// Files being uploaded before they are sent or attached: a card per file with progress,
// "✓ Uploaded" / "Failed" and a remove button. Used by the chat composer and the New task form.

import { upload } from "../api.js";
import { h, clear, icon, fmtSize, toast, toastError } from "../ui.js";

export function uploadTray() {
  const pending = [];  // {file, att, failed, el}
  const el = h("div.pending-files");

  function add(files) {
    for (const file of files) {
      const bar = h("div");
      const status = h("span.up-status", "Uploading 0%");
      const progress = h("div.progress", bar);
      const p = { file, att: null, failed: false };
      p.el = h("div.pending-file",
        h("div.row", h("span.grow.ellipsis", { title: file.name }, file.name), h("button.btn.ghost.sm.icon", { type: "button", title: "Remove", onclick: () => { pending.splice(pending.indexOf(p), 1); p.el.remove(); } }, "✕")),
        h("div.small.up-meta", h("span.muted", fmtSize(file.size)), " · ", status), progress);
      pending.push(p);
      el.append(p.el);
      upload(file, (f) => {
        bar.style.width = Math.round(f * 100) + "%";
        status.textContent = f < 1 ? `Uploading ${Math.round(f * 100)}%` : "Finishing…";
      })
        .then((att) => {
          p.att = att;
          p.el.classList.add("done");
          status.textContent = "✓ Uploaded"; status.title = "Ready to send";
          progress.remove();
        })
        .catch((e) => {
          p.failed = true;
          p.el.classList.add("failed");
          status.textContent = "Failed — " + (e.message || "upload error");
          status.title = e.message || "";
          progress.remove();
          toastError(e);
        });
    }
  }

  return {
    el, add,
    /** True while something is still uploading. */
    busy: () => pending.some((p) => !p.att && !p.failed),
    failed: () => pending.filter((p) => p.failed).map((p) => p.file.name),
    ids: () => pending.filter((p) => p.att).map((p) => p.att.id),
    reset: () => { pending.length = 0; clear(el); },
  };
}

/** Lets files dragged from the computer be dropped on `el`; shows `hint` over it meanwhile. */
export function fileDrop(el, hint, onFiles) {
  const hasFiles = (e) => [...(e.dataTransfer?.types || [])].includes("Files");
  let depth = 0;
  el.classList.add("drop-target");
  el.append(h("div.drop-zone", icon("upload", 34), h("div", "Drop files to attach"), h("div.small", hint)));
  el.addEventListener("dragenter", (e) => { if (!hasFiles(e)) return; e.preventDefault(); depth++; el.classList.add("dragging"); });
  el.addEventListener("dragover", (e) => { if (!hasFiles(e)) return; e.preventDefault(); e.dataTransfer.dropEffect = "copy"; });
  el.addEventListener("dragleave", () => { if (depth && --depth === 0) el.classList.remove("dragging"); });
  el.addEventListener("drop", (e) => {
    depth = 0;
    el.classList.remove("dragging");
    if (!hasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    const files = [...e.dataTransfer.files].filter((f) => f.size > 0 || f.type);   // folders come through as empty, typeless entries
    if (files.length < e.dataTransfer.files.length) toast("Folders can't be attached — drop the files inside instead", "error");
    if (files.length) onFiles(files);
  });
}
