export async function clientKeys(req,db,agency,reply){
  const path=new URL(req.url).pathname;
  if(path==='/v1/keys'){
    if(req.method==='GET'){
      const values=new URL(req.url).searchParams.getAll('offset');
      const offset=Number(values[0]??0);
      if(values.length>1 || values.some(value=>!/^\d+$/.test(value)) || !Number.isSafeInteger(offset))return reply({error:'Supply one non-negative integer offset'},400);
      const {results}=await db.prepare(`SELECT k.digest AS id,k.client,k.expires_at,k.last_seen,k.limit_micro_gbp,k.disabled,
        COALESCE((SELECT SUM(s.actual) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest),0) AS spent_micro_gbp,
        COALESCE((SELECT SUM(r.maximum) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL),0) AS held_micro_gbp,
        (SELECT COUNT(*) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest) AS settled_requests,
        (SELECT COUNT(*) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL) AS pending_requests
        FROM channel_keys k WHERE k.agency=? AND k.client IS NOT NULL ORDER BY k.client,k.digest LIMIT -1 OFFSET ?`).bind(agency,offset).all();

      return reply({data:results});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const body=await req.json().catch(()=>null);
    if(typeof body?.client!=='string'||!body.client.trim())return reply({error:'Supply an existing client name'},400);
    if(Object.keys(body).some(field=>!['client','days','expires_at','limit_micro_gbp'].includes(field)))
      return reply({error:'Key creation accepts client, days, expires_at and limit_micro_gbp.'},400);
    const days=body.days;
    if(days!==undefined && (!Number.isInteger(days)||days<1||days>365))return reply({error:'Choose 1 to 365 days'},400);
    const limit=body.limit_micro_gbp;
    if(limit!==undefined && limit!==null && (!Number.isSafeInteger(limit)||limit<0))
      return reply({error:'Supply a non-negative safe integer for spend cap'},400);
    const limitMicroGbp=limit??null;
    let expiry=null;
    if(body.expires_at!=null){
      const timestamp=body.expires_at;
      const date=new Date(typeof timestamp==='string'?timestamp:NaN);
      const now=Math.floor(Date.now()/1000);
      expiry=Math.floor(date.getTime()/1000);
      if(days!==undefined || typeof timestamp!=='string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(timestamp) ||
         !Number.isFinite(expiry) || date.toISOString().replace('.000Z','Z')!==timestamp || expiry<=now || expiry>now+365*86400)
        return reply({error:'Use either days or a future UTC expires_at (YYYY-MM-DDTHH:mm:ssZ) within 365 days'},400);
    }
    const key='ch_'+Array.from(crypto.getRandomValues(new Uint8Array(32)),v=>v.toString(16).padStart(2,'0')).join('');
    const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(key));
    const id=Array.from(new Uint8Array(digest),v=>v.toString(16).padStart(2,'0')).join('');
    const write=await db.prepare('INSERT INTO channel_keys(digest,agency,client,expires_at,limit_micro_gbp) SELECT ?,agency,client,coalesce(?,unixepoch()+?),? FROM clients WHERE agency=? AND client=?').bind(id,expiry,days===undefined?null:days*86400,limitMicroGbp,agency,body.client).run();
    if(!write.meta.changes)return reply({error:'Unknown client'},404);
    return reply({id,client:body.client,key,limit_micro_gbp:limitMicroGbp},201);
  }
  if(req.method==='GET'){
    const id=path.slice('/v1/keys/'.length);
    const record=await db.prepare(`SELECT k.digest AS id,k.client,k.expires_at,k.last_seen,k.limit_micro_gbp,k.disabled,
      COALESCE((SELECT SUM(s.actual) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest),0) AS spent_micro_gbp,
      COALESCE((SELECT SUM(r.maximum) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL),0) AS held_micro_gbp,
      (SELECT COUNT(*) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest) AS settled_requests,
      (SELECT COUNT(*) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL) AS pending_requests
      FROM channel_keys k WHERE k.digest=? AND k.agency=? AND k.client IS NOT NULL`).bind(id,agency).first();
    return record?reply({data:record}):reply({error:'Unknown client key'},404);
  }
if (req.method === 'POST' || req.method === 'PATCH') {
    const id=path.slice('/v1/keys/'.length),body=await req.json().catch(()=>null);
    if(!body||typeof body!=='object'||Array.isArray(body)||Object.keys(body).some(field=>!['days','disabled'].includes(field)))
      return reply({error:'Key updates accept days and disabled.'},400);
    if(body.days===undefined&&body.disabled===undefined)return reply({error:'Supply days or disabled'},400);
    if(body.days!==undefined&&(!Number.isInteger(body.days)||body.days<1||body.days>365))return reply({error:'Choose 1 to 365 days'},400);
    if(body.disabled!==undefined&&typeof body.disabled!=='boolean')return reply({error:'disabled must be a boolean'},400);
    const writes=[];
    if(body.days!==undefined)writes.push(db.prepare('UPDATE channel_keys SET expires_at=unixepoch()+? WHERE digest=? AND agency=? AND client IS NOT NULL AND (expires_at IS NULL OR expires_at>unixepoch())').bind(body.days*86400,id,agency));
    if(body.disabled!==undefined)writes.push(db.prepare('UPDATE channel_keys SET disabled=? WHERE digest=? AND agency=? AND client IS NOT NULL').bind(body.disabled?1:0,id,agency));
    const results=await db.batch(writes);
    if(body.days!==undefined&&!results[0].meta.changes)return reply({error:'Unknown or expired key'},404);
    if(body.disabled!==undefined){
      const result=results[body.days===undefined?0:1];
      if(!result.meta.changes){
        const exists=await db.prepare('SELECT 1 AS found FROM channel_keys WHERE digest=? AND agency=? AND client IS NOT NULL').bind(id,agency).first();
        if(!exists)return reply({error:'Unknown or expired key'},404);
      }
    }
    return reply({ok:true});
  }
  if(req.method!=='DELETE')return reply({error:'Use DELETE'},405);
  const id=path.slice('/v1/keys/'.length);
  if(!/^[a-f0-9]{64}$/.test(id))return reply({error:'Unknown client key'},404);
  const deleted=await db.prepare('DELETE FROM channel_keys WHERE agency=? AND digest=? AND client IS NOT NULL').bind(agency,id).run();
  return deleted.meta.changes?reply({id,revoked:true}):reply({error:'Unknown client key'},404);
}
