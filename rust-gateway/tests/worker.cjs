const {Miniflare,convertV4MiniflareOptions}=require(process.env.CHANNEL_MINIFLARE || 'miniflare');
const {readFileSync,readdirSync}=require('node:fs');
process.chdir(require('node:path').resolve(__dirname,'../..'));
const assert=require('node:assert/strict');
const digest=k=>require('node:crypto').createHash('sha256').update(k).digest('hex');
const key='ch_'+'a'.repeat(64);
const orders=new Map();
let payments=0;
let demand=false,openaiStatus=200,rejectClock=false;
let streamSeq=0,interrupt=false;
let pauseStream=false,releaseStream;
const calls=[];
let fixturePort;
let scripted;
const requests=[];
let oauthEmail='OAuth@Example.invalid',verified=true,challenge;
const worker={name:'test',modules:[{type:'ESModule',path:'rust-gateway/build/index.js'},{type:'CompiledWasm',path:'rust-gateway/build/index_bg.wasm'}],compatibilityDate:'2025-09-01',r2Buckets:['MODEL_FILES'],d1Databases:['DB'],bindings:{CHANNEL_APP_ORIGIN:'https://local.test',GITHUB_CLIENT_ID:'github-id',GITHUB_CLIENT_SECRET:'github-secret',GOOGLE_CLIENT_ID:'google-id',GOOGLE_CLIENT_SECRET:'google-secret',REVOLUT_SECRET:'test',CHANNEL_LIVE_PROVIDERS:'enabled',OPENAI_API_KEY:'mock',ANTHROPIC_API_KEY:'mock',GEMINI_API_KEY:'mock'},outboundService:async req=>{
 const u=new URL(req.url);
 calls.push(u.hostname);
 if(scripted){
   requests.push({host:u.hostname,path:u.pathname,method:req.method,body:req.body?JSON.parse(await req.text()):null});
   const next=scripted.shift();
   if(!next)throw Error('Unexpected outbound call to '+u.hostname);
   const opts={status:next.status??200,headers:next.headers};
   return next.raw!==undefined?new Response(next.raw,opts):Response.json(next.body,opts);
 }
 if(fixturePort&&u.hostname==='api.openai.com'){
   return fetch('http://127.0.0.1:'+fixturePort+u.pathname,{method:req.method,body:await req.text(),redirect:'error'});
 }
 if(['oauth2.googleapis.com','github.com'].includes(u.hostname)){
   const form=new URLSearchParams(await req.text());
   const provider=u.hostname==='github.com'?'github':'google';
   assert.equal(req.method,'POST');
   assert.equal(form.get('client_id'),provider+'-id');
   assert.equal(form.get('client_secret'),provider+'-secret');
   assert.equal(form.get('redirect_uri'),'https://local.test/auth/oauth/'+provider+'/callback');
   assert.equal(form.get('code'),'a+b');
   assert.equal(require('node:crypto').createHash('sha256').update(form.get('code_verifier')).digest('base64url'),challenge);
   return Response.json({access_token:'fixture-access'});
 }
 if(['openidconnect.googleapis.com','api.github.com'].includes(u.hostname)){
   assert.equal(req.headers.get('authorization'),'Bearer fixture-access');
   if(u.hostname==='openidconnect.googleapis.com')return Response.json({sub:'google-subject',email:oauthEmail,email_verified:verified});
   if(u.pathname==='/user')return Response.json({id:123});
   return Response.json([{primary:false,verified:true,email:'ignore@example.invalid'},{primary:true,verified,email:oauthEmail}]);
 }
 if(u.hostname==='api.openai.com'&&openaiStatus!==200)return Response.json({error:{message:'synthetic'}},{status:openaiStatus,headers:{'Retry-After':'7'}});
 if(['merchant.revolut.com','sandbox-merchant.revolut.com'].includes(u.hostname)){
   assert.equal(u.hostname,worker.bindings.REVOLUT_MODE==='sandbox'?'sandbox-merchant.revolut.com':'merchant.revolut.com');
   assert.equal(req.headers.get('Authorization'),'Bearer test');
   if(u.pathname==='/api/customers')return Response.json({id:'customer'});
   if(u.pathname==='/api/customers/customer/payment-methods')return Response.json([{id:'card',type:'card',saved_for:'merchant',last_four:'1234'}]);
   if(u.pathname==='/api/orders'){
     const body=await req.json(),id='mock-'+orders.size;
     const order={...body,id,token:'fixture',checkout_url:'https://checkout.revolut.com/test',state:'pending'};
     if(!body.amount)Object.assign(order,{state:'completed',payments:[{payment_method:{id:'card'}}]});
     orders.set(id,order);
     return Response.json(order);
   }
   const order=orders.get(u.pathname.split('/')[3]);
   if(u.pathname.endsWith('/payments')){
     assert.equal((await req.json()).saved_payment_method.id,'card');
     payments++;
     order.state='completed';
     return new Response(null,{status:204});
   }
   return Response.json(order);
 }
 if(u.hostname==='api.frankfurter.dev')return Response.json({base:'USD',rates:{GBP:0.8,EUR:0.9},date:'2026-01-01'});
 if(req.method==='POST'){
   const payload=await req.json();
   if(payload.response_format?.json_schema?.name==='channel_extraction'){
     assert.equal(payload.response_format.json_schema.strict,true);
     const content=payload.messages[0].content;
     return Response.json({id:'extract',model:payload.model,usage:{prompt_tokens:20,completion_tokens:4},choices:[{finish_reason:'stop',message:{content}}]});
   }
   if(payload.tools?.[0]?.function?.name==='channel_datetime'){
     return Response.json({model:payload.model,id:'clock',usage:{prompt_tokens:20,completion_tokens:4},choices:[{message:{role:'assistant',content:null,tool_calls:[{type:'function',id:'time',function:{name:'channel_datetime',arguments:'{}'}}]},finish_reason:'tool_calls'}]});
   }
   if(payload.messages?.at(-1)?.tool_call_id==='time'){
     if(rejectClock)return Response.json({error:{message:'busy'}},{status:429});
     const t=JSON.parse(payload.messages.at(-1).content);
     assert.equal(t.timezone,'Asia/Kathmandu');
     assert.ok(t.datetime.endsWith('+05:45'));
     assert.ok(Math.abs(Date.parse(t.datetime)-Date.now())<60000);
     assert.equal(payload.tools,undefined);
     return Response.json({model:payload.model,id:'time-result',usage:{prompt_tokens:20,completion_tokens:4},choices:[{message:{content:'clock received'},finish_reason:'stop'}]});
   }
   if(payload.tools?.[0]?.name==='lookup'){
     assert.equal(payload.tool_choice.type,'tool');
     assert.equal(payload.tool_choice.disable_parallel_tool_use,true);
     return Response.json({id:'claude-function',model:payload.model,usage:{input_tokens:2,output_tokens:3},content:[{type:'tool_use',id:'x',name:'lookup',input:{item:'demo'}}],stop_reason:'tool_use'});
   }
   if(payload.messages?.[1]?.content?.[0]?.type==='tool_use'){
     assert.deepEqual(payload.messages[1].content[0].input,{item:'demo'});
     assert.equal(payload.messages[2].content[0].tool_use_id,'x');
     return Response.json({id:'claude-result',model:payload.model,usage:{input_tokens:3,output_tokens:2},content:[{type:'text',text:'received'}],stop_reason:'end_turn'});
   }
   if(payload.stream||u.searchParams.get('alt')==='sse'){
     const id='stream-'+(++streamSeq);
     let events;
     if(u.hostname==='api.openai.com'){
       assert.equal(payload.stream_options.include_usage,true);
       events=[{id,model:payload.model,choices:[{delta:{content:'hello'}}]},
         {id,choices:[{delta:{content:' world'},finish_reason:'stop'}]},
         {id,choices:[],usage:{prompt_tokens:20,completion_tokens:4}}];
       if(payload.tools){
         events[0].choices[0].delta={tool_calls:[{index:0,id:'abc',type:'function',function:{name:'lookup',arguments:'{'}}]};
         events[1].choices[0]={delta:{tool_calls:[{index:0,function:{arguments:'}'}}]},finish_reason:'tool_calls'};
       }
       if(!interrupt)events.push('[DONE]');
     }else if(u.hostname==='api.anthropic.com'){
       events=[{type:'message_start',message:{id,model:payload.model,usage:{input_tokens:2},content:[]}},
         {type:'content_block_start',index:0,content_block:{type:'text',text:''}},
         {type:'content_block_delta',index:0,delta:{type:'text_delta',text:'hello world'}},
         {type:'content_block_stop',index:0},
         {type:'message_delta',delta:{stop_reason:'end_turn'},usage:{output_tokens:3}},
         {type:'message_stop'}];
     }else{
       assert.match(u.pathname,/:streamGenerateContent$/);
       events=[{responseId:id,usageMetadata:{promptTokenCount:2,candidatesTokenCount:3,totalTokenCount:5},candidates:[{finishReason:'STOP',content:{parts:[{text:'hello world'}]}}]}];
     }
     const frames=events.map(v=>'data: '+(typeof v==='string'?v:JSON.stringify(v))+'\n\n');
     const result=pauseStream?new ReadableStream({start(controller){
       const encode=new TextEncoder();
       controller.enqueue(encode.encode(frames.shift()));
       releaseStream=()=>{controller.enqueue(encode.encode(frames.join('')));controller.close()};
     }}):frames.join('');
     return new Response(result,{headers:{'content-type':'text/event-stream'}});
   }
 }
 if(u.hostname==='api.openai.com'&&u.pathname==='/v1/embeddings')return Response.json({model:'text-embedding-3-small',data:[{index:0,embedding:[1]}],usage:{prompt_tokens:100,total_tokens:100}},{headers:{'x-request-id':'vector'}});
 if(u.hostname==='api.openai.com')return Response.json({model:'gpt-5.4-mini',id:'synthetic',usage:{prompt_tokens:20,completion_tokens:4},choices:[{message:{content:'ok'},finish_reason:'stop'}]});
 if(u.hostname==='api.anthropic.com')return Response.json({id:'claude',usage:{input_tokens:2,output_tokens:3},content:[{type:'text',text:'ok'}],stop_reason:'end_turn'});
 if(demand&&u.hostname==='generativelanguage.googleapis.com')return Response.json({error:{code:503,status:'UNAVAILABLE',message:'Currently experiencing high demand'}},{status:503,headers:{'Retry-After':'15'}});
 if(u.hostname==='generativelanguage.googleapis.com')return Response.json({responseId:'gemini',usageMetadata:{promptTokenCount:2,candidatesTokenCount:3,totalTokenCount:5},candidates:[{finishReason:'STOP',content:{parts:[{text:'ok'}]}}]});
 return new Response(null,{status:403})
}};
(async()=>{
if(process.argv.includes('--ledger-bench')){
 for(const m of worker.modules)m.path=m.path.replace('/build/','/build-bench/');
 worker.bindings.BENCH_KEY='fixture-only';
}
if(process.argv.includes('--two-providers'))delete worker.bindings.ANTHROPIC_API_KEY;
if(process.argv.includes('--flash35'))worker.bindings.GEMINI_FLASH_LITE_35_ENABLED='true';
if(process.argv.includes('--sandbox')){
 worker.bindings.REVOLUT_MODE='sandbox';
 for(const k of ['OPENAI_API_KEY','GEMINI_API_KEY','ANTHROPIC_API_KEY'])if(!process.argv.includes(k))delete worker.bindings[k];
}
const mf=new Miniflare(convertV4MiniflareOptions({workers:[worker]}));
try{
const db=await mf.getD1Database('DB');
for(const f of readdirSync('migrations').filter(n=>n.endsWith('.sql')).sort()){
 const sql=readFileSync('migrations/'+f,'utf8').replace(/^--.*$/gm,'');
 for(const part of sql.match(/CREATE TRIGGER[\s\S]*?^END;|(?:PRAGMA|CREATE|ALTER|DROP|INSERT|UPDATE)[\s\S]*?;/gm)||[])await db.prepare(part).run();
}
// Line-delimited transport for the Rust integration tests. Only the test
// process can submit fixture operations, never a deployed HTTP client.
if(process.argv.includes('--bridge')){
 const lines=require('node:readline').createInterface({input:process.stdin});
 let reader,deadline;
 for await(const line of lines){
  const message=JSON.parse(line);
  const batch=message.batch;
  if(batch){
   console.log(JSON.stringify(await Promise.all(batch.map(async ({path,method,headers,body})=>{
    const start=performance.now();
    const r=await mf.dispatchFetch('https://local.test'+path,{method,headers,body:JSON.stringify(body)});
    return {status:r.status,text:await r.text(),elapsed:performance.now()-start};
   }))));
   continue;
  }
  const {sql,args=[],path,method,headers,body,ticks,order,patch,provider,script,stream}=message;
  if(stream==='open'){
   pauseStream=true;
   deadline=setTimeout(()=>{console.error('Stream fixture timed out');process.exit(1)},10000);
   const r=await mf.dispatchFetch('https://local.test'+path,{method,headers,body:JSON.stringify(body)});
   reader=r.body.getReader();
   let text='';
   while(!text.includes('\n\n')){
    const chunk=await reader.read();
    if(chunk.done)break;
    text+=new TextDecoder().decode(chunk.value);
   }
   console.log(JSON.stringify({status:r.status,headers:Object.fromEntries(r.headers),text}));
  }else if(stream==='cancel'||stream==='finish'){
   const cancelled=stream==='cancel'?reader.cancel():null;
   releaseStream();releaseStream=null;pauseStream=false;
   let text='';
   if(cancelled)await cancelled;
   else for(;;){
    const chunk=await reader.read();
    if(chunk.done)break;
    text+=new TextDecoder().decode(chunk.value);
   }
   clearTimeout(deadline);
   console.log(JSON.stringify(text));
  }else if(script!==undefined){
   console.log(JSON.stringify({requests:requests.splice(0),remaining:scripted?.length??0}));
   scripted=script;
  }else if(provider){
   fixturePort=provider.port;
   openaiStatus=provider.status??200;
   interrupt=provider.interrupt??false;
   console.log(JSON.stringify(calls.splice(0)));
  }else if(ticks){
   const service=await mf.getWorker('test');
   await Promise.all(Array.from({length:ticks},()=>service.scheduled({cron:'* * * * *',scheduledTime:Date.now()})));
   console.log(JSON.stringify({payments}));
  }else if(order){
   console.log(JSON.stringify(Object.assign(orders.get(order),patch)));
  }else if(sql){
   const stmt=db.prepare(sql);
   try{console.log(JSON.stringify((await (args.length?stmt.bind(...args):stmt).all()).results))}
   catch(e){if(!message.captureError)throw e;console.log(JSON.stringify(String(e)))}
  }else{
   const r=await mf.dispatchFetch('https://local.test'+path,{method,headers,redirect:'manual',body:JSON.stringify(body)});
   if(path.startsWith('/auth/oauth/')&&path.endsWith('/start')&&r.status===303)
     challenge=new URL(r.headers.get('location')).searchParams.get('code_challenge');
   console.log(JSON.stringify({status:r.status,headers:Object.fromEntries(r.headers),text:await r.text()}));
  }
 }
 return;
}
await db.prepare("INSERT INTO wallets(agency,available) VALUES('work',50000)").run();
await db.prepare("INSERT INTO channel_keys(digest,agency) VALUES(?,'work')").bind(digest(key)).run();
async function call(path,body,token=key,status=200,headers={},method=body?'POST':'GET'){
 const res=await mf.dispatchFetch('https://local.test/v1/'+path,{method,body:JSON.stringify(body),headers:{authorization:'Bearer '+token,'Content-Type':'application/json',...headers}});
 const text=await res.text();console.log(path,res.status);assert.equal(res.status,status,text.slice(0,260));return path.includes('csv')||status===204?text:JSON.parse(text)
}
{
 const auth=(path,cookie='')=>mf.dispatchFetch('https://local.test/auth/'+path,{redirect:'manual',headers:{cookie}});
 assert.deepEqual(await (await auth('providers')).json(),{google:true,github:true});
 assert.equal((await auth('oauth/invalid/start')).status,404);
 const begin=async(provider,cookie='')=>{
   const r=await auth('oauth/'+provider+'/start',cookie);
   assert.equal(r.status,303);
   const dest=new URL(r.headers.get('location'));
   assert.equal(dest.hostname,provider==='google'?'accounts.google.com':'github.com');
   assert.equal(dest.searchParams.get('code_challenge_method'),'S256');
   challenge=dest.searchParams.get('code_challenge');
   const ticket=r.headers.get('set-cookie');
   assert.match(ticket,/Secure; HttpOnly; SameSite=Lax; Max-Age=600/);
   const state=dest.searchParams.get('state');
   return (code='&code=a%2Bb',stateValue=state,account=cookie)=>auth('oauth/'+provider+'/callback?state='+stateValue+code,ticket.split(';')[0]+(account?'; '+account:''));
 };
 const check=(r,reason='')=>{
   assert.equal(r.status,303);
   assert.equal(r.headers.get('location'),'https://local.test/workspace'+(reason?'?auth_error='+reason:''));
   assert.equal(r.headers.get('referrer-policy'),'no-referrer');
   assert.match(r.headers.get('set-cookie'),/Max-Age=0/);
   if(!reason)return r.headers.get('set-cookie').match(/__Host-channel=[a-f0-9]{64}/)[0];
 };
 const google=await begin('google');
 check(await google('&code=a%2Bb','bad'),'expired');
 check(await google(''),'cancelled');
 assert.equal(calls.length,0);
 verified=false;
 check(await google(),'email');
 verified=true;
 const session=check(await (await begin('google'))());
 const account=await db.prepare("SELECT agency FROM members WHERE email='oauth@example.invalid'").first();
 assert.ok(account.agency);
 assert.equal((await db.prepare("SELECT agency FROM sessions WHERE digest=?").bind(digest(session.split('=')[1])).first()).agency,account.agency);
 check(await (await begin('github'))(),'link');
 const linking=await begin('github',session);
 check(await linking(undefined,undefined,''),'expired');
 check(await linking());
 assert.equal((await db.prepare('SELECT COUNT(*) AS n FROM oauth_identities WHERE agency=?').bind(account.agency).first()).n,2);
 oauthEmail='updated@example.invalid';
 check(await (await begin('github'))());
 assert.equal(await db.prepare('SELECT agency FROM members WHERE email=?').bind(oauthEmail).first(),null);
 calls.length=0;
}
const client=await call('clients',{name:'demo'},key,201);
assert.deepEqual((await call('clients')).clients,['demo']);
await call('clients',{name:'demo'},key,409);
{
 const cookie='c'.repeat(64);
 await db.prepare("INSERT INTO sessions VALUES(?,'work',unixepoch()+120)").bind(digest(cookie)).run();
 const session=async()=>mf.dispatchFetch('https://local.test/v1/hosting',{headers:{cookie:'__Host-channel='+cookie}});
 await call('hosting',undefined,client.key,403);
 await call('hosting',{filename:'../x.gguf',bytes:4},key,400);
 await call('hosting',{filename:'x.gguf',bytes:16*1024**3+1},key,400);
 const upload=await call('hosting',{filename:'tiny.GGUF',bytes:8},key,201);
 let path='hosting/'+upload.id;
 assert.equal(upload.partSize,8*1024**2);
 const list=await session();
 assert.equal(list.status,200);
 assert.equal((await list.json()).models[0].state,'uploading');
 const part=async(n,data,code)=> {
   const r=await mf.dispatchFetch('https://local.test/v1/'+path+'/parts/'+n,{method:'PUT',headers:{authorization:'Bearer '+key},body:Buffer.from(data)});
   const text=await r.text();
   assert.equal(r.status,code,text.slice(0,200));
   return JSON.parse(text);
 };
 await part(1,'GGUF',400);
 await part(2,'GGUFtest',400);
 await part(1,'BAD!test',400);
 const uploaded=await part(1,'GGUFtest',200);
 assert.equal(uploaded.partNumber,1);
 await call(path+'/complete',{parts:[]},key,400);
 await call(path+'/complete',{parts:[{...uploaded,partNumber:2}]},key,400);
 assert.equal((await call(path+'/complete',{parts:[uploaded]})).state,'stored');
 assert.equal((await call(path+'/complete',{})).state,'stored');
 const bucket=await mf.getR2Bucket('MODEL_FILES');
 assert.equal(await (await bucket.get('work/'+upload.id)).text(),'GGUFtest');
 await call(path,undefined,key,200,{},'DELETE');
 assert.equal(await bucket.head('work/'+upload.id),null);
 const multiPart=await call('hosting',{filename:'split.gguf',bytes:upload.partSize+4},key,201);
 path='hosting/'+multiPart.id;
 const firstPart=Buffer.alloc(upload.partSize,65);
 firstPart.write('GGUF');
 const lastPart=await part(2,'tail',200);
 const startPart=await part(1,firstPart,200);
 await call(path+'/complete',{parts:[lastPart,startPart]},key,400);
 await call(path+'/complete',{parts:[startPart,lastPart]});
 const stored=await bucket.get('work/'+multiPart.id);
 assert.equal(stored.size,upload.partSize+4);
 assert.deepEqual(Buffer.from(await stored.arrayBuffer()),Buffer.concat([firstPart,Buffer.from('tail')]));
 await call(path,undefined,key,200,{},'DELETE');
 const large={filename:'max.gguf',bytes:16*1024**3};
 const ids=[];
 for(let i=0;i<2;i++)ids.push((await call('hosting',large,key,201)).id);
 await call('hosting',{filename:'overflow.gguf',bytes:4},key,409);
 for(const id of ids)await call('hosting/'+id,undefined,key,200,{},'DELETE');
 assert.deepEqual((await call('hosting')).models,[]);
 await db.prepare('DELETE FROM sessions WHERE digest=?').bind(digest(cookie)).run();
 assert.equal((await session()).status,401);
}
const ticket=await call('support',{message:'help'},key,201);
assert.equal((await call('support?id='+ticket.id)).ticket.message,'help');
await call('support',undefined,client.key,403);
await call('credits',undefined,client.key,403);
assert.equal((await call('models/user',undefined,client.key)).data[0].id,'gpt-5.4-mini');
assert.equal((await call('models/count')).data.count,3);
assert.equal((await call('models/count?output_modalities=all&limit=1')).data.count,4);
assert.equal((await call('models?sort=pricing-low-to-high&limit=1')).data[0].owned_by,'google');
assert.equal((await call('models?provider=google&supported_parameters=tools')).data.length,0);
assert.equal((await call('routers/user',undefined,client.key)).data[0].models.length,3);
assert.equal((await call('providers')).data.length,3);
assert.equal((await call('models/openai%2Fgpt-5.4-mini/endpoints')).data.endpoints[0].tool_limits.max_definition_bytes,4096);
assert.equal((await call('model/openai/gpt-5.4-mini')).data.id,'openai/gpt-5.4-mini');
assert.equal((await call('embeddings/models')).data[0].limits.max_dimensions,1536);
assert.deepEqual((await call('endpoints/zdr')).data,[]);
await call('models?strict=true&bad=1',undefined,key,400);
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
const turn=await call('responses',{model:body.model,input:'hello',store:false},client.key);
assert.equal(turn.output[0].content[0].text,'ok');
assert.equal(turn.usage.total_tokens,24);
await call('responses',{model:body.model,input:[...body.messages,...turn.output,...body.messages]},client.key);
await call('responses',{model:body.model,input:'hello',store:true},client.key,400);
assert.equal((await call('messages',{...body,max_tokens:5},key,403)).error.type,'permission_error');
const msg=await mf.dispatchFetch('https://local.test/v1/messages',{method:'POST',headers:{'x-api-key':client.key,'Content-Type':'application/json'},body:JSON.stringify({...body,max_tokens:5})});
assert.equal(msg.status,200);
assert.equal((await msg.json()).content[0].text,'ok');
const preset={slug:'short',config:{model:body.model,max_tokens:8}};
await call('presets',preset,client.key,403);
await call('presets',preset);
const first=(await call('presets/short/revisions')).data[0];
await call('presets',{...preset,config:{...preset.config,max_tokens:20}});
await call('presets/short/restore',{revision:first.id});
assert.deepEqual((await call('presets?slug=short')).data,preset);
assert.equal((await call('presets/short/revisions')).data.length,3);
await call('chat/completions',{model:'@preset/short',messages:body.messages},client.key);
await call('chat/completions',{preset:'short',messages:body.messages,max_tokens:9},client.key,400);
await call('chat/completions',{preset:'missing',messages:body.messages},client.key,404);
await db.prepare("INSERT INTO openrouter_models(id,name,metadata,fetched_at) VALUES('a','one','{}','2026-01-01'),('b','two','{}','2026-01-01')").run();
await db.prepare("INSERT INTO openrouter_model_metrics(id,weekly_usage,observed_at) VALUES('a',7,'2026-01-03'),('b',10,'2026-01-02')").run();
const ranked=await call('rankings',undefined,client.key);
assert.deepEqual(ranked.data.map(r=>[r.rank,r.model]),[[1,'b'],[2,'a']]);
assert.equal(ranked.as_of,'2026-01-03');
await call('rankings?window=7d&window=7d',undefined,key,400);
await call('rankings',undefined,'invalid',401);
const batch={requests:[{custom_id:'one',body}]}, idem={'Idempotency-Key':'demo'};
const submit=(token,data=batch,status=201)=>call('batches',data,token,status,idem);
await call('batches',batch,key,400);
const [left,right]=await Promise.all([submit(key),submit(key)]);
assert.equal(left.id,right.id);
const job=await submit(client.key);
assert.notEqual(job.id,left.id);
await submit(client.key,{requests:[{custom_id:'two',body}]},409);
await submit(client.key,{requests:[...batch.requests,...batch.requests]},400);
assert.equal((await call('batches',undefined,client.key)).data.length,1);
assert.equal((await call('batches')).data.length,2);
await call('batches/'+left.id,undefined,client.key,404);
await call('batches/'+job.id+'/results',undefined,client.key,202);
assert.equal((await call('batches/'+job.id+'/cancel',{},client.key)).status,'cancelled');
assert.equal((await call('batches/'+job.id)).status,'cancelled');
await call('presets?slug=short',undefined,key,200,{},'DELETE');
await call('presets/short/revisions',undefined,key,404);
const upload={filename:'demo.txt',mime_type:'text/plain',content:'£'};
await call('files',upload,client.key,403);
await call('files',{...upload,filename:'../bad'},key,400);
const file=await call('files',upload,key,201);
assert.equal(file.size_bytes,2);
assert.equal((await call('files/'+file.id)).content,upload.content);
assert.equal((await call('files')).data.length,1);
await call('files/'+file.id,undefined,key,204,{},'DELETE');
await call('files/'+file.id,undefined,key,404);
await call('containers',{network:'public'},key,400);
const box=await call('containers',{network:'none'},key,201);
assert.equal(box.status,'not_started');
const dir='containers/'+box.id+'/files';
const artifact=await call(dir,{name:'out.txt',content:'result'},key,201);
assert.equal((await call(dir+'/'+artifact.id)).content,'result');
await call(dir+'/'+artifact.id,undefined,key,200,{},'DELETE');
await call(dir+'/'+artifact.id,undefined,key,404);
for(const [path,settings] of [['private-endpoints',{model:'one',name:'test',weight:20}],['broadcasts/destinations',{events:['credit.low']}]]){
 const entry={...settings,url:'https://example.org/test'};
 await call(path,entry,client.key,403);
 await call(path,{...entry,url:'https://localhost/test'},key,400);
 const created=await call(path,entry,key,201);
 const item=path+'/'+created.id;
 assert.equal((await call(item)).url,entry.url);
 assert.equal((await call(item,{enabled:false},key,200,{},'PATCH')).enabled,false);
 assert.equal((await call(path)).data[0].enabled,false);
 await call(item,undefined,key,200,{},'DELETE');
 await call(item,undefined,key,404);
}
await call('checkout',{credit_pence:1999},key,400);
await call('checkout',{credit_pence:2000},client.key,403);
const checkout=await call('checkout',{credit_pence:2000});
const statusPath='checkout?order='+checkout.id;
const order=orders.get('mock-0');
assert.equal(order.amount,2090);
assert.equal((await call(statusPath)).state,'pending');
const balance=async()=> (await call('credits')).available_micro_gbp;
const start=await balance();
order.state='completed';
for(const [k,v] of Object.entries({amount:1,currency:'USD',id:'wrong',merchant_order_data:{reference:'wrong'}})){
 const old=order[k];order[k]=v;await call(statusPath,undefined,key,502);order[k]=old;
}
assert.equal(await balance(),start);
await Promise.all([call(statusPath),call(statusPath)]);
assert.equal(await balance(),start+20000000);
await db.prepare("INSERT INTO members(email,agency,salt,verifier) VALUES('fixture@example.invalid','work','salt','verifier')").run();
{
 const cookie='d'.repeat(64);
 await db.prepare("INSERT INTO sessions VALUES(?,'work',unixepoch()+120)").bind(digest(cookie)).run();
 const session=async(path,data,status=200)=>{
   const res=await mf.dispatchFetch('https://local.test/v1/'+path,{method:data?'POST':'GET',headers:{cookie:'__Host-channel='+cookie,'content-type':'application/json'},body:JSON.stringify(data)});
   const text=await res.text();
   assert.equal(res.status,status,path+' '+text.slice(0,160));
   return JSON.parse(text);
 };
 await call('account/privacy',undefined,key,403);
 assert.deepEqual(await session('account/privacy'),{zdr:false,blocked:[]});
 await session('account/privacy',{zdr:true,blocked:['unknown']},400);
 await session('account/privacy',{zdr:false,blocked:['openai','openai']});
 assert.deepEqual((await session('account/privacy')).blocked,['openai']);
 await db.prepare("INSERT INTO wallets(agency) VALUES('child'),('sibling'),('external')").run();
 await db.prepare("INSERT INTO members VALUES('other@example.invalid','external','salt','verifier')").run();
 await db.prepare("INSERT INTO account_workspaces VALUES('child','work','Test'),('sibling','work','Other')").run();
 for(const id of ['work','child'])assert.equal((await session('account/workspaces/'+id)).workspace.agency,id);
 await session('account/workspaces/external',undefined,404);
 const rename=async(id,name,origin='https://local.test')=>{
  const r=await mf.dispatchFetch('https://local.test/v1/account/workspaces/'+id,{method:'PATCH',headers:{origin,cookie:'__Host-channel='+cookie,'content-type':'application/json'},body:JSON.stringify({name})});
  return r.status;
 };
 assert.equal(await rename('child','Other'),409);
 assert.equal(await rename('external','Changed'),404);
 assert.equal(await rename('work','Changed'),400);
 assert.equal(await rename('child','Changed','https://foreign.invalid'),403);
 assert.equal((await session('account/workspaces/child')).workspace.name,'Test');
 assert.equal(await rename('child','  Studio  '),200);
 assert.equal((await session('account/workspaces/child')).workspace.name,'Studio');
 const childKey='ch_'+'e'.repeat(64);
 await db.prepare("INSERT INTO channel_keys(digest,agency) VALUES(?,'child')").bind(digest(childKey)).run();
 assert.deepEqual((await call('guardrails/workspace',undefined,childKey)).blocked,['openai']);
 assert.equal((await call('models/user',undefined,childKey)).data.some(m=>m.id===body.model),false);
 const policy='guardrails/workspace';
 assert.deepEqual((await call(policy)).blocked,['openai']);
 assert.equal((await session('models/user')).data.some(m=>m.owned_by==='openai'),false);
 assert.equal((await session('providers/user')).data.some(p=>p.slug==='openai'),false);
 const visible=async()=> (await call('models/user',undefined,client.key)).data.some(r=>r.id===body.model);
 assert.equal(await visible(),false);
 await session('account/privacy',{zdr:false,blocked:[]});
 assert.equal(await visible(),true);
 await call(policy,undefined,client.key,403);
 const rules={providers:null,models:null,zdr:false,tools:false};
 await call(policy,{...rules,models:['unknown']},key,400);
 await call(policy,{...rules,providers:['google'],models:[body.model]});
 assert.equal(await visible(),false);
 assert.deepEqual((await call(policy)).models,[body.model]);
 await call(policy,rules);
 const guard='guardrails/keys/'+digest(client.key);
 await call(guard,{allowed_providers:['google','google']},key,400,{},'PUT');
 await call(guard,{allowed_providers:['google']},key,200,{},'PUT');
 assert.deepEqual((await call(guard)).allowed_providers,['google']);
 assert.equal(await visible(),false);
 await call(guard,undefined,key,200,{},'DELETE');
 assert.equal(await visible(),true);
 await call('guardrails/providers',{providers:[]});
 assert.equal(await visible(),false);
 await call('guardrails/providers',undefined,key,200,{},'DELETE');
 await session('security/ips',{addresses:['bad']},400);
 await session('security/ips',{addresses:['2001:db8::1','2001:0db8::1']});
 assert.deepEqual((await session('security/ips')).addresses,['2001:db8::1']);
 await call('logs',undefined,key,401);
 await session('security/ips',{addresses:[]});
 assert.equal((await session('transactions')).transactions[0].credit_pence,2000);
 await call('transactions',undefined,client.key,403);
 await call('logs',undefined,client.key,403);
 await call('logs?days=8',undefined,key,400);
 await call('logs?limit=501',undefined,key,400);
 const page=await call('logs?limit=1');
 assert.equal(page.next_cursor,page.logs[0].request);
 const next=await call('logs?limit=1&cursor='+page.next_cursor);
 assert.notEqual(page.logs[0].request,next.logs[0].request);
 await call('logs?client=other&cursor='+result.channel.request,undefined,key,400);
 const receipt=await call('generation?id='+result.channel.request,undefined,client.key);
 assert.equal(receipt.data.status,'settled');
 assert.equal(receipt.data.micro_gbp,26);
 assert.equal(receipt.data.serving_provider,'openai');
 assert.equal(receipt.data.attempts.at(-1).provider,'openai');
 await db.prepare('DELETE FROM sessions WHERE digest=?').bind(digest(cookie)).run();
 await session('account/privacy',undefined,403);
}
const auto=(action,args={},code=200)=>call('auto-topup',{action,...args},key,code);
await auto('enable',{},400);
assert.equal((await auto('setup')).token,'fixture');
await auto('confirm');
assert.equal((await call('auto-topup')).card,'1234');
await auto('enable',{threshold:3000,amount:2000});
const service=await mf.getWorker('test');
const tick=()=>service.scheduled({cron:'* * * * *',scheduledTime:Date.now()});
await Promise.all([tick(),tick()]);
await tick();
assert.equal(payments,1);
assert.equal(await balance(),start+40000000);
await auto('disable');
assert.equal((await call('auto-topup')).enabled,false);
{
 const other=await call('clients',{name:'other'},key,201);
 await call('generation?id='+result.channel.request,undefined,other.key,404);
 const duplicate=await call('chat/completions',body,other.key);
 assert.equal((await call('generation?id=synthetic',undefined,other.key)).data.id,duplicate.channel.request);
 assert.equal((await call('generation?id=synthetic',undefined,client.key)).data.client,'demo');
}
{
 const schema={type:'object',additionalProperties:false,required:['quantity'],properties:{quantity:{type:'integer'}}};
 const task={model:body.model,input:'{"quantity":5}',schema};
 const oldBalance=await balance();
 calls.length=0;
 await call('extractions',task,key,403);
 await call('extractions',{...task,schema:{...schema,required:['missing']}},client.key,400);
 await call('extractions',{...task,provider:[]},client.key,400);
 assert.deepEqual(calls,[]);
 const extracted=await call('extractions',task,client.key);
 assert.equal(extracted.output.quantity,5);
 assert.equal(extracted.usage.total_tokens,24);
 assert.equal(extracted.usage.prompt_tokens_details.cached_tokens,0);
 assert.equal(extracted.channel.micro_gbp,26);
 for(const input of ['bad','{"quantity":3.5}','{"quantity":5,"extra":true}']){
   const res=await mf.dispatchFetch('https://local.test/v1/extractions',{method:'POST',body:JSON.stringify({...task,input}),headers:{authorization:'Bearer '+client.key,'Content-Type':'application/json'}});
   assert.equal(res.status,502);
   assert.equal(res.headers.get('x-should-retry'),'false');
   const data=await res.json();
   assert.equal(data.channel.micro_gbp,26);
   assert.equal(data.channel.request,res.headers.get('x-channel-request-id'));
 }
 assert.equal(await balance(),oldBalance-4*26);
}
const multi={messages:body.messages,models:[body.model,'gemini-3.1-flash-lite']};
const settings={model:'channel/auto',locked:true,sort:'',cost_tier:'low',allowed_models:['google/*'],excluded_models:[]};
calls.length=0;
await call('routing/settings',settings,client.key,403);
await call('routing/settings',settings);
assert.equal((await call('routing/settings')).settings.locked,true);
const preview=(payload,code=200)=>call('routing/preview',payload,client.key,code);
const fn={type:'function',function:{name:'lookup',parameters:{type:'object',properties:{item:{type:'string'}}}}};
const toolBody={...body,model:'claude-haiku-4-5-20251001',tools:[fn],tool_choice:{type:'function',function:{name:'lookup'}},parallel_tool_calls:false};
assert.deepEqual((await preview({...multi,tools:[fn]})).routes.map(r=>r.provider),['openai']);
await preview({...toolBody,tools:[fn,fn]},400);
await preview({...toolBody,temperature:0.2,top_p:0.4},400);
await preview({...body,messages:[{role:'user',content:[{type:'image_url',image_url:{url:'https://example.test/img'}},{type:'text',text:'question'}]}]},400);
const compressed=await preview({...body,messages:[{role:'user',content:'£'.repeat(3000)}],plugins:[{id:'context-compression'}]});
assert.equal(compressed.original_message_bytes,6000);
assert.ok(compressed.forwarded_message_bytes<=4096);
assert.deepEqual(compressed.retained_message_indices,[0]);
assert.deepEqual(calls,[]);
const firstTool=await call('chat/completions',toolBody,client.key);
assert.equal(firstTool.choices[0].finish_reason,'tool_calls');
const history=[...body.messages,firstTool.choices[0].message];
calls.length=0;
const beforeInvalid=await balance();
const missing=await call('chat/completions',{model:toolBody.model,messages:history},client.key,400);
assert.deepEqual(missing.missing_tool_call_ids,['x']);
assert.equal(await balance(),beforeInvalid);
assert.deepEqual(calls,[]);
const secondTool=await call('chat/completions',{model:toolBody.model,messages:[...history,{role:'tool',tool_call_id:'x',content:'ok'}]},client.key);
assert.equal(secondTool.choices[0].message.content,'received');
calls.length=0;
const clockBody={...body,tools:[{type:'openrouter:datetime',parameters:{timezone:'Asia/Kathmandu'}}]};
const clockPlan=await preview(clockBody);
assert.equal(clockPlan.hosted_tool.max_billable_model_calls,2);
assert.equal((await preview({...clockBody,tool_choice:'none'})).hosted_tool.max_billable_model_calls,1);
await preview({...clockBody,stream:true},400);
await preview({...body,tools:[{type:'openrouter:datetime',parameters:{timezone:'Invalid/Place'}}]},400);
assert.deepEqual(calls,[]);
const beforeClock=await balance();
const clockAnswer=await call('chat/completions',clockBody,client.key);
assert.equal(clockAnswer.choices[0].message.content,'clock received');
assert.equal(clockAnswer.tool_receipts.length,2);
assert.notEqual(clockAnswer.tool_receipts[0].request,clockAnswer.tool_receipts[1].request);
assert.equal(await balance(),beforeClock-clockAnswer.tool_receipts.reduce((n,r)=>n+r.micro_gbp,0));
const clockResponses=await call('responses',{model:body.model,input:'hi',tools:clockBody.tools},client.key);
assert.equal(clockResponses.tool_receipts.length,2);
assert.equal(clockResponses.output[0].content[0].text,'clock received');
calls.length=0;
rejectClock=true;
const beforeReject=await balance();
const rejected=await call('chat/completions',clockBody,client.key,429);
assert.equal(rejected.failed_stage,'datetime_followup');
assert.equal(rejected.billing_status,'released');
assert.equal(rejected.tool_receipts.length,1);
assert.equal(await balance(),beforeReject-rejected.tool_receipts[0].micro_gbp);
rejectClock=false;
calls.length=0;
const automatic=await preview({messages:body.messages});
assert.equal(automatic.routes[0].provider,'google');
assert.ok(automatic.routing_decision.price_comparison[0].estimated_cost_usd_nano>0);
const ep=await call('embeddings/preview',vector,client.key);
assert.equal(ep.input_count,1);
assert.equal(ep.encoding_format,'base64');
await preview({...body,model:'channel/auto',plugins:[{id:'auto-router'}]},400);
await preview({...multi,provider:{zdr:true}},400);
await preview({...multi,provider:{max_price:{prompt:0}}},400);
assert.equal((await preview({...multi,provider:{order:['google']}})).routes[0].provider,'google');
assert.equal((await preview({...multi,provider:{allow_fallbacks:false}})).routes.length,1);
await call('messages/preview',{...body,max_tokens:8},client.key);
await call('responses/preview',{input:'test',models:multi.models},client.key);
assert.deepEqual(calls,[]);
openaiStatus=429;
const before=await balance();
const alternate=await call('chat/completions',multi,client.key,200,{'X-Channel-Metadata':'enabled'});
assert.equal(alternate.channel.provider,'google');
assert.equal(alternate.channel.routing_decision.max_provider_attempts,2);
assert.equal(alternate.channel.attempts[0].retry_after_seconds,7);
assert.deepEqual(alternate.channel.attempts.map(a=>a.outcome),['unavailable','served']);
assert.equal(await balance(),before-alternate.channel.micro_gbp);
assert.deepEqual(calls,['api.frankfurter.dev','api.openai.com','generativelanguage.googleapis.com']);
calls.length=0;
const limited=await call('chat/completions',{...multi,provider:{allow_fallbacks:false}},client.key,429);
assert.equal(limited.code,'provider_rate_limited');
assert.deepEqual(calls,['api.frankfurter.dev','api.openai.com']);
calls.length=0;
demand=true;
const busy=await call('chat/completions',multi,client.key,503,{'X-OpenRouter-Title':' Channel test ','X-Title':'fallback'});
assert.equal(busy.code,'model_high_demand');
assert.equal(busy.billing_status,'released');
assert.deepEqual(busy.attempts.map(a=>a.retry_after_seconds),[7,15]);
assert.equal((await db.prepare('SELECT title FROM request_apps WHERE request=?').bind(busy.request).first()).title,'Channel test');
assert.equal(await balance(),before-alternate.channel.micro_gbp);
demand=false;
calls.length=0;
openaiStatus=500;
const pending=await call('chat/completions',multi,client.key,502);
assert.equal(pending.billing_status,'pending');
assert.equal(pending.attempts.at(-1).outcome,'uncertain');
assert.deepEqual(calls,['api.frankfurter.dev','api.openai.com']);
await db.prepare("UPDATE reservations SET recorded_at=datetime('now','-11 minutes') WHERE request=?").bind(pending.request).run();
await tick();
assert.equal(await balance(),before-alternate.channel.micro_gbp);
openaiStatus=200;
const stream=async(path,payload)=>{
 const res=await mf.dispatchFetch('https://local.test/v1/'+path,{method:'POST',body:JSON.stringify({...payload,stream:true}),headers:{authorization:'Bearer '+client.key,'Content-Type':'application/json'}});
 assert.equal(res.status,200,res.status===200?'':await res.text());
 assert.match(res.headers.get('content-type'),/^text\/event-stream/);
 assert.ok(res.headers.get('x-channel-request-id'));
 return res;
};
for(const model of [body.model,'claude-haiku-4-5-20251001','gemini-3.1-flash-lite']){
 const start=await balance();
 const res=await stream('chat/completions',{...body,model,stream_options:{include_usage:false}});
 const frames=(await res.text()).trim().split('\n\n');
 assert.equal(frames.pop(),'data: [DONE]');
 const chunks=frames.map(s=>JSON.parse(s.slice(6)));
 const last=chunks.pop();
 assert.equal(last.channel.request,res.headers.get('x-channel-request-id'));
 assert.equal(last.usage,undefined);
 assert.equal(chunks.map(c=>c.choices[0].delta.content).join(''),'hello world');
 assert.equal(await balance(),start-last.channel.micro_gbp);
}
const toolStream=await stream('responses',{model:body.model,input:'hi',tools:[{type:'function',...fn.function}]});
const toolFrames=(await toolStream.text()).trim().split('\n\n').map(s=>JSON.parse(s.split('\ndata: ')[1]));
assert.deepEqual(toolFrames.map(e=>e.type),['response.created','response.in_progress','response.output_item.added','response.function_call_arguments.delta','response.function_call_arguments.done','response.output_item.done','response.completed']);
assert.equal(toolFrames.at(-1).response.output[0].arguments,'{}');
assert.equal(toolFrames.at(-1).response.output[0].call_id,'abc');
const responseStream=await stream('responses',{model:body.model,input:'hi'});
const events=(await responseStream.text()).trim().split('\n\n').map(s=>JSON.parse(s.split('\ndata: ')[1]));
assert.equal(events[0].type,'response.created');
assert.equal(events.at(-1).type,'response.completed');
assert.equal(events.at(-1).response.output[0].content[0].text,'hello world');
assert.equal(events.at(-1).response.usage.total_tokens,24);
await call('chat/completions',{...body,stream_options:{}},client.key,400);
await call('chat/completions',{...body,stream:true,stream_options:{include_usage:1}},client.key,400);
pauseStream=true;
let timeout;
try{
 await Promise.race([(async()=>{
   const live=await stream('chat/completions',body);
   const reader=live.body.getReader();
   const decoder=new TextDecoder();
   let first='';
   while(!first.includes('\n\n')){
     const part=await reader.read();
     assert.ok(!part.done);
     first+=decoder.decode(part.value,{stream:true});
   }
   assert.match(first,/hello/);
   assert.equal(await db.prepare('SELECT actual FROM settlements WHERE request=?').bind(live.headers.get('x-channel-request-id')).first(),null);
   releaseStream();releaseStream=null;
   let rest='';
   for(;;){const part=await reader.read();if(part.done)break;rest+=decoder.decode(part.value,{stream:true})}
   assert.match(rest,/"prompt_tokens":20/);
   assert.match(rest,/\[DONE\]/);
 })(),new Promise((_,reject)=>{timeout=setTimeout(()=>reject(Error('No early SSE chunk')),5000)})]);
}finally{clearTimeout(timeout);releaseStream?.();pauseStream=false}
const cancelled=await stream('chat/completions',body);
await cancelled.body.cancel();
const settled=async()=>db.prepare('SELECT actual FROM settlements WHERE request=?').bind(cancelled.headers.get('x-channel-request-id')).first();
for(let i=0;i<50&&!await settled();i++)await new Promise(r=>setTimeout(r,20));
assert.equal((await settled()).actual,26);
interrupt=true;
const broken=await stream('chat/completions',body);
assert.match(await broken.text(),/"billing_status":"pending"/);
assert.equal(await db.prepare('SELECT actual FROM settlements WHERE request=?').bind(broken.headers.get('x-channel-request-id')).first(),null);
const attempt=path=>mf.dispatchFetch('https://local.test/auth/'+path,{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'});
for(let i=0;i<10;i++)assert.equal((await attempt(i%2?'signup':'login')).status,400);
assert.equal((await attempt('login')).status,429);
assert.equal((await attempt('logout')).status,200);
await db.prepare('UPDATE auth_rate_limits SET window_started=unixepoch()-61').run();
assert.equal((await attempt('signup')).status,400);
const brokenId=broken.headers.get('x-channel-request-id');
await tick();
assert.equal(await db.prepare('SELECT actual FROM settlements WHERE request=?').bind(brokenId).first(),null);
const heldBalance=await balance();
const {maximum}=await db.prepare('SELECT maximum FROM reservations WHERE request=?').bind(brokenId).first();
await db.prepare("UPDATE reservations SET recorded_at=datetime('now','-11 minutes') WHERE request=?").bind(brokenId).run();
await Promise.all([tick(),tick()]);
assert.equal(await balance(),heldBalance+maximum);
assert.equal((await db.prepare('SELECT actual FROM settlements WHERE request=?').bind(brokenId).first()).actual,0);
console.log('PASS streams, cancellation settlement and incomplete hold');
}finally{await mf.dispose()}
})().catch(e=>{console.error(e);process.exitCode=1})
