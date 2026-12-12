import {randomUUID} from 'node:crypto';

const userSchema='urn:ietf:params:scim:schemas:core:2.0:User';
const userPath='/scim/v2/Users';
function representation(row){
  return {schemas:[userSchema],id:row.id,userName:row.user_name,active:!!row.active,
    meta:{resourceType:'User',created:row.created_at,lastModified:row.updated_at,location:userPath+'/'+row.id}};
}
export async function scimUsers(req,db,agency,reply){
  const path=new URL(req.url).pathname;
  if(path===userPath){
    if(req.method==='GET'){
      const {results}=await db.prepare('SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE agency=? ORDER BY created_at,id').bind(agency).all();
      const users=results.map(representation);
      return reply({schemas:['urn:ietf:params:scim:api:messages:2.0:ListResponse'],totalResults:users.length,startIndex:1,itemsPerPage:users.length,Resources:users});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const body=await req.json().catch(()=>null);
    const username=typeof body?.userName==='string'?body.userName.trim():'';
    if(!body||!username||username.length>256||!Array.isArray(body.schemas)||!body.schemas.includes(userSchema)||
      (body.active!==undefined&&typeof body.active!=='boolean'))return reply({error:'Supply a SCIM User with userName and the core User schema'},400);
    const id=randomUUID();
    try{await db.prepare('INSERT INTO scim_users(id,agency,user_name,active) VALUES(?,?,?,?)').bind(id,agency,username,body.active===false?0:1).run();}
    catch(e){if(String(e).includes('UNIQUE constraint'))return reply({error:'A user with this userName already exists'},409);throw e;}
    return reply(representation(await db.prepare('SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE id=? AND agency=?').bind(id,agency).first()),201);
  }
  const match=path.match(/^\/scim\/v2\/Users\/([0-9a-f-]{36})$/i);
  if(!match)return reply({error:'Unknown SCIM resource'},404);
  const id=match[1];
  const row=await db.prepare('SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE id=? AND agency=?').bind(id,agency).first();
  if(!row)return reply({error:'Unknown SCIM user'},404);
  if(req.method==='GET')return reply(representation(row));
  if(req.method==='DELETE'){
    await db.prepare('DELETE FROM scim_users WHERE id=? AND agency=?').bind(id,agency).run();
    return new Response(null,{status:204});
  }
  if(req.method==='PATCH'){
    const body=await req.json().catch(()=>null),operation=body?.Operations;
    if(!Array.isArray(operation)||operation.length!==1||operation[0]?.op?.toLowerCase()!=='replace'||
      !operation[0].value||typeof operation[0].value.active!=='boolean')return reply({error:'Use one SCIM replace operation for active'},400);
    await db.prepare('UPDATE scim_users SET active=?,updated_at=unixepoch() WHERE id=? AND agency=?').bind(Number(operation[0].value.active),id,agency).run();
    return reply(representation(await db.prepare('SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE id=? AND agency=?').bind(id,agency).first()));
  }
  return reply({error:'Use GET, PATCH or DELETE'},405);
}
