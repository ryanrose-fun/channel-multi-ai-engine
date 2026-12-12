-- A verified identity can fund its workspace once, including existing linked accounts.
CREATE TABLE trial_grants (
  agency TEXT PRIMARY KEY REFERENCES wallets(agency),
  amount_micro_gbp INTEGER NOT NULL DEFAULT 250000 CHECK(amount_micro_gbp = 250000),
  granted_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE TRIGGER credit_trial AFTER INSERT ON trial_grants BEGIN
  UPDATE wallets SET available = available + NEW.amount_micro_gbp WHERE agency = NEW.agency;
END;
CREATE TRIGGER grant_verified_workspace AFTER INSERT ON oauth_identities BEGIN
  INSERT INTO trial_grants(agency) VALUES(NEW.agency) ON CONFLICT(agency) DO NOTHING;
END;
INSERT INTO trial_grants(agency) SELECT DISTINCT agency FROM oauth_identities;
