import {permitsModel} from './provider-rule.mjs';
import {hasToolHistory} from './client-tools.mjs';
import {publishedTokenRate,routePrice} from './app/token-rates.mjs';
export const chatParameters = ['max_tokens','max_completion_tokens'];
const envelope = new Set(['model','models','messages','provider','stream','stream_options','plugins']);
const precisions = new Set(['int4','int8','fp4','mxfp4','nvfp4','fp6','fp8','mxfp8','fp16','bf16','fp32','unknown']);
const precisionFamily = new Map([['mxfp4','fp4'],['nvfp4','fp4'],['mxfp8','fp8']]);

export function selectRoutes(body, routes, allowedProviders=null, decision, workspacePolicy=null) {
  const defaults=workspacePolicy?.routing;
  if(defaults && body && typeof body==='object'){
    if(defaults.model && body.model===undefined && body.models===undefined)body={...body,model:defaults.model};
    if(defaults.sort && (body.provider===undefined || (body.provider && typeof body.provider==='object' && !Array.isArray(body.provider) && body.provider.sort===undefined)))
      body={...body,provider:{...body.provider,sort:{by:'price',partition:'none'}}};
  }
  const automatic = body?.model === 'channel/auto';
  const freePool = body?.model === 'channel/free';
  if (automatic && body.models !== undefined) throw Error('Use channel/auto or an explicit model list');
  const restrictions=Array.isArray(body?.plugins)?body.plugins.filter(p=>p?.id==='auto-router'):[];
  if(automatic && defaults?.locked && restrictions.length)throw Error('Auto Router overrides are disabled for this workspace');
  const rule=restrictions[0] ?? (automatic ? defaults?.rule : undefined);
  if(rule){
    if(!automatic || restrictions.length>1 || Object.keys(rule).some(k=>!['id','allowed_models','excluded_models','cost_tier'].includes(k)))
      throw Error('Use one auto-router plugin with channel/auto');
    if(rule.cost_tier!==undefined && rule.cost_tier!=='low')throw Error('Channel supports the low cost tier');
    for(const list of [rule.allowed_models,rule.excluded_models]){
      if(list!==undefined && (!Array.isArray(list)||list.length>100||list.some(v=>typeof v!=='string'||v.length>160||!/^[a-z0-9.*_-]+\/[a-z0-9.*_-]+$/i.test(v))))
        throw Error('Supply provider/model patterns in the auto-router lists');
    }
  }
  function matches(pattern, slug){
    // Literal pieces punctuated by wildcards. Avoid backtracking on caller-provided patterns.
    const parts=pattern.split('*');
    if(parts.length===1)return pattern===slug;
    const first=parts.shift(), last=parts.pop();
    if(!slug.startsWith(first)||!slug.endsWith(last))return false;
    let position=first.length;
    for(const part of parts){
      position=slug.indexOf(part,position);
      if(position<0)return false;
      position+=part.length;
    }
    return position<=slug.length-last.length;
  }
  const requested = automatic || freePool ? [...routes.keys()] : body?.models ?? [body?.model];
  if (!Array.isArray(requested) || requested.length > routes.size) throw Error('Supply supported models in preference order');
  const canonical = value => {
    // Each connected model currently has one serving endpoint, also its lowest-price endpoint.
    if (typeof value === 'string' && (value.endsWith(':floor') || value.endsWith(':nitro'))) value=value.slice(0,-6);
    if (routes.has(value)) return value;
    for (const [id,route] of routes) if (value === route.provider+'/'+id) return id;
    return undefined;
  };
  const models = requested.map(canonical);
  if (models.length < 1 ||
      new Set(models).size !== models.length || models.some(id=>!routes.has(id)) ||
      (!automatic && !freePool && body?.model !== undefined && canonical(body.model) !== models[0])) throw Error('Supply supported models in preference order');
  const policy = body.provider === undefined ? {} : body.provider;
  if (!policy || typeof policy !== 'object' || Array.isArray(policy) ||
      Object.keys(policy).some(k=>!['only','ignore','order','allow_fallbacks','max_price','sort','require_parameters','zdr','region','data_collection','enforce_distillable_text','quantizations'].includes(k))) throw Error('Unsupported provider policy');
  const sort=policy.sort;
  const structuredSort=sort!==null && typeof sort==='object' && !Array.isArray(sort);
  if(sort!==undefined && sort!=='price' && !(structuredSort && sort.by==='price' &&
      Object.keys(sort).every(k=>k==='by'||k==='partition') &&
      (sort.partition===undefined || ['model','none'].includes(sort.partition))))
    throw Error('Supported provider sort: price with an optional model or none partition');
  const levels=policy.quantizations;
  if(levels!==undefined && (!Array.isArray(levels)||!levels.length||levels.some(level=>!precisions.has(level))))
    throw Error('Supply a non-empty quantizations list with supported precision levels');
  if(policy.region!==undefined && !['uk','eu','us'].includes(policy.region))throw Error('Choose one processing region: uk, eu or us');
  if(policy.require_parameters!==undefined && typeof policy.require_parameters!=='boolean')throw Error('require_parameters must be boolean');
  if(policy.zdr!==undefined && typeof policy.zdr!=='boolean')throw Error('zdr must be boolean');
  if(policy.enforce_distillable_text!==undefined && typeof policy.enforce_distillable_text!=='boolean')throw Error('enforce_distillable_text must be boolean');
  if(policy.data_collection!==undefined && !['allow','deny'].includes(policy.data_collection))
    throw Error('data_collection must be allow or deny');
  if(body.top_p!==undefined && (!Number.isFinite(body.top_p)||body.top_p<0||body.top_p>1))throw Error('top_p must be a number from 0 to 1');
  if(body.temperature!==undefined && (!Number.isFinite(body.temperature)||body.temperature<0||body.temperature>2))throw Error('temperature must be a number from 0 to 2');
  const format=body.response_format;
  if(body.stop!=null){
    const stops=Array.isArray(body.stop)?body.stop:[body.stop];
    if(stops.length<1 || stops.length>4 || stops.some(s=>typeof s!=='string'||!s.length))
      throw Error('stop requires one to four non-empty strings');
  }
  if(format?.type==='json_schema'){
    const spec=format.json_schema;
    if(Object.keys(format).length!==2 || !spec || spec.strict!==true ||
      typeof spec.name!=='string' || !/^[A-Za-z0-9_-]{1,64}$/.test(spec.name) ||
      spec.schema?.type!=='object' || spec.schema.additionalProperties!==false ||
      Object.keys(spec).some(k=>!['name','description','schema','strict'].includes(k)) ||
      new TextEncoder().encode(JSON.stringify(spec)).length>2048)
      throw Error('response_format.json_schema requires a named strict object schema within 2048 UTF-8 bytes');
  }else if(format!==undefined && (!format||!['json_object','text'].includes(format.type)||Object.keys(format).length!==1))
    throw Error('Use response_format with type text or json_object');
  const required=policy.require_parameters?Object.keys(body).filter(key=>!envelope.has(key)&&key!=='stop'):[];
  if(body.temperature!==undefined)required.push('temperature');
  if(body.top_p!==undefined && !required.includes('top_p'))required.push('top_p');
  if(body.tools!=null || hasToolHistory(body.messages))required.push('tools');
  if(body.stop!=null)required.push('stop');
  if(format?.type==='json_schema')required.push('structured_outputs');
  if(format?.type==='json_object'&&!required.includes('response_format'))required.push('response_format');
  if((format?.type==='text'||format?.type==='json_schema')&&required.includes('response_format'))required.splice(required.indexOf('response_format'),1);
  if(policy.require_parameters && body.plugins!==undefined &&
     (!Array.isArray(body.plugins)||body.plugins.some(p=>p?.id!=='auto-router' && (p?.id!=='context-compression'||Object.keys(p).some(k=>!['id','enabled'].includes(k))))))
    throw Error('Unsupported required plugin');
  const known = new Set([...routes.values()].map(route=>route.provider));
  validateProviderLists(policy,known,['only','ignore','order']);
  if(policy.allow_fallbacks!==undefined && typeof policy.allow_fallbacks!=='boolean')throw Error('allow_fallbacks must be boolean');
  const ceiling=policy.max_price;
  if(ceiling!==undefined && (!ceiling || typeof ceiling!=='object' || Array.isArray(ceiling) ||
    !Object.keys(ceiling).length || Object.entries(ceiling).some(([field,value])=>
      !['prompt','completion','input_cache_read','request'].includes(field) || !Number.isFinite(value) || value<0)))
    throw Error('Use non-negative numeric token ceilings per million tokens or a request ceiling in USD per call');
  const imageInput=Array.isArray(body.messages) && body.messages.some(m=>Array.isArray(m?.content) && m.content.some(p=>p?.type==='image_url'));
  const plan=models.filter(id=>{
    if(freePool && routes.get(id).free!==true)return false;
    if(body.temperature>routes.get(id).maxTemperature)return false;
    if(routes.get(id).exclusiveSampling && body.temperature!==undefined && body.top_p!==undefined)return false;
    if(imageInput && !routes.get(id).imageInput)return false;
    if(!rule)return true;
    const slug=routes.get(id).provider+'/'+id;
    return (!rule.allowed_models || rule.allowed_models.some(p=>matches(p,slug))) &&
      !rule.excluded_models?.some(p=>matches(p,slug));
  }).map(id=>({...routes.get(id),id})).filter(r=>(!policy.only||policy.only.includes(r.provider)) && !policy.ignore?.includes(r.provider))
    .filter(route=>body.stream!==true || route.parameters?.includes('stream'))
    .filter(route=>policy.zdr!==true || route.zdr===true)
    .filter(route=>policy.allow_fallbacks!==false || !policy.order?.length || policy.order.includes(route.provider))
    .filter(route=>policy.enforce_distillable_text!==true || route.distillableText===true)
    .filter(route=>!levels || levels.includes(route.quantization??'unknown') || levels.includes(precisionFamily.get(route.quantization)))
    .filter(route=>policy.data_collection!=='deny' || route.dataCollection==='deny')
    .filter(route=>policy.region===undefined || route.processingRegion===policy.region)
    .filter(route=>required.every(parameter=>(route.parameters??chatParameters).includes(parameter)))
    .filter(route=>!ceiling || Object.entries(ceiling).every(([field,max])=>field==='request'
      ? route.requestPriceUsd<=max : publishedTokenRate(route.rateKey ?? route.provider,field)/1000<=max));
  if(!plan.length){
    if(freePool){
      if(decision)Object.assign(decision,{router:'channel/free',cost_tier:'free',candidates:[],max_provider_attempts:0,can_try_another_provider:false});
      return [];
    }
    throw Error('No eligible provider');
  }
  const permitted=plan.filter(route=>(allowedProviders===null || allowedProviders.includes(route.provider)) && permitsModel(workspacePolicy,route.id,route));
  // Keep unavailable candidates when none can serve so the gateway reports 503.
  const eligible=automatic && permitted.some(route=>route.key)
    ? permitted.filter(route=>route.key)
    : permitted;
  if(!eligible.length)return [];
  const grouped=sort!==undefined && !automatic && sort.partition!=='none';
  if(automatic || sort!==undefined)eligible.sort((a,b)=>routePrice(a.rateKey ?? a.provider)-routePrice(b.rateKey ?? b.provider));
  let estimatedCost;
  if(rule?.cost_tier==='low'){
    const inputEstimate=Math.max(1,Math.ceil(new TextEncoder().encode(JSON.stringify(body.messages??[])).length/4));
    const outputBudget=body.max_completion_tokens??body.max_tokens??256;
    estimatedCost=route=>inputEstimate*publishedTokenRate(route.rateKey ?? route.provider,'prompt')+outputBudget*publishedTokenRate(route.rateKey ?? route.provider,'completion');
    eligible.sort((a,b)=>estimatedCost(a)-estimatedCost(b));
    if(decision)Object.assign(decision,{cost_tier:'low',estimated_input_tokens:inputEstimate,output_token_budget:outputBudget});
  }
  if(policy.order){
    const rank=p=>policy.order.includes(p)?policy.order.indexOf(p):Infinity;
    eligible.sort((a,b)=>rank(a.provider)-rank(b.provider));
  }
  if(grouped)eligible.sort((a,b)=>models.indexOf(a.id)-models.indexOf(b.id));
  const selected=policy.allow_fallbacks===false && !policy.order?.length?eligible.slice(0,1):eligible;
  if(decision){
    decision.ordering=grouped?['model_order']:[];
    if(policy.order)decision.ordering.push('provider_preference');
    decision.ordering.push(automatic || sort!==undefined?'price':'request_order');
    decision.required_parameters=[...new Set(required)];
    decision.fallbacks_allowed=policy.allow_fallbacks!==false;
    decision.candidates=selected.filter(route=>route.key).map(route=>({model:route.id,provider:route.provider}));
    decision.max_provider_attempts=decision.candidates.length;
    decision.can_try_another_provider=new Set(decision.candidates.map(candidate=>candidate.provider)).size>1;
    if(automatic || sort!==undefined){
      decision.price_basis=rule?.cost_tier==='low'?'estimated_input_plus_requested_output_budget':'one_uncached_input_token_plus_one_output_token';
      decision.price_comparison=selected.filter(route=>route.key).map(route=>({
        model:route.id,provider:route.provider,
        ...(estimatedCost && {estimated_cost_usd_nano:estimatedCost(route)}),
        input_usd_nano_per_token:publishedTokenRate(route.rateKey ?? route.provider,'prompt'),
        output_usd_nano_per_token:publishedTokenRate(route.rateKey ?? route.provider,'completion')
      }));
    }
  }
  return selected;
}

