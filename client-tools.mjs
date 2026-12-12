const functionName = /^[A-Za-z0-9_-]{1,64}$/;
const byteLength = value => new TextEncoder().encode(JSON.stringify(value)).length;
export const toolLimits = Object.freeze({
  max_definition_bytes:4096, max_history_bytes:4096, max_history_messages:31,
  compression_max_history_messages:1023, compression_max_history_bytes:262144
});

export function toolSettings(body) {
  if (body?.tools == null && body?.tool_choice == null && body?.parallel_tool_calls == null) return undefined;
  const {tools, tool_choice, parallel_tool_calls} = body;
  if (!Array.isArray(tools) || !tools.length || byteLength(tools) > toolLimits.max_definition_bytes) throw Error('Supply function tools within 4096 UTF-8 bytes');
  const names = new Set();
  for (const tool of tools) {
    if(tool?.type==='openrouter:datetime')
      throw Error('Hosted datetime is unavailable. Supply the clock reading in messages as shown at https://example.com/docs/cookbook#supply-current-time');
    const fn = tool?.function;
    if(fn?.strict!==undefined && typeof fn.strict!=='boolean')throw Error('Function strict must be a boolean');
    if (tool?.type !== 'function' || typeof fn?.name !== 'string' || !functionName.test(fn.name) || names.has(fn.name) ||
        (fn.parameters !== undefined && fn.parameters?.type !== 'object')) throw Error('Supply distinct named function tools with object parameters');
    names.add(fn.name);
  }
  if (tool_choice !== undefined && !['auto','none','required'].includes(tool_choice) &&
      !(tool_choice?.type === 'function' && names.has(tool_choice.function?.name) &&
        Object.keys(tool_choice).every(key=>key==='type'||key==='function') &&
        Object.keys(tool_choice.function).every(key=>key==='name'))) throw Error('Invalid tool choice');
  if (parallel_tool_calls !== undefined && typeof parallel_tool_calls !== 'boolean') throw Error('parallel_tool_calls must be boolean');
  return {tools, tool_choice, parallel_tool_calls};
}

export function hasToolHistory(messages) {
  return Array.isArray(messages) && messages.some(m=>m?.role==='tool' || m?.tool_calls!=null);
}

export function toolHistory(messages, compress=false, retainedIndices, reject=()=>null) {
  const maxMessages=compress?toolLimits.compression_max_history_messages:toolLimits.max_history_messages;
  const maxBytes=compress?toolLimits.compression_max_history_bytes:toolLimits.max_history_bytes;
  if(messages.length>maxMessages)return reject('tool_history_limit',`Tool history exceeds ${maxMessages} messages.`);
  let bytes=byteLength(messages);
  if(bytes>maxBytes)return reject('tool_history_limit',`Tool history exceeds ${maxBytes} serialised UTF-8 bytes.`);
  const pending = new Set();
  const missing=()=>reject('missing_tool_results','Supply a result for each outstanding tool call.',{missing_tool_call_ids:[...pending]});
  let expected = 'user';
  for (const [index,m] of messages.entries()) {
    if (!m) return null;
    if (!index && ['developer','system'].includes(m.role) && typeof m.content==='string') continue;
    if (pending.size) {
      if (m.role!=='tool')return missing();
      if (typeof m.content!=='string' || !pending.delete(m.tool_call_id)) return null;
      continue;
    }
    if (m.role!==expected) return null;
    if (m.tool_calls!=null) {
      if (m.role!=='assistant' || (m.content!=null && typeof m.content!=='string') ||
          !Array.isArray(m.tool_calls) || !m.tool_calls.length) return null;
      for (const call of m.tool_calls) {
        if (call?.type!=='function' || typeof call.id!=='string' || !call.id || pending.has(call.id) ||
            typeof call.function?.name!=='string' || !functionName.test(call.function.name) || typeof call.function.arguments!=='string') return null;
        try{
          const args=JSON.parse(call.function.arguments);
          if(!args || typeof args!=='object' || Array.isArray(args))return null;
        }catch{return null;}
        pending.add(call.id);
      }
      expected='assistant';
    } else {
      if (typeof m.content!=='string' || !m.content.trim()) return null;
      expected=m.role==='user'?'assistant':'user';
    }
  }
  if(pending.size)return missing();
  if(expected!=='assistant')return null;
  const first=['system','developer'].includes(messages[0]?.role)?1:0;
  let start=first;
  while(bytes>toolLimits.max_history_bytes || first+messages.length-start>toolLimits.max_history_messages){
    // Only a new user message can begin an independent turn after validation.
    do {
      bytes-=byteLength(messages[start])+1;
      start++;
    } while(start<messages.length && messages[start].role!=='user');
    if(start===messages.length)return reject('tool_turn_too_large','Shorten the latest tool turn or the initial instruction so they fit the model’s tool history limits.');
  }
  if(retainedIndices){
    if(first)retainedIndices.push(0);
    for(let i=start;i<messages.length;i++)retainedIndices.push(i);
  }
  return start===first?messages:[...messages.slice(0,first),...messages.slice(start)];
}

