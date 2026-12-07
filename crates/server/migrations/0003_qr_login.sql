-- One-time sign-in codes shown as a QR code in the desktop app and scanned by the phone.
CREATE TABLE qr_logins (
    id          TEXT PRIMARY KEY,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash  TEXT NOT NULL UNIQUE,
    expires_at  INTEGER NOT NULL,
    used_at     INTEGER,
    created_at  INTEGER NOT NULL
);
CREATE INDEX idx_qr_logins_user ON qr_logins(user_id);
