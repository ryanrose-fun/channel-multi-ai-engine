import {randomUUID} from 'node:crypto';

function safeUrl(value){
  if(typeof value!=='string'||value.length>2048)return false;
  try{
    const u=new URL(value),h=u.hostname.toLowerCase();
    if(u.protocol!=='https:'||u.username||u.password||u.hash||u.search)return false;
    if(h==='localhost'||h.endsWith('.localhost')||h.endsWith('.local')||h==='::1'||h==='127.0.0.1'||h==='0.0.0.0'||
      /^10\./.test(h)||/^192\.168\./.test(h)||/^172\.(1[6-9]|2\d|3[01])\./.test(h))return false;
    return true;
  }catch{return false}
}
function rowShape(row){return {id:row.id,name:row.name,model:row.model,url:row.url,weight:row.weight,enabled:!!row.enabled,created_at:row.created_at}}
export async function privateEndpoints(req,db,agency,client,reply){
  if(client!==null)return reply({error:'Workspace access required'},403);
  const path=new URL(req.url).pathname,prefix='/v1/private-endpoints';
  if(path===prefix){
    if(req.method==='GET'){
      const {results}=await db.prepare('SELECT id,name,model,url,weight,enabled,created_at FROM private_provider_endpoints WHERE agency=? ORDER BY created_at,id').bind(agency).all();
      return reply({data:results.map(rowShape)});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).some(k=>!['name','model','url','weight'].includes(k))||
      typeof body.name!=='string'||!body.name.trim()||body.name.trim().length>100||typeof body.model!=='string'||!body.model.trim()||body.model.length>200||
      !safeUrl(body.url)||!Number.isSafeInteger(body.weight)||body.weight<1||body.weight>100)
      return reply({error:'Supply a name, qualified model, safe HTTPS URL and weight from 1 to 100'},400);
    const id='ep_'+randomUUID();
    await db.prepare('INSERT INTO private_provider_endpoints(id,agency,name,model,url,weight) VALUES(?,?,?,?,?,?)')
      .bind(id,agency,body.name.trim(),body.model.trim(),body.url,body.weight).run();
    return reply({...rowShape(await db.prepare('SELECT id,name,model,url,weight,enabled,created_at FROM private_provider_endpoints WHERE id=? AND agency=?').bind(id,agency).first()),routing_status:'not_enabled_for_inference'},201);
  }
  const match=path.match(/^\/v1\/private-endpoints\/(ep_[0-9a-f-]{36})$/i);
  if(!match)return reply({error:'Unknown private endpoint'},404);
  const id=match[1];
  if(req.method==='GET'){
    const row=await db.prepare('SELECT id,name,model,url,weight,enabled,created_at FROM private_provider_endpoints WHERE id=? AND agency=?').bind(id,agency).first();
    return row?reply({...rowShape(row),routing_status:'not_enabled_for_inference'}):reply({error:'Unknown private endpoint'},404);
  }
  if(req.method==='PATCH'){
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).length!==1||typeof body.enabled!=='boolean')return reply({error:'Supply enabled as a boolean'},400);
    const result=await db.prepare('UPDATE private_provider_endpoints SET enabled=? WHERE id=? AND agency=?').bind(Number(body.enabled),id,agency).run();
    return result.meta.changes?reply({id,enabled:body.enabled,routing_status:'not_enabled_for_inference'}):reply({error:'Unknown private endpoint'},404);
  }
  if(req.method==='DELETE'){
    const result=await db.prepare('DELETE FROM private_provider_endpoints WHERE id=? AND agency=?').bind(id,agency).run();
    return result.meta.changes?reply({id,deleted:true}):reply({error:'Unknown private endpoint'},404);
  }
  return reply({error:'Use GET, PATCH or DELETE'},405);
}
