-- Newest app build published by the GitHub "Build apps" workflow (one row).
CREATE TABLE app_release (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    build        INTEGER NOT NULL,
    version      TEXT NOT NULL,
    download_url TEXT NOT NULL,
    released_at  INTEGER NOT NULL
);
