// Settings: profile, password, theme, notifications, start with computer, sign out.

import { session, patch, post, changePassword, loadMe, bus } from "../api.js";
import { h, clear, avatar, ROLE_LABEL, toast, toastError, modal } from "../ui.js";
import { prefs, autostart, isDesktop } from "../desktop.js";
import { signOut, state } from "../app.js";

export function applyTheme(choice) {
  localStorage.setItem("pp24.theme", choice);
  const t = choice === "system" ? (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : choice;
  document.documentElement.dataset.theme = t;
}
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => {
  if ((localStorage.getItem("pp24.theme") || "system") === "system") applyTheme("system");
});

export function mount(main) {
  const u = session.user;
  const name = h("input.input", { value: u.full_name });
  const cur = h("input.input", { type: "password", autocomplete: "current-password" });
  const pw1 = h("input.input", { type: "password", autocomplete: "new-password" });
  const pw2 = h("input.input", { type: "password", autocomplete: "new-password" });
  const theme = localStorage.getItem("pp24.theme") || "system";
  const themeChips = h("div.chips", [["system", "Same as computer"], ["light", "Light"], ["dark", "Dark"]].map(([k, label]) =>
    h("button.chip", { class: k === theme ? "active" : "", onclick: (e) => {
      applyTheme(k);
      themeChips.querySelectorAll(".chip").forEach((c) => c.classList.remove("active"));
      e.target.classList.add("active");
    } }, label)));
  const notifyBox = h("input", { type: "checkbox", checked: prefs.notifications, onchange: (e) => { prefs.notifications = e.target.checked; } });
  const autoBox = h("input", { type: "checkbox", disabled: !isDesktop, onchange: async (e) => {
    try { await autostart(e.target.checked); toast(e.target.checked ? "PrimeProjects24 will start with your computer" : "Start with computer turned off"); }
    catch (err) { toastError(err); e.target.checked = !e.target.checked; }
  } });
  if (isDesktop) autostart().then((v) => (autoBox.checked = v)).catch(() => {});

  main.append(h("div.page-head", h("h1.grow", "Settings")), h("div.scroll.grow", h("div.settings",
    h("div.card.col", { style: { gap: "14px" } },
      h("div.row", avatar(u, "lg"), h("div", h("h2", u.full_name), h("div.small.muted", `${u.email} · ${ROLE_LABEL[u.role]}`))),
      h("label.field", "Display name", name),
      h("div", h("button.btn", { onclick: async () => {
        try { await patch(`/users/${u.id}`, { full_name: name.value }); await loadMe(); toast("Name updated"); } catch (e) { toastError(e); }
      } }, "Save name"))),
    h("div.card.row", { style: { gap: "14px" } },
      h("div.grow", h("h3", "Sign in on your phone"),
        h("div.small.muted", "Show a QR code and scan it with the PrimeProjects24 mobile app — no typing needed.")),
      h("button.btn.primary", { onclick: showPhoneQr }, "Show QR code")),
    h("div.card.col", { style: { gap: "12px" } },
      h("h3", "Appearance"), themeChips),
    h("div.card.col", { style: { gap: "12px" } },
      h("h3", "Desktop"),
      h("label.check", notifyBox, "Show desktop notifications for new messages, assigned tasks and status changes"),
      h("label.check", autoBox, "Start PrimeProjects24 when the computer starts (runs in the tray)"),
      h("div.small.muted", "Closing the window keeps PrimeProjects24 running in the system tray so you still get notifications. Use Quit in the tray menu to exit.")),
    h("div.card.col", { style: { gap: "12px" } },
      h("h3", "Change password"),
      h("label.field", "Current password", cur), h("label.field", "New password", pw1), h("label.field", "Repeat new password", pw2),
      h("div", h("button.btn", { onclick: async () => {
        if (pw1.value !== pw2.value) return toastError("The new passwords don't match");
        try { await changePassword(cur.value, pw1.value); cur.value = pw1.value = pw2.value = ""; toast("Password changed. Other devices were signed out."); }
        catch (e) { toastError(e); }
      } }, "Change password"))),
    h("div.card.row",
      h("div.grow", h("h3", "Server"), h("div.small.muted", session.server)),
      h("button.btn.danger", { onclick: signOut }, "Sign out")))));
}

const isLocal = (url) => /^https?:\/\/(localhost|127\.|\[::1\])/i.test(url);

/** QR code the phone scans to sign in as me (single use, valid 2 minutes). */
async function showPhoneQr() {
  // The phone can't use "localhost": suggest the server's public address instead.
  const suggested = !isLocal(session.server) ? session.server : (state.config.public_url && !isLocal(state.config.public_url) ? state.config.public_url : "");
  const server = h("input.input", { value: suggested, placeholder: "http://192.168.1.25:8080" });
  const qrBox = h("div", { style: { display: "flex", justifyContent: "center", minHeight: "260px", alignItems: "center", background: "#fff", borderRadius: "8px" } });
  const status = h("div.small.muted", { style: { textAlign: "center" } });
  const hint = h("div.small.muted", "The address your phone uses to reach the server. On your office network use this computer's IP address (see TESTING.md), not localhost.");
  let timer = null, closed = false;

  async function generate() {
    clearInterval(timer);
    if (!/^https?:\/\//.test(server.value.trim())) {
      clear(qrBox, h("div.small.muted", { style: { padding: "20px", textAlign: "center", color: "#555" } }, "Enter the server address your phone should use, then press “New code”."));
      return;
    }
    if (isLocal(server.value)) toast("“localhost” only works on this computer — your phone needs the computer's network address", "error");
    try {
      const r = await post("/auth/qr", { server: server.value.trim() });
      qrBox.innerHTML = r.svg;
      const svg = qrBox.querySelector("svg");
      if (svg) { svg.setAttribute("width", "260"); svg.setAttribute("height", "260"); }
      const tick = () => {
        const left = Math.max(0, Math.round((r.expires_at - Date.now()) / 1000));
        status.textContent = left ? `Code expires in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")} · works once` : "Code expired — press “New code”.";
        if (!left) { clearInterval(timer); qrBox.style.opacity = ".25"; } else qrBox.style.opacity = "1";
      };
      tick();
      timer = setInterval(tick, 1000);
    } catch (e) {
      toastError(e);
    }
  }

  const onUsed = () => {
    if (closed) return;
    document.querySelector(".overlay")?.remove();
    toast("Signed in on your phone ✓");
  };
  bus.addEventListener("live:qr_login_used", onUsed);
  generate();
  await modal("Sign in on your phone", h("div.col", { style: { gap: "12px" } },
    h("ol.small", { style: { margin: 0, paddingLeft: "18px", lineHeight: 1.6 } },
      h("li", "Open PrimeProjects24 on your phone."),
      h("li", "On the sign-in screen tap “Scan QR from desktop”."),
      h("li", "Point the camera at this code.")),
    qrBox, status,
    h("label.field", "Server address for the phone", server), hint), [
    { label: "New code", onClick: async () => { await generate(); return false; } },
    { label: "Close" },
  ], { width: 420 });
  closed = true;
  clearInterval(timer);
  bus.removeEventListener("live:qr_login_used", onUsed);
}
