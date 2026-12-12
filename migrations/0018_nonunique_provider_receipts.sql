-- A provider receipt ID is useful for lookup but is not Channel's idempotency
-- key. The Channel request ID is the unique key for usage and settlement.
CREATE TABLE openai_usage_rebuild (
  request TEXT PRIMARY KEY REFERENCES reservations(request),
  provider_id TEXT NOT NULL,
  model TEXT NOT NULL,
  input_tokens INTEGER NOT NULL,
  cached_tokens INTEGER NOT NULL,
  output_tokens INTEGER NOT NULL,
  usd_nano INTEGER NOT NULL,
  gbp_per_usd REAL NOT NULL,
  fx_date TEXT NOT NULL
) STRICT;

INSERT INTO openai_usage_rebuild
  (request,provider_id,model,input_tokens,cached_tokens,output_tokens,usd_nano,gbp_per_usd,fx_date)
SELECT request,provider_id,model,input_tokens,cached_tokens,output_tokens,usd_nano,gbp_per_usd,fx_date
FROM openai_usage;

DROP TABLE openai_usage;
ALTER TABLE openai_usage_rebuild RENAME TO openai_usage;
CREATE INDEX openai_usage_by_provider_receipt ON openai_usage(provider_id);
