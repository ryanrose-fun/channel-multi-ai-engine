// Local SQLite exercise of the frozen ledger migrations used by the Rust
// reservation path. This does not invoke the Worker HTTP boundary or replace
// the frozen acceptance scripts.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync} from 'node:fs';
import {DatabaseSync} from 'node:sqlite';

const db=new DatabaseSync(':memory:');
for(const name of readdirSync(new URL('../../migrations/',import.meta.url))
  .filter(name=>name.endsWith('.sql')).sort()){
  db.exec(readFileSync(new URL('../../migrations/'+name,import.meta.url),'utf8'));
}

const digest=key=>createHash('sha256').update(key).digest('hex');
const cappedKey='ch_'+'a'.repeat(64);
const zeroKey='ch_'+'b'.repeat(64);
const unlimitedKey='ch_'+'c'.repeat(64);
db.exec("INSERT INTO wallets(agency,available) VALUES('a',10000); INSERT INTO clients VALUES('a','demo')");
db.prepare('INSERT INTO channel_keys(digest,agency,client,limit_micro_gbp) VALUES(?,?,?,?)')
  .run(digest(cappedKey),'a','demo',100);
db.prepare('INSERT INTO channel_keys(digest,agency,client,limit_micro_gbp) VALUES(?,?,?,?)')
  .run(digest(zeroKey),'a','demo',0);
db.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)')
  .run(digest(unlimitedKey),'a','demo');

const reserve=db.prepare('INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,?,?,?,?)');
const settle=db.prepare('INSERT INTO settlements(request,actual) VALUES(?,?)');
const wallet=()=>Object.values(db.prepare("SELECT available,held FROM wallets WHERE agency='a'").get());
const reserveFor=(id,key,maximum)=>reserve.run(id,'a','demo',maximum,digest(key));

reserveFor('settled-half',cappedKey,60);
settle.run('settled-half',50);
assert.throws(()=>reserveFor('over-remaining-cap',cappedKey,51),/key spend limit exceeded/);
assert.deepEqual(wallet(),[9950,0]);

// A failed upstream request settled at zero releases its hold and does not
// consume the cumulative key cap.
reserveFor('failed-request',cappedKey,50);
settle.run('failed-request',0);
assert.deepEqual(wallet(),[9950,0]);
reserveFor('exactly-reach-cap',cappedKey,50);
settle.run('exactly-reach-cap',50);
assert.throws(()=>reserveFor('past-cap',cappedKey,1),/key spend limit exceeded/);
assert.deepEqual(wallet(),[9900,0]);

assert.throws(()=>reserveFor('zero-cap',zeroKey,1),/key spend limit exceeded/);
reserveFor('legacy-uncapped',unlimitedKey,100);
settle.run('legacy-uncapped',75);
assert.deepEqual(wallet(),[9825,0]);

console.log('PASS local SQLite migration smoke: settled actual counts toward cap; zero-settlement releases hold; exact cap accepted; over-cap and zero-cap reservations rejected; uncapped legacy key remains usable.');
