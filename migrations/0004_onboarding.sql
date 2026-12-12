CREATE TABLE members (
  email TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL UNIQUE REFERENCES wallets(agency),
  salt TEXT NOT NULL,
  verifier TEXT NOT NULL
) STRICT;
CREATE TABLE sessions (
  digest TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL REFERENCES wallets(agency),
  expires INTEGER NOT NULL
) STRICT;
CREATE INDEX sessions_expiry ON sessions(expires);
CREATE TABLE checkout_orders (
  id TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL REFERENCES wallets(agency),
  credit_pence INTEGER NOT NULL CHECK(credit_pence BETWEEN 2000 AND 100000),
  provider_id TEXT UNIQUE,
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
ALTER TABLE checkout_orders ADD COLUMN checked_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE checkout_orders ADD COLUMN resolved INTEGER NOT NULL DEFAULT 0;
