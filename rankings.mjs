const windows=new Set(['7d']);
export async function rankings(req,db,reply){
  if(req.method!=='GET')return reply({error:'Use GET'},405);
  const params=new URL(req.url).searchParams,window=params.get('window')??'7d';
  if(!windows.has(window)||params.getAll('window').length>1)return reply({error:'Only the 7d public weekly snapshot is available'},400);
  const {results}=await db.prepare(`SELECT id AS model,weekly_usage,usage_unit,latency_ms,throughput_tps,observed_at
    FROM openrouter_model_metrics WHERE weekly_usage IS NOT NULL AND weekly_usage>=0
    ORDER BY weekly_usage DESC,id LIMIT 100`).all();
  const asOf=results.reduce((latest,row)=>row.observed_at>latest?row.observed_at:latest,'')||new Date().toISOString();
  return reply({data:results.map((row,index)=>({rank:index+1,...row})),as_of:asOf,window,
    source:'OpenRouter public catalogue metrics',privacy:'Channel tenant usage is not included'});
}
