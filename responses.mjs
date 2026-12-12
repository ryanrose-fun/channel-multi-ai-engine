const fields = new Set(['model','models','provider','preset','instructions','input','text','max_output_tokens','temperature','top_p','store','stream','tools','tool_choice','parallel_tool_calls','plugins']);

export function responseRequest(body) {
  if (!body || !(typeof body.input==='string' && body.input.trim() || Array.isArray(body.input) && body.input.length))
    throw Error('Supply text or a non-empty list of text messages');
  if(Object.hasOwn(body,'previous_response_id'))
    throw Error('Channel Responses are stateless. Send the earlier messages and completed output items in input.');
  const unsupported=Object.keys(body).find(key=>!fields.has(key));
  if(unsupported)throw Error('Unsupported Responses field: '+unsupported);
  if (body.store !== undefined && body.store !== false) throw Error('Store option is not supported. Please set store to false.');
  if (body.stream !== undefined && typeof body.stream !== 'boolean') throw Error('stream must be a boolean');
  const {input,instructions,text,max_output_tokens,store,stream,...routing}=body;
  if(routing.tools!=null){
    if(!Array.isArray(routing.tools))throw Error('Supply a list of function tools');
    routing.tools=routing.tools.map(tool=>{
      // Let the shared gateway validator supply the datetime migration guide.
      if(tool?.type==='openrouter:datetime')return tool;
      if(tool?.type!=='function')throw Error('Only client function tools are supported');
      const {type,...definition}=tool;
      return {type,function:definition};
    });
  }
  if(routing.tool_choice && typeof routing.tool_choice==='object'){
    const choice=routing.tool_choice;
    if(choice.type!=='function'||typeof choice.name!=='string'||Object.keys(choice).some(key=>!['type','name'].includes(key)))
      throw Error('A named Responses tool_choice accepts only type and name');
    routing.tool_choice={type:'function',function:{name:choice.name}};
  }
  if(text!==undefined){
    if(!text || typeof text!=='object' || Array.isArray(text) || Object.keys(text).some(key=>key!=='format'))
      throw Error('Supply text.format for response formatting');
    if(text.format!==undefined){
      const format=text.format;
      if(!format || !['text','json_object','json_schema'].includes(format.type))throw Error('Unsupported text.format type');
      const {type,...settings}=format;
      routing.response_format=type==='json_schema'?{type,json_schema:settings}:format;
    }
  }
  const messages=[];
  if (instructions!==undefined){
    if(typeof instructions!=='string'||!instructions.trim())throw Error('Supply non-empty text instructions');
    messages.push({role:'system',content:instructions});
  }
  if(typeof input==='string')messages.push({role:'user',content:input});
  else for(const item of input){
    if(item?.type==='function_call'){
      if(item.status!==undefined && item.status!=='completed')
        throw Error('Only completed function calls can be replayed in a follow-up');
      if(messages.at(-1)?.role!=='assistant')messages.push({role:'assistant',content:null});
      const assistant=messages.at(-1);
      (assistant.tool_calls??=[]).push({id:item.call_id,type:'function',function:{name:item.name,arguments:item.arguments}});
      continue;
    }
    if(item?.type==='function_call_output'){
      if(item.status!==undefined && item.status!=='completed')
        throw Error('Only completed function results can be replayed in a follow-up');
      let content=item.output;
      if(Array.isArray(content)){
        if(!content.length || !content.every(part=>part?.type==='input_text' && typeof part.text==='string'))
          throw Error('Supply a string or a non-empty array of input_text blocks for function results');
        content=content.map(part=>part.text).join('\n');
      }
      messages.push({role:'tool',tool_call_id:item.call_id,content});
      continue;
    }
    if(!item || (item.type!==undefined && item.type!=='message') || !['user','assistant','system','developer'].includes(item.role))
      throw Error('Only text message items are supported');
    let content=item.content;
    if(Array.isArray(content)){
      // Preserve the visible refusal when replaying a prior assistant response.
      if(item.role==='assistant')content=content.map(part=>
        part?.type==='refusal' && typeof part.refusal==='string'
          ? {type:'output_text',text:part.refusal} : part);
      const allowed=item.role==='assistant'?['input_text','output_text']:['input_text'];
      if(content.some(part=>part?.type==='input_image')){
        if(item.role!=='user')throw Error('Images belong in the final user message');
        const parts=content.map(part=>{
          if(part?.type==='input_text' && typeof part.text==='string')return {type:'text',text:part.text};
          if(part?.type==='input_image' && typeof part.image_url==='string' &&
              Object.keys(part).every(key=>['type','image_url','detail'].includes(key)))
            return {type:'image_url',image_url:{url:part.image_url,detail:part.detail}};
          throw Error('Supply input_text and an inline input_image');
        });
        messages.push({role:item.role,content:parts});
        continue;
      }
      if(!content.every(part=>allowed.includes(part?.type)&&typeof part.text==='string'))
        throw Error('Only text content parts are supported');
      content=content.map(part=>part.text).join('');
    }
    if(typeof content!=='string'||!content.trim())throw Error('Supply non-empty message text');
    if(['system','developer'].includes(item.role) && messages.length){
      if(messages.length!==1 || !['system','developer'].includes(messages[0].role))
        throw Error('Place system and developer instructions before the first conversation turn.');
      if(messages[0].role!==item.role)
        throw Error('Use one instruction role per request. The instructions field uses the system role.');
      messages[0].content+='\n\n'+content;
      continue;
    }
    messages.push({role:item.role,content});
  }
  return {...routing,messages,...(max_output_tokens!==undefined?{max_completion_tokens:max_output_tokens}:{}),
    ...(stream!==undefined?{stream}:{})};
}

export function textResponse(completion,maxOutputTokens) {
  const {channel,usage,model,choices}=completion;
  const choice=choices[0];
  const reason=['pause_turn','model_context_window_exceeded'].includes(choice.native_finish_reason)
    ? choice.native_finish_reason : choice.finish_reason;
  const status=['stop','tool_calls'].includes(reason)?'completed':'incomplete';
  const refusal=choice.message.refusal;
  const content=refusal?[{type:'refusal',refusal}]:[{type:'output_text',text:choice.message.content??'',annotations:[]}];
  const calls=choice.message.tool_calls??[];
  const output=[];
  if(!calls.length||choice.message.content||refusal)output.push({type:'message',id:'msg_'+channel.request,role:'assistant',status,content});
  for(const [index,call] of calls.entries())output.push({type:'function_call',id:'fc_'+channel.request+'_'+index,
    call_id:call.id,name:call.function.name,arguments:call.function.arguments,status});
  return {id:channel.request,object:'response',created_at:completion.created??Math.floor(Date.now()/1000),
    model,status,error:null,store:false,incomplete_details:status==='completed'?null:{reason:reason==='length'?'max_output_tokens':reason},
    output,max_output_tokens:maxOutputTokens,
    usage:{input_tokens:usage.prompt_tokens,input_tokens_details:{cached_tokens:usage.prompt_tokens_details.cached_tokens},
      output_tokens:usage.completion_tokens,
      ...(usage.completion_tokens_details?.reasoning_tokens != null && {
        output_tokens_details:{reasoning_tokens:usage.completion_tokens_details.reasoning_tokens}
      }),
      total_tokens:usage.total_tokens},channel};
}
