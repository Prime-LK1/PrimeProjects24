// Settings: profile, password, theme, notifications, start with computer, sign out.

import { APP_VERSION, APP_BUILD } from "../config.js";
import { session, patch, post, changePassword, loadMe, bus, setAvatar } from "../api.js";
import { h, clear, avatar, ROLE_LABEL, toast, toastError, modal, refreshAvatars } from "../ui.js";
import { prefs, autostart, isDesktop } from "../desktop.js";
import { signOut, state, loadUsers } from "../app.js";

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

  // profile picture: any image; the server crops the centre square
  const photoInput = h("input", { type: "file", accept: "image/png,image/jpeg,image/webp,image/gif,image/bmp", style: { display: "none" },
    onchange: (e) => { const f = e.target.files[0]; e.target.value = ""; if (f) savePhoto(f); } });
  async function savePhoto(file) {
    try {
      const me = await setAvatar(file);
      session.user = { ...session.user, avatar_version: me.avatar_version };
      await loadUsers().catch(() => {});
      refreshAvatars();
      toast(file ? "Profile photo updated" : "Profile photo removed");
      clear(main);
      mount(main);
    } catch (e) { toastError(e); }
  }
  main.append(photoInput);
  main.append(h("div.page-head", h("h1.grow", "Settings")), h("div.scroll.grow", h("div.settings",
    h("div.card.col", { style: { gap: "14px" } },
      h("div.row", { style: { gap: "16px" } }, avatar(u, "xl"),
        h("div.col", { style: { gap: "6px" } }, h("h2", u.full_name), h("div.small.muted", `${u.email} · ${ROLE_LABEL[u.role]}`),
          h("div.row", { style: { gap: "6px" } },
            h("button.btn.sm", { onclick: () => photoInput.click() }, u.avatar_version ? "Change photo" : "Add photo"),
            u.avatar_version ? h("button.btn.sm.ghost", { onclick: () => savePhoto(null) }, "Remove photo") : null))),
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
      h("div.grow", h("h3", "PrimeProjects24"),
        h("div.small.muted", APP_BUILD ? `Version ${APP_VERSION} (build ${APP_BUILD})` : "Development build")),
      h("button.btn.danger", { onclick: signOut }, "Sign out")))));
}

/** QR code the phone scans to sign in as me (single use, valid 2 minutes). */
async function showPhoneQr() {
  const qrBox = h("div", { style: { display: "flex", justifyContent: "center", minHeight: "260px", alignItems: "center", background: "#fff", borderRadius: "8px" } });
  const status = h("div.small.muted", { style: { textAlign: "center" } });
  let timer = null, closed = false;

  async function generate() {
    clearInterval(timer);
    try {
      // The phone app has the server address built in; it's included in the code only as a check.
      const r = await post("/auth/qr", { server: session.server });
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
    qrBox, status), [
    { label: "New code", onClick: async () => { await generate(); return false; } },
    { label: "Close" },
  ], { width: 420 });
  closed = true;
  clearInterval(timer);
  bus.removeEventListener("live:qr_login_used", onUsed);
}
