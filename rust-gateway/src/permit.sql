SELECT 1 AS allowed FROM channel_keys k
LEFT JOIN workspace_provider_rules w ON w.agency=k.agency
LEFT JOIN workspace_model_rules m ON m.agency=k.agency
LEFT JOIN key_provider_rules p ON p.agency=k.agency AND p.digest=k.digest
LEFT JOIN account_workspaces aw ON aw.agency=k.agency
LEFT JOIN account_privacy a ON a.account=coalesce(aw.account,k.agency)
LEFT JOIN workspace_ip_rules ip ON ip.agency=k.agency
WHERE k.digest=?1 AND k.disabled=0 AND (k.expires_at IS NULL OR k.expires_at>unixepoch())
 AND (ip.addresses IS NULL OR ?2 IN (SELECT value FROM json_each(ip.addresses)))
 AND (w.providers IS NULL OR ?3 IN (SELECT value FROM json_each(w.providers)))
 AND (p.allowed_providers IS NULL OR ?3 IN (SELECT value FROM json_each(p.allowed_providers)))
 AND (m.models IS NULL OR ?4 IN (SELECT value FROM json_each(m.models)))
 AND NOT EXISTS (SELECT 1 FROM json_each(a.blocked) WHERE value=?3)
 AND coalesce(m.zdr,0)=0 AND coalesce(a.zdr,0)=0
 AND (coalesce(m.tools,0)=0 OR (?3 IN ('openai','anthropic') AND ?4 <> 'text-embedding-3-small'))
