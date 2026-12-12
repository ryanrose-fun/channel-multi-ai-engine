CREATE TABLE IF NOT EXISTS batch_jobs (
 id TEXT PRIMARY KEY NOT NULL,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 client TEXT,
 idempotency_key TEXT NOT NULL CHECK(length(idempotency_key) BETWEEN 1 AND 128),
 request_hash TEXT NOT NULL CHECK(length(request_hash)=64),
 request_json TEXT NOT NULL CHECK(json_valid(request_json)),
 request_count INTEGER NOT NULL CHECK(request_count BETWEEN 1 AND 1000),
 status TEXT NOT NULL CHECK(status IN ('queued','running','cancelling','cancelled','completed','failed')),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
 UNIQUE(agency,client,idempotency_key)
) STRICT;

CREATE INDEX IF NOT EXISTS batch_jobs_queue ON batch_jobs(status,created_at);
CREATE INDEX IF NOT EXISTS batch_jobs_workspace ON batch_jobs(agency,client,created_at DESC);
