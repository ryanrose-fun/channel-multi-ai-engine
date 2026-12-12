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
    all:()=>({results:statement.all(...args)}),run:()=>statement.columns().length?{results:statement.all(...args)}:{meta:{changes:statement.run(...args).changes}}};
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
 const digest=createHash('sha256').update(key).digest('hex');
 const change=(token,days,id=digest)=>gateway.fetch(new Request('https://example.test/v1/keys/'+id,{method:'PATCH',headers:{Authorization:'Bearer '+token},body:JSON.stringify({days})}),env);
 assert.equal((await change(workspaceKey,7)).status,200,'PATCH expiry');
 const meta=await call('key');
 const desc=(await meta.json()).data;
 assert.ok(Math.abs(Date.parse(desc.expires_at)-Date.now()-7*86400000)<10000);
 assert.equal((await change(workspaceKey,0)).status,400);
 assert.equal((await change(key,8)).status,403);
 assert.equal((await change(workspaceKey,7,'d'.repeat(64))).status,404);
 assert.equal(wallet().held,0);
}finally{provider.closeAllConnections();await new Promise(r=>provider.close(r))}
