import assert from 'node:assert/strict';
import { recordTopup, reserve, settle } from './ledger.mjs';

export async function testReservations(db, runId = 'agency', reserveRequest = reserve) {
  const timings = [];
  for (let round = 0; round < 5; round++) {
    const agency = runId + "-" + round;
    await db.prepare('INSERT INTO wallets(agency) VALUES(?)').bind(agency).run();
    for (const client of ['a','b']) {
      await db.prepare('INSERT INTO clients VALUES(?,?)').bind(agency,client).run();
    }
    await recordTopup(db,agency,agency,2000,2090);
    await assert.rejects(recordTopup(db,agency,agency,2000,2090), /UNIQUE/);
    const start = performance.now();
    const attempts = await Promise.all(Array.from({length:40}, async (_,i) => {
      const request = agency + '-' + i, client = i % 2 ? 'a' : 'b';
      const t = performance.now();
      let accepted = true;
      try { await reserveRequest(db,request,agency,client,5_000_000); }
      catch (e) { if (!String(e).includes('insufficient credit')) throw e; accepted = false; }
      timings.push(performance.now()-t);
      return {request,client,accepted};
    }));
    const elapsed = performance.now()-start;
    const winners = attempts.filter(x=>x.accepted);
    assert.equal(winners.length,4);
    const balance = () => db.prepare('SELECT available,held FROM wallets WHERE agency=?').bind(agency).first();
    assert.deepEqual(await balance(),{available:0,held:20_000_000});
    await assert.rejects(settle(db,winners[0].request,5_000_001), /exceeds reservation/);
    for (const w of winners) await settle(db,w.request,4_000_000);
    await assert.rejects(settle(db,winners[0].request,4_000_000), /UNIQUE/);
    assert.deepEqual(await balance(),{available:4_000_000,held:0});
    const usage = await db.prepare('SELECT * FROM client_usage WHERE agency=?').bind(agency).all();
    for (const client of ['a','b']) {
      assert.equal(usage.results.find(x=>x.client===client)?.usage_micro_gbp ?? 0,
        winners.filter(x=>x.client===client).length*4_000_000);
    }
    console.log(`Round ${round+1}: 4 accepted, 36 declined; burst ${elapsed.toFixed(1)} ms`);
  }
  timings.sort((a,b)=>a-b);
  for (const p of [50,95,99]) console.log(`p${p}: ${timings[Math.ceil(timings.length*p/100)-1].toFixed(1)} ms`);
}
