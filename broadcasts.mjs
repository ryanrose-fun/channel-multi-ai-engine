import {randomUUID} from 'node:crypto';
const events=new Set(['request.completed','request.failed','batch.completed','batch.failed','credit.low']);
function safeHttps(value){
  if(typeof value!=='string'||value.length>2048)return false;
  try{
    const url=new URL(value),host=url.hostname.toLowerCase();
    if(url.protocol!=='https:'||url.username||url.password||url.hash)return false;
    if(['localhost','localhost.localdomain'].includes(host)||host.endsWith('.localhost')||host.endsWith('.local')||
      host==='127.0.0.1'||host==='::1'||/^10\./.test(host)||/^192\.168\./.test(host)||/^172\.(1[6-9]|2\d|3[01])\./.test(host))return false;
    return true;
  }catch{return false}
}
export async function broadcastDestinations(req,db,agency,reply){
  const path=new URL(req.url).pathname,prefix='/v1/broadcasts/destinations';
  if(path===prefix){
    if(req.method==='GET'){
      const {results}=await db.prepare('SELECT id,url,events,enabled,created_at FROM broadcast_destinations WHERE agency=? ORDER BY created_at,id').bind(agency).all();
      return reply({data:results.map(row=>({...row,events:JSON.parse(row.events),enabled:!!row.enabled}))});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).some(k=>!['url','events'].includes(k))||!safeHttps(body.url)||!Array.isArray(body.events)||
      !body.events.length||new Set(body.events).size!==body.events.length||body.events.some(event=>!events.has(event)))
      return reply({error:'Supply an HTTPS destination URL and supported unique event names'},400);
    const id='dest_'+randomUUID();
    await db.prepare('INSERT INTO broadcast_destinations(id,agency,url,events) VALUES(?,?,?,?)').bind(id,agency,body.url,JSON.stringify(body.events)).run();
    return reply({id,url:body.url,events:body.events,enabled:true,delivery_status:'not_dispatched'},201);
  }
  const match=path.match(/^\/v1\/broadcasts\/destinations\/(dest_[0-9a-f-]{36})$/);
  if(!match)return reply({error:'Unknown destination'},404);
  const id=match[1];
  if(req.method==='GET'){
    const row=await db.prepare('SELECT id,url,events,enabled,created_at FROM broadcast_destinations WHERE id=? AND agency=?').bind(id,agency).first();
    return row?reply({...row,events:JSON.parse(row.events),enabled:!!row.enabled,delivery_status:'not_dispatched'}):reply({error:'Unknown destination'},404);
  }
  if(req.method==='PATCH'){
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).length!==1||typeof body.enabled!=='boolean')return reply({error:'Supply enabled as a boolean'},400);
    const result=await db.prepare('UPDATE broadcast_destinations SET enabled=? WHERE id=? AND agency=?').bind(Number(body.enabled),id,agency).run();
    if(!result.meta.changes)return reply({error:'Unknown destination'},404);
    return reply({id,enabled:body.enabled});
  }
  if(req.method==='DELETE'){
    const result=await db.prepare('DELETE FROM broadcast_destinations WHERE id=? AND agency=?').bind(id,agency).run();
    return result.meta.changes?reply({id,deleted:true}):reply({error:'Unknown destination'},404);
  }
  return reply({error:'Use GET, PATCH or DELETE'},405);
}
