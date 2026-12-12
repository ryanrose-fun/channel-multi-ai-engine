import {retryAfterSeconds} from './retry-after.mjs';
import {streamEvents} from './stream-events.mjs';
import {usageNano} from './token-rates.mjs';
export const claudeModel = 'claude-haiku-4-5-20251001';
export const anthropicVersion = '2023-06-01';

function claudeTurns(messages) {
  const turns=[];
  for(const message of messages){
    if(message.role==='tool'){
      const block={type:'tool_result',tool_use_id:message.tool_call_id,content:message.content,
        ...(message.is_error===true && {is_error:true})};
      const previous=turns.at(-1);
      if(previous?.role==='user' && Array.isArray(previous.content))previous.content.push(block);
      else turns.push({role:'user',content:[block]});
    }else if(message.tool_calls){
      const blocks=message.content?[{type:'text',text:message.content}]:[];
      for(const call of message.tool_calls)blocks.push({type:'tool_use',id:call.id,name:call.function.name,input:JSON.parse(call.function.arguments)});
      turns.push({role:'assistant',content:blocks});
    }else if(Array.isArray(message.content)){
      const content=message.content.map(part=>{
        if(part.type!=='image_url')return part;
        const url=part.image_url.url;
        const separator=url.indexOf(';base64,');
        return {type:'image',source:{type:'base64',media_type:url.slice(5,separator),data:url.slice(separator+8)}};
      });
      turns.push({role:message.role,content});
    }else turns.push({role:message.role,content:message.content});
  }
  return turns;
}

export async function queryClaude(messages, key, maxTokens = 256, format, temperature, stopSequences, settings, onChunk, topP) {
  const system = ['system','developer'].includes(messages[0]?.role) ? messages[0].content : undefined;
  const output_config = format?.type === 'json_schema' ? {format:{type:'json_schema', schema:format.json_schema.schema}} : undefined;
  const turns = system === undefined ? messages : messages.slice(1);
  const tools=settings?.tools.map(({function:fn})=>({name:fn.name,description:fn.description,
    input_schema:fn.parameters??{type:'object',properties:{}},strict:fn.strict,
    eager_input_streaming:onChunk?true:undefined}));
  const choice=settings?.tool_choice;
  const tool_choice=settings?{type:typeof choice==='object'?'tool':choice==='required'?'any':choice??'auto',
    name:choice?.function?.name,disable_parallel_tool_use:choice==='none'||settings.parallel_tool_calls===undefined?undefined:!settings.parallel_tool_calls}:undefined;
  const response = await fetch('https://api.anthropic.com/v1/messages', {
    method: 'POST', signal: AbortSignal.timeout(60000),
    headers: {'x-api-key': key, 'anthropic-version': anthropicVersion, 'Content-Type': 'application/json'},
    body: JSON.stringify({model: claudeModel, stream:onChunk?true:undefined, max_tokens: maxTokens, temperature, top_p:topP, system, output_config, stop_sequences:stopSequences, tools,tool_choice,messages: claudeTurns(turns)}),
  });
  if (!response.ok) {
    const error = new Error('Anthropic HTTP '+response.status);
    error.unbilled = [400,401,402,403,404,429].includes(response.status);
    error.status=response.status;
    if(response.status===429)error.retryAfter=retryAfterSeconds(response.headers.get('retry-after'));
    error.retryable=[401,402,404,429].includes(response.status);
    if(response.status===401)error.routeReason='provider_authentication_failed';
    if(response.status===402)error.routeReason='provider_payment_required';
    if(response.status===400){
      const detail=await response.json().catch(()=>null);
      error.retryable=/credit balance is too low/i.test(detail?.error?.message||'');
      if(error.retryable)error.routeReason='provider_credit_exhausted';
    }
    throw error;
  }
  const message = onChunk ? await readClaudeStream(response,onChunk) : await response.json();
  const input = message.usage?.input_tokens, output = message.usage?.output_tokens;
  if (![input,output].every(n=>Number.isSafeInteger(n)&&n>=0) ||
      message.usage.cache_creation_input_tokens || message.usage.cache_read_input_tokens)
    throw new Error('Unexpected Anthropic usage');
  const content = message.content.filter(b=>b.type==='text').map(b=>b.text).join('');
  const calls=message.content.filter(b=>b.type==='tool_use').map(b=>({id:b.id,type:'function',function:{name:b.name,arguments:JSON.stringify(b.input)}}));
  const data = {id:message.id,model:message.model,object:'chat.completion',
    choices:[{index:0,message:{role:'assistant',content:content||(calls.length?null:''),...(calls.length?{tool_calls:calls}:{})},native_finish_reason:message.stop_reason??null,...(typeof message.stop_sequence==='string'&&{native_stop_sequence:message.stop_sequence}),finish_reason:finishReason(message.stop_reason)}],
    usage:{prompt_tokens:input,completion_tokens:output,total_tokens:input+output}};
  return {data,input,output,cached:0,nano:usageNano('anthropic',input,0,output)};
}


