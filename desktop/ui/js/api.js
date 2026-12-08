// Server API client: base URL, tokens (with automatic refresh), uploads, downloads.

export const bus = new EventTarget();
export const emit = (type, detail) => bus.dispatchEvent(new CustomEvent(type, { detail }));
export const on = (type, fn) => bus.addEventListener(type, (e) => fn(e.detail));

import { SERVER_URL } from "./config.js";

const K_AUTH = "pp24.auth";
localStorage.removeItem("pp24.server"); // server address used to be typed in by users; now it's built in

export const session = {
  // Fixed at build time (config.js). "pp24.devServer" is only for automated tests.
  server: (localStorage.getItem("pp24.devServer") || SERVER_URL).trim().replace(/\/+$/, ""),
  auth: JSON.parse(localStorage.getItem(K_AUTH) || "null"), // {access, refresh, expiresAt}
  user: null,
};

export class ApiError extends Error {
  constructor(status, code, message) { super(message); this.status = status; this.code = code; }
}

function saveTokens(t) {
  session.auth = { access: t.access_token, refresh: t.refresh_token, expiresAt: Date.now() + t.expires_in * 1000 };
  localStorage.setItem(K_AUTH, JSON.stringify(session.auth));
  session.user = t.user;
}

/** Used after self-registration in "open" mode, which returns tokens directly. */
export function adoptTokens(t) {
  saveTokens(t);
}

/** Sign-up settings of a server (no sign-in needed). Null if unreachable. */
export async function publicConfig(server = session.server) {
  try {
    const r = await fetch(server.replace(/\/+$/, "") + "/api/public-config");
    return r.ok ? await r.json() : null;
  } catch {
    return null;
  }
}

export function clearSession() {
  session.auth = null;
  session.user = null;
  localStorage.removeItem(K_AUTH);
}

let refreshing = null;
/** Exchanges the refresh token for a new pair (one request at a time). */
export async function refreshTokens() {
  if (!session.auth?.refresh) throw new ApiError(401, "unauthorized", "Not signed in");
  refreshing ??= (async () => {
    try {
      const r = await fetch(session.server + "/api/auth/refresh", {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ refresh_token: session.auth.refresh }),
      });
      if (!r.ok) {
        if (r.status === 401) { clearSession(); emit("signed-out"); }
        throw new ApiError(r.status, "unauthorized", "Your session has ended. Please sign in again.");
      }
      saveTokens(await r.json());
    } finally {
      refreshing = null;
    }
  })();
  return refreshing;
}

/** Refreshes a little before expiry so WebSocket reconnects and downloads always have a valid token. */
export async function freshToken() {
  if (session.auth && session.auth.expiresAt - Date.now() < 60_000) await refreshTokens();
  return session.auth?.access;
}

export async function api(method, path, body, { retry = true } = {}) {
  await freshToken().catch(() => {});
  let r;
  try {
    r = await fetch(session.server + "/api" + path, {
      method,
      headers: { ...(body !== undefined ? { "Content-Type": "application/json" } : {}), ...(session.auth ? { Authorization: "Bearer " + session.auth.access } : {}) },
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new ApiError(0, "offline", "Cannot reach the server. Check your connection.");
  }
  if (r.status === 401 && retry && session.auth) {
    await refreshTokens();
    return api(method, path, body, { retry: false });
  }
  const data = r.headers.get("content-type")?.includes("json") ? await r.json() : null;
  if (!r.ok) throw new ApiError(r.status, data?.error, data?.message || `Request failed (${r.status})`);
  return data;
}
export const get = (p) => api("GET", p);
export const post = (p, b = {}) => api("POST", p, b);
export const patch = (p, b) => api("PATCH", p, b);
export const put = (p, b) => api("PUT", p, b);
export const del = (p) => api("DELETE", p);

// ---------- auth ----------
export async function login(email, password) {
  const t = await api("POST", "/auth/login", { email, password }, { retry: false });
  saveTokens(t);
  return t.user;
}
export async function changePassword(current_password, new_password) {
  const t = await post("/auth/change-password", { current_password, new_password });
  saveTokens(t);
  return t.user;
}
export async function logout() {
  try { if (session.auth) await post("/auth/logout", { refresh_token: session.auth.refresh }); } catch { /* offline is fine */ }
  clearSession();
}
export async function loadMe() {
  session.user = await get("/me");
  return session.user;
}

// ---------- files ----------
export const MAX_FILE = 100 * 1024 * 1024;

/** Sets (file) or removes (null) my profile picture; returns my updated profile. */
export async function setAvatar(file) {
  if (!file) return api("DELETE", "/me/avatar");
  if (file.size > 15 * 1024 * 1024) throw new ApiError(413, "too_large", "Pictures must be smaller than 15 MB");
  const fd = new FormData();
  fd.append("file", file, file.name);
  const r = await fetch(session.server + "/api/me/avatar", { method: "PUT", body: fd, headers: { Authorization: "Bearer " + await freshToken() } })
    .catch(() => { throw new ApiError(0, "offline", "Cannot reach the server"); });
  const data = await r.json().catch(() => null);
  if (!r.ok) throw new ApiError(r.status, data?.error, data?.message || "Upload failed");
  return data;
}

/** Uploads one file; onProgress(0..1). Resolves to the attachment. */
export async function upload(file, onProgress) {
  if (file.size > MAX_FILE) throw new ApiError(413, "too_large", `"${file.name}" is larger than 100 MB`);
  if (file.size === 0) throw new ApiError(400, "bad_request", `"${file.name}" is empty`);
  const token = await freshToken();
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", session.server + "/api/files");
    xhr.setRequestHeader("Authorization", "Bearer " + token);
    xhr.upload.onprogress = (e) => e.lengthComputable && onProgress?.(e.loaded / e.total);
    xhr.onload = () => {
      let data = null;
      try { data = JSON.parse(xhr.responseText); } catch { /* not json */ }
      xhr.status === 200 ? resolve(data) : reject(new ApiError(xhr.status, data?.error, data?.message || "Upload failed"));
    };
    xhr.onerror = () => reject(new ApiError(0, "offline", "Upload failed: cannot reach the server"));
    const fd = new FormData();
    fd.append("file", file, file.name);
    xhr.send(fd);
  });
}

/** URL usable in <img src> (token in the query). */
export function fileUrl(id) {
  return `${session.server}/api/files/${id}?token=${encodeURIComponent(session.auth?.access || "")}`;
}
