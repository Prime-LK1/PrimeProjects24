// Sign-in, first-login password change, and "forgot password".

import { session, setServer, login, changePassword, post, loadMe, adoptTokens, publicConfig } from "../api.js";
import { h, clear } from "../ui.js";

export function renderAuth(root, onSignedIn) {
  if (session.auth && session.user?.must_change_password) return renderChange(root, onSignedIn, true);
  renderLogin(root, onSignedIn);
}

function card(...children) {
  return h("div.auth", h("form.auth-card", { onsubmit: (e) => e.preventDefault() }, h("img.logo", { src: "img/logo.png", alt: "PELa" }), ...children));
}

function busy(btn, on, label) {
  btn.disabled = on;
  btn.textContent = on ? "Please wait…" : label;
}

function renderLogin(root, onSignedIn, notice) {
  const err = h("div.error-text");
  const email = h("input.input", { type: "email", placeholder: "you@company.com", autocomplete: "username", value: localStorage.getItem("pp24.lastEmail") || "" });
  const pw = h("input.input", { type: "password", placeholder: "Password", autocomplete: "current-password" });
  const server = h("input.input", { value: session.server, placeholder: "https://projects.prime.lk" });
  const signupRow = h("div.small.muted", { style: { textAlign: "center" } }, "New here? Your administrator creates your account and emails you a one-time password.");
  // Offer "Create an account" only if this server allows self-registration.
  const refreshSignup = async () => {
    const cfg = await publicConfig(server.value || session.server);
    if (cfg && cfg.signup_mode !== "off") {
      clear(signupRow, "New here? ", h("button.link", { type: "button", onclick: () => { setServer(server.value || session.server); renderRegister(root, onSignedIn, cfg); } }, "Create an account"));
    }
  };
  server.addEventListener("change", refreshSignup);
  refreshSignup();
  const serverBox = h("label.field.hidden", "Server address", server);
  const btn = h("button.btn.primary", { type: "submit" }, "Sign in");
  btn.onclick = async () => {
    err.textContent = "";
    if (!email.value || !pw.value) return (err.textContent = "Enter your email and password.");
    setServer(server.value || session.server);
    busy(btn, true, "Sign in");
    try {
      localStorage.setItem("pp24.lastEmail", email.value.trim());
      const user = await login(email.value.trim(), pw.value);
      user.must_change_password ? renderChange(root, onSignedIn, true) : onSignedIn();
    } catch (e) {
      err.textContent = e.message;
    } finally {
      busy(btn, false, "Sign in");
    }
  };
  clear(root, card(
    h("div.title", "Sign in to PrimeProjects24"),
    notice ? h("div.small", { style: { color: "var(--st-completed)" } }, notice) : null,
    h("label.field", "Email", email),
    h("label.field", "Password", pw),
    serverBox, err, btn,
    h("div.row", { style: { justifyContent: "space-between" } },
      h("button.link.small", { type: "button", onclick: () => renderForgot(root, onSignedIn, email.value) }, "Forgot password?"),
      h("button.link.small", { type: "button", onclick: () => serverBox.classList.toggle("hidden") }, "Server settings")),
    signupRow));
  (email.value ? pw : email).focus();
}

function renderChange(root, onSignedIn, first) {
  const err = h("div.error-text");
  const cur = h("input.input", { type: "password", autocomplete: "current-password" });
  const pw1 = h("input.input", { type: "password", autocomplete: "new-password" });
  const pw2 = h("input.input", { type: "password", autocomplete: "new-password" });
  const btn = h("button.btn.primary", { type: "submit" }, "Save password");
  btn.onclick = async () => {
    err.textContent = "";
    if (pw1.value !== pw2.value) return (err.textContent = "The new passwords don't match.");
    busy(btn, true, "Save password");
    try {
      await changePassword(cur.value, pw1.value);
      await loadMe();
      onSignedIn();
    } catch (e) {
      err.textContent = e.message;
    } finally {
      busy(btn, false, "Save password");
    }
  };
  clear(root, card(
    h("div.title", first ? `Welcome, ${session.user?.full_name || ""}! Choose your own password.` : "Change password"),
    h("label.field", first ? "One-time password (from the email)" : "Current password", cur),
    h("label.field", "New password", pw1),
    h("label.field", "Repeat new password", pw2),
    h("div.small.muted", "At least 8 characters, with a letter and a number."),
    err, btn));
  cur.focus();
}

function renderForgot(root, onSignedIn, emailValue) {
  const err = h("div.error-text");
  const email = h("input.input", { type: "email", value: emailValue || "" });
  const btn = h("button.btn.primary", { type: "submit" }, "Email me a code");
  btn.onclick = async () => {
    err.textContent = "";
    if (!email.value) return (err.textContent = "Enter your email.");
    busy(btn, true, "Email me a code");
    try {
      await post("/auth/forgot-password", { email: email.value.trim() });
      renderReset(root, onSignedIn, email.value.trim());
    } catch (e) {
      err.textContent = e.message;
      busy(btn, false, "Email me a code");
    }
  };
  clear(root, card(
    h("div.title", "Reset your password"),
    h("label.field", "Email", email), err, btn,
    h("button.link.small", { type: "button", onclick: () => renderLogin(root, onSignedIn) }, "Back to sign in")));
  email.focus();
}

