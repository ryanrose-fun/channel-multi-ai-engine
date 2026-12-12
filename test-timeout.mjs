import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync} from 'node:fs';
import {createServer} from 'node:http';
import gateway from './gateway.mjs';
import {messagesResult} from './messages-api.mjs';
import {textResponse} from './responses.mjs';

for (const [finish, expected] of [['length','max_tokens'], ['content_filter','refusal']]) {
  const channel = {request:'interrupted-test',micro_gbp:12};
  const tool_calls = ['{}','{"sku":'].map((args,i)=>({
    id:'call'+i, function:{name:'price',arguments:args}
  }));
  const response = messagesResult({
    model:'fixture', channel, usage:{prompt_tokens:10,completion_tokens:4},
    choices:[{finish_reason:finish,message:{content:'Partial answer',tool_calls}}]
  });
  assert.equal(response.stop_reason,expected);
  assert.deepEqual(response.content,[{type:'text',text:'Partial answer'}]);
  assert.deepEqual(response.channel,channel);
  assert.equal(response.usage.output_tokens,4);
  const partial=textResponse({model:'fixture',channel,usage:{prompt_tokens:10,completion_tokens:4,total_tokens:14,prompt_tokens_details:{cached_tokens:0}},
    choices:[{finish_reason:finish,message:{tool_calls}}]},4);
  assert.equal(partial.status,'incomplete');
  assert.equal(partial.incomplete_details.reason,finish==='length'?'max_output_tokens':finish);
  assert.deepEqual(partial.output.map(item=>item.status),['incomplete','incomplete']);
}

const sql=new DatabaseSync(':memory:');
for(const name of readdirSync('migrations').filter(n=>n.endsWith('.sql')).sort())
  sql.exec(readFileSync('migrations/'+name,'utf8'));
function prepare(query,args=[]) {
  const statement=sql.prepare(query);
  return {bind:(...values)=>prepare(query,values),first:()=>statement.get(...args),
    all:()=>({results:statement.all(...args)}),run:()=>statement.columns().length?{results:statement.all(...args)}:statement.run(...args)};
}
const DB={prepare,batch(writes){sql.exec('BEGIN');try{const result=writes.map(w=>w.run());sql.exec('COMMIT');return result;}catch(e){sql.exec('ROLLBACK');throw e;}}};
const key='ch_'+'1'.repeat(64);
sql.exec("INSERT INTO wallets(agency,available) VALUES('a',1000000); INSERT INTO clients VALUES('a','demo')");
sql.prepare("INSERT INTO channel_keys(digest,agency,client) VALUES(?,'a','demo')").run(createHash('sha256').update(key).digest('hex'));
let accepted=0;
const provider=createServer(async(req,res)=>{
  for await(const chunk of req){} // Read the complete inference request before dropping the response.
  accepted++;
  res.writeHead(200,{'Content-Type':'application/json'});
  res.write('{"usage":');
  setImmediate(()=>res.destroy());
});
await new Promise(resolve=>provider.listen(0,'127.0.0.1',resolve));
const network=globalThis.fetch;
globalThis.fetch=(url,opts)=>String(url).includes('frankfurter')?
  Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}}):
  network('http://127.0.0.1:'+provider.address().port,opts);
const env={DB,OPENAI_API_KEY:'fixture',GEMINI_API_KEY:'fixture'};
function call(path,body,headers={}){return gateway.fetch(new Request('https://example.test/v1/'+path,{
  method:body?'POST':'GET',headers:{Authorization:'Bearer '+key,'X-Title':'Synthetic reader',...headers},body:body&&JSON.stringify(body)}),env);}
