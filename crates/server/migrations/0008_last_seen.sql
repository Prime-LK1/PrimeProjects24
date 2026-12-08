-- Presence: when the user's apps were last connected (set when the last connection closes).
ALTER TABLE users ADD COLUMN last_seen_at INTEGER;
