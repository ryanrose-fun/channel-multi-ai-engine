// Node 20+. One billable request per run. Use a Channel client key.
import assert from 'node:assert/strict';

const key = process.env.CHANNEL_API_KEY;
if (!key) throw Error('Set CHANNEL_API_KEY to your Channel client key.');
const base = 'https://app.example.com/v1/';
async function request(path, body) {
  const response = await fetch(base + path, {
    method: body ? 'POST' : 'GET',
    headers: { Authorization: 'Bearer ' + key, 'Content-Type': 'application/json' },
    redirect: 'error',
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(120000)
  });
  const data = await response.json();
  if (!response.ok) throw Error(JSON.stringify({status:response.status, error:data.error, request:data.request}));
  return data;
}

const {data:identity} = await request('key');
assert.equal(identity.scope, 'client');
const document = [
  'Purchase order PO-204. Revision A requested 30 cartons of A4 at £18.50 per carton.',
  'Signed amendment B replaces line 1 with 24 cartons at the same unit price.',
  'Delivery to the central print room is due on 14 March 2027. Freight is included. VAT is excluded.',
  'Return a JSON object with order_id, net_pence (integer, excluding VAT), and delivery_date (YYYY-MM-DD).'
].join('\n');
const answer = await request('chat/completions', {
  models: ['gpt-5.4-mini','gemini-3.1-flash-lite'],
  messages: [{role:'user', content:document}],
  max_tokens: 128, response_format: {type:'json_object'}
});
const id = answer.channel.request;
console.log('Channel request', id);
const {data:receipt} = await request('generation?id=' + encodeURIComponent(id));
assert.equal(receipt.status, 'settled');
const month = receipt.settled_at.slice(0,7);
const statement = await request('statement?month=' + month);
const rows = statement.requests.filter(row => row.request === id);
assert.equal(rows.length, 1);
assert.equal(statement.client, identity.client);
assert.equal(rows[0].held_micro_gbp, 0);
assert.ok(Number.isSafeInteger(receipt.micro_gbp) && receipt.micro_gbp >= 0);
assert.equal(rows[0].micro_gbp, receipt.micro_gbp);
assert.equal(receipt.micro_gbp, answer.channel.micro_gbp);
assert.deepEqual(rows[0].routing_attempts, receipt.attempts);
console.log('Client', identity.client, 'charge GBP', (receipt.micro_gbp / 1e6).toFixed(6), 'attempts', receipt.attempts);
assert.equal(answer.choices[0].finish_reason, 'stop');
const extracted = JSON.parse(answer.choices[0].message.content);
assert.deepEqual(extracted, {order_id:'PO-204', net_pence:44400, delivery_date:'2027-03-14'});
console.log('Verified document answer and one settled statement charge.', extracted);

