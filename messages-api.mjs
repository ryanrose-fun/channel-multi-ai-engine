function isTextBlock(block) {
  return block?.type === 'text' && typeof block.text === 'string' &&
    Object.keys(block).every(key => key === 'type' || key === 'text');
}

export function messagesError(data, status) {
  if (status < 400 || typeof data?.error !== 'string') return data;
  const types = {401:'authentication_error',402:'billing_error',403:'permission_error',
    404:'not_found_error',413:'request_too_large',429:'rate_limit_error',529:'overloaded_error'};
  const type = types[status] ?? (status >= 500 ? 'api_error' : 'invalid_request_error');
  return {...data,type:'error',error:{type,message:data.error}};
}

function messagePart(block) {
  if (isTextBlock(block)) return block;
  const source = block?.source;
  if (block?.type !== 'image' || source?.type !== 'base64' ||
      !['image/png','image/jpeg','image/webp'].includes(source.media_type) ||
      typeof source.data !== 'string' ||
      Object.keys(block).some(key => !['type','source'].includes(key)) ||
      Object.keys(source).some(key => !['type','media_type','data'].includes(key))) {
    throw Error('Use plain text blocks or inline base64 PNG, JPEG or WebP images');
  }
  return {type:'image_url',image_url:{url:'data:'+source.media_type+';base64,'+source.data}};
}

export function messagesRequest(body){
  const accepted=['model','models','max_tokens','system','messages','stream','temperature','top_p','stop_sequences','tools','tool_choice','provider','plugins'];
  if(!Array.isArray(body?.messages) || !body.messages.length)
    throw Error('Supply at least one message');
  if(typeof body.model!=='string' || !body.model.trim())
    throw Error('Supply a model ID');
  if(!Number.isSafeInteger(body.max_tokens) || body.max_tokens < 1)
    throw Error('Supply a positive integer max_tokens');
  if(Object.keys(body).some(key=>!accepted.includes(key)) || (body.stream!==undefined && body.stream!==false))
    throw Error('Use supported non-streaming Messages fields');
  const messages=[];
  if(body.system!==undefined){
    let content = body.system;
    if (Array.isArray(content) && content.length && content.every(isTextBlock)) {
      content = content.map(block => block.text).join('\n\n');
    }
    if(typeof content!=='string')throw Error('Supply a system string or plain text blocks');
    messages.push({role:'system',content});
  }
  for(const turn of body.messages){
    if(!['user','assistant'].includes(turn?.role))throw Error('Use user and assistant messages');
    const unknown=Object.keys(turn).find(key=>!['role','content'].includes(key));
    if(unknown)throw Error('Unsupported Messages turn field: '+unknown);
    const parts=Array.isArray(turn.content)?turn.content:[];
    if(parts.some(p=>p?.type==='tool_result')){
      if(turn.role!=='user')throw Error('Supply tool results in a user message');
      for(const p of parts){
        if(p?.type!=='tool_result'||typeof p.tool_use_id!=='string'||Object.keys(p).some(k=>!['type','content','tool_use_id','is_error'].includes(k)))
          throw Error('Supply tool results with matching IDs and supported fields');
        if(p.is_error!==undefined && typeof p.is_error!=='boolean')throw Error('Supply a boolean tool_result.is_error');
        const {content:rawContent=''}=p;
        const content=Array.isArray(rawContent)&&rawContent.every(isTextBlock)
          ? rawContent.map(block=>block.text).join('') : rawContent;
        if(typeof content!=='string')throw Error('Supply tool result content as a string or plain text blocks');
        messages.push({role:'tool',tool_call_id:p.tool_use_id,content,...(p.is_error===true && {is_error:true})});
      }
      continue;
    }
    if(parts.some(p=>p?.type==='tool_use')){
      for(const part of parts.filter(p=>p?.type==='tool_use')){
        const unknown=Object.keys(part).find(key=>!['type','id','name','input'].includes(key));
        if(unknown)throw Error('Unsupported tool_use field: '+unknown);
      }
      if(turn.role!=='assistant'||!parts.every(p=>isTextBlock(p)||(p?.type==='tool_use'&&typeof p.id==='string'&&typeof p.name==='string'&&p.input&&typeof p.input==='object'&&!Array.isArray(p.input))))throw Error('Invalid assistant tool use');
      const calls=parts.filter(p=>p.type==='tool_use').map(p=>({id:p.id,type:'function',function:{name:p.name,arguments:JSON.stringify(p.input)}}));
      messages.push({role:'assistant',content:parts.filter(isTextBlock).map(p=>p.text).join('')||null,tool_calls:calls});
      continue;
    }
    const content=parts.length && parts.every(isTextBlock)?parts.map(p=>p.text).join(''):Array.isArray(turn.content) ? turn.content.map(messagePart) : turn.content;
    if(typeof content!=='string' && !Array.isArray(content))
      throw Error('Use string content or a list of content blocks');
    messages.push({role:turn.role,content});
  }
  const {model,max_tokens,temperature,top_p,stop_sequences}=body;
  if(stop_sequences!==undefined && !(Array.isArray(stop_sequences) && stop_sequences.every(s=>typeof s==='string' && s.length)))
    throw Error('Supply stop_sequences as an array of non-empty strings');
  const settings={};
  if(body.tools!==undefined){
    if(!Array.isArray(body.tools))throw Error('Supply named tools with object input schemas');
    settings.tools=body.tools.map(t=>{
      if(t?.type==='openrouter:datetime')return t;
      if(t?.input_schema?.type!=='object'||Object.keys(t).some(k=>!['name','description','input_schema','strict'].includes(k)))throw Error('Supply named tools with object input schemas');
      return {type:'function',function:{name:t.name,description:t.description,parameters:t.input_schema,...(t.strict!==undefined && {strict:t.strict})}};
    });
  }
  if(body.tool_choice!==undefined){
    const c=body.tool_choice;
    if(!['auto','none','any','tool'].includes(c?.type)||Object.keys(c).some(k=>!['type','disable_parallel_tool_use',...(c.type==='tool'?['name']:[])].includes(k)))throw Error('Unsupported tool choice');
    settings.tool_choice=c.type==='tool'?{type:'function',function:{name:c.name}}:c.type==='any'?'required':c.type;
    if(c.disable_parallel_tool_use!==undefined){
      if(typeof c.disable_parallel_tool_use!=='boolean')throw Error('disable_parallel_tool_use must be boolean');
      settings.parallel_tool_calls=!c.disable_parallel_tool_use;
    }
  }
  if(body.models!==undefined && !Array.isArray(body.models))throw Error('Supply models as an ordered list');
  return {model,max_tokens,messages,...settings,...(body.plugins!==undefined&&{plugins:body.plugins}),...(body.models!==undefined&&{models:body.models}),...(body.provider!==undefined&&{provider:body.provider}),...(temperature!==undefined&&{temperature}),...(top_p!==undefined&&{top_p}),...(stop_sequences?.length && {stop:stop_sequences})};
}

