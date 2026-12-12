CREATE TABLE IF NOT EXISTS hosted_models (
 id TEXT PRIMARY KEY, agency TEXT NOT NULL REFERENCES wallets(agency),
 filename TEXT NOT NULL, bytes INTEGER NOT NULL, upload_id TEXT,
 state TEXT NOT NULL DEFAULT 'uploading', created INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX IF NOT EXISTS hosted_models_workspace ON hosted_models(agency,created);
