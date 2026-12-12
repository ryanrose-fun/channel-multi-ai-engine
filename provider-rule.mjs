import {embeddingModel} from './app/embeddings.mjs';

export async function providerRule(db,agency){
  const row=await db.prepare('SELECT providers FROM workspace_provider_rules WHERE agency=?').bind(agency).first();
  return row ? JSON.parse(row.providers) : null;
}

export async function manageProviderRule(req,db,agency,routes,reply){
  if(req.method==='GET')return reply({providers:await providerRule(db,agency)});
  if(req.method==='DELETE'){
    await db.prepare('DELETE FROM workspace_provider_rules WHERE agency=?').bind(agency).run();
    return reply({providers:null});
  }
  if(req.method!=='POST')return reply({error:'Use GET, POST or DELETE'},405);
  const body=await req.json().catch(()=>null);
  const providers=body?.providers;
  const known=new Set([...routes.values()].map(route=>route.provider));
  if(!Array.isArray(providers)||Object.keys(body).length!==1||providers.some(p=>!known.has(p))||new Set(providers).size!==providers.length)
    return reply({error:'Supply a providers array of unique connected provider slugs'},400);
  await db.prepare('INSERT INTO workspace_provider_rules(agency,providers) VALUES(?,?) ON CONFLICT(agency) DO UPDATE SET providers=excluded.providers')
    .bind(agency,JSON.stringify(providers)).run();
  return reply({providers});
}

export async function manageKeyRule(req,db,agency,digest,routes,reply){
  if(!/^[a-f0-9]{64}$/.test(digest))return reply({error:'Unknown client key'},404);
  const key=await db.prepare('SELECT digest FROM channel_keys WHERE digest=? AND agency=? AND client IS NOT NULL').bind(digest,agency).first();
  if(!key)return reply({error:'Unknown client key'},404);
  if(req.method==='GET'){
    const row=await db.prepare('SELECT allowed_providers FROM key_provider_rules WHERE digest=? AND agency=?').bind(digest,agency).first();
    return reply({allowed_providers:row?JSON.parse(row.allowed_providers):null});
  }
  if(req.method==='DELETE'){
    await db.prepare('DELETE FROM key_provider_rules WHERE digest=? AND agency=?').bind(digest,agency).run();
    return reply({allowed_providers:null});
  }
  if(req.method!=='PUT')return reply({error:'Use GET, PUT or DELETE'},405);
  const body=await req.json().catch(()=>null);
  const known=new Set([...routes.values()].map(route=>route.provider));
  if(!body||Object.keys(body).length!==1||!Array.isArray(body.allowed_providers)||
    body.allowed_providers.some(provider=>!known.has(provider))||new Set(body.allowed_providers).size!==body.allowed_providers.length)
    return reply({error:'Supply an allowed_providers list of unique connected providers'},400);
  await db.prepare('INSERT INTO key_provider_rules(digest,agency,allowed_providers) VALUES(?,?,?) ON CONFLICT(digest) DO UPDATE SET allowed_providers=excluded.allowed_providers')
    .bind(digest,agency,JSON.stringify(body.allowed_providers)).run();
  return reply({allowed_providers:body.allowed_providers});
}

export async function workspacePolicy(db,agency){
  const row=await db.prepare(`SELECT
    (SELECT providers FROM workspace_provider_rules WHERE agency=?1) providers,
    (SELECT config FROM workspace_routing WHERE agency=?1) routing,m.models,m.zdr,m.tools,p.zdr account_zdr,p.blocked FROM (SELECT ?1 agency) w
    LEFT JOIN workspace_model_rules m USING(agency) LEFT JOIN account_workspaces aw ON aw.agency=w.agency LEFT JOIN account_privacy p ON p.account=coalesce(aw.account,w.agency)`).bind(agency).first();
  return {...(row.routing?{routing:JSON.parse(row.routing)}:{}),account_zdr:!!row.account_zdr,blocked:JSON.parse(row.blocked??"[]"),providers:JSON.parse(row.providers),models:JSON.parse(row.models),zdr:!!row.zdr,tools:!!row.tools,key_providers:null};
}

export function permitsModel(policy,id,route){
  return (!policy || (
    (policy.providers===null || policy.providers.includes(route.provider)) &&
    (policy.key_providers==null || policy.key_providers.includes(route.provider)) &&
    (policy.models===null || policy.models.includes(id)) &&
    (!policy.blocked?.includes(route.provider)) && (!(policy.zdr||policy.account_zdr) || route.zdr===true) &&
    (!policy.tools || route.parameters?.includes('tools'))
  ));
}

export async function manageWorkspacePolicy(req,db,agency,routes,reply){
  if(req.method==='GET')return reply(await workspacePolicy(db,agency));
  if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
  const p=await req.json().catch(()=>null);
  const validList=(values,known)=>values===null || (Array.isArray(values) &&
    values.length<=known.size && new Set(values).size===values.length && values.every(v=>known.has(v)));
  if(!p || Object.keys(p).length!==4 || typeof p.zdr!=='boolean' || typeof p.tools!=='boolean' ||
    !validList(p.models,new Set([...routes.keys(),embeddingModel])) || !validList(p.providers,new Set([...routes.values()].map(r=>r.provider))))
    return reply({error:'Supply provider and model allowlists and both policy switches.'},400);
  const providerWrite=p.providers===null ? db.prepare('DELETE FROM workspace_provider_rules WHERE agency=?').bind(agency) :
    db.prepare('INSERT INTO workspace_provider_rules(agency,providers) VALUES(?,?) ON CONFLICT(agency) DO UPDATE SET providers=excluded.providers').bind(agency,JSON.stringify(p.providers));
  await db.batch([providerWrite,db.prepare(`INSERT INTO workspace_model_rules(agency,models,zdr,tools) VALUES(?,?,?,?)
    ON CONFLICT(agency) DO UPDATE SET models=excluded.models,zdr=excluded.zdr,tools=excluded.tools`)
    .bind(agency,p.models===null?null:JSON.stringify(p.models),Number(p.zdr),Number(p.tools))]);
  return reply(p);
}
