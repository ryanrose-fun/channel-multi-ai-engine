import {createHash,randomUUID} from 'node:crypto';
const hash=value=>createHash('sha256').update(value).digest('hex');
export async function batches(req,db,agency,client,reply){
  const path=new URL(req.url).pathname;
  if(path==='/v1/batches'){
    if(req.method==='GET'){
      const {results}=client===null
        ? await db.prepare('SELECT id,status,request_count,created_at,updated_at FROM batch_jobs WHERE agency=? ORDER BY created_at DESC LIMIT 100').bind(agency).all()
        : await db.prepare('SELECT id,status,request_count,created_at,updated_at FROM batch_jobs WHERE agency=? AND client=? ORDER BY created_at DESC LIMIT 100').bind(agency,client).all();
      return reply({data:results});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const key=req.headers.get('Idempotency-Key');
    if(!key||key.length>128||!/^[\x21-\x7e]+$/.test(key))return reply({error:'Supply an Idempotency-Key header'},400);
    const body=await req.json().catch(()=>null);
    if(!body||Object.keys(body).length!==1||!Array.isArray(body.requests)||!body.requests.length||body.requests.length>1000||
      body.requests.some(row=>!row||typeof row!=='object'||Array.isArray(row)||typeof row.custom_id!=='string'||!row.custom_id.trim()||!row.body||typeof row.body!=='object'||Array.isArray(row.body))||
      new Set(body.requests.map(row=>row.custom_id)).size!==body.requests.length)
      return reply({error:'Supply 1 to 1000 requests with unique custom_id values and object bodies'},400);
    const serialized=JSON.stringify(body),bytes=new TextEncoder().encode(serialized).length;
    if(bytes>1_000_000)return reply({error:'Batch input is limited to 1,000,000 UTF-8 bytes'},413);
    const requestHash=hash(serialized);
    const existing=await db.prepare('SELECT id,request_hash FROM batch_jobs WHERE agency=? AND client IS ? AND idempotency_key=?').bind(agency,client,key).first();
    if(existing){
      if(existing.request_hash!==requestHash)return reply({error:'Idempotency-Key was already used with a different request'},409);
      const job=await db.prepare('SELECT id,status,request_count,created_at,updated_at FROM batch_jobs WHERE id=?').bind(existing.id).first();
      return reply(job,201);
    }
    const id='batch_'+randomUUID();
    const result=await db.prepare('INSERT INTO batch_jobs(id,agency,client,idempotency_key,request_hash,request_json,request_count,status) VALUES(?,?,?,?,?,?,?,?)')
      .bind(id,agency,client,key,requestHash,serialized,body.requests.length,'queued').run();
    if(!result.meta.changes){
      const raced=await db.prepare('SELECT id,request_hash,status,request_count,created_at,updated_at FROM batch_jobs WHERE agency=? AND client IS ? AND idempotency_key=?').bind(agency,client,key).first();
      if(!raced||raced.request_hash!==requestHash)return reply({error:'Idempotency-Key was already used with a different request'},409);
      return reply(raced,201);
    }
    return reply({id,status:'queued',request_count:body.requests.length},201);
  }
  const match=path.match(/^\/v1\/batches\/(batch_[0-9a-f-]{36})(?:\/(cancel|results))?$/);
  if(!match)return reply({error:'Unknown batch'},404);
  const [,id,action]=match;
  const scope='agency=? AND id=?'+(client===null?'':' AND client=?');
  const params=client===null?[agency,id]:[agency,id,client];
  const job=await db.prepare('SELECT id,status,request_count,created_at,updated_at,request_json FROM batch_jobs WHERE '+scope).bind(...params).first();
  if(!job)return reply({error:'Unknown batch'},404);
  if(action==='cancel'){
    if(req.method!=='POST')return reply({error:'Use POST'},405);
    if(job.status==='queued'||job.status==='cancelling'){
      await db.prepare("UPDATE batch_jobs SET status='cancelled',updated_at=unixepoch() WHERE id=? AND agency=? AND status IN ('queued','cancelling')").bind(id,agency).run();
      return reply({id,status:'cancelled'});
    }
    return reply({id,status:job.status});
  }
  if(action==='results'){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    if(job.status!=='completed'&&job.status!=='failed')return reply({error:'Batch results are not ready',id,status:job.status},202);
    const items=JSON.parse(job.request_json).requests.map(request=>({custom_id:request.custom_id,status:'unavailable'}));
    return reply({id,data:items});
  }
  if(req.method!=='GET')return reply({error:'Use GET'},405);
  return reply({id:job.id,status:job.status,request_count:job.request_count,created_at:job.created_at,updated_at:job.updated_at});
}
