CREATE TABLE IF NOT EXISTS oauth_identities (
  provider TEXT NOT NULL,
  subject TEXT NOT NULL,
  agency TEXT NOT NULL REFERENCES wallets(agency),
  PRIMARY KEY(provider,subject),
  UNIQUE(agency,provider)
) STRICT;
