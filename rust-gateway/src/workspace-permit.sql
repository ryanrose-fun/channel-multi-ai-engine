SELECT 1 AS allowed FROM (SELECT ?1 AS agency) k
LEFT JOIN workspace_provider_rules w ON w.agency=k.agency
LEFT JOIN workspace_model_rules m ON m.agency=k.agency
LEFT JOIN account_workspaces aw ON aw.agency=k.agency
LEFT JOIN account_privacy a ON a.account=coalesce(aw.account,k.agency)
WHERE 1=1
 AND (w.providers IS NULL OR ?2 IN (SELECT value FROM json_each(w.providers)))
 AND (m.models IS NULL OR ?3 IN (SELECT value FROM json_each(m.models)))
 AND NOT EXISTS (SELECT 1 FROM json_each(a.blocked) WHERE value=?2)
 AND coalesce(m.zdr,0)=0 AND coalesce(a.zdr,0)=0
 AND (coalesce(m.tools,0)=0 OR (?2 IN ('openai','anthropic') AND ?3 <> 'text-embedding-3-small'))
