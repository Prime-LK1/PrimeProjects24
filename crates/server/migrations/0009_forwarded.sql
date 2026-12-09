-- Forwarded messages are labelled "Forwarded" (the original chat and author are not revealed).
ALTER TABLE messages ADD COLUMN forwarded INTEGER NOT NULL DEFAULT 0;
