-- Task checklists. The creator (or an admin) writes the items; everyone on the task can tick them.
CREATE TABLE task_checklist (
    id          TEXT PRIMARY KEY,
    task_id     TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    text        TEXT NOT NULL,
    position    INTEGER NOT NULL,
    done_at     INTEGER,                     -- NULL = not ticked
    done_by     TEXT REFERENCES users(id),
    created_at  INTEGER NOT NULL
);
CREATE INDEX idx_checklist_task ON task_checklist(task_id, position);
