SELECT b.limit_micro_gbp, strftime('%Y-%m','now') AS month_utc, COALESCE(SUM(CASE WHEN s.request IS NOT NULL AND s.recorded_at >= strftime('%Y-%m-%d %H:%M:%S','now','start of month') AND s.recorded_at < strftime('%Y-%m-%d %H:%M:%S','now','start of month','+1 month') THEN s.actual ELSE 0 END),0) AS used_micro_gbp, COALESCE(SUM(CASE WHEN s.request IS NULL THEN r.maximum ELSE 0 END),0) AS held_micro_gbp FROM workspace_budgets b
LEFT JOIN reservations r ON r.agency=b.agency LEFT JOIN settlements s USING(request) WHERE b.agency=?
GROUP BY b.agency
