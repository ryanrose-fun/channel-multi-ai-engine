const {Miniflare,convertV4MiniflareOptions}=require(process.env.CHANNEL_MINIFLARE || 'miniflare');
const {readFileSync,readdirSync}=require('node:fs');
process.chdir(require('node:path').resolve(__dirname,'../..'));
const assert=require('node:assert/strict');
const digest=k=>require('node:crypto').createHash('sha256').update(k).digest('hex');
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
 const lines=require('node:readline').createInterface({input:process.stdin});
 let reader,deadline;
 for await(const line of lines){
  const message=JSON.parse(line);
  if(message.oauth){
   verified=message.oauth.verified;
   oauthEmail=message.oauth.email;
   console.log(JSON.stringify(calls.splice(0)));
   continue;
  }
  if(message.object){
   const bucket=await mf.getR2Bucket('MODEL_FILES');
   const item=await bucket.get(message.object);
   console.log(JSON.stringify(item?{size:item.size,digest:digest(Buffer.from(await item.arrayBuffer()))}:null));
   continue;
  }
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
  if(stream==='cancelImmediately'){
   const r=await mf.dispatchFetch('https://local.test'+path,{method,headers,body:JSON.stringify(body)});
   await r.body.cancel();
   console.log(JSON.stringify({status:r.status,headers:Object.fromEntries(r.headers)}));
  }else if(stream==='open'){
   pauseStream=true;
   deadline=setTimeout(()=>{console.error('Stream fixture timed out');process.exit(1)},5000);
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
   demand=provider.demand??false;
   rejectClock=provider.rejectClock??false;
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
   const r=await mf.dispatchFetch('https://local.test'+path,{method,headers,redirect:'manual',body:message.raw!==undefined?Buffer.from(message.raw):JSON.stringify(body)});
   if(path.startsWith('/auth/oauth/')&&path.endsWith('/start')&&r.status===303)
     challenge=new URL(r.headers.get('location')).searchParams.get('code_challenge');
   const resultHeaders=Object.fromEntries(r.headers);
   if(r.headers.has('set-cookie'))resultHeaders['set-cookie']=r.headers.get('set-cookie');
   console.log(JSON.stringify({status:r.status,headers:resultHeaders,text:await r.text()}));
  }
 }
}finally{await mf.dispose()}
})().catch(e=>{console.error(e);process.exitCode=1})
