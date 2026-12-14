INSERT INTO openrouter_model_metrics
  (id,weekly_usage,usage_unit,latency_ms,throughput_tps,observed_at)
  SELECT value ->> 0,value ->> 1,value ->> 2,value ->> 3,value ->> 4,value ->> 5
  FROM json_each(?) WHERE 1
  ON CONFLICT(id) DO UPDATE SET weekly_usage=excluded.weekly_usage, usage_unit=excluded.usage_unit,
    latency_ms=excluded.latency_ms, throughput_tps=excluded.throughput_tps, observed_at=excluded.observed_at
  WHERE excluded.observed_at >= openrouter_model_metrics.observed_at
