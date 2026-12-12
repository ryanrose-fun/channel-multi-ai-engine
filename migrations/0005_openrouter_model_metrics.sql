CREATE TABLE IF NOT EXISTS openrouter_model_metrics (
  id TEXT PRIMARY KEY REFERENCES openrouter_models(id) ON DELETE CASCADE,
  weekly_usage REAL, usage_unit TEXT, latency_ms REAL, throughput_tps REAL,
  observed_at TEXT NOT NULL
);
