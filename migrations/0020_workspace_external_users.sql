CREATE TABLE workspace_external_users (
  id TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL REFERENCES wallets(agency),
  external_id TEXT NOT NULL,
  name TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(agency,external_id)
) STRICT;
CREATE INDEX workspace_external_users_by_agency
  ON workspace_external_users(agency,created_at,id);
