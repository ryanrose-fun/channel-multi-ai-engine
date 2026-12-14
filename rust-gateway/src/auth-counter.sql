INSERT INTO auth_rate_limits(rate_key,window_started,attempts) VALUES(?,unixepoch(),1)
ON CONFLICT(rate_key) DO UPDATE SET window_started=CASE WHEN auth_rate_limits.window_started<=unixepoch()-60 THEN unixepoch() ELSE auth_rate_limits.window_started END,attempts=CASE WHEN auth_rate_limits.window_started<=unixepoch()-60 THEN 1 ELSE auth_rate_limits.attempts+1 END RETURNING attempts
