import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';

const db = new DatabaseSync(':memory:');
db.exec(`
  PRAGMA foreign_keys=ON;
  CREATE TABLE wallets(agency TEXT PRIMARY KEY) STRICT;
  CREATE TABLE clients(agency TEXT NOT NULL REFERENCES wallets(agency), client TEXT NOT NULL, PRIMARY KEY(agency,client)) STRICT;
  CREATE TABLE reservations(request TEXT PRIMARY KEY, agency TEXT NOT NULL, client TEXT NOT NULL, maximum INTEGER NOT NULL, recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, FOREIGN KEY(agency,client) REFERENCES clients(agency,client)) STRICT;
  CREATE TABLE settlements(request TEXT PRIMARY KEY REFERENCES reservations(request), actual INTEGER NOT NULL, recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP) STRICT;
  INSERT INTO wallets VALUES('agency-a'),('agency-b'),('agency-old');
  INSERT INTO clients VALUES('agency-a','client'),('agency-b','client'),('agency-old','client');
`);
db.exec(readFileSync(new URL('../../migrations/0028_workspace_monthly_budgets.sql', import.meta.url), 'utf8'));

const reserve = db.prepare('INSERT INTO reservations(request,agency,client,maximum) VALUES(?,?,?,?)');
const settle = db.prepare('INSERT INTO settlements(request,actual) VALUES(?,?)');
const failsBudget = (agency, amount) => {
  assert.throws(() => reserve.run(`denied-${agency}-${amount}`, agency, 'client', amount), /workspace monthly budget exceeded/);
};
const budgetSnapshot = agency => {
  const row = db.prepare(`SELECT b.limit_micro_gbp,
      strftime('%Y-%m','now') AS month_utc,
      COALESCE(SUM(CASE WHEN s.request IS NOT NULL
        AND s.recorded_at >= strftime('%Y-%m-%d %H:%M:%S','now','start of month')
        AND s.recorded_at < strftime('%Y-%m-%d %H:%M:%S','now','start of month','+1 month')
        THEN s.actual ELSE 0 END),0) AS used_micro_gbp,
      COALESCE(SUM(CASE WHEN s.request IS NULL THEN r.maximum ELSE 0 END),0) AS held_micro_gbp
    FROM workspace_budgets b
    LEFT JOIN reservations r ON r.agency=b.agency
    LEFT JOIN settlements s USING(request)
    WHERE b.agency=? GROUP BY b.agency`).get(agency);
  if (!row) return null;
  return {
    limit_micro_gbp: row.limit_micro_gbp,
    used_micro_gbp: row.used_micro_gbp,
    held_micro_gbp: row.held_micro_gbp,
    remaining_micro_gbp: Math.max(0, row.limit_micro_gbp - row.used_micro_gbp - row.held_micro_gbp),
    month_utc: row.month_utc,
  };
};

db.prepare('INSERT INTO workspace_budgets(agency,limit_micro_gbp) VALUES(?,?)').run('agency-a', 100);
reserve.run('first', 'agency-a', 'client', 60);
failsBudget('agency-a', 41);
settle.run('first', 40);
reserve.run('second', 'agency-a', 'client', 60); // settled 40 + held 60 equals cap
failsBudget('agency-a', 1);
settle.run('second', 0); // zero settlement releases the reservation from budget use
reserve.run('third', 'agency-a', 'client', 60);
assert.deepEqual(budgetSnapshot('agency-a'), {
  limit_micro_gbp: 100,
  used_micro_gbp: 40,
  held_micro_gbp: 60,
  remaining_micro_gbp: 0,
  month_utc: db.prepare("SELECT strftime('%Y-%m','now') AS month").get().month,
});

db.prepare(`INSERT INTO reservations(request,agency,client,maximum,recorded_at)
  VALUES('old-open','agency-old','client',80,strftime('%Y-%m-%d %H:%M:%S','now','start of month','-1 second'))`).run();
db.prepare(`INSERT INTO reservations(request,agency,client,maximum,recorded_at)
  VALUES('old-settled','agency-old','client',999,strftime('%Y-%m-%d %H:%M:%S','now','start of month','-1 second'))`).run();
db.prepare(`INSERT INTO settlements(request,actual,recorded_at)
  VALUES('old-settled',999,strftime('%Y-%m-%d %H:%M:%S','now','start of month','-1 second'))`).run();
db.prepare('INSERT INTO workspace_budgets(agency,limit_micro_gbp) VALUES(?,?)').run('agency-old', 100);
reserve.run('current-window', 'agency-old', 'client', 20);
failsBudget('agency-old', 1);
assert.deepEqual(budgetSnapshot('agency-old'), {
  limit_micro_gbp: 100,
  used_micro_gbp: 0,
  held_micro_gbp: 100,
  remaining_micro_gbp: 0,
  month_utc: db.prepare("SELECT strftime('%Y-%m','now') AS month").get().month,
});

db.prepare('UPDATE workspace_budgets SET limit_micro_gbp=0 WHERE agency=?').run('agency-a');
failsBudget('agency-a', 1);
reserve.run('unconfigured-budget', 'agency-b', 'client', 1_000);
assert.equal(budgetSnapshot('agency-b'), null);

console.log('PASS current-month exact cap and over-cap reservation');
console.log('PASS settlement replaces hold; zero settlement releases it');
console.log('PASS prior-month open holds still count; prior-month settled actuals do not');
console.log('PASS zero cap rejects spend and unset workspace remains uncapped');
console.log('PASS budget summary reports current-month settled actuals and all open holds');
