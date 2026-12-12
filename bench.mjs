import { testReservations } from './reservation-test.mjs';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';



const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = require(process.env.CHANNEL_MINIFLARE || 'miniflare');
const runtime = new Miniflare(convertV4MiniflareOptions({ workers: [{ name: "channel-bench",
  modules: true, script: 'export default {fetch(){return new Response("local benchmark")}}',
  compatibilityDate: '2025-09-01', d1Databases: ['DB'],
}] }));
try {
  const db = await runtime.getD1Database('DB');
  const sql = readFileSync(new URL('./migrations/0001_ledger.sql', import.meta.url), 'utf8');
  // Send complete DDL statements, preserving each trigger body.
  const ddl = sql.replace(/^--.*$/gm, '').match(/CREATE TRIGGER[\s\S]*?\bEND;|(?:PRAGMA|CREATE)[\s\S]*?;/g);
  for (const statement of ddl) await db.prepare(statement).run();
  await testReservations(db);
} finally { await runtime.dispose(); }
