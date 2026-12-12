import { model as openaiModel, queryOpenAI } from './openai.mjs';
import { createServer } from 'node:http';
import { randomBytes, createHash, randomUUID } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import { readFileSync, mkdirSync, readdirSync } from 'node:fs';
import { recordTopup, reserve, settle } from '../ledger.mjs';

const dir = new URL('../.channel-local/', import.meta.url);
mkdirSync(dir,{recursive:true});
const db = new DatabaseSync(new URL('preview.sqlite',dir));
db.exec('PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS schema_versions(name TEXT PRIMARY KEY)');
for (const name of readdirSync(new URL('../migrations/',import.meta.url)).filter(name=>name.endsWith('.sql')).sort()) {
  if (db.prepare('SELECT 1 FROM schema_versions WHERE name=?').get(name)) continue;
  db.exec('BEGIN IMMEDIATE');
  try {
    db.exec(readFileSync(new URL('../migrations/'+name,import.meta.url),'utf8'));
    db.prepare('INSERT INTO schema_versions VALUES(?)').run(name);
    db.exec('COMMIT');
  } catch(error) { db.exec('ROLLBACK'); throw error; }
}
const binding={prepare:sql=>({bind:(...args)=>({run:()=>db.prepare(sql).run(...args)})})};
const digest = key => createHash('sha256').update(key).digest('hex');
function issue(agency,client) {
  const key='ch_'+randomBytes(32).toString('hex');
  db.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)').run(digest(key),agency,client);
  return key;
}
const ui=readFileSync(new URL('./index.html',import.meta.url));
const server=createServer(async (req,res)=>{
  const path=new URL(req.url,'http://localhost').pathname;
  const json=(code,data)=>{res.writeHead(code,{'Content-Type':'application/json','Cache-Control':'no-store'});res.end(JSON.stringify(data));};
  try {
    if(req.method==='GET' && path==='/'){res.writeHead(200,{'Content-Type':'text/html; charset=utf-8'});return res.end(ui);}
    if(req.headers.host!=='127.0.0.1:'+server.address().port) return json(403,{error:'Use the loopback URL'});
    if(req.headers.origin && req.headers.origin!=='http://'+req.headers.host) return json(403,{error:'Invalid origin'});
    if(req.method==='POST' && path==='/session'){
      const agency=randomUUID();
      db.exec('BEGIN');
      let key;
      try {
        db.prepare('INSERT INTO wallets(agency) VALUES(?)').run(agency);
        key=issue(agency,null);
        db.exec('COMMIT');
      } catch(e){db.exec('ROLLBACK');throw e;}
      return json(201,{key});
    }
    const key=(req.headers.authorization||'').replace(/^Bearer /,'');
    const owner=db.prepare('SELECT agency,client FROM channel_keys WHERE digest=?').get(digest(key));
    if(!owner)return json(401,{error:'A valid Channel key is required'});
    const {agency,client}=owner;
    if(req.method==='GET' && path==='/statement' && client===null){
      const month=new Date().toISOString().slice(0,7);
      const clients=db.prepare('SELECT c.client,coalesce(u.usage_micro_gbp,0) AS usage,coalesce(u.settled_requests,0) AS requests FROM clients c LEFT JOIN client_usage u ON u.agency=c.agency AND u.client=c.client AND u.month_utc=? WHERE c.agency=? ORDER BY c.client').all(month,agency);
      let running=0;
      for(const row of clients){
        const before=Math.round(running*0.045/10000);
        running+=row.usage;
        row.feePence=Math.round(running*0.045/10000)-before;
      }
      const providerUsage=db.prepare('SELECT r.client,s.actual AS micro_gbp,u.* FROM openai_usage u JOIN reservations r USING(request) JOIN settlements s USING(request) WHERE r.agency=? AND substr(s.recorded_at,1,7)=? ORDER BY s.rowid DESC').all(agency,month);
      return json(200,{month,clients,providerUsage,wallet:db.prepare('SELECT available,held FROM wallets WHERE agency=?').get(agency),receipts:db.prepare('SELECT payment,credit_pence,fee_pence,paid_pence,recorded_at FROM topups WHERE agency=? AND substr(recorded_at,1,7)=? ORDER BY rowid DESC').all(agency,month)});
    }
    if(req.method!=='POST')return json(404,{error:'Unknown endpoint'});
    let raw='';for await(const part of req){raw+=part;if(raw.length>16384)return json(413,{error:'Request too large'});}
    let body;try{body=JSON.parse(raw||'{}');}catch{return json(400,{error:'Invalid JSON'});}
    if(path==='/clients' && client===null){
      const name=String(body.name||'').trim();
      if(!name||name.length>80)return json(400,{error:'Enter a client name (1–80 characters)'});
      if(db.prepare('SELECT 1 FROM clients WHERE agency=? AND client=?').get(agency,name))return json(409,{error:'Client already exists'});
      db.exec('BEGIN');
      try{db.prepare('INSERT INTO clients VALUES(?,?)').run(agency,name);const token=issue(agency,name);db.exec('COMMIT');return json(201,{key:token,client:name});}catch(e){db.exec('ROLLBACK');throw e;}
    }
    if(path==='/demo/topup' && client===null){
      if(!/^[a-zA-Z0-9-]{1,80}$/.test(body.id||''))return json(400,{error:'Provide a payment reference'});
      const payment=agency+'-'+body.id;
      if(!db.prepare('SELECT 1 FROM topups WHERE payment=?').get(payment))await recordTopup(binding,payment,agency,2000,2090);
      return json(200,{creditsPence:2000,feePence:90,paidPence:2090});
    }
    if(path==='/v1/chat/completions' && client!==null){
      if(body.model===openaiModel){
        if(!process.env.OPENAI_API_KEY || agency!==process.env.CHANNEL_PROVIDER_AGENCY)return json(403,{error:'Live provider access is disabled for this agency'});
        if(!Array.isArray(body.messages)||body.messages.length!==1||body.messages[0]?.role!=='user'||typeof body.messages[0].content!=='string'||!body.messages[0].content.trim()||Buffer.byteLength(body.messages[0].content)>4096)return json(400,{error:'Send one text question up to 4096 bytes'});
        const fx=Number(process.env.CHANNEL_GBP_PER_USD),date=process.env.CHANNEL_FX_DATE;
        if(!(fx>0 && fx<2)||!/^\d{4}-\d{2}-\d{2}$/.test(date||''))return json(503,{error:'GBP conversion unavailable'});
        const id=randomUUID();
        await reserve(binding,id,agency,client,10000);
        let result;
        try{result=await queryOpenAI([{role:'user',content:body.messages[0].content}]);}
        catch(e){if(e.unbilled)await settle(binding,id,0);console.error(e.message);return json(502,{error:e.message,request:id});}
        const {data,input,cached,output,nano}=result, actual=Math.round(nano*fx/1000);
        db.exec('BEGIN IMMEDIATE');
        try{
          db.prepare('INSERT INTO openai_usage VALUES(?,?,?,?,?,?,?,?,?)').run(id,data.id,data.model,input,cached,output,nano,fx,date);
          db.prepare('INSERT INTO settlements(request,actual) VALUES(?,?)').run(id,actual);
          db.exec('COMMIT');
        }catch(e){db.exec('ROLLBACK');throw e;}
        return json(200,{...data,channel:{request:id,micro_gbp:actual}});
      }
      if(body.model!=='channel/demo'||!Array.isArray(body.messages)||!body.messages.some(m=>m?.role==='user' && typeof m.content==='string' && m.content.trim()))return json(400,{error:'Use channel/demo and supply a user message'});
      const id=randomUUID();
      await reserve(binding,id,agency,client,100000);
      await settle(binding,id,100000);
      return json(200,{id,object:'chat.completion',model:'channel/demo',choices:[{index:0,message:{role:'assistant',content:'Channel received your test message. This simulated request used £0.10 of your client budget.'},finish_reason:'stop'}]});
    }
    return json(403,{error:'Unavailable for this key'});
  }catch(e){if(String(e).includes('insufficient credit'))return json(402,{error:'Insufficient credits'});console.error(e.message);return json(500,{error:'Operation failed'});}
});
server.listen(Number(process.env.CHANNEL_PORT||8789),'127.0.0.1',()=>console.log('Channel preview: http://127.0.0.1:'+server.address().port));

