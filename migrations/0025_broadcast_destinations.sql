CREATE TABLE IF NOT EXISTS broadcast_destinations (
 id TEXT PRIMARY KEY NOT NULL,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 url TEXT NOT NULL CHECK(length(url) BETWEEN 9 AND 2048),
 events TEXT NOT NULL CHECK(json_valid(events) AND json_type(events)='array'),
 enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE INDEX IF NOT EXISTS broadcast_destinations_workspace ON broadcast_destinations(agency,created_at);
