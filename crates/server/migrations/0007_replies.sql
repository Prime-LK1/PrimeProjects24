-- Replies: a message can quote an earlier message in the same chat.
ALTER TABLE messages ADD COLUMN reply_to_id TEXT REFERENCES messages(id) ON DELETE SET NULL;
