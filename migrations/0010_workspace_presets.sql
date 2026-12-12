CREATE TABLE IF NOT EXISTS workspace_presets (
 agency TEXT NOT NULL REFERENCES wallets(agency),
 slug TEXT NOT NULL,
 config TEXT NOT NULL CHECK(json_valid(config)),
 PRIMARY KEY(agency,slug)
) STRICT;
