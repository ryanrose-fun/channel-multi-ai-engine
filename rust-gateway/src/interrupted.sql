SELECT r.request,NULL AS serving_provider,app.title AS app_title,coalesce(s.recorded_at,r.recorded_at) AS recorded_at,
  json_extract(d.attempts,'$[#-1].model') model,d.attempts AS routing_attempts,
  CASE WHEN s.request IS NULL THEN 'pending' ELSE 'released' END status,
  s.actual micro_gbp,CASE WHEN s.request IS NULL THEN r.maximum ELSE 0 END held_micro_gbp
  FROM reservations r JOIN routing_decisions d USING(request) LEFT JOIN request_apps app USING(request) LEFT JOIN settlements s USING(request)
  WHERE r.agency=? AND r.client=? AND substr(coalesce(s.recorded_at,r.recorded_at),1,7)=?
    AND (json_extract(d.attempts,'$[#-1].outcome')='uncertain' OR
      (s.actual=0 AND json_extract(d.attempts,'$[#-1].reason')='model_high_demand'))