const wallet=()=>({...sql.prepare('SELECT available,held FROM wallets').get()});
const workspaceKey='ch_'+'2'.repeat(64);
sql.prepare("INSERT INTO channel_keys(digest,agency,client) VALUES(?,'a',NULL)").run(createHash('sha256').update(workspaceKey).digest('hex'));
async function readCredit(){
  const response=await gateway.fetch(new Request('https://example.test/v1/credits',{headers:{Authorization:'Bearer '+workspaceKey}}),env);
  assert.equal(response.status,200);
  return response.json();
}
try {
  const distillable=await call('models/user?enforce_distillable_text=true');
  assert.equal(distillable.status,200);
  assert.deepEqual((await distillable.json()).data,[]);
  assert.deepEqual((await (await call('models?enforce_distillable_text=false')).json()).data,
    (await (await call('models')).json()).data);
  assert.equal((await call('models?enforce_distillable_text=true&enforce_distillable_text=false')).status,400);
  const invoiceQuery='models/user?endpoints=/v1/chat/completions&input_modalities=text&response_format=json_schema&max_price=3&max_output_price=15&sort=pricing-low-to-high';
  const invoiceModels=await call(invoiceQuery);
  assert.equal(invoiceModels.status,200);
  const {data:eligible}=await invoiceModels.json();
  assert.ok(eligible.length>0);
  for(const entry of eligible){
    assert.ok(entry.supported_parameters.includes('structured_outputs'));
    assert.ok(entry.pricing.prompt*1e6<=3 && entry.pricing.completion*1e6<=15);
    assert.ok(entry.qualified_id.startsWith(entry.owned_by+'/'));
  }
  const noBudget=await call(invoiceQuery.replace('max_price=3','max_price=0'));
  assert.equal(noBudget.status,200);
  assert.deepEqual((await noBudget.json()).data,[]);
  const messagesModels=async parameter=>(await (await call('models/user?endpoints=/v1/messages&supported_parameters='+parameter)).json()).data;
  const stopModels=await messagesModels('stop_sequences');
  assert.ok(stopModels.length>0);
  assert.deepEqual(stopModels,await messagesModels('stop'));
  assert.ok(stopModels.every(entry=>entry.supported_parameters.includes('stop')));
  assert.deepEqual(await messagesModels('stream'),[]);
  const support=(suffix='',message)=>gateway.fetch(new Request('https://example.test/v1/support'+suffix,{
    method:message?'POST':'GET',headers:{Authorization:'Bearer '+workspaceKey},body:message&&JSON.stringify({message})
  }),env);
  const created=await support('','Synthetic billing question');
  assert.equal(created.status,201);
  const {id:ticketId}=await created.json();
  assert.equal((await (await support('?id='+ticketId)).json()).ticket.message,'Synthetic billing question');
  sql.exec("INSERT INTO wallets(agency) VALUES('support-other'); INSERT INTO support_tickets(id,agency,message) VALUES('other-ticket','support-other','Private')");
  assert.equal((await support('?id=other-ticket')).status,404);
  assert.deepEqual((await (await support()).json()).tickets.map(t=>t.id),[ticketId]);
  assert.equal((await call('support')).status,403);
  assert.equal((await call('credits')).status,403);
  assert.deepEqual(await (await call('key')).json(),{data:{client:'demo',scope:'client',is_management_key:false,expires_at:null}});
  assert.equal((await call('key',{})).status,405);
  const expiry=Math.floor(Date.now()/1000)+3600;
  sql.prepare("UPDATE channel_keys SET expires_at=? WHERE client='demo'").run(expiry);
  assert.equal((await (await call('key')).json()).data.expires_at,new Date(expiry*1000).toISOString());
  sql.exec("UPDATE channel_keys SET expires_at=NULL WHERE client='demo'");
  const multipart=content=>({model:'gpt-5.4-mini',messages:[{role:'user',content}]});
  const parts=[{type:'text',text:'Seven '},{type:'text',text:'seats.'}];
  const {chatMessages}=await import('./chat-messages.mjs');
  const instruction={role:'developer',content:'Use British English.'};
  const user={role:'user',content:'Hello'};
  assert.deepEqual(chatMessages([instruction,user]),[{...instruction,role:'system'},user]);
  assert.equal(chatMessages([user,instruction,user]),null);
  assert.equal(chatMessages([{...instruction,role:'system'},instruction,user]),null);
  const routerList=await gateway.fetch(new Request('https://example.test/v1/routers'),env);
  const providerDirectory=await (await call('providers')).json();
  const openaiProvider=providerDirectory.data.find(provider=>provider.slug==='openai');
  assert.deepEqual(openaiProvider.embedding_models,['text-embedding-3-small']);
  assert.deepEqual(openaiProvider.models,['gpt-5.4-mini']);
  const embeddingDetail=await (await call('model/'+openaiProvider.slug+'/'+openaiProvider.embedding_models[0])).json();
  assert.deepEqual(embeddingDetail.data.endpoints,['/v1/embeddings']);
  const catalogue=await (await call('models?output_modalities=all')).json();
  const clockFilter='strict=true&supported_hosted_tools=openrouter%3Adatetime';
  const clockList=await (await call('models?'+clockFilter)).json();
  assert.deepEqual(clockList.data.map(row=>row.owned_by),['openai']);
  assert.equal((await (await call('models/count?'+clockFilter)).json()).data.count,1);
  assert.deepEqual((await (await call('models?'+clockFilter+'&provider=google')).json()).data,[]);
  for(const row of catalogue.data){
    const supported=row.supported_hosted_tools??[];
    assert.deepEqual(supported,row.supported_parameters?.includes('tools')?['openrouter:datetime']:[]);
  }
  assert.deepEqual(providerDirectory.data.find(provider=>provider.slug==='google').embedding_models,[]);
  for(const [path,providers] of [
    ['models?q=GPT&providers=OpenAI,Google',['openai']],
    ['models/user?q=GPT&providers=Google',[]],
    ['models?provider=google&q=FLASH',['google']],
    ['models?min_price=0.25&max_price=0.25',['google']],
    ['models/user?min_price=0.5',['openai']],
    ['models?max_price=0',[]],
    ['models?model_authors=Google,Anthropic',['google']],
    ['models/user?model_authors=openai&providers=Google',[]],
    ['models?model_authors=OpenAI&output_modalities=embeddings',['openai']],
    ['models?min_output_price=1.5&max_output_price=1.5',['google']],
    ['models/user?min_output_price=4&max_price=0.25',[]],
    ['models?output_modalities=all&max_output_price=0',['openai']],
    ['models?sort=pricing-low-to-high&limit=1',['google']],
    ['models/user?sort=pricing-low-to-high&limit=1&offset=1',['openai']],
    ['models?q=gpt&offset=1',[]],
  ]){
    const response=await call(path);
    assert.equal(response.status,200);
    assert.deepEqual((await response.json()).data.map(model=>model.owned_by),providers);
  }
  assert.equal((await (await call('models/count?q=GPT&providers=Google')).json()).data.count,0);
  for(const endpoint of ['models','models/count']){
    for(const filter of ['q=gpt&q=claude','sort=pricing-low-to-high&sort=pricing-high-to-low']){
      assert.equal((await call(endpoint+'?strict=true&'+filter)).status,400);
    }
  }
  assert.equal((await (await call('models/count?max_price=0.25')).json()).data.count,1);
  assert.equal((await (await call('models/count?min_output_price=4.5')).json()).data.count,1);
  assert.equal((await call('models?min_output_price=2&max_output_price=1')).status,400);
  assert.equal((await (await call('models/count?offset=2&limit=1')).json()).data.count,2);
  for(const query of ['limit=0','limit=1001','offset=-1','limit=2.5','offset=','limit=1&limit=2']){
    assert.equal((await call('models?'+query)).status,400);
  }
  for(const query of ['max_price=-1','min_price=','max_price=Infinity','min_price=1&max_price=.5','max_price=0&max_price=1']){
    assert.equal((await call('models?'+query)).status,400);
  }
  assert.deepEqual((await routerList.json()).data,[{id:'channel/auto',strategy:'price',supported_cost_tiers:['low'],available:true,models:['gemini-3.1-flash-lite','gpt-5.4-mini']}]);
  assert.equal((await call('routers',{})).status,405);
  const fallbackPreview=await call('routing/preview',{models:['gpt-5.4-mini','claude-haiku-4-5-20251001'],messages:[user]});
  const fallbackTerms=await fallbackPreview.json();
  assert.deepEqual(fallbackTerms.routes.map(route=>route.provider),['openai']);
  assert.equal(fallbackTerms.maximum_hold_micro_gbp,10000);
  {
    const guide=readFileSync(new URL('./cloudflare-public/docs/routing.html',import.meta.url),'utf8');
    const samples=[...guide.matchAll(/<pre\b[^>]*>([\s\S]*?)<\/pre>/gi)];
    const expected=[['google'],['google'],['google','openai'],['openai','google'],['google'],['openai'],['google','openai']];
    assert.equal(samples.length,expected.length,'Review the routing guide examples when they change');
    const before=wallet();

    for(const [i,sample] of samples.entries()){
      const body=JSON.parse(sample[1].replace(/<\/?code>/g,''));
      const preview=await call('routing/preview',body);
      assert.equal(preview.status,200,'Routing guide example '+(i+1));
      const {routes,routing_decision}=await preview.json();
      assert.deepEqual(routes.map(route=>route.provider),expected[i]);
      if(body.plugins?.some(plugin=>plugin.cost_tier==='low')){
        assert.equal(routing_decision.cost_tier,'low');
        assert.equal(routing_decision.output_token_budget,body.max_tokens);
        for(const row of routing_decision.price_comparison){
          assert.equal(row.estimated_cost_usd_nano,routing_decision.estimated_input_tokens*row.input_usd_nano_per_token+body.max_tokens*row.output_usd_nano_per_token);
        }
        assert.equal(routing_decision.estimated_input_tokens,Math.ceil(Buffer.byteLength(JSON.stringify(body.messages))/4));
      }
      if(body.provider?.sort?.partition==='model'){
        body.provider.sort.partition='none';
        for(const allow of [true,false]){
          body.provider.allow_fallbacks=allow;
          const globalPreview=await call('routing/preview',body);
          assert.equal(globalPreview.status,200);
          const plan=await globalPreview.json();
          assert.deepEqual(plan.routes.map(route=>route.provider),allow?['google','openai']:['google']);
        }
      }
    }
    assert.deepEqual(wallet(),before);
  }
  const automatic={model:'channel/auto',messages:[user]};
  const definitions=[{type:'function',function:{name:'stock',description:'é'}}];
  const toolTranscript=[user,{role:'assistant',tool_calls:[{id:'q',type:'function',function:{name:'stock',arguments:'{}'}}]},
    {role:'tool',tool_call_id:'q',content:'é'}];
  for(const [field,value,item,property] of [['tools',definitions,definitions[0].function,'description'],['messages',toolTranscript,toolTranscript[2],'content']]){
    item[property]+='x'.repeat(4096-Buffer.byteLength(JSON.stringify(value)));
    assert.equal((await call('routing/preview',{...automatic,[field]:value})).status,200);
    item[property]+='x';
    assert.equal((await call('routing/preview',{...automatic,[field]:value})).status,400);
  }
  const strictPreview={...automatic,provider:{require_parameters:true}};
  const withoutStop=await (await call('routing/preview',strictPreview)).json();
  for(const path of ['routing/preview','chat/completions']){
    const before=wallet();
    const regional=await call(path,{...automatic,provider:{region:'uk'}});
    assert.equal(regional.status,400);
    assert.match((await regional.json()).error,/No eligible provider/);
    assert.deepEqual(wallet(),before);
  }
  const nullStop=await (await call('routing/preview',{...strictPreview,stop:null})).json();
  assert.deepEqual(nullStop.routes,withoutStop.routes);
  assert.ok(nullStop.routes.some(route=>route.provider==='openai'));
  for(const temperature of [0,0.5,2]){
    const preview=await call('routing/preview',{...automatic,temperature});
    assert.deepEqual((await preview.json()).routes.map(route=>route.provider),['google']);
  }
  for(const temperature of [null,'0',-1,2.1]){
    assert.equal((await call('routing/preview',{...automatic,temperature})).status,400);
  }
  const retentionList=await gateway.fetch(new Request('https://example.test/v1/endpoints/zdr'),env);
  assert.deepEqual(await retentionList.json(),{data:[]});
  assert.equal((await call('endpoints/zdr',{})).status,405);
  for(const stop of [[],[''],123,['a','b','c','d','e']])assert.equal((await call('routing/preview',{...automatic,stop})).status,400);
  const beforePrivateRequest=wallet();
  const cookbook=readFileSync(new URL('./cloudflare-public/docs/cookbook.html',import.meta.url),'utf8');
  const clockExample=JSON.parse(cookbook.split('id="responses-hosted-clock"')[1].match(/<pre><code>([\s\S]*?)<\/code>/)[1]);
  const clockPreview=await call('responses/preview',clockExample);
  assert.equal(clockPreview.status,200);
  const clockPlan=await clockPreview.json();
  assert.ok(clockPlan.routes.length>0);
  assert.deepEqual(clockPlan.hosted_tool,{type:'openrouter:datetime',timezone:'Europe/London',max_billable_model_calls:2,reservation_scope:'per_model_call'});
  assert.deepEqual(wallet(),beforePrivateRequest);
  const messagesClockExample=JSON.parse(cookbook.split('id="messages-hosted-clock"')[1].match(/<pre><code>([\s\S]*?)<\/code>/)[1]);
  const messagesClockPreview=await gateway.fetch(new Request('https://example.test/v1/messages/preview',{
    method:'POST',headers:{'x-api-key':key,'Content-Type':'application/json'},body:JSON.stringify(messagesClockExample)
  }),env);
  assert.equal(messagesClockPreview.status,200);
  const messagesClockPlan=await messagesClockPreview.json();
  assert.ok(messagesClockPlan.routes.length>0);
  assert.deepEqual(messagesClockPlan.hosted_tool,clockPlan.hosted_tool);
  const disabledPreview=await call('responses/preview',{...clockExample,tool_choice:'none'});
  assert.equal(disabledPreview.status,200);
  assert.equal((await disabledPreview.json()).hosted_tool.max_billable_model_calls,1);
  assert.deepEqual(wallet(),beforePrivateRequest);
  for(const path of ['responses/preview','responses']){
    const clock=await call(path,{model:'channel/auto',input:'What time is it?',tools:[{type:'openrouter:datetime',parameters:{timezone:'Invalid/Zone'}}]});
    assert.equal(clock.status,400);
    assert.match(JSON.stringify(await clock.json()),/IANA timezone/);
  }
  for(const path of ['routing/preview','chat/completions']){
    const clock=await call(path,{...automatic,tools:[{type:'openrouter:datetime',parameters:{timezone:'Invalid/Zone'}}]});
    assert.equal(clock.status,400);
    assert.match((await clock.json()).error,/IANA timezone/);
    for(const options of [{tools:[{type:'function'}]},{tool_choice:'required'},{function_call:'auto'},{parallel_tool_calls:true},{plugins:[{id:'web'}]},{plugins:[{id:'context-compression',enable:false}]}]){
      assert.equal((await call(path,{...automatic,...options})).status,400);
    }
  }
  for(const path of ['routing/preview','chat/completions']){
    const denied=await call(path,{...automatic,provider:{zdr:true}});
    assert.equal(denied.status,400);
    assert.equal((await denied.json()).error,'No eligible provider');
  }
  assert.equal(accepted,0);
  assert.deepEqual(wallet(),beforePrivateRequest);
  const unavailable={...automatic,provider:{only:['anthropic']}};
  for(const endpoint of ['routing/preview','chat/completions']){
    const rejection=await call(endpoint,unavailable);
    assert.equal(rejection.status,503);
    assert.equal((await rejection.json()).error,'Provider unavailable');
  }
  assert.equal(sql.prepare('SELECT count(*) n FROM reservations').get().n,0);
  const autoPreview=await (await call('routing/preview',automatic)).json();
  const messagesPlan={model:'channel/auto',messages:[{role:'user',content:'Hello'}],max_tokens:16,provider:{only:['openai'],max_price:{completion:4.5}}};
  const messagesFallbackPlan={...messagesPlan,model:'openai/gpt-5.4-mini',models:['openai/gpt-5.4-mini','google/gemini-3.1-flash-lite'],provider:{}};
  const versioned=(path,version)=>gateway.fetch(new Request('https://example.test/v1/'+path,{
    method:'POST',headers:{'x-api-key':key,'anthropic-version':version},body:JSON.stringify(messagesPlan)
  }),env);
  assert.equal(stopModels[0].anthropic_version,'2023-06-01');
  assert.equal((await versioned('messages/preview',stopModels[0].anthropic_version)).status,200);
  for(const path of ['messages','messages/preview']){
    const rejected=await versioned(path,'2026-10-21');
    assert.equal(rejected.status,400);
    assert.equal((await rejected.json()).error.type,'invalid_request_error');
  }
  assert.equal(sql.prepare('SELECT count(*) n FROM reservations').get().n,0);
  const previewProviders=async body=>(await (await call('messages/preview',body)).json()).routes.map(route=>route.provider);
  assert.deepEqual(await previewProviders(messagesFallbackPlan),['openai','google']);
  assert.deepEqual(await previewProviders({...messagesFallbackPlan,provider:{only:['google']}}),['google']);
  assert.deepEqual(await previewProviders({...messagesFallbackPlan,provider:{allow_fallbacks:false}}),['openai']);
  assert.equal((await call('messages/preview',{...messagesFallbackPlan,models:[]})).status,400);
  const previewResponse=await call('messages/preview',messagesPlan);
  assert.equal(previewResponse.status,200);
  assert.deepEqual((await previewResponse.json()).routes.map(r=>r.provider),['openai']);
  messagesPlan.provider.max_price.completion=4.49;
  const overBudget=await call('messages/preview',messagesPlan);
  assert.equal(overBudget.status,400);
  assert.equal((await overBudget.json()).error.type,'invalid_request_error');
  assert.equal(accepted,0);
  assert.equal(sql.prepare('SELECT count(*) n FROM reservations').get().n,0);
  assert.deepEqual(autoPreview.routes.map(route=>route.provider),['google','openai']);
  const ordered=await (await call('routing/preview',{...automatic,provider:{order:['openai'],allow_fallbacks:false}})).json();
  assert.deepEqual(ordered.routes.map(route=>route.provider),['openai']);
  assert.equal((await call('routing/preview',{...automatic,models:['gpt-5.4-mini']})).status,400);
  const instructionPreview=await call('routing/preview',{model:'gpt-5.4-mini',messages:[instruction,user]});
  assert.equal(instructionPreview.status,200);
  assert.deepEqual(chatMessages(multipart(parts).messages),[{role:'user',content:'Seven seats.'}]);
  assert.equal((await call('routing/preview',multipart(parts))).status,200);
  for(const invalid of [[...parts,{type:'image_url',image_url:{url:'https://example.org/x'}}],[],[{type:'text',text:'ü'.repeat(2049)}]]){
    assert.equal((await call('routing/preview',multipart(invalid))).status,400);
  }
  assert.equal((await gateway.fetch(new Request('https://example.test/v1/models/user',{headers:{Authorization:'Bearer invalid'}}),env)).status,401);
  assert.deepEqual((await (await call('models?provider=google&supported_parameters=temperature')).json()).data.map(m=>m.owned_by),['google']);
  assert.equal((await (await call('models/count?provider=missing')).json()).data.count,0);
  for(const path of ['models','models/user']){
    assert.deepEqual((await (await call(path+'?zdr=true&output_modalities=all')).json()).data,[]);
    assert.equal((await call(path+'?zdr=false')).status,400);
  }
  assert.equal((await (await call('models/count?zdr=true')).json()).data.count,0);
  for(const path of ['models','models/user']){
    assert.deepEqual((await (await call(path+'?output_modalities=all&data_collection=deny')).json()).data,[]);
    assert.deepEqual(await (await call(path+'?data_collection=allow')).json(),await (await call(path)).json());
  }
  assert.equal((await (await call('models/count?data_collection=deny')).json()).data.count,0);
  assert.equal((await call('models?data_collection=deny&data_collection=allow')).status,400);
  assert.equal((await call('models?data_collection=false')).status,400);
  const embeddingCatalogue=await (await call('embeddings/models')).json();
  assert.deepEqual(embeddingCatalogue.data.map(entry=>entry.id),['openai/text-embedding-3-small']);
  for(const filter of ['data_collection=deny','zdr=true','region=uk','output_modalities=text','offset=1']){
    assert.deepEqual(await (await call('embeddings/models?'+filter)).json(),{data:[]});
  }
  assert.deepEqual(await (await call('embeddings/models?data_collection=allow')).json(),embeddingCatalogue);
  assert.equal((await call('embeddings/models?zdr=invalid')).status,400);
  for(const region of ['uk','eu','us']){
    assert.deepEqual((await (await call('models/user?output_modalities=all&region='+region)).json()).data,[]);
    assert.equal((await (await call('models/count?region='+region)).json()).data.count,0);
  }
  assert.equal((await call('models?region=uk&region=us')).status,400);
  assert.equal((await call('models?region=unknown')).status,400);
  assert.equal((await call('models?zdr=true&zdr=false')).status,400);
  const catalog=await (await call('models?supported_parameters=structured_outputs')).json();
  for(const slug of ['openai/gpt-5.4-mini','openai/text-embedding-3-small']){
    const lookup=await call('model/'+encodeURIComponent(slug));
    assert.equal(lookup.status,200);
    const {data}=await lookup.json();
    assert.equal(data.id,slug);
    const details=await call(data.links.details.slice('/v1/'.length));
    assert.equal((await details.json()).data.endpoints[0].pricing.prompt,data.pricing.prompt);
  }
  assert.equal((await call('model/google/gpt-5.4-mini')).status,404);
  assert.equal((await call('model/openai/gpt-5.4-mini',{})).status,405);
  for(const query of ['output_modalities=embeddings','endpoints=/v1/embeddings','output_modalities=all&max_price=0.02']){
    const list=await (await call('models/user?'+query)).json();
    assert.deepEqual(list.data.map(m=>m.qualified_id),['openai/text-embedding-3-small']);
  }
  assert.equal(catalog.data.length,2);
  for(const model of catalog.data){
    assert.deepEqual(model.architecture.input_modalities,model.input_modalities);
    assert.deepEqual(model.architecture.output_modalities,model.output_modalities);
    assert.equal(model.architecture.modality,model.input_modalities.join('+')+'->text');
  }
  const streamOptions=await (await call('models?supported_parameters=stream_options&endpoints=/v1/chat/completions')).json();
  assert.deepEqual(streamOptions.data.map(m=>m.id),catalog.data.map(m=>m.id));
  assert.equal((await (await call('models/count?supported_parameters=stream_options&endpoints=/v1/responses')).json()).data.count,0);
  const textModels=await (await call('models?input_modalities=text&supported_parameters=structured_outputs')).json();
  assert.deepEqual(textModels.data,catalog.data);
  for(const query of ['input_modalities=image','input_modalities=text,image','input_modalities=text&input_modalities=image']){
    assert.deepEqual((await (await call('models?'+query)).json()).data.map(model=>model.owned_by),['openai','google']);
  }
  assert.deepEqual(Object.fromEntries(catalog.data.map(m=>[m.owned_by,m.pricing.input_cache_read])),{openai:'0.000000075',google:'0.000000025'});
  for(const model of catalog.data){
    for(const id of [model.id,model.qualified_id,encodeURIComponent(model.qualified_id)]){
      const detail=await call('models/'+id);
      assert.equal(detail.status,200);
      assert.deepEqual(await detail.json(),model);
      const endpointList=await call('models/'+id+'/endpoints');
      const details=(await endpointList.json()).data;
      assert.equal(details.id,model.id);
      assert.equal(details.endpoints[0].quantization,'unknown');
    }
    if(model.owned_by==='openai')assert.deepEqual(model.tool_limits,{max_definition_bytes:4096,max_history_bytes:4096,max_history_messages:31,
      compression_max_history_messages:1023,compression_max_history_bytes:262144});
    else assert.equal(model.tool_limits,undefined);
    const response=await gateway.fetch(new Request('https://example.test/v1/models/'+model.id+'/endpoints'),env);
    assert.equal(response.status,200);
    const {data}=await response.json();
    assert.equal(data.id,model.id);
    assert.deepEqual(model.limits,{max_completion_tokens:256,max_content_bytes:4096,max_turns:31,compression_max_content_bytes:262144,compression_max_turns:1023});
    for (const [max_tokens,status] of [[model.limits.max_completion_tokens,200],[model.limits.max_completion_tokens+1,400]]){
      assert.equal((await call('routing/preview',{model:model.id,max_tokens,messages:[user]})).status,status);
    }
    assert.deepEqual(data.endpoints,[{provider_name:model.owned_by,model_name:model.id,quantization:'unknown',
      limits:model.limits,...(model.tool_limits?{tool_limits:model.tool_limits}:{}),supported_parameters:model.supported_parameters,pricing:model.pricing}]);
  }
  assert.equal((await call('models/unknown/endpoints')).status,404);
  sql.exec("INSERT INTO wallets(agency) VALUES('other'); INSERT INTO workspace_presets VALUES('other','private','{}')");
  const presetRequest={preset:'private',messages:[{role:'user',content:'Test'}]};
  assert.equal((await call('chat/completions',presetRequest)).status,404);
  assert.equal((await call('presets')).status,403);
  const saveRoutingPreset=config=>gateway.fetch(new Request('https://example.test/v1/presets',{
    method:'POST',headers:{Authorization:'Bearer '+workspaceKey},body:JSON.stringify({slug:'checked',config})
  }),env);
  const originalConfig={model:'channel/auto',provider:{only:['google']},max_tokens:16};
  assert.equal((await saveRoutingPreset(originalConfig)).status,200);
  assert.equal((await saveRoutingPreset({...originalConfig,max_tokens:257})).status,400);
  const capped={model:'@preset/checked',messages:[user]};
  const cappedResponse={model:'@preset/checked',input:'Count to three.'};
  const beforePresetPreview=wallet();
  assert.equal((await (await call('responses/preview',cappedResponse)).json()).max_completion_tokens,16);
  assert.equal((await (await call('responses/preview',{...cappedResponse,max_output_tokens:8})).json()).max_completion_tokens,8);
  const abovePreset=await call('responses',{...cappedResponse,max_output_tokens:17});
  assert.equal(abovePreset.status,400);
  assert.match((await abovePreset.json()).error,/exceeds preset/);
  assert.deepEqual(wallet(),beforePresetPreview);
  assert.equal((await (await call('routing/preview',capped)).json()).max_completion_tokens,16);
  assert.equal((await (await call('routing/preview',{...capped,max_completion_tokens:8})).json()).max_completion_tokens,8);
  assert.equal((await (await call('routing/preview',automatic)).json()).max_completion_tokens,256);
  assert.equal((await call('chat/completions',{...capped,max_tokens:17})).status,400);
  const restricted=await saveRoutingPreset({model:'channel/auto',provider:{region:'uk'}});
  assert.equal(restricted.status,400);
  assert.match((await restricted.json()).error,/No eligible provider/);
  const saved=await gateway.fetch(new Request('https://example.test/v1/presets',{headers:{Authorization:'Bearer '+workspaceKey}}),env);
  assert.deepEqual((await saved.json()).data.find(p=>p.slug==='checked').config,originalConfig);
  const lookupPreset=query=>gateway.fetch(new Request('https://example.test/v1/presets?'+query,{headers:{Authorization:'Bearer '+workspaceKey}}),env);
  assert.deepEqual((await (await lookupPreset('slug=checked')).json()).data,{slug:'checked',config:originalConfig});
  assert.equal((await lookupPreset('slug=private')).status,404);
  assert.equal((await lookupPreset('slug=checked&slug=private')).status,400);
  assert.equal((await call('presets?slug=checked')).status,403);
  assert.equal((await call('chat/completions',{...presetRequest,model:'gpt-5.4-mini'})).status,400);
  sql.prepare('INSERT INTO workspace_presets VALUES(?,?,?)').run('a','local',JSON.stringify({models:['gpt-5.4-mini','gemini-3.1-flash-lite']}));
  const ambiguousDelete=await gateway.fetch(new Request('https://example.test/v1/presets?slug=checked&slug=local',{
    method:'DELETE',headers:{Authorization:'Bearer '+workspaceKey}
  }),env);
  assert.equal(ambiguousDelete.status,400);
  for(const slug of ['checked','local'])assert.equal((await lookupPreset('slug='+slug)).status,200);
  sql.prepare("INSERT INTO workspace_provider_rules VALUES('a','[]')").run();
  assert.deepEqual((await (await call('models/user?output_modalities=embeddings')).json()).data,[]);
  assert.deepEqual((await (await call('models/user')).json()).data,[]);
  assert.deepEqual((await (await call('routers/user')).json()).data[0].models,[]);
  assert.ok((await (await call('routers')).json()).data[0].models.length>0);
  assert.equal((await gateway.fetch(new Request('https://example.test/v1/routers/user',{headers:{Authorization:'Bearer invalid'}}),env)).status,401);
  assert.ok((await (await call('models')).json()).data.length>0);
  for(const choice of [{preset:'local'},{model:'gpt-5.4-mini',provider:{only:['openai']}}]){
    assert.equal((await call('chat/completions',{...choice,messages:presetRequest.messages})).status,403);
  }
  assert.equal((await call('guardrails/providers',{providers:['openai']})).status,403);
  assert.equal(sql.prepare('SELECT count(*) n FROM reservations').get().n,0);
  assert.equal((await call('routing/preview',automatic)).status,403);
  assert.equal((await call('routing/preview',{preset:'local',messages:presetRequest.messages})).status,403);
  sql.prepare("UPDATE workspace_provider_rules SET providers=? WHERE agency='a'").run(JSON.stringify(['google']));
  assert.deepEqual((await (await call('models/user?supported_parameters=temperature')).json()).data.map(m=>m.owned_by),['google']);
  assert.deepEqual((await (await call('models/user?supported_parameters=tools')).json()).data,[]);
  const preview=await (await call('routing/preview',{preset:'local',messages:presetRequest.messages})).json();
  const aliasPreview=await call('routing/preview',{model:'@preset/local',messages:presetRequest.messages});
  assert.deepEqual(await aliasPreview.json(),preview);
  assert.equal((await call('chat/completions',{model:'@preset/private',messages:presetRequest.messages})).status,404);
  assert.equal((await call('routing/preview',{model:'@preset/local',preset:'local',messages:presetRequest.messages})).status,400);
  assert.equal((await call('routing/preview',{model:'@preset/local',provider:{only:['openai']},messages:presetRequest.messages})).status,400);
  assert.deepEqual(preview.routes,[{model:'gemini-3.1-flash-lite',provider:'google'}]);
  assert.equal(preview.maximum_hold_micro_gbp,10000);
  const beforeUnsupportedPlugins=wallet();
  for(const id of ['web','response-healing','alignment','armor']){
    const rejected=await call('chat/completions',{...automatic,plugins:[{id}]});
    assert.equal(rejected.status,400);
    assert.match((await rejected.json()).error,/Unsupported plugin/);
  }
  assert.deepEqual(wallet(),beforeUnsupportedPlugins);
  const history=Array.from({length:33},(_,i)=>({role:i%2?'assistant':'user',content:'Repeated text'}));
  const longResponse={model:'channel/auto',instructions:'Keep units.',input:history};
  assert.equal((await call('responses/preview',longResponse)).status,400);
  const compactResponse={...longResponse,plugins:[{id:'context-compression'}]};
  const compactPreview=await (await call('responses/preview',compactResponse)).json();
  const crowded={...compactResponse,instructions:'a'.repeat(4084),input:'b'.repeat(64)};
  const crowdedResult=await call('responses/preview',crowded);
  assert.equal(crowdedResult.status,400);
  assert.match((await crowdedResult.json()).error,/Shorten the opening instruction/);
  const justFits=await call('responses/preview',{...crowded,instructions:'a'.repeat(4083)});
  assert.equal(justFits.status,200);
  const truncated=await justFits.json();
  assert.equal(truncated.truncated_message_index,1);
  assert.equal(truncated.original_message_bytes,64);
  assert.equal(truncated.forwarded_message_bytes,13);
  const tight={...compactResponse,input:[{role:'user',content:'x'.repeat(4096)},{role:'assistant',content:'Seen.'},{role:'user',content:'Next?'}]};
  const tightPlan=await (await call('responses/preview',tight)).json();
  assert.deepEqual(tightPlan.retained_message_indices,[0,3]);
  assert.equal(compactPreview.messages_removed,2);
  const messagesHistory={model:'channel/auto',max_tokens:24,system:'Keep units.',messages:history};
  for(const enabled of [true,false]){
    const response=await call('messages/preview',{...messagesHistory,plugins:[{id:'context-compression',enabled}]});
    assert.equal(response.status,enabled?200:400);
    if(enabled)assert.deepEqual((await response.json()).retained_message_indices,compactPreview.retained_message_indices);
  }
  assert.equal(compactPreview.retained_message_indices.length,32);
  assert.deepEqual(compactPreview.retained_message_indices.slice(0,2),[0,1]);
  assert.equal(compactPreview.retained_message_indices.at(-1),33);
  assert.equal((await call('responses/preview',{...longResponse,plugins:[{id:'context-compression',enabled:false}]})).status,400);
  const compressed=await (await call('routing/preview',{preset:'local',plugins:[{id:'context-compression'}],messages:history})).json();
  assert.equal(compressed.messages_removed,2);
  const imageQuestion={role:'user',content:[{type:'text',text:'What colour?'},{type:'image_url',image_url:{url:'data:image/png;base64,AQID'}}]};
  const imageHistory=[...history.slice(0,-1),imageQuestion];
  const imagePreview=await call('routing/preview',{preset:'local',plugins:[{id:'context-compression'}],messages:imageHistory});
  assert.equal(imagePreview.status,200);
  const imagePlan=await imagePreview.json();
  assert.equal(imagePlan.messages_removed,2);
  assert.equal(imagePlan.retained_message_indices.at(-1),32);
  const oversizedImage={...imageQuestion,content:[{type:'text',text:'x'.repeat(4097)},imageQuestion.content[1]]};
  const oversizedPreview=await call('routing/preview',{preset:'local',plugins:[{id:'context-compression'}],messages:[oversizedImage]});
  assert.equal(oversizedPreview.status,400);
  assert.equal((await oversizedPreview.json()).message_index,0);
  assert.deepEqual(compressed.retained_message_indices,history.map((_,i)=>i).filter(i=>i!==16 && i!==17));
  assert.equal(sql.prepare('SELECT count(*) n FROM reservations').get().n,0);
  assert.equal(accepted,0);
  sql.exec("DELETE FROM workspace_provider_rules WHERE agency='a'");
  const failure=await call('chat/completions',{preset:'local',messages:[{role:'user',content:'Test'}]});
  assert.equal(failure.status,502);
  assert.equal(failure.headers.get('x-should-retry'),'false');
  const receipt=await failure.json();
  assert.equal(receipt.billing_status,'pending');
  const billingId=failure.headers.get('X-Channel-Request-Id');
  assert.equal(billingId,receipt.request);
  const lookupHold=async()=> (await (await call('generation?id='+encodeURIComponent(billingId))).json()).data;
  const pendingHold=await lookupHold();
  assert.equal(pendingHold.status,'pending');
  assert.equal(pendingHold.serving_provider,null);
  assert.equal(pendingHold.held_micro_gbp,10000);
  assert.equal(pendingHold.micro_gbp,null);
  await gateway.scheduled(null,env);
  let statement=await (await call('statement')).json();
  assert.equal(statement.requests.length,1);
  assert.equal(statement.requests[0].request,receipt.request);
  assert.equal(statement.requests[0].status,'pending');
  assert.equal(statement.total_held_micro_gbp,10000);
  assert.equal(statement.total_usd_nano,0);
  assert.equal(statement.total_micro_eur,0);
  assert.equal(statement.total_micro_gbp,0);
  assert.equal(statement.requests[0].micro_gbp,null);
  assert.deepEqual(wallet(),{available:990000,held:10000});
  assert.deepEqual(await readCredit(),{currency:'GBP',trial_granted_micro_gbp:0,available_micro_gbp:990000,held_micro_gbp:10000,settled_usage_micro_gbp:0});
  console.log('Pending',wallet());
  sql.prepare("UPDATE reservations SET recorded_at='2001-01-31 23:59:59' WHERE request=?").run(receipt.request);
  for(const query of ['month=2026-13','month=2026-1','month=2026-01&month=2026-02'])
    assert.equal((await call('statement?'+query)).status,400);
  assert.equal((await (await call('statement?month=2001-01')).json()).requests[0].status,'pending');
  await Promise.all([gateway.scheduled(null,env),gateway.scheduled(null,env)]);
  statement=await (await call('statement')).json();
  assert.equal((await (await call('statement?month=2001-01')).json()).requests.length,0);
  assert.equal(accepted,1);
  assert.equal(statement.requests.length,1);
  assert.equal(statement.requests[0].status,'released');
  assert.equal(statement.total_held_micro_gbp,0);
  assert.equal(statement.total_micro_gbp,0);
  const releasedHold=await lookupHold();
  assert.equal(releasedHold.status,'released');
  assert.equal(releasedHold.held_micro_gbp,0);
  assert.equal(releasedHold.micro_gbp,0);
  assert.equal(statement.requests[0].micro_gbp,0);
  assert.equal(sql.prepare('SELECT count(*) n FROM settlements').get().n,1);
  assert.deepEqual(wallet(),{available:1000000,held:0});
  console.log('Released',wallet(),'provider calls:',accepted,'statement charge:',statement.total_micro_gbp);
  const schema={type:'object',properties:{seats:{type:'integer'}},required:['seats'],additionalProperties:false};
  let rejectionStatus=429, rejectionCode;
  const routes=[];
  globalThis.fetch=async(url,options)=>{
    const host=new URL(url).hostname;
    if(host==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    const body=JSON.parse(options.body);
    routes.push(host);
    if(host==='api.openai.com'){
      assert.deepEqual(body.response_format.json_schema.schema,schema);
      return Response.json({error:{code:rejectionCode}},{status:rejectionStatus});
    }
    assert.equal(host,'generativelanguage.googleapis.com');
    assert.deepEqual(body.generationConfig.responseJsonSchema,schema);
    return Response.json({responseId:crypto.randomUUID(),usageMetadata:{promptTokenCount:20,cachedContentTokenCount:rejectionStatus===400?10:0,candidatesTokenCount:3,thoughtsTokenCount:2,totalTokenCount:25},
      candidates:[{finishReason:'STOP',content:{parts:[{text:'{"seats":7}'}]}}]});
  };
  const result=await call('chat/completions',{models:['gpt-5.4-mini','gemini-3.1-flash-lite'],
    messages:[{role:'user',content:'Seven seats. Return their count.'}],
    response_format:{type:'json_schema',json_schema:{name:'seats',strict:true,schema}}});
  assert.equal(result.status,200);
  const reply=await result.json();
  assert.equal(reply.choices[0].native_finish_reason,'STOP');
  assert.deepEqual(JSON.parse(reply.choices[0].message.content),{seats:7});
  assert.deepEqual(routes,['api.openai.com','generativelanguage.googleapis.com']);
  assert.equal(reply.provider,'google');
  assert.equal(Object.hasOwn(reply.channel,'retained_message_indices'),false);
  assert.equal(reply.usage.prompt_tokens_details.cached_tokens,0);
  assert.deepEqual(reply.channel.attempts.map(x=>x.outcome),['unavailable','served']);
  const billed=(await (await call('statement')).json()).requests.filter(x=>x.request===reply.channel.request);
  assert.equal(billed.length,1);
  for(const [grouping,column,expected] of [['model','model',reply.model],['app','app_title','Synthetic reader'],['provider','serving_provider','google']]){
    const activity=await gateway.fetch(new Request('https://example.test/v1/activity?group_by='+grouping,{headers:{Authorization:'Bearer '+workspaceKey}}),env);
    const {usage}=await activity.json();
    assert.equal(usage.length,1);
    assert.equal(usage[0].requests,1);
    assert.equal(usage[0].spend,reply.channel.micro_gbp);
    assert.equal(usage[0][column],expected);
    for(const [selected,match] of [[usage[0].client,true],['unused-client',false]]){
      const filtered=await gateway.fetch(new Request('https://example.test/v1/activity?'+new URLSearchParams({group_by:grouping,client:selected}),{headers:{Authorization:'Bearer '+workspaceKey}}),env);
      const body=await filtered.json();
      assert.deepEqual(body.usage,match?usage:[]);
      assert.equal(body.started,match);
    }
  }
  const byCompletion=await call('generation?id='+encodeURIComponent(reply.id));
  const recentLogs=await gateway.fetch(new Request('https://example.test/v1/logs?client=demo&days=1&limit=50',{headers:{Authorization:'Bearer '+workspaceKey}}),env);
  const matchingLog=(await recentLogs.json()).logs.find(row=>row.request===reply.channel.request);
  assert.equal(matchingLog.client,'demo');
  assert.equal(matchingLog.status,'Settled');
  assert.equal((await call('logs?client=demo')).status,403);
  assert.equal(byCompletion.status,200);
  const generation=(await byCompletion.json()).data;
  assert.equal(generation.id,reply.channel.request);
  assert.deepEqual(generation.attempts,reply.channel.attempts);
  assert.ok(generation.attempts.every(attempt=>Number.isInteger(attempt.duration_ms) && attempt.duration_ms>=0));
  assert.equal(generation.micro_gbp,billed[0].micro_gbp);
  assert.equal(generation.model,reply.model);
  assert.equal(generation.settled_at,billed[0].recorded_at);
  const csv=await (await call('statement?format=csv&month='+generation.settled_at.slice(0,7))).text();
  const [header,...lines]=csv.trimEnd().split('\r\n');
  assert.ok(header.endsWith(',provider_id,fx_date,gbp_per_usd,eur_per_usd,serving_provider'));
  const csvRow=lines.find(line=>line.includes(reply.channel.request));
  assert.ok(csvRow.endsWith('"'+reply.id+'","2026-12-04","0.78","0.92","'+reply.channel.provider+'"'));
  assert.equal(generation.fx_date,'2026-12-04');
  assert.equal(generation.gbp_per_usd,.78);
  assert.equal(generation.eur_per_usd,.92);
  assert.equal(Math.round(generation.usd_nano*generation.gbp_per_usd/1000),generation.micro_gbp);
  assert.equal(Math.round(generation.usd_nano*generation.eur_per_usd/1000),generation.micro_eur);
  assert.equal(billed[0].app_title,'Synthetic reader');
  assert.equal((await (await call('generation?id='+reply.channel.request)).json()).data.app_title,'Synthetic reader');
  assert.equal(billed[0].usd_nano,12500);
  assert.equal(billed[0].micro_gbp,10);
  assert.deepEqual(wallet(),{available:999990,held:0});
  assert.deepEqual(await readCredit(),{currency:'GBP',trial_granted_micro_gbp:0,available_micro_gbp:999990,held_micro_gbp:0,settled_usage_micro_gbp:10});
  rejectionStatus=400;
  for (const code of ['context_length_exceeded','invalid_value']) {
    rejectionCode=code;
    routes.length=0;
    const response=await call('chat/completions',{models:['gpt-5.4-mini','gemini-3.1-flash-lite'],
      messages:[{role:'user',content:'Seven seats.'}],
      response_format:{type:'json_schema',json_schema:{name:'seats',strict:true,schema}}});
    if(code==='context_length_exceeded'){
      assert.equal(response.status,200);
      const result=await response.json();
      const receipt=await (await call('generation?id='+result.channel.request)).json();
      assert.equal(receipt.data.attempts[0].reason,'context_length_exceeded');
      assert.equal(result.usage.completion_tokens,5);
      assert.equal(result.usage.completion_tokens_details.reasoning_tokens,2);
      assert.equal(receipt.data.output_tokens,5);
      assert.equal(result.usage.prompt_tokens,20);
      assert.equal(result.usage.prompt_tokens_details.cached_tokens,10);
      assert.equal(receipt.data.cached_tokens,10);
      assert.equal(receipt.data.usd_nano,10250);
      assert.equal(result.channel.micro_gbp,8);
      assert.equal(result.usage.cost,0.00001025);
      assert.equal(Math.round(result.usage.cost*1e9),receipt.data.usd_nano);
      assert.equal(receipt.data.micro_gbp,8);
      assert.deepEqual(routes,['api.openai.com','generativelanguage.googleapis.com']);
    }else{
      assert.ok(response.status>=400);
      assert.deepEqual(routes,['api.openai.com']);
    }
    assert.deepEqual(wallet(),{available:999982,held:0});
  }
  env.ANTHROPIC_API_KEY='fixture';
  const samplingModels=async names=>(await (await call('models?supported_parameters='+names)).json()).data.map(entry=>entry.owned_by).sort();
  assert.deepEqual(await samplingModels('top_p'),['anthropic','google']);
  assert.deepEqual(await samplingModels('temperature,top_p'),['google']);
  for(const [temperature,status] of [[0,200],[1,200],[1.1,400]])assert.equal((await call('routing/preview',{...automatic,provider:{only:['anthropic']},temperature})).status,status);
  const claude='claude-haiku-4-5-20251001';
  for(const [type,count] of [['text',3],['json_object',2],['json_schema',3],['json_object,json_schema',2]]){
    const response=await call('models?response_format='+type);
    assert.equal(response.status,200);
    assert.equal((await response.json()).data.length,count);
  }
  assert.equal((await call('models?response_format=unknown')).status,400);
  const beforeImageFetch=globalThis.fetch;
  try{
    globalThis.fetch=async(url,options)=>{
      if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
      const forwarded=JSON.parse(options.body).messages;
      assert.equal(forwarded.length,31);
      const content=forwarded.at(-1).content;
      assert.deepEqual(content,[{type:'text',text:'Colour?'},{type:'image',source:{type:'base64',media_type:'image/png',data:'AQID'}}]);
      return Response.json({id:'image-demo',model:claude,usage:{input_tokens:150,output_tokens:2},stop_reason:'end_turn',content:[{type:'text',text:'Blue'}]});
    };
    const answer=await call('chat/completions',{model:claude,plugins:[{id:'context-compression'}],messages:[...history.slice(0,-1),{role:'user',content:[{type:'text',text:'Colour?'},{type:'image_url',image_url:{url:'data:image/png;base64,AQID'}}]}]},{'X-Channel-Metadata':'enabled'});
    assert.equal(answer.status,200);
    const receipt=await answer.json();
    assert.equal(receipt.usage.prompt_tokens,150);
    assert.deepEqual(receipt.channel.retained_message_indices,imagePlan.retained_message_indices);
    assert.equal(receipt.choices[0].message.content,'Blue');
  }finally{globalThis.fetch=beforeImageFetch;}
  const plain=await call('routing/preview',{model:claude,messages:[user],response_format:{type:'text'},provider:{require_parameters:true}});
  assert.equal(plain.status,200);
  assert.equal(Object.hasOwn((await (await call('models/'+claude)).json()).pricing,'input_cache_read'),false);
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.equal(new URL(url).hostname,'api.anthropic.com');
    assert.deepEqual(JSON.parse(options.body).stop_sequences,['END']);
    assert.deepEqual(JSON.parse(options.body).output_config,{format:{type:'json_schema',schema}});
    return Response.json({model:claude,id:crypto.randomUUID(),usage:{input_tokens:20,output_tokens:5},stop_reason:'end_turn',content:[{type:'text',text:'{"seats":7}'}]});
  };
  const claudeReply=await call('chat/completions',{model:claude,stop:'END',provider:{require_parameters:true},messages:[{role:'user',content:'Seven seats.'}],response_format:{type:'json_schema',json_schema:{name:'seats',strict:true,schema}}});
  assert.equal(claudeReply.status,200);
  const claudeChoice=(await claudeReply.json()).choices[0];
  assert.equal(claudeChoice.native_finish_reason,'end_turn');
  assert.deepEqual(JSON.parse(claudeChoice.message.content),{seats:7});
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.equal(new URL(url).hostname,'api.anthropic.com');
    assert.deepEqual(JSON.parse(options.body).stop_sequences,['DONE','END']);
    return Response.json({model:claude,id:crypto.randomUUID(),usage:{input_tokens:12,output_tokens:2},stop_reason:'stop_sequence',stop_sequence:'END',content:[{type:'text',text:'seven'}]});
  };
  const stopped=await call('messages',{model:claude,max_tokens:24,stop_sequences:['DONE','END'],messages:[user]});
  assert.equal(stopped.status,200);
  const stoppedMessage=await stopped.json();
  assert.equal(stoppedMessage.stop_reason,'stop_sequence');
  assert.equal(stoppedMessage.stop_sequence,'END');
  assert.deepEqual(stoppedMessage.content,[{type:'text',text:'seven'}]);
  const stoppedRows=(await (await call('statement')).json()).requests.filter(row=>row.request===stoppedMessage.channel.request);
  assert.equal(stoppedRows.length,1);
  assert.equal(stoppedRows[0].micro_gbp,stoppedMessage.channel.micro_gbp);
  for(const reason of ['pause_turn','model_context_window_exceeded']){
    globalThis.fetch=async url=>new URL(url).hostname==='api.frankfurter.dev'
      ? Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}})
      : Response.json({model:claude,id:crypto.randomUUID(),usage:{input_tokens:12,output_tokens:2},stop_reason:reason,content:[{type:'text',text:'Partial result'}]});
    const partial=await call('messages',{model:claude,max_tokens:24,messages:[user]});
    assert.equal(partial.status,200);
    const result=await partial.json();
    assert.equal(result.stop_reason,reason);
    assert.equal(result.stop_sequence,null);
    assert.equal(result.content[0].text,'Partial result');
    const response=await call('responses',{model:claude,max_output_tokens:24,input:'Seven seats.'});
    assert.equal(response.status,200);
    const partialResponse=await response.json();
    assert.equal(partialResponse.status,'incomplete');
    assert.deepEqual(partialResponse.incomplete_details,{reason});
    assert.equal(partialResponse.output[0].status,'incomplete');
    assert.equal(partialResponse.output[0].content[0].text,'Partial result');
    const chat=await call('chat/completions',{model:claude,messages:[user]});
    const [choice]=(await chat.json()).choices;
    assert.equal(choice.finish_reason,reason==='pause_turn'?'stop':'length');
    assert.equal(choice.native_finish_reason,reason);
  }
  console.log('Verified context-limit fallback and ordinary validation rejection.');
  for(const stream of [false,true]){
    const blocked={responseId:crypto.randomUUID(),promptFeedback:{blockReason:'SAFETY'},usageMetadata:{promptTokenCount:10,totalTokenCount:10}};
    globalThis.fetch=async url=>String(url).includes('frankfurter')
      ? Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}})
      : stream?new Response('data: '+JSON.stringify(blocked)+'\n\n'):Response.json(blocked);
    const response=await call('chat/completions',{model:'gemini-3.1-flash-lite',stream,messages:[user]});
    assert.equal(response.status,200);
    const events=stream?(await response.text()).split('\n').filter(line=>line.startsWith('data: {')).map(line=>JSON.parse(line.slice(6))):[await response.json()];
    assert.equal(events[0].choices[0].finish_reason,'content_filter');
    assert.equal(events[0].choices[0].native_finish_reason,'SAFETY');
    assert.ok(events.at(-1).channel.request);
  }
  for(const stream of [false,true]){
    let dispatches=0;
    globalThis.fetch=async url=>{
      if(String(url).includes('frankfurter'))return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
      dispatches++;
      const blocked={responseId:crypto.randomUUID(),promptFeedback:{blockReason:'SAFETY'}};
      return stream?new Response('data: '+JSON.stringify(blocked)+'\n\n'):Response.json(blocked);
    };
    const response=await call('chat/completions',{models:['gemini-3.1-flash-lite','gpt-5.4-mini'],stream,messages:[user]});
    const failure=stream?(await response.text()).split('\n').filter(line=>line.startsWith('data: {')).map(line=>JSON.parse(line.slice(6))).at(-1):await response.json();
    assert.equal(failure.billing_status,'pending');
    assert.equal(dispatches,1);
    const {data}=await (await call('generation?id='+failure.request)).json();
    assert.equal(data.status,'pending');
    assert.equal(data.micro_gbp,null);
    assert.ok(data.held_micro_gbp>0);
  }
  for(const [reason,finish,sequence] of [['stop_sequence','stop','END'],['model_context_window_exceeded','length',null]]){
    const events=[
      {type:'message_start',message:{id:crypto.randomUUID(),model:claude,content:[],usage:{input_tokens:12}}},
      {type:'content_block_start',index:0,content_block:{type:'text',text:'Seven'}},
      {type:'content_block_stop',index:0},
      {type:'message_delta',delta:{stop_reason:reason,stop_sequence:sequence},usage:{output_tokens:2}},
      {type:'message_stop'}
    ];
    globalThis.fetch=async url=>String(url).includes('frankfurter')
      ? Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}})
      : new Response(events.map(event=>'data: '+JSON.stringify(event)+'\n\n').join(''));
    const streamed=await call('chat/completions',{model:claude,stream:true,messages:[user]});
    assert.equal(streamed.status,200);
    const frames=(await streamed.text()).split('\n').filter(line=>line.startsWith('data: {')).map(line=>JSON.parse(line.slice(6)));
    const finalChoice=frames.flatMap(frame=>frame.choices??[]).find(choice=>choice.finish_reason);
    assert.equal(finalChoice.finish_reason,finish);
    assert.equal(finalChoice.native_finish_reason,reason);
    assert.equal(finalChoice.native_stop_sequence,sequence??undefined);
    assert.equal(frames.at(-1).channel.request,streamed.headers.get('x-channel-request-id'));
  }
  const tools=[{type:'function',function:{name:'stock',parameters:{type:'object',properties:{}}}}];
  {
    const events=[
      {type:'message_start',message:{id:'partial-tool',model:claude,content:[],usage:{input_tokens:4}}},
      {type:'content_block_start',index:0,content_block:{type:'tool_use',id:'stock-1',name:'stock',input:{}}},
      {type:'content_block_delta',index:0,delta:{type:'input_json_delta',partial_json:'{"quantity":'}},
      {type:'message_delta',delta:{stop_reason:'tool_use'},usage:{output_tokens:8}},
      {type:'message_stop'}
    ];
    globalThis.fetch=async url=>String(url).includes('frankfurter')
      ? Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}})
      : new Response(events.map(event=>'data: '+JSON.stringify(event)+'\n\n').join(''));
    const mockProvider=globalThis.fetch;
    let sentTool;
    globalThis.fetch=async (url,options)=>{
      if(String(url).includes('api.anthropic.com'))sentTool=JSON.parse(options.body).tools[0];
      return mockProvider(url,options);
    };
    const streamed=await call('chat/completions',{model:claude,stream:true,messages:[user],tools});
    assert.equal(sentTool.eager_input_streaming,true);
    const frames=(await streamed.text()).split('\n').filter(line=>line.startsWith('data: {')).map(line=>JSON.parse(line.slice(6)));
    assert.equal(frames.at(-1).billing_status,'pending');
    assert.ok(!frames.some(frame=>frame.choices?.some(choice=>choice.finish_reason==='tool_calls')));
    events.splice(3,0,
      {type:'content_block_delta',index:0,delta:{type:'input_json_delta',partial_json:'7}'}},
      {type:'content_block_stop',index:0});
    const complete=await call('chat/completions',{model:claude,stream:true,messages:[user],tools});
    const chunks=(await complete.text()).split('\n').filter(line=>line.startsWith('data: {')).map(line=>JSON.parse(line.slice(6)));
    const choices=chunks.flatMap(chunk=>chunk.choices??[]);
    const argumentsText=choices.flatMap(choice=>choice.delta.tool_calls??[]).map(call=>call.function.arguments).join('');
    assert.deepEqual(JSON.parse(argumentsText),{quantity:7});
    assert.equal(choices.filter(choice=>choice.finish_reason==='tool_calls').length,1);
    assert.equal(chunks.at(-1).channel.request,complete.headers.get('x-channel-request-id'));
  }
  const assistant={role:'assistant',content:null,tool_calls:[{id:'stock-1',type:'function',function:{name:'stock',arguments:'{}'}}]};
  const toolResult={role:'tool',tool_call_id:'stock-1',content:'7'};
  const secondCall={...assistant.tool_calls[0],id:'stock-2'};
  const parallel={...assistant,tool_calls:[...assistant.tool_calls,secondCall]};
  const secondResult={role:'tool',tool_call_id:'stock-2',content:'19'};
  const parallelWallet=wallet();
  for(const [endpoint,body] of [
    ['responses',{model:automatic.model,input:'Stock?',tools:[{type:'function',...tools[0].function}],tool_choice:{type:'function',name:'stock',parallel_tool_calls:false}}],
    ['chat/completions',{...automatic,tools,tool_choice:{type:'function',function:{name:'stock',parallel_tool_calls:false}}}]
  ]){
    const rejected=await call(endpoint,body);
    assert.equal(rejected.status,400);
  }
  assert.deepEqual(wallet(),parallelWallet);
  for(const request of [{messages:[user],tools},{messages:[user,assistant,toolResult]}]){
    const discovery=await call('routing/preview',{...automatic,...request});
    assert.equal(discovery.status,200);
    assert.ok((await discovery.json()).routes.every(route=>route.provider!=='google'));
    const pinned=await call('chat/completions',{model:'gemini-3.1-flash-lite',...request});
    assert.equal(pinned.status,400);
    assert.equal((await pinned.json()).error,'No eligible provider');
  }
  assert.deepEqual(wallet(),parallelWallet);
  const oldTurns=Array.from({length:16},()=>[user,{role:'assistant',content:'OK'}]).flat();
  const longToolTurns=[{role:'system',content:'Keep units'},...oldTurns,user,parallel,secondResult,toolResult];
  const compactTools={...automatic,messages:longToolTurns,plugins:[{id:'context-compression'}]};
  const toolPreview=await call('routing/preview',compactTools);
  assert.equal(toolPreview.status,200);
  const kept=(await toolPreview.json()).retained_message_indices;
  assert.deepEqual(kept,[0,...Array.from({length:30},(_,i)=>i+7)]);
  for(const [messages,plugins,code] of [
    [longToolTurns.slice(0,-1),compactTools.plugins,'missing_tool_results'],
    [[...longToolTurns.slice(0,-1),user],compactTools.plugins,'missing_tool_results'],
    [longToolTurns,[],'tool_history_limit'],
    [[user,assistant,{...toolResult,content:'x'.repeat(4096)}],compactTools.plugins,'tool_turn_too_large']
  ]){
    const refused=await call('routing/preview',{...compactTools,messages,plugins});
    assert.equal(refused.status,400);
    const failure=await refused.json();
    assert.equal(failure.code,code);
    if(code==='missing_tool_results')assert.deepEqual(failure.missing_tool_call_ids,[toolResult.tool_call_id]);
  }
  for(const results of [[secondResult,toolResult],[toolResult,secondResult]]){
    const preview=await call('routing/preview',{...automatic,messages:[user,parallel,...results]});
    assert.equal(preview.status,200);
  }
  for(const results of [[toolResult],[secondResult,secondResult],[toolResult,user,secondResult]]){
    const refused=await call('chat/completions',{...automatic,messages:[user,parallel,...results]});
    assert.equal(refused.status,400);
  }
  assert.deepEqual(wallet(),parallelWallet);
  const initialWallet=wallet();
  let toolRequests=0;
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.equal(new URL(url).hostname,'api.openai.com');
    const sent=JSON.parse(options.body);
    if(!toolRequests)assert.deepEqual(sent.tools,tools);
    else assert.deepEqual(sent.messages,[user,assistant,toolResult]);
    const message=toolRequests++?{role:'assistant',content:'7'}:assistant;
    return Response.json({id:crypto.randomUUID(),model:'gpt-5.4-mini',choices:[{message,finish_reason:message.tool_calls?'tool_calls':'stop'}],usage:{prompt_tokens:20,completion_tokens:5}});
  };
  const first=await (await call('chat/completions',{...automatic,tools,tool_choice:'required'})).json();
  assert.deepEqual(first.choices[0].message,assistant);
  assert.equal((await call('chat/completions',{...automatic,messages:[user,assistant,{...toolResult,tool_call_id:'wrong'}]})).status,400);
  const last=await (await call('chat/completions',{...automatic,messages:[user,assistant,toolResult]})).json();
  assert.equal(last.choices[0].message.content,'7');
  assert.equal(toolRequests,2);
  assert.notEqual(first.channel.request,last.channel.request);
  assert.equal(initialWallet.available-wallet().available,first.channel.micro_gbp+last.channel.micro_gbp);
  let anthropicRequests=0;
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.equal(new URL(url).hostname,'api.anthropic.com');
    const sent=JSON.parse(options.body);
    const use={type:'tool_use',id:'call-1',name:'stock',input:{sku:'A17'}};
    if(anthropicRequests++===0){
      assert.equal(sent.temperature,0);
      assert.deepEqual(sent.tools[0].input_schema,tools[0].function.parameters);
      assert.equal(sent.tools[0].eager_input_streaming,undefined);
      assert.deepEqual(sent.tool_choice,{type:'any',disable_parallel_tool_use:true});
      return Response.json({id:crypto.randomUUID(),model:claude,usage:{input_tokens:7,output_tokens:5},content:[use],stop_reason:'tool_use'});
    }
    assert.deepEqual(sent.messages[1],{role:'assistant',content:[use]});
    assert.equal(Object.hasOwn(sent,'temperature'),false);
    assert.equal(sent.top_p,anthropicRequests===2?0.8:undefined);
    assert.deepEqual(sent.messages[2],{role:'user',content:[{type:'tool_result',tool_use_id:use.id,content:'37'}]});
    return Response.json({id:crypto.randomUUID(),model:claude,usage:{input_tokens:11,output_tokens:2},content:[{type:'text',text:'37'}],stop_reason:'end_turn'});
  };
  const beforeClaudeTool=wallet();
  const toolChoice=await (await call('chat/completions',{model:claude,messages:[user],temperature:0,tools,tool_choice:'required',parallel_tool_calls:false})).json();
  assert.equal(toolChoice.channel.micro_gbp,25);
  assert.deepEqual(wallet(),{available:beforeClaudeTool.available-25,held:beforeClaudeTool.held});
  assert.equal(toolChoice.choices[0].finish_reason,'tool_calls');
  const claudeMsg=toolChoice.choices[0].message;
  assert.deepEqual(JSON.parse(claudeMsg.tool_calls[0].function.arguments),{sku:'A17'});
  const finalClaude=await (await call('chat/completions',{model:claude,top_p:0.8,messages:[user,claudeMsg,{role:'tool',tool_call_id:'call-1',content:'37'}]})).json();
  assert.equal(finalClaude.choices[0].message.content,'37');
  assert.notEqual(finalClaude.channel.request,toolChoice.channel.request);
  assert.equal(finalClaude.channel.micro_gbp,16);
  assert.deepEqual(wallet(),{available:beforeClaudeTool.available-41,held:beforeClaudeTool.held});
  assert.equal(anthropicRequests,2);
  {
    const previousFetch=globalThis.fetch;
    let turns=0;
    let failFollowup=false;
    try{
      globalThis.fetch=async(url,options)=>{
        if(String(url).includes('frankfurter'))return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
        const sent=JSON.parse(options.body);
        const first=++turns===1;
        if(first)assert.equal(sent.tools[0].name,'channel_datetime');
        else assert.equal(JSON.parse(sent.messages.at(-1).content[0].content).timezone,'Europe/London');
        if(!first && failFollowup)return Response.json({error:{type:'rate_limit_error',message:'Fixture rate limit'}},{status:429});
        return Response.json({id:crypto.randomUUID(),model:claude,usage:{input_tokens:7,output_tokens:5},
          content:first?[{type:'tool_use',id:'clock1',name:'channel_datetime',input:{}}]:[{type:'text',text:'Clock received'}],
          stop_reason:first?'tool_use':'end_turn'});
      };
      const before=wallet();
      const response=await call('chat/completions',{model:claude,messages:[user],tools:[{type:'openrouter:datetime',parameters:{timezone:'Europe/London'}}]});
      const body=await response.json();
      assert.equal(response.status,200,JSON.stringify(body));
      assert.equal(body.choices[0].message.content,'Clock received');
      assert.equal(turns,2);
      assert.deepEqual(body.tool_receipts.map(row=>row.micro_gbp),[25,25]);
      assert.equal(wallet().available,before.available-50);
      turns=0;
      const responseClock=await call('responses',{model:claude,input:'What time is it?',tools:[{type:'openrouter:datetime',parameters:{timezone:'Europe/London'}}]});
      const envelope=await responseClock.json();
      assert.equal(responseClock.status,200,JSON.stringify(envelope));
      assert.equal(envelope.object,'response');
      assert.equal(envelope.output[0].content[0].text,'Clock received');
      assert.deepEqual(envelope.tool_receipts.map(row=>row.micro_gbp),[25,25]);
      assert.equal(wallet().available,before.available-100);
      turns=0;
      const messagesClock=await call('messages',{model:claude,max_tokens:64,messages:[user],tools:[{type:'openrouter:datetime',parameters:{timezone:'Europe/London'}}]});
      const messageClockBody=await messagesClock.json();
      assert.equal(messagesClock.status,200,JSON.stringify(messageClockBody));
      assert.equal(messageClockBody.content[0].text,'Clock received');
      assert.equal(messagesClock.headers.get('request-id'),messageClockBody.channel.request);
      assert.deepEqual(messageClockBody.tool_receipts.map(row=>row.micro_gbp),[25,25]);
      assert.equal(wallet().available,before.available-150);
      turns=0;
      const disabled=await call('chat/completions',{model:claude,messages:[user],tool_choice:'none',tools:[{type:'openrouter:datetime'}]});
      assert.equal(disabled.status,502);
      assert.equal(disabled.headers.get('x-should-retry'),'false');
      assert.equal((await disabled.json()).channel.micro_gbp,25);
      assert.equal(turns,1);
      assert.equal(wallet().available,before.available-175);
      turns=0;
      failFollowup=true;
      const beforeFailure=wallet();
      const failure=await call('chat/completions',{model:claude,messages:[user],tools:[{type:'openrouter:datetime',parameters:{timezone:'Europe/London'}}]});
      const rejected=await failure.json();
      assert.equal(failure.status,429);
      assert.equal(failure.headers.get('x-should-retry'),'false');
      assert.equal(rejected.billing_status,'released');
      assert.equal(rejected.failed_stage,'datetime_followup');
      assert.match(rejected.message,/no additional charge/);
      assert.deepEqual(rejected.tool_receipts.map(row=>row.micro_gbp),[25]);
      assert.notEqual(rejected.request,rejected.tool_receipts[0].request);
      assert.equal(turns,2);
      assert.deepEqual(wallet(),{available:beforeFailure.available-25,held:beforeFailure.held});
    }finally{globalThis.fetch=previousFetch;}
  }
  assert.equal((await call('routing/preview',{model:claude,messages:[user],temperature:0,top_p:0.8})).status,400);
  {
    const originalFetch=globalThis.fetch;
    let calls=0;
    try{
      globalThis.fetch=async(url,options)=>{
        if(String(url).includes('frankfurter'))return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
        assert.equal(new URL(url).hostname,'api.anthropic.com');
        assert.equal(JSON.parse(options.body).tools[0].strict,true);
        calls++;
        return Response.json({id:crypto.randomUUID(),model:claude,usage:{input_tokens:7,output_tokens:1},content:[{type:'text',text:'OK'}],stop_reason:'end_turn'});
      };
      const strictMessage=strict=>({model:claude,max_tokens:24,messages:[user],tools:[{name:'stock',input_schema:{type:'object',properties:{},additionalProperties:false},strict}]});
      assert.equal((await call('messages',strictMessage('true'))).status,400);
      assert.equal((await call('messages',strictMessage(true))).status,200);
      assert.equal(calls,1);
    }finally{globalThis.fetch=originalFetch;}
  }
  const resultBlocks=[{type:'text',text:'3'},{type:'text',text:'7'}];
  const nativeFollowup=content=>({model:claude,max_tokens:32,messages:[user,
    {role:'assistant',content:[{type:'tool_use',id:'call-1',name:'stock',input:{sku:'A17'}}]},
    {role:'user',content:[{type:'tool_result',tool_use_id:'call-1',content}]}]});
  const nativeAnswer=await call('messages',nativeFollowup(resultBlocks));
  assert.equal(nativeAnswer.status,200);
  assert.equal((await nativeAnswer.json()).content[0].text,'37');
  assert.equal((await call('messages',nativeFollowup([{type:'image'}]))).status,400);
  assert.equal(anthropicRequests,3);
  const responseInput={model:'gpt-5.4-mini',instructions:'Count.',input:'Seven seats.',max_output_tokens:32,store:false};
  for(const status of ['incomplete','in_progress']){
    const before=wallet();
    const rejected=await call('responses',{...responseInput,input:[user,
      {type:'function_call',status,call_id:'partial',name:'price',arguments:'{}'},
      {type:'function_call_output',call_id:'partial',output:'7'}]});
    assert.equal(rejected.status,400);
    assert.match((await rejected.json()).error,/Only completed function calls/);
    assert.deepEqual(wallet(),before);
  }
  const beforeResponsesPreview=wallet();
  const priorFetch=globalThis.fetch;
  globalThis.fetch=()=>{throw Error('Preview unexpectedly attempted a network request');};
  try {
    const previewResult=await call('responses/preview',{...responseInput,model:'channel/auto',temperature:0,text:{format:{type:'json_object'}}});
    assert.equal(previewResult.status,200);
    const plan=await previewResult.json();
    assert.deepEqual(plan.routes.map(route=>route.provider),['google']);
    assert.equal(plan.maximum_hold_micro_gbp,10000);
    assert.equal((await call('responses/preview',{...responseInput,store:true})).status,400);
    assert.deepEqual(wallet(),beforeResponsesPreview);
  }finally{globalThis.fetch=priorFetch;}
  for(const unsupported of [{stream:'true'},{store:true},{previous_response_id:'previous'}]){
    assert.equal((await call('responses',{...responseInput,...unsupported})).status,400);
  }
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    const sent=JSON.parse(options.body);
    assert.deepEqual(sent.messages,[{role:'system',content:'Count.'},{role:'user',content:'Seven seats.'}]);
    assert.equal(sent.max_completion_tokens,32);
    return Response.json({id:'completion-responses-test',model:responseInput.model,choices:[{message:{content:'7'},finish_reason:'stop'}],usage:{prompt_tokens:9,completion_tokens:1,total_tokens:10}});
  };
  const responseHttp=await call('responses',responseInput);
  const responseReply=await responseHttp.json();
  assert.equal(responseHttp.headers.get('X-Channel-Request-Id'),responseReply.channel.request);
  assert.equal(responseReply.object,'response');
  assert.equal(responseReply.status,'completed');
  assert.equal(responseReply.max_output_tokens,32);
  assert.equal(responseReply.usage.output_tokens,1);
  assert.equal(responseReply.output[0].content[0].text,'7');
  assert.equal(responseReply.usage.total_tokens,10);
  assert.equal(responseReply.id,responseReply.channel.request);
  const receiptRow=(await (await call('generation?id='+responseReply.id)).json()).data;
  assert.equal(receiptRow.micro_gbp,responseReply.channel.micro_gbp);
  const settledStatement=(await (await call('statement')).json()).requests.find(row=>row.request===responseReply.id);
  assert.equal(settledStatement.status,'settled');
  assert.equal(settledStatement.serving_provider,'openai');
  assert.equal(receiptRow.serving_provider,settledStatement.serving_provider);
  assert.equal(settledStatement.held_micro_gbp,0);
  assert.equal(settledStatement.micro_gbp,receiptRow.micro_gbp);
  const currencyStatement=await (await call('statement')).json();
  const settledRows=currencyStatement.requests.filter(row=>row.status==='settled');
  assert.equal(currencyStatement.total_usd_nano,settledRows.reduce((sum,row)=>sum+row.usd_nano,0));
  assert.equal(currencyStatement.total_micro_eur,settledRows.reduce((sum,row)=>sum+row.micro_eur,0));
  sql.exec('SAVEPOINT legacy_fx');
  sql.prepare('DELETE FROM request_eur_fx WHERE request=?').run(responseReply.id);
  const historical=await (await call('statement')).json();
  assert.equal(historical.total_micro_eur,null);
  assert.equal(historical.total_usd_nano,currencyStatement.total_usd_nano);
  sql.exec('ROLLBACK TO legacy_fx; RELEASE legacy_fx');
  const followup=[{role:'user',content:'Seven seats.'},...responseReply.output,{role:'user',content:[{type:'input_text',text:'Double that.'}]}];
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.deepEqual(JSON.parse(options.body).messages,[{role:'system',content:'Count.'},{role:'user',content:'Seven seats.'},{role:'assistant',content:'7'},{role:'user',content:'Double that.'}]);
    return Response.json({id:'completion-responses-followup',model:responseInput.model,choices:[{message:{content:'14'},finish_reason:'stop'}],usage:{prompt_tokens:15,completion_tokens:1,total_tokens:16}});
  };
  const nextResponse=await (await call('responses',{...responseInput,input:followup})).json();
  assert.equal(nextResponse.output[0].content[0].text,'14');
  assert.notEqual(nextResponse.id,responseReply.id);
  assert.equal((await call('responses',{...responseInput,input:[{role:'user',content:[{type:'input_image',image_url:'unused'}]}]})).status,400);
  const structured={...responseInput,text:{format:{type:'json_schema',name:'seat_count',strict:true,schema}}};
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.deepEqual(JSON.parse(options.body).response_format,{type:'json_schema',json_schema:{name:'seat_count',strict:true,schema}});
    return Response.json({id:'structured-response-test',model:responseInput.model,choices:[{message:{content:'{"seats":7}'},finish_reason:'stop'}],usage:{prompt_tokens:30,completion_tokens:5,total_tokens:35}});
  };
  const structuredResult=await (await call('responses',structured)).json();
  assert.deepEqual(JSON.parse(structuredResult.output[0].content[0].text),{seats:7});
  const afterStructured=wallet();
  for(const text of [{format:{type:'json_schema',name:'bad',schema}},{format:{type:'xml'}},{verbosity:'high'}]){
    assert.equal((await call('responses',{...responseInput,text})).status,400);
  }
  assert.deepEqual(wallet(),afterStructured);
  let responseToolTurns=0;
  {
  let malformedRequests=0;
  const beforeMalformed=wallet();
  globalThis.fetch=async(url)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    assert.equal(new URL(url).hostname,'api.openai.com');
    malformedRequests++;
    return Response.json({id:crypto.randomUUID(),model:'gpt-5.4-mini',choices:[{
      finish_reason:'tool_calls',message:{role:'assistant',tool_calls:[{id:'bad',type:'function',function:{name:'stock',arguments:'{'}}]}
    }],usage:{prompt_tokens:12,completion_tokens:3}});
  };
  const malformed=await call('messages',{model:'gpt-5.4-mini',messages:[user],max_tokens:32,
    tools:[{name:'stock',input_schema:{type:'object'}}]});
  assert.equal(malformed.status,502);
  assert.equal(malformed.headers.get('x-should-retry'),'false');
  const failure=await malformed.json();
  assert.equal(malformed.headers.get('request-id'),failure.channel.request);
  assert.equal(failure.code,'invalid_provider_tool_call');
  assert.equal(failure.billing_status,'settled');
  assert.equal(malformedRequests,1);
  const statement=await (await call('statement')).json();
  const billed=statement.requests.filter(row=>row.request===failure.request);
  assert.equal(billed.length,1);
  assert.equal(billed[0].micro_gbp,failure.channel.micro_gbp);
  assert.equal(beforeMalformed.available-wallet().available,billed[0].micro_gbp);
  }
  globalThis.fetch=async(url,options)=>{
    if(new URL(url).hostname==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
    const sent=JSON.parse(options.body);
    if(responseToolTurns++===0){
      assert.deepEqual(sent.tools,tools);
      assert.deepEqual(sent.tool_choice,{type:'function',function:{name:'stock'}});
    }else assert.deepEqual(sent.messages,[user,assistant,{...toolResult,content:'Quantity\n7'}]);
    return Response.json({id:crypto.randomUUID(),model:responseInput.model,choices:[responseToolTurns===1?
      {message:assistant,finish_reason:'tool_calls'}:{message:{content:'7'},finish_reason:'stop'}],usage:{prompt_tokens:12,completion_tokens:3,total_tokens:15}});
  };
  const startTools=await (await call('responses',{model:responseInput.model,input:user.content,tools:[{type:'function',...tools[0].function}],tool_choice:{type:'function',name:'stock'}})).json();
  assert.equal(startTools.status,'completed');
  assert.equal(startTools.output.length,1);
  assert.equal(startTools.output[0].type,'function_call');
  assert.equal(startTools.output[0].call_id,assistant.tool_calls[0].id);
  const followUp={model:responseInput.model,input:[user,...startTools.output,{type:'function_call_output',call_id:toolResult.tool_call_id,output:[{type:'input_text',text:'Quantity'},{type:'input_text',text:'7'}],status:'completed'}]};
  const beforeReplay=wallet();
  const imageResult={...followUp.input.at(-1),output:[{type:'input_image',image_url:'example'}]};
  assert.equal((await call('responses',{...followUp,input:[...followUp.input.slice(0,-1),imageResult]})).status,400);
  const incompleteResult={...followUp.input.at(-1),status:'incomplete'};
  const premature=await call('responses',{...followUp,input:[...followUp.input.slice(0,-1),incompleteResult]});
  assert.equal(premature.status,400);
  assert.match((await premature.json()).error,/completed function results/);
  const stateful=await call('responses',{...followUp,previous_response_id:startTools.id});
  assert.equal(stateful.status,400);
  assert.match((await stateful.json()).error,/stateless/);
  assert.deepEqual(wallet(),beforeReplay);
  const finishTools=await (await call('responses',followUp)).json();
  assert.equal(finishTools.output[0].content[0].text,'7');
  assert.notEqual(startTools.channel.request,finishTools.channel.request);
  console.log('Verified text Responses request, completion envelope and receipt.');
  console.log('Verified Anthropic tool selection, argument translation and follow-up result.');
  console.log('Verified two client tool turns, matched call IDs and both debits.');
  console.log('Schema preserved after 429; one statement row, 10 micro-GBP settled.');
  assert.equal((await call('routing/preview',{...automatic,stream:true,stream_options:{include_usage:1}})).status,400);
  for(const [disconnect,includeUsage] of [[false,true],[false,false],[false,undefined],[true,true]]){
    let upstream;
    const frame=value=>'data: '+JSON.stringify(value)+'\n\n';
    const bytes=new TextEncoder();
    globalThis.fetch=async url=>String(url).includes('frankfurter')
      ? Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}})
      : new Response(new ReadableStream({start(controller){
        upstream=controller;
        controller.enqueue(bytes.encode(frame({id:'stream-'+disconnect+'-'+includeUsage,model:'gpt-5.4-mini',choices:[{delta:{content:'Hi'}}]})));
      }}));
    let work;
    const req=new Request('https://example.test/v1/chat/completions',{method:'POST',headers:{Authorization:'Bearer '+key},
      body:JSON.stringify({model:'gpt-5.4-mini',stream:true,stream_options:includeUsage===undefined?undefined:{include_usage:includeUsage},provider:{require_parameters:true},messages:[{role:'user',content:'Hello'}]})});
    const response=await gateway.fetch(req,env,{waitUntil(p){work=p;}});
    assert.equal(response.headers.get('content-type'),'text/event-stream');
    const reader=response.body.getReader();
    assert.match(new TextDecoder().decode((await reader.read()).value),/"content":"Hi"/);
    if(disconnect)await reader.cancel();
    upstream.enqueue(bytes.encode(frame({choices:[{delta:{},finish_reason:'stop'}]})+
      frame({choices:[],usage:{prompt_tokens:3,completion_tokens:2}})+'data: [DONE]\n\n'));
    upstream.close();
    await work;
    const request=response.headers.get('x-channel-request-id');
    const rows=sql.prepare('SELECT actual FROM settlements WHERE request=?').all(request);
    assert.equal(rows.length,1);
    assert.equal(rows[0].actual,9);
    if(!disconnect){
      let tail='';
      for(;;){const part=await reader.read();if(part.done)break;tail+=new TextDecoder().decode(part.value);}
      assert.equal(tail.includes('"usage"'),includeUsage!==false);
      assert.ok(tail.includes(request)&&tail.endsWith('data: [DONE]\n\n'));
    }
  }
  const beforeThrottle=wallet();
  globalThis.fetch=async url=>String(url).includes('frankfurter')
    ? Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}})
    : Response.json({error:{}},{status:429,headers:{'Retry-After':String(url).includes('openai')?'5':'12'}});
  const throttled=await call('chat/completions',{models:['gpt-5.4-mini','gemini-3.1-flash-lite'],messages:[user]});
  assert.equal(throttled.status,429);
  assert.equal(throttled.headers.get('Retry-After'),'12');
  const failureReceipt=await throttled.json();
  assert.equal(throttled.headers.get('X-Channel-Request-Id'),failureReceipt.request);
  assert.equal(failureReceipt.code,'provider_rate_limited');
  assert.equal(failureReceipt.billing_status,'released');
  assert.deepEqual(failureReceipt.attempts.map(a=>a.status),[429,429]);
  assert.deepEqual(wallet(),beforeThrottle);
  console.log('Verified early text delivery and one settlement with and without client disconnection.');
  {
    const model='text-embedding-3-small';
    const policy={providers:['openai'],models:[model],zdr:false,tools:false};
    const savePolicy=body=>gateway.fetch(new Request('https://example.test/v1/guardrails/workspace',{
      method:'POST',headers:{Authorization:'Bearer '+workspaceKey},body:JSON.stringify(body)
    }),env);
    assert.equal((await call('guardrails/workspace',policy)).status,403);
    assert.equal((await savePolicy(policy)).status,200);
    const catalogue=await (await call('models/user?output_modalities=all')).json();
    const scopedProviders=await (await call('providers/user')).json();
    assert.deepEqual(scopedProviders.data,[{slug:'openai',name:'OpenAI',models:[],embedding_models:[model]}]);
    assert.equal((await gateway.fetch(new Request('https://example.test/v1/providers/user'),env)).status,401);
    const bounds=catalogue.data[0].limits;
    assert.deepEqual(bounds,{max_inputs:64,max_input_bytes:32768,max_dimensions:1536});
    for(const invalid of [{input:Array(bounds.max_inputs+1).fill('x')},{input:'é'.repeat(bounds.max_input_bytes/2)+'x'},{input:'x',dimensions:bounds.max_dimensions+1}]){
      assert.equal((await call('embeddings',{model,...invalid})).status,400);
    }
    assert.deepEqual(catalogue.data.map(entry=>entry.id),[model]);
    const routers=await (await call('routers/user')).json();
    assert.deepEqual(routers.data,[{id:'channel/auto',strategy:'price',supported_cost_tiers:['low'],available:false,models:[]}]);
    const denied=await call('chat/completions',{model:'gpt-5.4-mini',messages:[user]});
    assert.equal(denied.status,403);
    let embeddingCalls=0;
    globalThis.fetch=async (url,options)=>{
      if(String(url).includes('frankfurter'))return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
      assert.equal(String(url),'https://api.openai.com/v1/embeddings');
      assert.deepEqual(JSON.parse(options.body).input,['First example','Second example']);
      return Response.json({model,data:[{index:1,embedding:[0,1]},{index:0,embedding:[1,0]}],usage:{prompt_tokens:1000,total_tokens:1000}},
        {headers:{'x-request-id':'req_embedding_test_'+(++embeddingCalls)}});
    };
    const before=wallet();
    const preview=await call('embeddings/preview',{model,input:['First private text','Second private text'],dimensions:2});
    assert.equal(preview.status,200);
    const plan=await preview.json();
    assert.equal(plan.input_count,2);
    assert.equal(plan.dimensions,2);
    assert.equal(plan.maximum_hold_micro_gbp,2000);
    assert.ok(!JSON.stringify(plan).includes('private text'));
    assert.equal((await call('embeddings/preview',{model,input:'Private text',provider:{zdr:true}})).status,400);
    for(const restriction of [{data_collection:'deny'},{zdr:true},{data_collection:'invalid'},{zdr:'false'},
      {only:['google']},{only:['openai'],ignore:['openai']},{only:[]},{ignore:['unknown']},
      {max_price:{prompt:0.019}},{max_price:{prompt:'0.02'}},{max_price:{}},{max_price:{request:-1}}]){
      const rejected=await call('embeddings',{model,input:'Private fixture',provider:restriction});
      assert.equal(rejected.status,400);
    }
    assert.equal(embeddingCalls,0);
    assert.deepEqual(wallet(),before);
    for(const encoding_format of [undefined,'base64']){
      const response=await call('embeddings',{model,input:['First example','Second example'],dimensions:2,encoding_format,provider:{only:['openai'],ignore:['google'],data_collection:'allow',zdr:false,max_price:{prompt:0.02,completion:0,request:0}}});
      assert.equal(response.status,200);
      const result=await response.json();
      assert.deepEqual(result.data[0].embedding,encoding_format?'AACAPwAAAAA=':[1,0]);
      assert.deepEqual(result.data[1].embedding,encoding_format?'AAAAAAAAgD8=':[0,1]);
      assert.deepEqual(result.data.map(({index,object})=>[index,object]),[[0,'embedding'],[1,'embedding']]);
      assert.equal(result.channel.usd_nano,20000);
      const rows=(await (await call('statement')).json()).requests.filter(r=>r.request===result.channel.request);
      assert.equal(rows.length,1);
      assert.equal(rows[0].micro_gbp,16);
    }
    const invalid=await call('embeddings',{model,input:'Synthetic example',encoding_format:'hex'});
    assert.equal(invalid.status,400);
    assert.equal(embeddingCalls,2);
    assert.equal((await savePolicy({...policy,models:['gpt-5.4-mini']})).status,200);
    assert.equal((await call('embeddings/preview',{model,input:'Denied example'})).status,403);
    assert.equal((await call('embeddings',{model,input:'Denied example'})).status,403);
    assert.equal(embeddingCalls,2);
    assert.equal(before.available-wallet().available,32);
    console.log('Verified float and base64 embedding receipts and zero additional debit for invalid encoding.');
  }
  {
    const loginEnv={DB,GOOGLE_CLIENT_ID:'fixture',GOOGLE_CLIENT_SECRET:'fixture'};
    const loginBase='https://app.example.com/auth/oauth/google/';
    const start=await gateway.fetch(new Request(loginBase+'start'),loginEnv);
    const location=new URL(start.headers.get('Location'));
    assert.equal(location.hostname,'accounts.google.com');
    globalThis.fetch=async(url)=>{
      if(url==='https://oauth2.googleapis.com/token')return Response.json({access_token:'fixture'});
      assert.equal(url,'https://openidconnect.googleapis.com/v1/userinfo');
      return Response.json({sub:'agency-fixture',email:'agency@example.test',email_verified:true});
    };
    const callback=await gateway.fetch(new Request(loginBase+'callback?'+new URLSearchParams({code:'fixture',state:location.searchParams.get('state')}),
      {headers:{Cookie:start.headers.get('Set-Cookie').split(';')[0]}}),loginEnv);
    assert.equal(callback.headers.get('Location'),'https://app.example.com/workspace');
    const session=callback.headers.getSetCookie().find(value=>value.startsWith('__Host-channel=')).split(';')[0];
    const request=(path,body,token=clientKey,bindings=env)=>gateway.fetch(new Request('https://example.test/v1/'+path,{
      method:body?'POST':'GET',headers:token===session?{Cookie:session}:{Authorization:'Bearer '+token},body:body&&JSON.stringify(body)
    }),bindings);
    const createdClient=await request('clients',{name:'Stationery'},session);
    assert.equal(createdClient.status,201);
    const {key:clientKey}=await createdClient.json();
    assert.match(clientKey,/^ch_[a-f0-9]{64}$/);
    assert.deepEqual((await (await request('key')).json()).data,
      {client:'Stationery',scope:'client',is_management_key:false,expires_at:null});
    assert.equal((await request('clients',{name:'Stationery'},session)).status,409);
    assert.equal((await request('credits')).status,403);
    const credit=async()=>(await (await request('credits',null,session)).json()).available_micro_gbp;
    const document='Purchase order PO-204, revision B. Deliver 24 cartons of A4 paper at £18.50 per carton to the central print room by 14 March. The earlier draft listed 30 cartons. Freight is included. VAT is excluded. Return the order reference, net value and delivery deadline.';
    const answer='PO-204 revision B: £444.00 net, delivery by 14 March.';
    let rejectPrimary=false;
    let order;
    globalThis.fetch=async(url,options)=>{
      const host=new URL(url).hostname;
      if(host==='api.frankfurter.dev')return Response.json({base:'USD',date:'2026-12-04',rates:{GBP:.78,EUR:.92}});
      if(host==='sandbox-merchant.revolut.com'){
        if(options.method==='POST')order={...JSON.parse(options.body),id:'agency-order',state:'completed',checkout_url:'https://sandbox.example/checkout'};
        return Response.json(order);
      }
      assert.ok(JSON.parse(options.body) && options.body.includes('PO-204'));
      if(host==='api.openai.com'){
        if(rejectPrimary)return Response.json({error:{message:'rate limit'}},{status:429});
        return Response.json({id:crypto.randomUUID(),model:'gpt-5.4-mini',choices:[{finish_reason:'stop',message:{role:'assistant',content:answer}}],usage:{prompt_tokens:80,completion_tokens:20}});
      }
      assert.equal(host,'generativelanguage.googleapis.com');
      return Response.json({responseId:crypto.randomUUID(),usageMetadata:{promptTokenCount:80,candidatesTokenCount:20,totalTokenCount:100},candidates:[{finishReason:'STOP',content:{parts:[{text:answer}]}}]});
    };
    async function review(){
      const before=await credit();
      const response=await request('chat/completions',{models:['gpt-5.4-mini','gemini-3.1-flash-lite'],messages:[{role:'user',content:document}]});
      assert.equal(response.status,200);
      const result=await response.json();
      assert.equal(result.choices[0].message.content,answer);
      assert.equal(result.choices[0].finish_reason,'stop');
      assert.equal(result.provider,rejectPrimary?'google':'openai');
      const rows=(await (await request('statement')).json()).requests.filter(row=>row.request===result.channel.request);
      assert.equal(rows.length,1);
      assert.ok(rows[0].micro_gbp>0);
      assert.equal(rows[0].micro_gbp,before-await credit());
      assert.equal(rows[0].micro_gbp,result.channel.micro_gbp);
      assert.equal(rows[0].status,'settled');
      assert.equal(rows[0].held_micro_gbp,0);
      assert.equal(rows[0].serving_provider,result.provider);
      assert.deepEqual(rows[0].routing_attempts.map(({provider,outcome})=>[provider,outcome]),
        rejectPrimary?[['openai','unavailable'],['google','served']]:[['openai','served']]);
      const receipt=await (await request('generation?id='+result.channel.request)).json();
      assert.deepEqual(receipt.data.attempts,rows[0].routing_attempts);
      assert.equal(receipt.data.micro_gbp,rows[0].micro_gbp);
    }
    assert.equal(await credit(),250000);
    await review();
    const remaining=await credit();
    const checkout={DB,REVOLUT_SECRET:'fixture',REVOLUT_MODE:'sandbox'};
    const purchase=await request('checkout',{credit_pence:2000},session,checkout);
    assert.equal(purchase.status,200);
    const {id}=await purchase.json();
    assert.equal(order.amount,2090);
    for(let i=0;i<2;i++)assert.equal((await request('checkout?order='+id,null,session,checkout)).status,200);
    assert.equal(await credit(),remaining+20000000);
    await review();
    rejectPrimary=true;
    await review();
    const monthEnd=await (await request('statement')).json();
    assert.equal(monthEnd.requests.length,3);
    assert.equal(new Set(monthEnd.requests.map(row=>row.request)).size,3);
    assert.equal(monthEnd.total_held_micro_gbp,0);
    assert.equal(await credit()+monthEnd.total_micro_gbp,20250000);
    const beforeDemand=await credit();
    const regularFetch=globalThis.fetch;
    globalThis.fetch=(url,options)=>new URL(url).hostname==='generativelanguage.googleapis.com'
      ? Response.json({error:{code:503,status:'UNAVAILABLE',message:'This model is currently experiencing high demand.'}},
          {status:503,headers:{'Retry-After':'15'}}) : regularFetch(url,options);
    const overloaded=await request('chat/completions',{models:['gpt-5.4-mini','gemini-3.1-flash-lite'],messages:[{role:'user',content:document}]});
    assert.equal(overloaded.status,503);
    assert.equal(overloaded.headers.get('Retry-After'),'15');
    const rejection=await overloaded.json();
    assert.equal(rejection.code,'model_high_demand');
    assert.equal(rejection.billing_status,'released');
    assert.equal(await credit(),beforeDemand);
    const released=(await (await request('statement')).json()).requests.find(row=>row.request===rejection.request);
    assert.equal(released.status,'released');
    assert.equal(released.micro_gbp,0);
    assert.equal(released.held_micro_gbp,0);
    console.log('Verified one agency wallet through trial inference, repeated checkout confirmation, paid document review and fallback.');
  }
}finally{globalThis.fetch=network;provider.close();}

