CREATE TABLE openai_usage (
  request TEXT PRIMARY KEY REFERENCES reservations(request),
  provider_id TEXT NOT NULL UNIQUE,
  model TEXT NOT NULL,
  input_tokens INTEGER NOT NULL,
  cached_tokens INTEGER NOT NULL,
  output_tokens INTEGER NOT NULL,
  usd_nano INTEGER NOT NULL,
  gbp_per_usd REAL NOT NULL,
  fx_date TEXT NOT NULL
) STRICT;
