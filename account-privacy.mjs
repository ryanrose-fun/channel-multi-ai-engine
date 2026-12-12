import {directProviderNames} from './app/direct-routes.mjs';
import {sessionOwner,reply} from './accounts.mjs';

export async function privacy(req,env){
  const owner=await sessionOwner(req,env);
  if(!owner||req.headers.has('Authorization'))return reply({error:'Account sign-in required'},403);
  if(req.method==='GET'){
    const row=await env.DB.prepare('SELECT zdr,blocked FROM account_privacy WHERE account=?').bind(owner.agency).first();
    return reply({zdr:!!row?.zdr,blocked:JSON.parse(row?.blocked??'[]')});
  }
  if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
  const body=await req.json().catch(()=>null);
  if(typeof body?.zdr!=='boolean'||!Array.isArray(body.blocked)||body.blocked.some(p=>!['openai','anthropic','google',...Object.keys(directProviderNames)].includes(p)))return reply({error:'Invalid privacy settings'},400);
  await env.DB.prepare('INSERT OR REPLACE INTO account_privacy VALUES(?,?,?)').bind(owner.agency,Number(body.zdr),JSON.stringify([...new Set(body.blocked)])).run();
  return reply({ok:true});
}
