CREATE TABLE IF NOT EXISTS openrouter_models (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  context_length INTEGER,
  metadata TEXT NOT NULL CHECK (json_valid(metadata)),
  fetched_at TEXT NOT NULL
);
