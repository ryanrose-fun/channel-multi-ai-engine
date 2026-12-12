CREATE TABLE IF NOT EXISTS key_provider_rules (
 digest TEXT PRIMARY KEY NOT NULL REFERENCES channel_keys(digest) ON DELETE CASCADE,
 agency TEXT NOT NULL REFERENCES wallets(agency),
 allowed_providers TEXT NOT NULL CHECK(json_valid(allowed_providers)),
 CHECK(json_type(allowed_providers)='array')
) STRICT;

CREATE INDEX IF NOT EXISTS key_provider_rules_by_agency ON key_provider_rules(agency,digest);
