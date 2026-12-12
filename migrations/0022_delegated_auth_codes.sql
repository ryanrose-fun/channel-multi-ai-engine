CREATE TABLE IF NOT EXISTS delegated_auth_codes (
 code_digest TEXT PRIMARY KEY NOT NULL CHECK(length(code_digest)=64),
 agency TEXT NOT NULL REFERENCES wallets(agency),
 challenge TEXT NOT NULL CHECK(length(challenge)=43),
 redirect_uri TEXT NOT NULL,
 expires_at INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS delegated_auth_codes_expiry ON delegated_auth_codes(expires_at);
