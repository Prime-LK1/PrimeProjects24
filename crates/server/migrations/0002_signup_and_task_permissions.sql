-- Self-registration and per-user task permissions.

-- 'approved' for normal accounts; 'pending' for self-registered users waiting for an admin.
ALTER TABLE users ADD COLUMN approval_status TEXT NOT NULL DEFAULT 'approved'
    CHECK (approval_status IN ('approved','pending'));
-- How the account was created: 'admin' or 'self'.
ALTER TABLE users ADD COLUMN registered_via TEXT NOT NULL DEFAULT 'admin';

-- Task authorities granted by administrators (admins and super admins always have both).
ALTER TABLE users ADD COLUMN can_create_tasks INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN can_delete_tasks INTEGER NOT NULL DEFAULT 0;
UPDATE users SET can_create_tasks = 1, can_delete_tasks = 1 WHERE role IN ('super_admin','admin','manager');

-- Email verification codes for self-registration.
CREATE TABLE signup_codes (
    id          TEXT PRIMARY KEY,
    email       TEXT NOT NULL COLLATE NOCASE,
    full_name   TEXT NOT NULL,
    code_hash   TEXT NOT NULL,
    expires_at  INTEGER NOT NULL,
    attempts    INTEGER NOT NULL DEFAULT 0,
    used        INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);
CREATE INDEX idx_signup_email ON signup_codes(email, created_at);

-- Read receipts: a row each time a member catches up on a conversation. The time a member
-- first saw a message = the earliest read_at at or after the message was sent.
CREATE TABLE read_receipts (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    read_at         INTEGER NOT NULL
);
CREATE INDEX idx_read_receipts ON read_receipts(conversation_id, user_id, read_at);
