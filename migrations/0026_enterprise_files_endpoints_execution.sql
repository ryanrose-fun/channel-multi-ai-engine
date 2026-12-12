CREATE TABLE IF NOT EXISTS scim_users (
 id TEXT PRIMARY KEY NOT NULL,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 user_name TEXT NOT NULL CHECK(length(user_name) BETWEEN 1 AND 256),
 active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
 UNIQUE(agency,user_name)
) STRICT;
CREATE INDEX IF NOT EXISTS scim_users_workspace ON scim_users(agency,created_at);

CREATE TABLE IF NOT EXISTS workspace_files (
 id TEXT PRIMARY KEY NOT NULL,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 filename TEXT NOT NULL CHECK(length(filename) BETWEEN 1 AND 255),
 mime_type TEXT NOT NULL CHECK(length(mime_type) BETWEEN 3 AND 127),
 content TEXT NOT NULL,
 size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 0 AND 1000000),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX IF NOT EXISTS workspace_files_workspace ON workspace_files(agency,created_at);

CREATE TABLE IF NOT EXISTS private_provider_endpoints (
 id TEXT PRIMARY KEY NOT NULL,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
 model TEXT NOT NULL CHECK(length(model) BETWEEN 1 AND 200),
 url TEXT NOT NULL CHECK(length(url) BETWEEN 9 AND 2048),
 weight INTEGER NOT NULL CHECK(weight BETWEEN 1 AND 100),
 enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 UNIQUE(agency,name,model)
) STRICT;
CREATE INDEX IF NOT EXISTS private_provider_endpoints_workspace ON private_provider_endpoints(agency,created_at);

CREATE TABLE IF NOT EXISTS execution_containers (
 id TEXT PRIMARY KEY NOT NULL,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 network TEXT NOT NULL CHECK(network='none'),
 ttl_seconds INTEGER NOT NULL CHECK(ttl_seconds BETWEEN 30 AND 3600),
 status TEXT NOT NULL CHECK(status IN ('not_started','running','succeeded','failed','expired')),
 expires_at INTEGER NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX IF NOT EXISTS execution_containers_expiry ON execution_containers(expires_at);
CREATE TABLE IF NOT EXISTS execution_artifacts (
 id TEXT PRIMARY KEY NOT NULL,
 container_id TEXT NOT NULL REFERENCES execution_containers(id) ON DELETE CASCADE,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 255),
 content TEXT NOT NULL,
 size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 0 AND 256000),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX IF NOT EXISTS execution_artifacts_scope ON execution_artifacts(agency,container_id,created_at);
