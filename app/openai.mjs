import {retryAfterSeconds} from './retry-after.mjs';
import {streamEvents} from './stream-events.mjs';
import {usageNano} from './token-rates.mjs';
export const model = 'gpt-5.4-mini';
export async function queryOpenAI(messages, apiKey = process.env.OPENAI_API_KEY, maxTokens = 256, format, _temperature, _stop, settings, onChunk) {
  const turns=messages.map(message=>message.role==='tool' && message.is_error===true
    ? {role:'tool',tool_call_id:message.tool_call_id,content:JSON.stringify({is_error:true,content:message.content})}
    : message);
  const response = await fetch('https://api.openai.com/v1/chat/completions', {
    method:'POST', signal:AbortSignal.timeout(60000),
    headers:{Authorization:'Bearer '+apiKey,'Content-Type':'application/json'},
    body:JSON.stringify({model,messages:turns,...settings,...(onChunk ? {stream:true,stream_options:{include_usage:true}} : {}),response_format:format,store:false,service_tier:'default',max_completion_tokens:maxTokens}),
  });
  if(!response.ok) {
    const error=new Error('OpenAI returned HTTP '+response.status);
    error.unbilled=[400,401,402,403,404,429].includes(response.status);
    error.status=response.status;
    if(response.status===429)error.retryAfter=retryAfterSeconds(response.headers.get('retry-after'));
    error.retryable=[401,402,404,429].includes(response.status);
    if(response.status===400){
      const rejection=await response.json().catch(()=>null);
      const param=rejection?.error?.param;
      if(typeof param==='string' && /^[a-zA-Z0-9_.\[\]-]{1,100}$/.test(param))error.routeReason='invalid_parameter:'+param;
      error.retryable=rejection?.error?.code==='context_length_exceeded';
      if(error.retryable)error.routeReason='context_length_exceeded';
    }
    throw error;
  }
  const data=onChunk ? await readTextStream(response,onChunk) : await response.json();
  const input=data.usage?.prompt_tokens, output=data.usage?.completion_tokens;
  const cached=data.usage?.prompt_tokens_details?.cached_tokens??0;
  if(![input,output,cached].every(x=>Number.isSafeInteger(x)&&x>=0)||cached>input)throw Error('Incomplete OpenAI usage');
  // Standard pricing in nanodollars per token: $0.75 / $0.075 / $4.50 per million.
  const nano=usageNano('openai',input,cached,output);
  for(const choice of data.choices??[])choice.native_finish_reason=choice.finish_reason??null;
  return {data,input,output,cached,nano};
}


async function readTextStream(response, onChunk) {
  let content = '';
  let refusal = '';
  const calls = new Map();
  let finish;
  let usage;
  let metadata;
  let done = false;
  for await (const payload of streamEvents(response)) {
      if (payload === '[DONE]') { done = true; break; }
      const chunk = JSON.parse(payload);
      if (chunk.error || !Array.isArray(chunk.choices)) throw Error('Invalid OpenAI stream');
      metadata ??= {id:chunk.id, model:chunk.model, created:chunk.created};
      const choice = chunk.choices[0];
      if (choice) {
        for (const delta of choice.delta?.tool_calls ?? []) {
          if (!Number.isSafeInteger(delta.index) || delta.index < 0) throw Error('Missing tool call index');
          const call = calls.get(delta.index) ?? {id:'',type:'function',function:{name:'',arguments:''}};
          call.id += delta.id ?? '';
          call.function.name += delta.function?.name ?? '';
          call.function.arguments += delta.function?.arguments ?? '';
          calls.set(delta.index, call);
        }
        content += choice.delta?.content ?? '';
        refusal += choice.delta?.refusal ?? '';
        finish = choice.finish_reason ?? finish;
      }
      usage = chunk.usage ?? usage;
      await onChunk(chunk);

  }
  if (!done || !finish || !usage) throw Error('Incomplete OpenAI stream');
  const toolCalls = [...calls.entries()].sort(([a],[b])=>a-b).map(([,call])=>call);
  return {...metadata, object:'chat.completion', usage, choices:[{index:0, finish_reason:finish,
    message:{role:'assistant',content:content || (calls.size ? null : ''),...(calls.size ? {tool_calls:toolCalls} : {}),...(refusal ? {refusal} : {})}}]};
}
