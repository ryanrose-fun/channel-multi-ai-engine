import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {readFileSync} from 'node:fs';
import {billing,reconcile} from './billing.mjs';
const sqlite=new DatabaseSync(':memory:');
for(const name of ['0001_ledger.sql','0004_onboarding.sql','0006_oauth_identities.sql','0013_verified_workspace_trial.sql'])sqlite.exec(readFileSync(new URL('./migrations/'+name,import.meta.url),'utf8'));
const DB={prepare:sql=>({bind:(...args)=>({first:()=>sqlite.prepare(sql).get(...args),run:()=>sqlite.prepare(sql).run(...args)})})};
sqlite.exec("INSERT INTO wallets(agency) VALUES('a'),('b')");
sqlite.exec("INSERT INTO oauth_identities VALUES('google','g','a'),('github','h','a')");
assert.equal(sqlite.prepare("SELECT available FROM wallets WHERE agency='a'").get().available,250000);
assert.equal(sqlite.prepare("SELECT available FROM wallets WHERE agency='b'").get().available,0);
sqlite.exec("INSERT INTO clients VALUES('a','trial'); INSERT INTO reservations(request,agency,client,maximum) VALUES('one','a','trial',250000); INSERT INTO settlements(request,actual) VALUES('one',250000)");
const reserveAgain=()=>sqlite.exec("INSERT INTO reservations(request,agency,client,maximum) VALUES('two','a','trial',10000)");
assert.throws(reserveAgain,/insufficient credit/);
let remote;
globalThis.fetch=async(url,opts)=>{if(opts.method==='POST'){const data=JSON.parse(opts.body);remote={...data,id:'order1',state:'pending',checkout_url:'https://sandbox.example/checkout'};}return Response.json(remote);};
const env={DB,REVOLUT_SECRET:'fixture',REVOLUT_MODE:'sandbox'}, owner={agency:'a',client:null};
const api='https://example.test/v1/checkout';
for(const provider of ['OPENAI_API_KEY','ANTHROPIC_API_KEY','GEMINI_API_KEY']){
  const mixed={...env,[provider]:'fixture'};
  const blocked=await billing(new Request(api,{method:'POST',body:JSON.stringify({credit_pence:2000})}),mixed,owner);
  assert.equal(blocked.status,503);
  assert.equal(sqlite.prepare('SELECT count(*) n FROM checkout_orders').get().n,0);
}
const created=await (await billing(new Request(api,{method:'POST',body:JSON.stringify({credit_pence:2000})}),env,owner)).json();
assert.equal(remote.amount,2090);
const read=()=>billing(new Request(api+'?order='+created.id),env,owner);
await read();
assert.equal(sqlite.prepare('SELECT count(*) n FROM topups').get().n,0);
assert.equal((await billing(new Request(api+'?order='+created.id),env,{agency:'b',client:null})).status,404);
remote.state='completed';remote.amount=1999;await assert.rejects(read);remote.amount=2090;
await read();await read();
assert.deepEqual({...sqlite.prepare('SELECT credit_pence,fee_pence,paid_pence FROM topups').get()},{credit_pence:2000,fee_pence:90,paid_pence:2090});
assert.equal(sqlite.prepare("SELECT available FROM wallets WHERE agency='a'").get().available,20000000);
console.log('PASS: £20 credit, 90p fee, pending, incorrect amount, foreign workspace and repeated confirmation');

reserveAgain();
