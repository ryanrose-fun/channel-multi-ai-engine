export function buildSnapshot(ids, data, observedAt) {
  const {models, analytics, endpoint_perf: performance} = data;
  if (!ids.size || !models?.length || !Object.keys(analytics || {}).length ||
      !Object.keys(performance || {}).length) throw Error('Incomplete OpenRouter snapshot');

  const rows = new Map();
  const metric = value => Number.isFinite(value) && value >= 0 ? value : null;
  for (const model of models) {
    const endpoint = model.endpoint;
    const id = endpoint?.model_variant_slug || model.slug;
    if (!ids.has(id) || rows.has(id)) continue;
    const usage = analytics[endpoint?.model_variant_permaslug || model.permaslug];
    const perf = performance[endpoint?.id];
    let total = null;
    let unit = 'tokens';
    if (model.output_modalities.includes('video') && Number.isFinite(usage?.video_output_seconds)) {
      total = usage.video_output_seconds / 3600;
      unit = 'hours';
    } else if (model.output_modalities.includes('transcription') && Number.isFinite(usage?.stt_transcript_characters)) {
      total = usage.stt_transcript_characters;
      unit = 'characters';
    } else if (Number.isFinite(usage?.total_prompt_tokens)) {
      total = usage.total_prompt_tokens + (usage.total_completion_tokens || 0);
    }
    rows.set(id, [id, metric(total > 0 ? total : null), unit, metric(perf?.p50_latency), metric(perf?.p50_throughput), observedAt]);
  }
  if (rows.size < ids.size * 0.9 || [1, 3, 4].some(i => !Array.from(rows.values()).some(row => row[i] !== null))) {
    throw Error('Insufficient OpenRouter metrics coverage');
  }
  return Array.from(rows.values());
}

export const upsert = `INSERT INTO openrouter_model_metrics
  (id,weekly_usage,usage_unit,latency_ms,throughput_tps,observed_at)
  SELECT value ->> 0,value ->> 1,value ->> 2,value ->> 3,value ->> 4,value ->> 5
  FROM json_each(?) WHERE 1
  ON CONFLICT(id) DO UPDATE SET weekly_usage=excluded.weekly_usage, usage_unit=excluded.usage_unit,
    latency_ms=excluded.latency_ms, throughput_tps=excluded.throughput_tps, observed_at=excluded.observed_at
  WHERE excluded.observed_at >= openrouter_model_metrics.observed_at`;
export const prune = 'DELETE FROM openrouter_model_metrics WHERE observed_at < ?';

export async function refreshMetrics(db, scheduledTime) {
  const response = await fetch('https://openrouter.ai/api/frontend/v1/public/catalog/models/find', {
    signal: AbortSignal.timeout(60000)
  });
  if (!response.ok) throw Error('OpenRouter returned HTTP ' + response.status);
  const {results} = await db.prepare('SELECT id FROM openrouter_models').all();
  const observedAt = new Date(scheduledTime).toISOString();
  const rows = buildSnapshot(new Set(results.map(row => row.id)), (await response.json()).data, observedAt);
  const statements = [];
  for (let start = 0; start < rows.length; start += 100) {
    statements.push(db.prepare(upsert).bind(JSON.stringify(rows.slice(start, start + 100))));
  }
  statements.push(db.prepare(prune).bind(observedAt));
  await db.batch(statements);
  console.log('OpenRouter metrics refreshed', observedAt, rows.length);
}
