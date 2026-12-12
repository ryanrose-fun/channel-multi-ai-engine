import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {readFileSync, readdirSync} from 'node:fs';

const db = new DatabaseSync(':memory:');
for (const file of readdirSync(new URL('../../migrations/', import.meta.url)).filter(name => name.endsWith('.sql')).sort()) {
  db.exec(readFileSync(new URL(`../../migrations/${file}`, import.meta.url), 'utf8'));
}

db.exec(`
  INSERT INTO wallets(agency,available) VALUES ('workspace-a',10000),('workspace-b',10000);
  INSERT INTO clients(agency,client) VALUES ('workspace-a','app'),('workspace-b','app');
  INSERT INTO channel_keys(digest,agency,client) VALUES
    ('key-a','workspace-a','app'),('key-b','workspace-b','app');
`);

const reserve = db.prepare(`INSERT INTO reservations(request,agency,client,maximum,key_digest)
  VALUES(?, 'workspace-a','app',?,'key-a')`);
reserve.run('settled-charge', 500);
db.prepare("INSERT INTO settlements(request,actual) VALUES ('settled-charge',300)").run();
reserve.run('settled-zero', 100);
db.prepare("INSERT INTO settlements(request,actual) VALUES ('settled-zero',0)").run();
reserve.run('open-hold', 200);

const usageSql = `SELECT k.digest AS id,k.client,k.expires_at,k.last_seen,k.limit_micro_gbp,k.disabled,
  COALESCE((SELECT SUM(s.actual) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest),0) AS spent_micro_gbp,
  COALESCE((SELECT SUM(r.maximum) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL),0) AS held_micro_gbp,
  (SELECT COUNT(*) FROM reservations r JOIN settlements s USING(request) WHERE r.key_digest=k.digest) AS settled_requests,
  (SELECT COUNT(*) FROM reservations r LEFT JOIN settlements s USING(request) WHERE r.key_digest=k.digest AND s.request IS NULL) AS pending_requests
  FROM channel_keys k WHERE k.digest=? AND k.agency=? AND k.client IS NOT NULL`;
const listSql = usageSql.replace('WHERE k.digest=? AND k.agency=? AND k.client IS NOT NULL',
  'WHERE k.agency=? AND k.client IS NOT NULL ORDER BY k.client,k.digest LIMIT -1 OFFSET ?');

const read = db.prepare(usageSql).get('key-a', 'workspace-a');
assert.deepEqual({
  spent: read.spent_micro_gbp,
  held: read.held_micro_gbp,
  settled: read.settled_requests,
  pending: read.pending_requests
}, {spent: 300, held: 200, settled: 2, pending: 1});
const listed = db.prepare(listSql).all('workspace-a', 0)[0];
assert.equal(listed.id, 'key-a');
assert.equal(listed.spent_micro_gbp, 300);
assert.equal(listed.held_micro_gbp, 200);
assert.equal(db.prepare(usageSql).get('key-a', 'workspace-b'), undefined);
assert.equal(db.prepare(usageSql).get('key-b', 'workspace-b').spent_micro_gbp, 0);

db.prepare("UPDATE channel_keys SET disabled=1 WHERE digest='key-a'").run();
db.prepare("UPDATE channel_keys SET disabled=0 WHERE digest='key-a'").run();
const afterReenable = db.prepare(usageSql).get('key-a', 'workspace-a');
assert.deepEqual([afterReenable.spent_micro_gbp, afterReenable.held_micro_gbp,
  afterReenable.settled_requests, afterReenable.pending_requests], [300, 200, 2, 1]);

console.log('PASS per-key settled spend, open holds, request counts, tenant isolation and disable/re-enable history');