export async function dispatch(plan,messages,maxTokens = 256,format,temperature,stop,settings,onChunk,topP){
  const stopSequences=stop==null?undefined:[].concat(stop);
  const attempts=[];
  for(const route of plan){
    const item={provider:route.provider,model:route.id};
    if(!route.key){attempts.push({...item,outcome:'unconfigured'});continue;}
    const started=performance.now();
    let emitted=false;
    const forward=onChunk && ((...args)=>{ emitted=true; return onChunk(...args); });
    try{
      const result=await route.query(messages,route.key,maxTokens,format,temperature,stopSequences,settings,forward,topP);
      attempts.push({...item,duration_ms:Math.round(performance.now()-started),outcome:'served'});
      return {result,attempts,provider:route.provider};
    }catch(error){
      if(emitted){
        attempts.push({...item,duration_ms:Math.round(performance.now()-started),outcome:'uncertain',reason:'stream_started',status:error.status??null});
        return {attempts,release:false};
      }
      const highDemand=route.provider==='google' && error.noClientCharge===true && error.routeReason==='model_high_demand';
      const canRetry=highDemand || (error.retryable===true && error.unbilled===true);
      attempts.push({...item,duration_ms:Math.round(performance.now()-started),outcome:canRetry?'unavailable':error.unbilled===true?'rejected':'uncertain',status:error.status??null,...(error.retryAfter!==undefined?{retry_after_seconds:error.retryAfter}:{}),...(error.routeReason?{reason:error.routeReason}:{})});
      if(!canRetry)return {attempts,release:error.unbilled===true};
    }
  }
  return {attempts,release:true};
}
import {validateProviderLists} from './provider-lists.mjs';

