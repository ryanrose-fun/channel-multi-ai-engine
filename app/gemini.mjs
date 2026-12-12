import {retryAfterSeconds} from './retry-after.mjs';
import {streamEvents} from './stream-events.mjs';
import {usageNano} from './token-rates.mjs';
export const geminiModel = 'gemini-3.1-flash-lite';

export async function queryGemini(messages, key, maxTokens = 256, format, temperature, stopSequences, _settings, onChunk, topP, selectedModel = geminiModel) {
  const url = 'https://generativelanguage.googleapis.com/v1beta/models/'+selectedModel+(onChunk ? ':streamGenerateContent?alt=sse' : ':generateContent');
  const system = messages[0]?.role === 'system' ? messages[0].content : undefined;
  const turns = system === undefined ? messages : messages.slice(1);
  const response = await fetch(url, {
    method: 'POST', signal: AbortSignal.timeout(60000),
    headers: {'x-goog-api-key':key,'Content-Type':'application/json'},
    body: JSON.stringify({
      systemInstruction: system === undefined ? undefined : {parts:[{text:system}]},
      contents: turns.map(({role,content}) => ({role:role === 'assistant' ? 'model' : 'user',parts:Array.isArray(content)
        ? content.map(part=>{
          if(part.type==='text')return {text:part.text};
          const url=part.image_url.url;
          const comma=url.indexOf(',');
          return {inlineData:{mimeType:url.slice(5,url.indexOf(';')),data:url.slice(comma+1)}};
        }) : [{text:content}]})),
      generationConfig: {temperature, topP, stopSequences, responseMimeType:['json_object','json_schema'].includes(format?.type)?'application/json':undefined,
        responseJsonSchema:format?.type==='json_schema'?format.json_schema.schema:undefined,maxOutputTokens:maxTokens,thinkingConfig:{thinkingLevel:'minimal'}},
    }),
  });
  if (!response.ok) {
    const error = new Error('Gemini HTTP '+response.status);
    error.unbilled = [400,401,402,403,404,429].includes(response.status);
    error.status=response.status;
    if([429,503].includes(response.status))error.retryAfter=retryAfterSeconds(response.headers.get('retry-after'));
    if(response.status===503){
      const failure=await response.json().catch(()=>null);
      if(failure?.error?.code===503 && failure.error.status==='UNAVAILABLE' &&
        /currently experiencing high demand/i.test(failure.error.message??'') &&
        !failure.candidates && !failure.usageMetadata){
        error.routeReason='model_high_demand';
        // Channel covers any upstream cost of this explicit rejection.
        error.noClientCharge=true;
      }
    }
    error.retryable=[401,402,404,429].includes(response.status);
    throw error;
  }
  const result = onChunk ? await readGeminiStream(response,onChunk,selectedModel) : await response.json();
  const usage = result.usageMetadata;
  const input = usage?.promptTokenCount, cached = usage?.cachedContentTokenCount ?? 0;
  const candidateTokens = usage?.candidatesTokenCount ?? 0;
  const reasoningTokens = usage?.thoughtsTokenCount ?? 0;
  const output = candidateTokens + reasoningTokens;
  if (![input,cached,candidateTokens,reasoningTokens,output].every(n=>Number.isSafeInteger(n)&&n>=0) || cached>input ||
      input+output!==usage.totalTokenCount || !result.responseId) throw Error('Incomplete Gemini usage');
  const candidate = result.candidates?.[0];
  const content = (candidate?.content?.parts ?? []).filter(p=>!p.thought).map(p=>p.text??'').join('');
  const finish_reason = candidate?.finishReason==='STOP'?'stop':candidate?.finishReason==='MAX_TOKENS'?'length':'content_filter';
  const data = {id:result.responseId,model:result.modelVersion||selectedModel,object:'chat.completion',
    choices:[{index:0,message:{role:'assistant',content},finish_reason,native_finish_reason:candidate?.finishReason??result.promptFeedback?.blockReason??null}],
    usage:{prompt_tokens:input,completion_tokens:output,total_tokens:input+output,
      ...(usage.thoughtsTokenCount == null ? {} : {completion_tokens_details:{reasoning_tokens:reasoningTokens}})}};
  return {data,input,cached,output,nano:usageNano(selectedModel === geminiModel ? 'google' : selectedModel,input,cached,output)};
}


async function readGeminiStream(response, onChunk, selectedModel) {
  let responseId, modelVersion, usageMetadata, finishReason;
  let content = '';
  for await (const payload of streamEvents(response)) {
    const event = JSON.parse(payload);
    if (event.error) throw Error('Gemini stream interrupted');
    responseId = event.responseId ?? responseId;
    modelVersion = event.modelVersion ?? modelVersion;
    usageMetadata = event.usageMetadata ?? usageMetadata;
    const candidate = event.candidates?.[0];
    const blocked = !candidate && event.promptFeedback?.blockReason;
    if (!candidate && !blocked) continue;
    const text = (candidate?.content?.parts ?? []).filter(part=>!part.thought).map(part=>part.text??'').join('');
    content += text;
    const finish = candidate?.finishReason ?? blocked;
    finishReason = finish || finishReason;
    await onChunk({id:responseId,model:modelVersion??selectedModel,object:'chat.completion.chunk',
      choices:[{index:0,delta:text?{content:text}:{},...(finish && {native_finish_reason:finish}),finish_reason:finish==='STOP'?'stop':finish==='MAX_TOKENS'?'length':finish?'content_filter':null}]});
  }
  if (!finishReason) throw Error('Incomplete Gemini stream');
  return {responseId,modelVersion,usageMetadata,candidates:[{finishReason,content:{parts:[{text:content}]}}]};
}
