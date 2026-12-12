CREATE TABLE IF NOT EXISTS workspace_preset_revisions (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 agency TEXT NOT NULL,
 slug TEXT NOT NULL,
 config TEXT NOT NULL CHECK(json_valid(config)),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 FOREIGN KEY(agency,slug) REFERENCES workspace_presets(agency,slug) ON DELETE CASCADE
) STRICT;

CREATE INDEX IF NOT EXISTS workspace_preset_revisions_lookup
 ON workspace_preset_revisions(agency,slug,id DESC);
