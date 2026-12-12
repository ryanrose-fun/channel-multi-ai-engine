import fs from 'node:fs';
const [catalogue, snapshot, destination] = process.argv.slice(2);
const read = file => JSON.parse(fs.readFileSync(file)).data;
const ids = new Set(read(catalogue).map(m=>m.id));
const {models,analytics,endpoint_perf} = read(snapshot);
if(!models.length || !Object.keys(analytics).length || !Object.keys(endpoint_perf).length) throw Error('Incomplete snapshot');
const seen = new Set();
const sql = [fs.readFileSync(new URL('./migrations/0005_openrouter_model_metrics.sql',import.meta.url),'utf8')];
const number = n => Number.isFinite(n) && n>=0 ? n : 'NULL';
const quote = s => "'"+s.replaceAll("'","''")+"'";
const fetched=quote(new Date().toISOString());
for(const m of models){
  const ep=m.endpoint, id=ep?.model_variant_slug || m.slug;
  if(!ids.has(id)||seen.has(id))continue;
  seen.add(id);
  const a=analytics[ep?.model_variant_permaslug || m.permaslug], p=endpoint_perf[ep?.id];
  let usage,unit='tokens';
  if(a){
    if(m.output_modalities.includes('video') && Number.isFinite(a.video_output_seconds)){usage=a.video_output_seconds/3600;unit='hours'}
    else if(m.output_modalities.includes('transcription') && Number.isFinite(a.stt_transcript_characters)){usage=a.stt_transcript_characters;unit='characters'}
    else usage=a.total_prompt_tokens+(a.total_completion_tokens||0);
  }
  sql.push(`INSERT OR REPLACE INTO openrouter_model_metrics VALUES (${quote(id)},${number(usage>0?usage:null)},${quote(unit)},${number(p?.p50_latency)},${number(p?.p50_throughput)},${fetched});`);
}
if(seen.size<ids.size*.9)throw Error('Unexpected catalogue coverage: '+seen.size);
sql.push(`DELETE FROM openrouter_model_metrics WHERE observed_at < ${fetched};`);
fs.writeFileSync(destination,sql.join('\n'));
console.log('Matched',seen.size,'catalogue IDs');
