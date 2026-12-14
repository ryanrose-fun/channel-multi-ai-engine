const {Miniflare,convertV4MiniflareOptions}=require(process.env.CHANNEL_MINIFLARE || 'miniflare');
const {readFileSync,readdirSync}=require('node:fs');
const assert=require('node:assert/strict');
const digest=k=>require('node:crypto').createHash('sha256').update(k).digest('hex');
const key='ch_'+'a'.repeat(64);
const worker={name:'test',modules:[{type:'ESModule',path:'rust-gateway/build/index.js'},{type:'CompiledWasm',path:'rust-gateway/build/index_bg.wasm'}],compatibilityDate:'2025-09-01',d1Databases:['DB'],bindings:{CHANNEL_LIVE_PROVIDERS:'enabled',OPENAI_API_KEY:'mock',ANTHROPIC_API_KEY:'mock',GEMINI_API_KEY:'mock'},outboundService:async req=>{
 const u=new URL(req.url);
 if(u.hostname==='api.frankfurter.dev')return Response.json({base:'USD',rates:{GBP:0.8,EUR:0.9},date:'2026-01-01'});
 if(u.hostname==='api.openai.com'&&u.pathname==='/v1/embeddings')return Response.json({model:'text-embedding-3-small',data:[{index:0,embedding:[1]}],usage:{prompt_tokens:100,total_tokens:100}},{headers:{'x-request-id':'vector'}});
 if(u.hostname==='api.openai.com')return Response.json({model:'gpt-5.4-mini',id:'synthetic',usage:{prompt_tokens:20,completion_tokens:4},choices:[{message:{content:'ok'},finish_reason:'stop'}]});
 if(u.hostname==='api.anthropic.com')return Response.json({id:'claude',usage:{input_tokens:2,output_tokens:3},content:[{type:'text',text:'ok'}],stop_reason:'end_turn'});
 if(u.hostname==='generativelanguage.googleapis.com')return Response.json({responseId:'gemini',usageMetadata:{promptTokenCount:2,candidatesTokenCount:3,totalTokenCount:5},candidates:[{finishReason:'STOP',content:{parts:[{text:'ok'}]}}]});
 return new Response(null,{status:403})
}};
(async()=>{
const mf=new Miniflare(convertV4MiniflareOptions({workers:[worker]}));
try{
const db=await mf.getD1Database('DB');
for(const f of readdirSync('migrations').filter(n=>n.endsWith('.sql')).sort()){
 const sql=readFileSync('migrations/'+f,'utf8').replace(/^--.*$/gm,'');
 for(const part of sql.match(/CREATE TRIGGER[\s\S]*?^END;|(?:PRAGMA|CREATE|ALTER|DROP|INSERT|UPDATE)[\s\S]*?;/gm)||[])await db.prepare(part).run();
}
await db.prepare("INSERT INTO wallets(agency,available) VALUES('work',50000)").run();
await db.prepare("INSERT INTO channel_keys(digest,agency) VALUES(?,'work')").bind(digest(key)).run();
async function call(path,body,token=key,status=200){
 const res=await mf.dispatchFetch('https://local.test/v1/'+path,{method:body?'POST':'GET',body:JSON.stringify(body),headers:{authorization:'Bearer '+token,'Content-Type':'application/json'}});
 const text=await res.text();console.log(path,res.status);assert.equal(res.status,status,text.slice(0,260));return path.includes('csv')?text:JSON.parse(text)
}
const client=await call('clients',{name:'demo'},key,201);
assert.deepEqual((await call('clients')).clients,['demo']);
await call('clients',{name:'demo'},key,409);
const ticket=await call('support',{message:'help'},key,201);
assert.equal((await call('support?id='+ticket.id)).ticket.message,'help');
await call('support',undefined,client.key,403);
await call('credits',undefined,client.key,403);
assert.equal((await call('models/user',undefined,client.key)).data[0].id,'gpt-5.4-mini');
const body={model:'gpt-5.4-mini',messages:[{role:'user',content:'test'}]};
const result=await call('chat/completions',body,client.key);
assert.equal(result.channel.micro_gbp,26);
assert.equal((await call('credits')).available_micro_gbp,49974);
assert.equal((await call('statement?client=other',undefined,client.key)).total_micro_gbp,26);
assert.match(await call('statement?client=demo&format=csv'),/synthetic/);
assert.equal((await call('activity?group_by=provider')).usage[0].serving_provider,'openai');
assert.match(await call('activity?format=csv'),/demo/);
for(const cap of [null,undefined,0]){
const k=await call('keys',{client:'demo',days:1,limit_micro_gbp:cap},key,201);
if(cap===0)await call('chat/completions',body,k.key,402);
}
await call('keys',{client:'demo',days:1,limit_micro_gbp:-1},key,400);
for(const model of ['claude-haiku-4-5-20251001','gemini-3.1-flash-lite']){
 const reply=await call('chat/completions',{...body,model},client.key);
 assert.equal(reply.choices[0].message.content,'ok');
 assert.ok(reply.channel.micro_gbp>0);
}
const vector={model:'text-embedding-3-small',input:'abc',dimensions:1,encoding_format:'base64'};
assert.equal((await call('embeddings',vector,client.key)).data[0].embedding,'AACAPw==');
await call('embeddings',{...vector,provider:{zdr:true}},client.key,400);
await call('chat/completions',vector,client.key,400);
}finally{await mf.dispose()}
})().catch(e=>{console.error(e);process.exitCode=1})
