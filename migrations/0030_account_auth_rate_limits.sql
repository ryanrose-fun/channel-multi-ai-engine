-- Store only a digest of the trusted edge IP used by account signup/login.
-- The fixed window matches the existing AUTH_LIMIT binding: 10 attempts/minute.
CREATE TABLE auth_rate_limits (
  rate_key TEXT PRIMARY KEY NOT NULL CHECK (
    length(rate_key)=64 AND rate_key NOT GLOB '*[^0-9a-f]*'
  ),
  window_started INTEGER NOT NULL,
  attempts INTEGER NOT NULL CHECK (attempts >= 1)
) STRICT;

CREATE INDEX auth_rate_limits_expiry ON auth_rate_limits(window_started);
