CREATE TABLE IF NOT EXISTS workspace_provider_rules (
  agency TEXT PRIMARY KEY REFERENCES wallets(agency),
  providers TEXT NOT NULL CHECK(json_valid(providers))
) STRICT;