export function messagesResult(completion){
  const {model,channel,choices,usage}=completion;
  const choice=choices[0];
  const nativeReason=choice.native_finish_reason;
  const reason=['stop_sequence','pause_turn','model_context_window_exceeded'].includes(nativeReason)
    ? nativeReason
    : choice.finish_reason==='length'?'max_tokens':choice.finish_reason==='content_filter'?'refusal':'end_turn';
  // A length-limited or refused turn cannot authorise a complete batch of calls.
  const calls=reason==='end_turn' ? (choice.message.tool_calls??[]) : [];
  const content=choice.message.content||!calls.length?[{type:'text',text:choice.message.content??''}]:[];
  const ids=new Set();
  for(const call of calls){
    let input;
    try { input=JSON.parse(call?.function?.arguments); } catch { input=null; }
    if(!input || typeof input!=='object' || Array.isArray(input) ||
        typeof call.id!=='string' || !call.id || ids.has(call.id) ||
        typeof call.function?.name!=='string' || !call.function.name){
      return {type:'error',error:{type:'api_error',message:'Provider returned an invalid tool call. No functions were dispatched by Channel.'},
        code:'invalid_provider_tool_call',request:channel.request,billing_status:'settled',channel,
        usage:{input_tokens:usage.prompt_tokens,output_tokens:usage.completion_tokens}};
    }
    ids.add(call.id);
    content.push({type:'tool_use',id:call.id,name:call.function.name,input});
  }
  return {id:'msg_'+channel.request,type:'message',role:'assistant',model,content,
    stop_reason:calls.length&&reason==='end_turn'?'tool_use':reason,stop_sequence:reason==='stop_sequence'?(choice.native_stop_sequence??null):null,usage:{input_tokens:usage.prompt_tokens,output_tokens:usage.completion_tokens},channel};
}
