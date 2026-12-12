const token = process.env.CHANNEL_API_KEY;
if (!token) throw new Error('Set CHANNEL_API_KEY before running this example.');

async function chat(body) {
  const response = await fetch('https://app.example.com/v1/chat/completions', {
    method: 'POST',
    headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
    body: JSON.stringify({ model: 'channel/auto', ...body })
  });
  const reply = await response.json();
  if (!response.ok) throw new Error(JSON.stringify(reply));
  console.log('Receipt', reply.channel.request, 'micro-GBP', reply.channel.micro_gbp);
  return reply.choices[0];
}

const question = { role: 'user', content: 'Look up stock for A17. Reply with the quantity only.' };
const first = await chat({
  messages: [question],
  tools: [{ type: 'function', function: {
    name: 'stock',
    description: 'Look up units available for a stock code.',
    parameters: {
      type: 'object', properties: { sku: { type: 'string' } },
      required: ['sku'], additionalProperties: false
    }
  }}],
  tool_choice: 'required',
  parallel_tool_calls: false
});
if (first?.finish_reason !== 'tool_calls') throw new Error('Expected a completed tool call');
const assistant = first.message;
const calls = assistant?.tool_calls;
if (calls?.length !== 1 || calls[0]?.type !== 'function' || calls[0].function?.name !== 'stock' ||
    typeof calls[0].id !== 'string' || !calls[0].id.trim()) throw new Error('Unexpected tool call');
const args = JSON.parse(calls[0].function.arguments);
if (args?.sku !== 'A17' || Object.keys(args).length !== 1) throw new Error('Unexpected stock code');

const stock = new Map([['A17', 37]]);
const result = { role: 'tool', tool_call_id: calls[0].id, content: String(stock.get(args.sku)) };
const answer = await chat({ messages: [question, assistant, result] });
if (answer?.finish_reason !== 'stop' || typeof answer.message?.content !== 'string' ||
    !answer.message.content.trim()) throw new Error('Expected a complete text answer');
console.log(answer.message.content);

