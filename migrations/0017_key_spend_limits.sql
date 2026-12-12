ALTER TABLE channel_keys ADD COLUMN limit_micro_gbp INTEGER
  CHECK(limit_micro_gbp IS NULL OR limit_micro_gbp BETWEEN 0 AND 9007199254740991);

ALTER TABLE reservations ADD COLUMN key_digest TEXT;
CREATE INDEX reservations_by_key ON reservations(key_digest);

CREATE TRIGGER enforce_key_spend_limit
BEFORE INSERT ON reservations
WHEN NEW.key_digest IS NOT NULL
BEGIN
  SELECT RAISE(ABORT, 'key spend limit exceeded')
  WHERE EXISTS (
    SELECT 1 FROM channel_keys k
    WHERE k.digest=NEW.key_digest AND k.limit_micro_gbp IS NOT NULL
  )
  AND COALESCE((
    SELECT SUM(CASE WHEN s.request IS NULL THEN r.maximum ELSE s.actual END)
    FROM reservations r LEFT JOIN settlements s USING(request)
    WHERE r.key_digest=NEW.key_digest
  ),0) + NEW.maximum > (
    SELECT limit_micro_gbp FROM channel_keys WHERE digest=NEW.key_digest
  );
END;
