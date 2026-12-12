import {randomUUID} from 'node:crypto';

const maxFileBytes=256_000;
export async function executionArtifacts(req,db,agency,client,reply){
  if(client!==null)return reply({error:'Workspace access required'},403);
  const path=new URL(req.url).pathname;
  if(path==='/v1/containers'){
    if(req.method!=='POST')return reply({error:'Use POST'},405);
    const body=await req.json().catch(()=>null),ttl=body?.ttl_seconds??300;
    if(!body||Object.keys(body).some(k=>!['network','ttl_seconds'].includes(k))||body.network!=='none'||!Number.isSafeInteger(ttl)||ttl<30||ttl>3600)
      return reply({error:'Containers require network:none and ttl_seconds from 30 to 3600'},400);
    const id='box_'+randomUUID();
    await db.prepare("INSERT INTO execution_containers(id,agency,network,ttl_seconds,status,expires_at) VALUES(?,?,?,?,'not_started',unixepoch()+?)")
      .bind(id,agency,'none',ttl,ttl).run();
    return reply({id,status:'not_started',network:'none',ttl_seconds:ttl},201);
  }
  const fileMatch=path.match(/^\/v1\/containers\/(box_[0-9a-f-]{36})\/files(?:\/(art_[0-9a-f-]{36}))?$/i);
  if(!fileMatch)return reply({error:'Unknown execution resource'},404);
  const [,containerId,artifactId]=fileMatch;
  const box=await db.prepare('SELECT id FROM execution_containers WHERE id=? AND agency=? AND expires_at>unixepoch()').bind(containerId,agency).first();
  if(!box)return reply({error:'Unknown or expired container'},404);
  if(!artifactId){
    if(req.method!=='POST')return reply({error:'Use POST'},405);
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).some(k=>!['name','content'].includes(k))||typeof body.name!=='string'||!body.name.trim()||body.name.length>255||
      /[\\/\0]/.test(body.name)||typeof body.content!=='string'||new TextEncoder().encode(body.content).length>maxFileBytes)
      return reply({error:'Supply a safe artifact name and text content up to 256,000 bytes'},400);
    const id='art_'+randomUUID();
    await db.prepare('INSERT INTO execution_artifacts(id,container_id,agency,name,content,size_bytes) VALUES(?,?,?,?,?,?)')
      .bind(id,containerId,agency,body.name.trim(),body.content,new TextEncoder().encode(body.content).length).run();
    return reply({id,name:body.name.trim(),size_bytes:new TextEncoder().encode(body.content).length},201);
  }
  if(req.method==='GET'){
    const row=await db.prepare('SELECT id,name,content,size_bytes,created_at FROM execution_artifacts WHERE id=? AND container_id=? AND agency=?').bind(artifactId,containerId,agency).first();
    return row?reply(row):reply({error:'Unknown artifact'},404);
  }
  if(req.method==='DELETE'){
    const result=await db.prepare('DELETE FROM execution_artifacts WHERE id=? AND container_id=? AND agency=?').bind(artifactId,containerId,agency).run();
    return result.meta.changes?reply({id:artifactId,deleted:true}):reply({error:'Unknown artifact'},404);
  }
  return reply({error:'Use GET or DELETE'},405);
}
