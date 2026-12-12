const partSize=8*1024*1024;
const gib=1024**3;
const json=(body,status=200)=>Response.json(body,{status,headers:{'Cache-Control':'no-store'}});

export async function hosting(req,env,agency,path){
 const db=env.DB, bucket=env.MODEL_FILES;
 if(path==='/v1/hosting'){
   if(req.method==='GET'){
     const rows=await db.prepare('SELECT id,filename,bytes,state FROM hosted_models WHERE agency=? ORDER BY created DESC').bind(agency).all();
     return json({models:rows.results});
   }
   if(req.method!=='POST')return json({error:'Use GET or POST'},405);
   const input=await req.json().catch(()=>null);
   if(!input || typeof input.filename!=='string'||!/^.{1,150}\.gguf$/i.test(input.filename)||/[\\/\u0000-\u001f]/.test(input.filename)||
     !Number.isSafeInteger(input.bytes)||input.bytes<4||input.bytes>16*gib)return json({error:'Choose a GGUF model up to 16 GiB.'},400);
   const id=crypto.randomUUID(),key=agency+'/'+id;
   const inserted=await db.prepare(`INSERT INTO hosted_models(id,agency,filename,bytes)
     SELECT ?,?,?,? WHERE (SELECT COALESCE(SUM(bytes),0) FROM hosted_models WHERE agency=?) + ? <= ?
     AND (SELECT COUNT(*) FROM hosted_models WHERE agency=?) < 16`).bind(id,agency,input.filename,input.bytes,agency,input.bytes,32*gib,agency).run();
   if(!inserted.meta.changes)return json({error:'Workspace storage is full. Remove an upload and try again.'},409);
   let upload;
   try{
     upload=await bucket.createMultipartUpload(key);
     await db.prepare('UPDATE hosted_models SET upload_id=? WHERE id=?').bind(upload.uploadId,id).run();
   }catch(error){
     if(upload)await upload.abort();
     await db.prepare('DELETE FROM hosted_models WHERE id=?').bind(id).run();throw error;
   }
   return json({id,partSize},201);
 }
 const match=/^\/v1\/hosting\/([0-9a-f-]{36})(?:\/(complete|parts\/([1-9]\d{0,3})))?$/.exec(path);
 if(!match)return json({error:'Unknown upload'},404);
 const [,id,action,num]=match;
 const row=await db.prepare('SELECT * FROM hosted_models WHERE agency=? AND id=?').bind(agency,id).first();
 if(!row)return json({error:'Unknown upload'},404);
 const key=agency+'/'+id, upload=row.upload_id && bucket.resumeMultipartUpload(key,row.upload_id);
 if(req.method==='DELETE'&&!action){
   if(upload && !(await bucket.head(key)))await upload.abort().catch(async err=>{if(!(await bucket.head(key)) && !String(err).includes('10024'))throw err});
   await bucket.delete(key);
   await db.prepare('DELETE FROM hosted_models WHERE id=? AND agency=?').bind(id,agency).run();
   return json({removed:true});
 }
 if(req.method==='POST'&&action==='complete'){
   if(!(await bucket.head(key))){
     const body=await req.json().catch(()=>null);
     if(!upload||!Array.isArray(body?.parts)||body.parts.length!==Math.ceil(row.bytes/partSize)||
       body.parts.some((p,i)=>p?.partNumber!==i+1||typeof p.etag!=='string'))return json({error:'Incomplete model upload'},400);
     await upload.complete(body.parts);
   }
   await db.prepare("UPDATE hosted_models SET state='stored',upload_id=NULL WHERE id=?").bind(id).run();
   return json({state:'stored'});
 }
 if(req.method==='PUT'&&num&&upload){
   const number=Number(num),expected=Math.min(partSize,row.bytes-(number-1)*partSize);
   if(expected<=0||Number(req.headers.get('Content-Length'))!==expected)return json({error:'Incorrect part size'},400);
   const bytes=await req.arrayBuffer();
   if(bytes.byteLength!==expected||(number===1&&new TextDecoder().decode(bytes.slice(0,4))!=='GGUF'))return json({error:'Invalid GGUF part'},400);
   return json(await upload.uploadPart(number,bytes));
 }
 return json({error:'Invalid upload operation'},400);
}
