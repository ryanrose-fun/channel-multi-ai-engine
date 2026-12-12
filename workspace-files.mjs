import {randomUUID} from 'node:crypto';

const maxBytes=1_000_000;
function validName(name){return typeof name==='string'&&name.trim().length>0&&name.trim().length<=255&&!/[\\/\0]/.test(name)}
export async function workspaceFiles(req,db,agency,client,reply){
  if(client!==null)return reply({error:'Workspace access required'},403);
  const path=new URL(req.url).pathname,prefix='/v1/files';
  if(path===prefix){
    if(req.method==='GET'){
      const {results}=await db.prepare('SELECT id,filename,mime_type,size_bytes,created_at FROM workspace_files WHERE agency=? ORDER BY created_at,id').bind(agency).all();
      return reply({data:results});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).some(k=>!['filename','mime_type','content'].includes(k))||!validName(body.filename)||
      typeof body.mime_type!=='string'||body.mime_type.length>127||!/^[-\w.+]+\/[-\w.+]+$/.test(body.mime_type)||typeof body.content!=='string')
      return reply({error:'Supply a safe filename, MIME type and UTF-8 text content'},400);
    const size=new TextEncoder().encode(body.content).length;
    if(size>maxBytes)return reply({error:'File exceeds the 1,000,000 byte limit'},413);
    const id='file_'+randomUUID();
    await db.prepare('INSERT INTO workspace_files(id,agency,filename,mime_type,content,size_bytes) VALUES(?,?,?,?,?,?)')
      .bind(id,agency,body.filename.trim(),body.mime_type,body.content,size).run();
    return reply({id,filename:body.filename.trim(),mime_type:body.mime_type,size_bytes:size},201);
  }
  const match=path.match(/^\/v1\/files\/(file_[0-9a-f-]{36})$/i);
  if(!match)return reply({error:'Unknown file'},404);
  const id=match[1];
  if(req.method==='GET'){
    const row=await db.prepare('SELECT id,filename,mime_type,content,size_bytes,created_at FROM workspace_files WHERE id=? AND agency=?').bind(id,agency).first();
    return row?reply(row):reply({error:'Unknown file'},404);
  }
  if(req.method==='DELETE'){
    const result=await db.prepare('DELETE FROM workspace_files WHERE id=? AND agency=?').bind(id,agency).run();
    return result.meta.changes?new Response(null,{status:204}):reply({error:'Unknown file'},404);
  }
  return reply({error:'Use GET or DELETE'},405);
}
