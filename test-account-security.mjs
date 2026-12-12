import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {readdirSync,readFileSync} from 'node:fs';
import {runTopups} from './auto-topups.mjs';
import gateway from './gateway.mjs';
import {digest} from './accounts.mjs';
import {workspacePolicy,permitsModel} from './provider-rule.mjs';
const sql=new DatabaseSync(':memory:');
for(const file of readdirSync('migrations').filter(x=>x.endsWith('.sql')).sort())sql.exec(readFileSync('migrations/'+file,'utf8'));
function prepare(q,args=[]){
 const s=sql.prepare(q);
 return {bind:(...a)=>prepare(q,a),all:()=>({results:s.all(...args)}),first:()=>s.get(...args),run:()=>({meta:s.run(...args)})};
}
const env={DB:{prepare},REVOLUT_SECRET:'mock',REVOLUT_MODE:'sandbox'};
sql.exec("INSERT INTO wallets(agency) VALUES('root'),('child'); INSERT INTO members VALUES('person@example.invalid','root','',''); INSERT INTO account_workspaces VALUES('child','root','Test');");
sql.prepare('INSERT INTO account_privacy VALUES(?,?,?)').run('root',0,'["openai"]');
const session='a'.repeat(64);
sql.prepare("INSERT INTO sessions VALUES(?,'root',unixepoch()+300)").run(await digest(session));
sql.exec("INSERT INTO wallets(agency) VALUES('external'); INSERT INTO members VALUES('external@example.invalid','external','','');");
const lookup=id=>gateway.fetch(new Request('https://example.test/v1/account/workspaces/'+id,{
  headers:{Cookie:'__Host-channel='+session}
}),env);
for(const id of ['root','child'])assert.equal((await (await lookup(id)).json()).workspace.agency,id);
assert.equal((await lookup('external')).status,404);
const rename=(id,name,headers={})=>gateway.fetch(new Request('https://example.test/v1/account/workspaces/'+id,{
  method:'PATCH',headers:{Cookie:'__Host-channel='+session,...headers},body:JSON.stringify({name})
}),env);
sql.exec("INSERT INTO wallets(agency) VALUES('sibling'); INSERT INTO account_workspaces VALUES('sibling','root','Other');");
assert.equal((await rename('child','Other')).status,409);
assert.equal((await rename('external','Changed')).status,404);
assert.equal((await rename('root','Changed')).status,400);
assert.equal((await rename('child','Changed',{Origin:'https://foreign.invalid'})).status,403);
assert.equal((await (await lookup('child')).json()).workspace.name,'Test');
assert.equal((await rename('child','  Studio  ')).status,200);
assert.equal((await (await lookup('child')).json()).workspace.name,'Studio');
assert.equal(permitsModel(await workspacePolicy(env.DB,'child'),'m',{provider:'openai'}),false);
sql.exec("INSERT INTO auto_topups(agency,customer,method,enabled) VALUES('child','customer','card',1)");
let order,charges=0;
globalThis.fetch=async(url,req)=>{
 if(url.endsWith('/payments')){charges++;return Response.json({state:'captured'})}
 if(req.method==='POST'){order={...JSON.parse(req.body),id:'order'};return Response.json(order)}
 return Response.json({...order,state:'completed'});
};
await Promise.all([runTopups(env),runTopups(env)]);
await runTopups(env);await runTopups(env);
assert.equal(charges,1);
assert.equal(sql.prepare("SELECT available FROM wallets WHERE agency='child'").get().available,20000000);
console.log('Inherited privacy, concurrent auto top-ups and single ledger credit passed.');
