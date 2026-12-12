import {selectRoutes} from './routing.mjs';
import {requestLimits} from './chat-messages.mjs';
const validSlug = value=>typeof value==='string' && /^[a-z0-9][a-z0-9-]{0,63}$/.test(value);
export function loadPreset(db,agency,slug){
  return db.prepare('SELECT config FROM workspace_presets WHERE agency=? AND slug=?').bind(agency,slug).first();
}
export async function presetManagement(req,db,agency,routes,reply){
  const path=new URL(req.url).pathname;
  const revisionPath=path.match(/^\/v1\/presets\/([a-z0-9][a-z0-9-]{0,63})\/revisions$/);
  const restorePath=path.match(/^\/v1\/presets\/([a-z0-9][a-z0-9-]{0,63})\/restore$/);
  if(revisionPath){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const {results}=await db.prepare('SELECT id,config,created_at FROM workspace_preset_revisions WHERE agency=? AND slug=? ORDER BY id DESC').bind(agency,revisionPath[1]).all();
    if(!results.length)return reply({error:'Unknown preset'},404);
    return reply({data:results.map(row=>({...row,config:JSON.parse(row.config)}))});
  }
  if(restorePath){
    if(req.method!=='POST')return reply({error:'Use POST'},405);
    const body=await req.json().catch(()=>null);
    if(!Number.isSafeInteger(body?.revision)||body.revision<1)return reply({error:'Supply a valid preset revision ID'},400);
    const revision=await db.prepare('SELECT config FROM workspace_preset_revisions WHERE agency=? AND slug=? AND id=?').bind(agency,restorePath[1],body.revision).first();
    if(!revision)return reply({error:'Unknown preset revision'},404);
    const config=JSON.parse(revision.config);
    await savePreset(db,agency,restorePath[1],config);
    return reply({slug:restorePath[1],config});
  }
  if(req.method==='GET'){
    const slugs=new URL(req.url).searchParams.getAll('slug');
    if(slugs.length){
      if(slugs.length!==1||!validSlug(slugs[0]))return reply({error:'Supply one valid preset slug'},400);
      const row=await loadPreset(db,agency,slugs[0]);
      return row?reply({data:{slug:slugs[0],config:JSON.parse(row.config)}}):reply({error:'Unknown preset'},404);
    }
    const {results}=await db.prepare('SELECT slug,config FROM workspace_presets WHERE agency=? ORDER BY slug').bind(agency).all();
    return reply({data:results.map(row=>({slug:row.slug,config:JSON.parse(row.config)}))});
  }
  if(req.method==='DELETE'){
    const slugs=new URL(req.url).searchParams.getAll('slug');
    if(slugs.length!==1||!validSlug(slugs[0]))return reply({error:'Supply one valid preset slug'},400);
    const slug=slugs[0];
    const removed=await db.prepare('DELETE FROM workspace_presets WHERE agency=? AND slug=?').bind(agency,slug).run();
    return removed.meta.changes?reply({deleted:slug}):reply({error:'Unknown preset'},404);
  }
  if(req.method!=='POST')return reply({error:'Use GET, POST or DELETE'},405);
  const body=await req.json().catch(()=>null);
  const config=body?.config;
  if(!validSlug(body?.slug)||!config||typeof config!=='object'||Array.isArray(config)||
    Object.keys(config).some(k=>!['model','models','provider','max_tokens'].includes(k))||JSON.stringify(config).length>4096)
    return reply({error:'Supply a slug and a model routing configuration'},400);
  if(config.max_tokens!==undefined && (!Number.isInteger(config.max_tokens)||config.max_tokens<1||config.max_tokens>requestLimits.max_completion_tokens))
    return reply({error:'Preset max_tokens must be an integer from 1 to '+requestLimits.max_completion_tokens},400);
  try{selectRoutes(config,routes);}catch(e){return reply({error:e.message},400);}
  await savePreset(db,agency,body.slug,config);
  return reply({slug:body.slug,config});
}

async function savePreset(db,agency,slug,config){
  const encoded=JSON.stringify(config);
  await db.batch([
    db.prepare('INSERT INTO workspace_presets(agency,slug,config) VALUES(?,?,?) ON CONFLICT(agency,slug) DO UPDATE SET config=excluded.config')
      .bind(agency,slug,encoded),
    db.prepare('INSERT INTO workspace_preset_revisions(agency,slug,config) VALUES(?,?,?)').bind(agency,slug,encoded)
  ]);
}
