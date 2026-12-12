CREATE TABLE IF NOT EXISTS workspace_model_rules (
  agency TEXT PRIMARY KEY REFERENCES wallets(agency),
  models TEXT CHECK(models IS NULL OR json_valid(models)),
  zdr INTEGER NOT NULL CHECK(zdr IN (0,1)),
  tools INTEGER NOT NULL CHECK(tools IN (0,1))
) STRICT;
