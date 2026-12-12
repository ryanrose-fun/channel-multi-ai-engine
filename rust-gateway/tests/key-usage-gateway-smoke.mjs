import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {DatabaseSync} from 'node:sqlite';
import {readFileSync, readdirSync} from 'node:fs';
import gateway from '../../gateway.mjs';

const sql = new DatabaseSync(':memory:');
for (const file of readdirSync(new URL('../../migrations/', import.meta.url)).filter(name => name.endsWith('.sql')).sort()) {
  sql.exec(readFileSync(new URL(`../../migrations/${file}`, import.meta.url), 'utf8'));
}
function prepare(query, args = []) {
  const statement = sql.prepare(query);
  return {
    bind: (...values) => prepare(query, values),
    first: () => statement.get(...args),
    all: () => ({results: statement.all(...args)}),
    run: () => statement.columns().length ? {results: statement.all(...args)} : {meta: statement.run(...args)}
  };
}
const DB = {prepare, batch(writes) {
  sql.exec('BEGIN');
  try { const results = writes.map(write => write.run()); sql.exec('COMMIT'); return results; }
  catch (error) { sql.exec('ROLLBACK'); throw error; }
}};
const digest = key => createHash('sha256').update(key).digest('hex');
const workspaceKey = 'ch_' + '1'.repeat(64);
const clientKey = 'ch_' + '2'.repeat(64);
const clientDigest = digest(clientKey);
sql.exec(`INSERT INTO wallets(agency,available) VALUES ('workspace-a',10000),('workspace-b',10000);
  INSERT INTO clients(agency,client) VALUES ('workspace-a','app'),('workspace-b','app');`);
sql.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)').run(digest(workspaceKey), 'workspace-a', null);
sql.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)').run(clientDigest, 'workspace-a', 'app');
for (const id of ['3', '4']) {
  sql.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)').run(id.repeat(64), 'workspace-a', 'app');
}
sql.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)').run('b'.repeat(64), 'workspace-b', 'app');
const reserve = sql.prepare(`INSERT INTO reservations(request,agency,client,maximum,key_digest)
  VALUES(?, 'workspace-a','app',?,?)`);
reserve.run('settled-charge', 500, clientDigest);
sql.prepare("INSERT INTO settlements(request,actual) VALUES ('settled-charge',300)").run();
reserve.run('settled-zero', 100, clientDigest);
sql.prepare("INSERT INTO settlements(request,actual) VALUES ('settled-zero',0)").run();
reserve.run('open-hold', 200, clientDigest);

async function request(path, method = 'GET', body) {
  return gateway.fetch(new Request('https://example.test' + path, {
    method,
    headers: {Authorization: `Bearer ${workspaceKey}`, 'Content-Type': 'application/json'},
    body: body === undefined ? undefined : JSON.stringify(body)
  }), {DB});
}
const aggregate = row => [row.spent_micro_gbp, row.held_micro_gbp, row.settled_requests, row.pending_requests];

const listResponse = await request('/v1/keys');
assert.equal(listResponse.status, 200);
const listed = (await listResponse.json()).data;
assert.equal(listed.length, 3);
const target = listed.find(row => row.id === clientDigest);
assert.deepEqual(aggregate(target), [300, 200, 2, 1]);
assert.deepEqual((await (await request('/v1/keys?offset=1')).json()).data, listed.slice(1));
assert.deepEqual((await (await request('/v1/keys?offset=99')).json()).data, []);

const readResponse = await request(`/v1/keys/${clientDigest}`);
assert.equal(readResponse.status, 200);
assert.deepEqual(aggregate((await readResponse.json()).data), [300, 200, 2, 1]);
assert.equal((await request(`/v1/keys/${'b'.repeat(64)}`)).status, 404);

assert.equal((await request(`/v1/keys/${clientDigest}`, 'PATCH', {disabled: true})).status, 200);
assert.equal((await request(`/v1/keys/${clientDigest}`, 'PATCH', {disabled: false})).status, 200);
const afterToggle = await (await request(`/v1/keys/${clientDigest}`)).json();
assert.deepEqual(aggregate(afterToggle.data), [300, 200, 2, 1]);
console.log('PASS key list/read usage aggregates, workspace isolation and disable/re-enable history');
