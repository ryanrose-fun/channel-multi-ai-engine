SELECT k.digest AS id,k.client,k.expires_at,k.last_seen,k.limit_micro_gbp,k.disabled,COALESCE((SELECT SUM(s.actual) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest),0) AS spent_micro_gbp,COALESCE((SELECT SUM(r.maximum) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL),0) AS held_micro_gbp,(SELECT COUNT(*) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest) AS settled_requests,(SELECT COUNT(*) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL) AS pending_requests
FROM channel_keys k
WHERE k.agency=? AND k.client IS NOT NULL
ORDER BY k.client,k.digest LIMIT -1 OFFSET ?
