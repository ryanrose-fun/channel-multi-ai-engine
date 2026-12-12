import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createInterface} from 'node:readline/promises';
import {writeFileSync} from 'node:fs';
const lines=createInterface({input:process.stdin,terminal:false});
const key=await lines.question('Waiting for provider credential\n');lines.close();
const base='http://127.0.0.1:18789';
let child;
async function start(env={}){child=spawn(process.execPath,['app/server.mjs'],{env:{...process.env,CHANNEL_PORT:'18789',...env},stdio:['ignore','pipe','inherit']});await Promise.race([once(child.stdout,'data'),once(child,'exit').then(()=>{throw Error('Startup failed')})]);}
async function stop(){if(child && child.exitCode===null){const done=once(child,'exit');child.kill();await done;}child=null;}
async function api(path,body,token){const r=await fetch(base+path,{method:body?'POST':'GET',headers:{'Content-Type':'application/json',Authorization:'Bearer '+(token||'')},body:body?JSON.stringify(body):undefined});const data=await r.json();if(!r.ok)throw Error(JSON.stringify(data));return data;}
try{
 await start();
 const admin=(await api('/session',{})).key;
 const client=(await api('/clients',{name:'Channel provider pilot'},admin)).key;
 await api('/demo/topup',{id:'pilot-funding'},admin);
 const agency=(await api('/statement',null,admin)).receipts[0].payment.slice(0,36);
 await stop();
 const fx=await (await fetch('https://api.frankfurter.dev/v1/latest?base=USD&symbols=GBP')).json();
 await start({OPENAI_API_KEY:key,CHANNEL_PROVIDER_AGENCY:agency,CHANNEL_GBP_PER_USD:String(fx.rates.GBP),CHANNEL_FX_DATE:fx.date});
 const question='What instrument measures atmospheric pressure? Answer in one short sentence.';
 const answer=await api('/v1/chat/completions',{model:'gpt-5.4-mini',messages:[{role:'user',content:question}]},client);
 const statement=await api('/statement',null,admin);
 const record={question,answer:answer.choices[0].message.content,statement};
 writeFileSync('openai-pilot-statement.json',JSON.stringify(record,null,2));
 console.log(JSON.stringify(record));
}finally{await stop();}
