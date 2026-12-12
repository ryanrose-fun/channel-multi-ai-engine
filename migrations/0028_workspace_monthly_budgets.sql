-- A single monthly GBP micro-unit spending cap for each workspace.
CREATE TABLE workspace_budgets (
  agency TEXT PRIMARY KEY NOT NULL REFERENCES wallets(agency) ON DELETE CASCADE,
  limit_micro_gbp INTEGER NOT NULL CHECK (
    limit_micro_gbp BETWEEN 0 AND 9007199254740991
  ),
  updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;

-- Settled actual charges in this UTC month and every still-open hold consume
-- the same workspace budget. Every pending hold remains counted across month end
-- until settlement/release; settled actuals consume their UTC settlement month.
CREATE TRIGGER enforce_workspace_monthly_budget
BEFORE INSERT ON reservations
WHEN EXISTS (
  SELECT 1 FROM workspace_budgets b WHERE b.agency=NEW.agency
)
BEGIN
  SELECT RAISE(ABORT, 'workspace monthly budget exceeded')
  WHERE COALESCE((
    SELECT SUM(CASE
      WHEN s.request IS NULL THEN r.maximum
      WHEN s.recorded_at >= strftime('%Y-%m-%d %H:%M:%S', 'now', 'start of month')
        AND s.recorded_at < strftime('%Y-%m-%d %H:%M:%S', 'now', 'start of month', '+1 month')
        THEN s.actual
      ELSE 0
    END)
    FROM reservations r
    LEFT JOIN settlements s USING(request)
    WHERE r.agency=NEW.agency
  ), 0) + NEW.maximum > (
    SELECT limit_micro_gbp FROM workspace_budgets WHERE agency=NEW.agency
  );
END;
