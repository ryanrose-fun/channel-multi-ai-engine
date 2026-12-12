ALTER TABLE channel_keys ADD COLUMN expires_at INTEGER;
ALTER TABLE channel_keys ADD COLUMN last_seen INTEGER;
CREATE TABLE account_privacy (
  account TEXT PRIMARY KEY REFERENCES members(agency),
  zdr INTEGER NOT NULL CHECK(zdr IN (0,1)),
  blocked TEXT NOT NULL
) STRICT;
CREATE TABLE auto_topups (
 agency TEXT PRIMARY KEY REFERENCES wallets(agency), customer TEXT, setup_order TEXT,
 method TEXT, last_four TEXT, threshold_pence INTEGER NOT NULL DEFAULT 500,
 credit_pence INTEGER NOT NULL DEFAULT 2000, enabled INTEGER NOT NULL DEFAULT 0,
 pending TEXT, status TEXT NOT NULL DEFAULT ''
) STRICT;