function finishReason(reason){
  if(reason==='max_tokens'||reason==='model_context_window_exceeded')return 'length';
  return reason==='tool_use'?'tool_calls':reason==='refusal'?'content_filter':'stop';
}

async function readClaudeStream(response,onChunk){
  let message;
  const tools=new Map();
  const openBlocks=new Set();
  let stopped=false;
  let finalUsage=false;
  for await(const payload of streamEvents(response)){
    const event=JSON.parse(payload);
    if(event.type==='error')throw Error('Claude stream interrupted');
    if(event.type==='ping')continue;
    if(event.type==='message_start'){
      message=event.message;
      continue;
    }
    if(!message)throw Error('Missing Claude message start');
    let delta, finish=null;
    if(event.type==='content_block_start'){
      if(message.content[event.index]!==undefined)throw Error('Duplicate Claude content block');
      openBlocks.add(event.index);
      const block=event.content_block;
      message.content[event.index]=block;
      if(block.type==='tool_use'){
        const index=tools.size;
        tools.set(event.index,{index,args:''});
        delta={tool_calls:[{index,id:block.id,type:'function',function:{name:block.name,arguments:''}}]};
      }else if(block.type==='text' && block.text)delta={content:block.text};
    }else if(event.type==='content_block_delta'){
      if(!openBlocks.has(event.index))throw Error('Claude delta outside a content block');
      if(event.delta.type==='text_delta'){
        message.content[event.index].text+=event.delta.text;
        delta={content:event.delta.text};
      }else if(event.delta.type==='input_json_delta'){
        const tool=tools.get(event.index);
        tool.args+=event.delta.partial_json;
        delta={tool_calls:[{index:tool.index,function:{arguments:event.delta.partial_json}}]};
      }
    }else if(event.type==='content_block_stop'){
      if(!openBlocks.delete(event.index))throw Error('Unexpected Claude content block stop');
      if(!tools.has(event.index))continue;
      const tool=tools.get(event.index);
      if(tool.args)message.content[event.index].input=JSON.parse(tool.args);
      else delta={tool_calls:[{index:tool.index,function:{arguments:JSON.stringify(message.content[event.index].input)}}]};
    }else if(event.type==='message_delta'){
      if(openBlocks.size)throw Error('Incomplete Claude content block');
      message.stop_reason=event.delta.stop_reason;
      message.stop_sequence=event.delta.stop_sequence;
      Object.assign(message.usage,event.usage);
      finalUsage=Number.isSafeInteger(event.usage?.output_tokens);
      finish=finishReason(message.stop_reason);
      delta={};
    }else if(event.type==='message_stop'){stopped=true;break;}
    if(delta)await onChunk({id:message.id,model:message.model,object:'chat.completion.chunk',
      choices:[{index:0,delta,finish_reason:finish,...(finish && {native_finish_reason:message.stop_reason}),
        ...(finish && typeof message.stop_sequence==='string' && {native_stop_sequence:message.stop_sequence})}]});
  }
  if(!stopped || !finalUsage || !message?.stop_reason)throw Error('Incomplete Claude stream');
  return message;
}
