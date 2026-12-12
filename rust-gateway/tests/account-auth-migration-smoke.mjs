import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {readFileSync, readdirSync} from 'node:fs';

const db = new DatabaseSync(':memory:');
for (const file of readdirSync(new URL('../../migrations/', import.meta.url)).filter(name => name.endsWith('.sql')).sort()) {
  db.exec(readFileSync(new URL(`../../migrations/${file}`, import.meta.url), 'utf8'));
}

const upsert = db.prepare(`INSERT INTO auth_rate_limits(rate_key,window_started,attempts)
  VALUES(?,unixepoch(),1)
  ON CONFLICT(rate_key) DO UPDATE SET
    window_started=CASE WHEN auth_rate_limits.window_started<=unixepoch()-60 THEN unixepoch() ELSE auth_rate_limits.window_started END,
    attempts=CASE WHEN auth_rate_limits.window_started<=unixepoch()-60 THEN 1 ELSE auth_rate_limits.attempts+1 END
  RETURNING attempts`);
const key = 'a'.repeat(64);
for (let attempt = 1; attempt <= 10; attempt++) {
  assert.equal(upsert.get(key).attempts, attempt);
}
assert.equal(upsert.get(key).attempts, 11);
assert.throws(() => upsert.get('raw-ip-address'), /CHECK constraint failed/);
assert.throws(() => db.prepare(`INSERT INTO auth_rate_limits(rate_key,window_started,attempts)
  VALUES(?,unixepoch(),0)`).run('b'.repeat(64)), /CHECK constraint failed/);
console.log('PASS signup/login fixed-window rate counter increments through the 10/minute threshold');
console.log('PASS rate-limit storage rejects raw IP values and invalid attempt counts');

db.prepare('UPDATE auth_rate_limits SET window_started=unixepoch()-61 WHERE rate_key=?').run(key);
assert.equal(upsert.get(key).attempts, 1);
assert.equal(db.prepare('SELECT COUNT(*) AS count FROM auth_rate_limits').get().count, 1);
console.log('PASS expired authentication window resets instead of inheriting old attempts');
