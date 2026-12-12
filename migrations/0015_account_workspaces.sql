CREATE TABLE account_workspaces (
  agency TEXT PRIMARY KEY REFERENCES wallets(agency),
  account TEXT NOT NULL REFERENCES members(agency),
  name TEXT NOT NULL,
  UNIQUE(account,name)
) STRICT;
CREATE TABLE workspace_selection (
  session TEXT PRIMARY KEY REFERENCES sessions(digest) ON DELETE CASCADE,
  agency TEXT NOT NULL REFERENCES account_workspaces(agency)
) STRICT;
CREATE TABLE workspace_ip_rules (
  agency TEXT PRIMARY KEY REFERENCES wallets(agency),
  addresses TEXT NOT NULL
) STRICT;