function renderReset(root, onSignedIn, email) {
  const err = h("div.error-text");
  const code = h("input.input", { inputMode: "numeric", maxLength: 6, placeholder: "6-digit code", autocomplete: "one-time-code" });
  const pw1 = h("input.input", { type: "password", autocomplete: "new-password" });
  const pw2 = h("input.input", { type: "password", autocomplete: "new-password" });
  const btn = h("button.btn.primary", { type: "submit" }, "Set new password");
  btn.onclick = async () => {
    err.textContent = "";
    if (pw1.value !== pw2.value) return (err.textContent = "The new passwords don't match.");
    busy(btn, true, "Set new password");
    try {
      await post("/auth/reset-password", { email, code: code.value.trim(), new_password: pw1.value });
      renderLogin(root, onSignedIn, "Password updated — sign in with your new password.");
    } catch (e) {
      err.textContent = e.message;
      busy(btn, false, "Set new password");
    }
  };
  clear(root, card(
    h("div.title", `If ${email} has an account, we've emailed a code. It expires in 15 minutes.`),
    h("label.field", "Code", code),
    h("label.field", "New password", pw1),
    h("label.field", "Repeat new password", pw2),
    err, btn,
    h("button.link.small", { type: "button", onclick: () => renderLogin(root, onSignedIn) }, "Back to sign in")));
  code.focus();
}

// ---------- self-registration ----------
function renderRegister(root, onSignedIn, cfg) {
  const err = h("div.error-text");
  const name = h("input.input", { placeholder: "Your full name", autocomplete: "name" });
  const domains = cfg.allowed_email_domains || [];
  const email = h("input.input", { type: "email", placeholder: domains.length ? `name@${domains[0]}` : "you@company.com", autocomplete: "email" });
  const btn = h("button.btn.primary", { type: "submit" }, "Email me a code");
  btn.onclick = async () => {
    err.textContent = "";
    if (!name.value.trim() || !email.value.trim()) return (err.textContent = "Enter your name and email.");
    busy(btn, true, "Email me a code");
    try {
      const r = await post("/auth/register", { email: email.value.trim(), full_name: name.value.trim() });
      renderRegisterVerify(root, onSignedIn, email.value.trim(), r.message, cfg);
    } catch (e) {
      err.textContent = e.message;
      busy(btn, false, "Email me a code");
    }
  };
  clear(root, card(
    h("div.title", "Create your PrimeProjects24 account"),
    h("label.field", "Full name", name),
    h("label.field", "Work email", email),
    domains.length ? h("div.small.muted", `Use your company email (${domains.map((d) => "@" + d).join(", ")}).`) : null,
    cfg.signup_mode === "approval" ? h("div.small.muted", "An administrator approves new accounts before you can sign in.") : null,
    err, btn,
    h("button.link.small", { type: "button", onclick: () => renderLogin(root, onSignedIn) }, "I already have an account")));
  name.focus();
}

function renderRegisterVerify(root, onSignedIn, email, message, cfg) {
  const err = h("div.error-text");
  const code = h("input.input", { inputMode: "numeric", maxLength: 6, placeholder: "6-digit code", autocomplete: "one-time-code" });
  const pw1 = h("input.input", { type: "password", autocomplete: "new-password" });
  const pw2 = h("input.input", { type: "password", autocomplete: "new-password" });
  const btn = h("button.btn.primary", { type: "submit" }, "Create account");
  btn.onclick = async () => {
    err.textContent = "";
    if (pw1.value !== pw2.value) return (err.textContent = "The passwords don't match.");
    busy(btn, true, "Create account");
    try {
      const r = await post("/auth/register/verify", { email, code: code.value.trim(), password: pw1.value });
      if (r.status === "active" && r.tokens) {
        adoptTokens(r.tokens);
        await loadMe();
        return onSignedIn();
      }
      clear(root, card(
        h("div.title", { style: { color: "var(--text)", fontWeight: 600 } }, "Almost there!"),
        h("p", { style: { margin: 0, lineHeight: 1.5 } }, r.message),
        h("button.btn.primary", { type: "button", onclick: () => renderLogin(root, onSignedIn) }, "Back to sign in")));
    } catch (e) {
      err.textContent = e.message;
      busy(btn, false, "Create account");
    }
  };
  clear(root, card(
    h("div.title", message),
    h("label.field", "Code from the email", code),
    h("label.field", "Choose a password", pw1),
    h("label.field", "Repeat password", pw2),
    h("div.small.muted", "At least 8 characters, with a letter and a number."),
    err, btn,
    h("div.row", { style: { justifyContent: "space-between" } },
      h("button.link.small", { type: "button", onclick: () => renderRegister(root, onSignedIn, cfg) }, "Use a different email"),
      h("button.link.small", { type: "button", onclick: () => renderLogin(root, onSignedIn) }, "Back to sign in"))));
  code.focus();
}
