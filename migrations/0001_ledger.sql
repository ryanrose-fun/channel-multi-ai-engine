PRAGMA foreign_keys = ON;
-- Wallet amounts use millionths of a pound. Card receipts use whole pence.
CREATE TABLE wallets (
  agency TEXT PRIMARY KEY NOT NULL,
  available INTEGER NOT NULL DEFAULT 0 CHECK (available >= 0),
  held INTEGER NOT NULL DEFAULT 0 CHECK (held >= 0)
) STRICT;
CREATE TABLE clients (
  agency TEXT NOT NULL REFERENCES wallets(agency),
  client TEXT NOT NULL,
  PRIMARY KEY (agency, client)
) STRICT;
CREATE TABLE topups (
  payment TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL REFERENCES wallets(agency),
  credit_pence INTEGER NOT NULL CHECK (credit_pence BETWEEN 1 AND 1000000000),
  fee_pence INTEGER GENERATED ALWAYS AS ((credit_pence * 45 + 500) / 1000) STORED,
  paid_pence INTEGER NOT NULL CHECK (paid_pence = credit_pence + fee_pence),
  recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE TRIGGER topup_credit AFTER INSERT ON topups BEGIN
  UPDATE wallets SET available = available + NEW.credit_pence * 10000 WHERE agency = NEW.agency;
END;
CREATE TABLE reservations (
  request TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL,
  client TEXT NOT NULL,
  maximum INTEGER NOT NULL CHECK (maximum > 0),
  recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  FOREIGN KEY (agency, client) REFERENCES clients(agency, client)
) STRICT;
CREATE TRIGGER reserve_funds AFTER INSERT ON reservations BEGIN
  SELECT RAISE(ABORT, 'insufficient credit') WHERE
    (SELECT available FROM wallets WHERE agency = NEW.agency) < NEW.maximum;
  UPDATE wallets SET available = available - NEW.maximum, held = held + NEW.maximum
    WHERE agency = NEW.agency;
END;
CREATE TABLE settlements (
  request TEXT PRIMARY KEY NOT NULL REFERENCES reservations(request),
  actual INTEGER NOT NULL CHECK (actual >= 0),
  recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE TRIGGER settle_funds AFTER INSERT ON settlements BEGIN
  SELECT RAISE(ABORT, 'exceeds reservation') WHERE
    NEW.actual > (SELECT maximum FROM reservations WHERE request = NEW.request);
  UPDATE wallets SET available = available + r.maximum - NEW.actual, held = held - r.maximum
    FROM reservations AS r WHERE r.request = NEW.request AND wallets.agency = r.agency;
END;
CREATE INDEX reservations_by_client ON reservations(agency, client);
CREATE INDEX settlements_by_date ON settlements(recorded_at);
CREATE VIEW client_usage AS
  SELECT r.agency, r.client, substr(s.recorded_at,1,7) AS month_utc,
         count(*) AS settled_requests, sum(s.actual) AS usage_micro_gbp
  FROM settlements s JOIN reservations r USING(request)
  GROUP BY r.agency, r.client, month_utc;
