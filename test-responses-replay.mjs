import assert from 'node:assert/strict';
import { test } from 'node:test';
import { responseRequest, textResponse } from './responses.mjs';
import { toolHistory } from './client-tools.mjs';
import { chatMessages } from './chat-messages.mjs';

test('Responses preserves measured reasoning usage without adding it twice', () => {
  for(const measured of [undefined,0,4]){
    const response=textResponse({
      model:'fixture',channel:{request:'usage'},
      choices:[{finish_reason:'stop',message:{content:'Done'}}],
      usage:{prompt_tokens:2,prompt_tokens_details:{cached_tokens:0},completion_tokens:6,total_tokens:8,
        ...(measured!==undefined && {completion_tokens_details:{reasoning_tokens:measured}})}
    },16);
    assert.equal(response.usage.total_tokens,8);
    assert.equal(response.usage.output_tokens,6);
    assert.equal(Object.hasOwn(response.usage,'output_tokens_details'),measured!==undefined);
    assert.equal(response.usage.output_tokens_details?.reasoning_tokens,measured);
  }
});

test('opening Responses instructions retain their order and role boundaries', () => {
  const question={role:'user',content:'Check stock.'};
  const rule={role:'system',content:'Use confirmed counts.'};
  const {messages}=responseRequest({instructions:'Answer briefly.',input:[rule,question]});
  assert.deepEqual(chatMessages(messages),[{role:'system',content:'Answer briefly.\n\nUse confirmed counts.'},question]);
  const toolCall={type:'function_call',call_id:'a',name:'stock',arguments:'{}'};
  const result={type:'function_call_output',call_id:'a',output:'3'};
  const replay=responseRequest({instructions:'Answer briefly.',input:[rule,question,toolCall,result]});
  assert.deepEqual(toolHistory(replay.messages)[0],messages[0]);
  assert.throws(()=>responseRequest({instructions:'System rule',input:[{...rule,role:'developer'},question]}),/one instruction role/);
  assert.throws(()=>responseRequest({input:[question,rule]}),/before the first/);
});

test('parallel Responses calls replay by call_id even when results finish in reverse order', () => {
  const question = { role: 'user', content: 'Check stock in both offices.' };
  const calls = ['York', 'Bath'].map(city => ({
    type: 'function', id: 'call_' + city,
    function: { name: 'stock', arguments: JSON.stringify({city}) }
  }));
  const previous = textResponse({
    model: 'test', channel: {request: 'first'},
    choices: [{finish_reason: 'tool_calls', message: {content: 'Checking both.', tool_calls: calls}}],
    usage: {prompt_tokens: 4, prompt_tokens_details: {cached_tokens: 0}, completion_tokens: 6, total_tokens: 10}
  }, 64);
  const input = [question, ...previous.output];
  function submit(results) {
    const {messages} = responseRequest({input: [...input, ...results]});
    return toolHistory(messages, false, undefined, (code, message, detail) => ({code, ...detail}));
  }
  const bath = {type: 'function_call_output', call_id: 'call_Bath', output: '5'};
  const york = {type: 'function_call_output', call_id: 'call_York', output: [{type: 'input_text', text: '3'}]};
  assert.deepEqual(submit([bath, york]), [
    question, {role: 'assistant', content: 'Checking both.', tool_calls: calls},
    {role: 'tool', tool_call_id: 'call_Bath', content: '5'},
    {role: 'tool', tool_call_id: 'call_York', content: '3'}
  ]);
  assert.deepEqual(submit([bath]), {code: 'missing_tool_results', missing_tool_call_ids: ['call_York']});
  assert.equal(submit([bath, bath]), null);
});

test('Responses accepts its own refusal in assistant history', () => {
  const refusal = 'I cannot answer that request.';
  const previous = textResponse({
    model: 'test',
    channel: { request: 'previous' },
    choices: [{ finish_reason: 'stop', message: { refusal } }],
    usage: { prompt_tokens: 3, prompt_tokens_details: { cached_tokens: 0 }, completion_tokens: 5, total_tokens: 8 }
  }, 16);
  const question = { role: 'user', content: 'What else can I ask?' };
  const { messages } = responseRequest({ input: [...previous.output, question] });
  assert.deepEqual(messages, [{ role: 'assistant', content: refusal }, question]);
  assert.throws(() => responseRequest({ input: [{ ...previous.output[0], role: 'user' }] }), /content parts/);
});
