const histories={throughput:'throughput-comparison',e2e:'latency-e2e-comparison',toolErrors:'tool-call-error-rate',structuredErrors:'structured-output-error-rate'};
const datasets = {
  ...histories,
  providers: 'endpoint', providerUptime: 'uptime-recent', pricing: 'effective-pricing', listed: 'listed-pricing',
  uptime: 'model-uptime-recent', benchmarks: 'benchmark-scores',
  apps: 'top-apps-for-model', activity: 'model-activity'
};

export async function modelDetail(request, env) {
  const url = new URL(request.url);
  const id = url.searchParams.get('id');
  const section = url.searchParams.get('section');
  if (request.method !== 'GET') return new Response(null, {status:405});
  if (!id || id.length > 300 || (section && !Object.hasOwn(datasets,section))) return new Response(null,{status:400});
  const row = await env.DB.prepare('SELECT metadata, weekly_usage, usage_unit, observed_at FROM openrouter_models LEFT JOIN openrouter_model_metrics USING(id) WHERE id=?').bind(id).first();
  if (!row) return new Response(null,{status:404});
  const model = JSON.parse(row.metadata);
  const options = {headers:{'Cache-Control':'public, max-age=300'}};
  if (!section) return Response.json({model,weeklyUsage:row.weekly_usage,unit:row.usage_unit,observedAt:row.observed_at},options);
  const [slug,variant='standard'] = (model.canonical_slug || id).split(':');
  const upstream = new URL('https://openrouter.ai/api/frontend/v1/public/stats/'+datasets[section]);
  upstream.searchParams.set('permaslug',slug);
  upstream.searchParams.set('variant',id.includes(':')?id.split(':').pop():variant);
  if(Object.hasOwn(histories,section)){
    upstream.searchParams.set('timeRange',url.searchParams.get('range')==='3d'?'3d':'1w');
    if(section.endsWith('Errors'))upstream.searchParams.delete('variant');
  }
  if (section==='pricing'||section==='listed') {
    upstream.searchParams.set('shape','chart');
    const range=url.searchParams.get('range');
    upstream.searchParams.set('range',['3d','1w','1m','3m','1y','all'].includes(range)?range:'3m');
  }
  const response=await fetch(upstream,{cf:{cacheTtlByStatus:{'200-299':1800,'400-599':0},cacheEverything:true},signal:AbortSignal.timeout(15000)});
  if(!response.ok)return new Response(null,{status:502});
  const {data}=await response.json();
  if(Object.hasOwn(histories,section)&&!Array.isArray(data))return new Response(null,{status:502});
  if(section==='providers')return Response.json((data||[]).map(e=>({
    id:e.id,name:e.provider_display_name||e.provider_name,region:e.declared_region||e.provider_region,
    quantization:e.quantization,prices:e.display_pricing,stats:e.stats
  })),options);
  if(section==='apps')return Response.json((data?.top_apps||[]).map(e=>({name:e.app?.title,requests:e.total_requests,tokens:e.total_tokens})),options);
  return Response.json(data??null,options);
}

