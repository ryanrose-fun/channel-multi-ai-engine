import {embeddingModel,embeddingInputRate,embeddingLimits,embeddingRequest,queryEmbeddings} from './app/embeddings.mjs';
import {messagesRequest,messagesResult,messagesError} from './messages-api.mjs';
import {manageTopup,runTopups} from './auto-topups.mjs';
import {privacy} from './account-privacy.mjs';
import {accountWorkspaces} from './account-workspaces.mjs';
import {sessionToken,digest as sessionDigest} from './accounts.mjs';
import {hosting} from './hosting.mjs';
import {responseRequest,textResponse} from './responses.mjs';
import {toolLimits,toolSettings,toolHistory,hasToolHistory} from './client-tools.mjs';
import {tokenRates,publishedTokenRate} from './app/token-rates.mjs';
import {statementCsv,activityCsv} from './statement-csv.mjs';
import {clientKeys} from './client-keys.mjs';
import {delegatedKeys} from './delegated-keys.mjs';
import {batches} from './batches.mjs';
import {createExtraction} from './extractions.mjs';
import openapi from './rust-gateway/src/openapi.json' with {type:'json'};
import {broadcastDestinations} from './broadcasts.mjs';
import {scimUsers} from './organization-scim.mjs';
import {workspaceFiles} from './workspace-files.mjs';
import {privateEndpoints} from './private-endpoints.mjs';
import {executionArtifacts} from './execution-artifacts.mjs';
import {rankings} from './rankings.mjs';
import {manageProviderRule,manageKeyRule,workspacePolicy,manageWorkspacePolicy,permitsModel} from './provider-rule.mjs';
import {loadPreset,presetManagement} from './presets.mjs';
import {chatMessages,requestLimits} from './chat-messages.mjs';
import {manageRouting} from './workspace-routing.mjs';
import {chatParameters,selectRoutes,dispatch} from './routing.mjs';
import {registerDirectRoutes,directProviderNames} from './app/direct-routes.mjs';
import {geminiModel,queryGemini} from './app/gemini.mjs';
import {oauth} from './oauth.mjs';
import {anthropicVersion,claudeModel,queryClaude} from './app/anthropic.mjs';
import {auth,sessionOwner} from './accounts.mjs';
import {billing,reconcilePending} from './billing.mjs';
import { model, queryOpenAI } from './app/openai.mjs';
import {reconcileDroppedRequests,interruptedStatement} from './reconciliation.mjs';
import { reserve } from './ledger.mjs';
import {datetimeResult} from './app/datetime.mjs';

const jsonReply=(data,status=200,headers={})=>Response.json(data,{status,headers:{'Cache-Control':'no-store',...headers}});
function canonicalIP(ip){
  if(typeof ip!=='string')return null;
  if(ip.includes(':')&&/^[a-f0-9:.]+$/i.test(ip)){
    try{return new URL('http://['+ip+']/').hostname.slice(1,-1)}catch{return null}
  }
  return ip.split('.').length===4&&ip.split('.').every(x=>/^(0|[1-9][0-9]{0,2})$/.test(x)&&Number(x)<=255)?ip:null;
}
async function requestOwner(req,env){
  const key=req.headers.get('authorization')?.match(/^Bearer (ch_[a-f0-9]{64})$/)?.[1];
  let owner,keyDigest;
  if(key){
    const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(key));
    keyDigest=Array.from(new Uint8Array(hash),v=>v.toString(16).padStart(2,'0')).join('');
    owner=await env.DB.prepare('SELECT agency,client,expires_at FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())').bind(keyDigest).first();
    if(owner){
      const rule=await env.DB.prepare('SELECT addresses FROM workspace_ip_rules WHERE agency=?').bind(owner.agency).first();
      if(rule&&!JSON.parse(rule.addresses).includes(canonicalIP(req.headers.get('CF-Connecting-IP'))))owner=null;
      if(owner)await env.DB.prepare('UPDATE channel_keys SET last_seen=unixepoch() WHERE digest=? AND (last_seen IS NULL OR last_seen<unixepoch()-3600)').bind(keyDigest).run();
    }
  }else if(!req.headers.has('Authorization')){
    owner=await sessionOwner(req,env);
    if(owner){
      const selected=await env.DB.prepare('SELECT w.agency FROM workspace_selection s JOIN account_workspaces w ON w.agency=s.agency WHERE s.session=? AND w.account=?').bind(await sessionDigest(sessionToken(req)),owner.agency).first();
      if(selected)owner.agency=selected.agency;
    }
  }
  return {key,keyDigest,owner};
}
export default {async scheduled(_event,env){await Promise.all([runTopups(env),reconcilePending(env),reconcileDroppedRequests(env.DB)]);},fetch:async function gatewayFetch(req,env,ctx){
  const path=new URL(req.url).pathname;
  const messagesRoute=path==='/v1/messages'||path==='/v1/messages/preview';
  const reply=(data,status=200,headers={})=>{
    const requestId=data?.channel?.request ?? (data?.billing_status && data.request);
    const receiptHeaders=requestId?{'X-Channel-Request-Id':requestId}:{};
    if(messagesRoute && requestId)receiptHeaders['request-id']=requestId;
    return jsonReply(messagesRoute?messagesError(data,status):data,status,{...headers,...receiptHeaders});
  };
  if(path==='/v1/openapi.json')return req.method==='GET'?jsonReply(openapi):reply({error:'Use GET'},405,{Allow:'GET'});
  if(messagesRoute && !req.headers.has('Authorization') && req.headers.has('x-api-key')){
    const headers=new Headers(req.headers);
    headers.set('Authorization','Bearer '+headers.get('x-api-key'));
    req=new Request(req,{headers});
  }
  if(['POST','PATCH','DELETE'].includes(req.method) && req.headers.has('Origin') && req.headers.get('Origin')!==new URL(req.url).origin)return reply({error:'Invalid origin'},403);
  if(path==='/v1/account/privacy')return privacy(req,env);
  if(path==='/v1/account/workspaces')return accountWorkspaces(req,env);
  const workspaceItem=path.match(/^\/v1\/account\/workspaces\/([^/]+)$/);
  if(workspaceItem)return accountWorkspaces(req,env,workspaceItem[1]);
  if(path==='/v1/hosting'||path.startsWith('/v1/hosting/')){
    const {owner}=await requestOwner(req,env);
    if(!owner||owner.client!==null)return reply({error:'Sign in to your workspace'},owner?403:401);
    return hosting(req,env,owner.agency,path);
  }
  if(path==='/auth/providers'||path.startsWith('/auth/oauth/'))return oauth(req,env);
  if(path.startsWith('/auth/'))return auth(req,env,path);
  const routes=new Map([
    [model,{provider:"openai",requestPriceUsd:0,imageInput:true,query:queryOpenAI,parameters:[...chatParameters,'stream','stream_options','tools','tool_choice','parallel_tool_calls','response_format','structured_outputs'],key:env.OPENAI_API_KEY,hold:10000}],
    [claudeModel,{provider:"anthropic",requestPriceUsd:0,imageInput:true,query:queryClaude,exclusiveSampling:true,maxTemperature:1,parameters:[...chatParameters,'stream','stream_options','tools','tool_choice','parallel_tool_calls','stop','temperature','top_p','structured_outputs'],key:env.ANTHROPIC_API_KEY,hold:15000}],
    [geminiModel,{provider:"google",requestPriceUsd:0,imageInput:true,query:queryGemini,parameters:[...chatParameters,'stream','stream_options','stop','temperature','top_p','response_format','structured_outputs'],key:env.GEMINI_API_KEY,hold:10000}]
  ]);
  registerDirectRoutes(routes,env);
  const flashLite35 = 'gemini-3.5-flash-lite';
  if(env.GEMINI_FLASH_LITE_35_ENABLED === "true") routes.set(flashLite35, {...routes.get(geminiModel), rateKey:flashLite35, query:(...args)=>queryGemini(...args,flashLite35)});
  const embeddingEntry={
      limits:embeddingLimits,
      id:'openai/'+embeddingModel,owned_by:'openai',name:'Text Embedding 3 Small',
      pricing:{prompt:(embeddingInputRate/1e9).toFixed(9),completion:'0',request:'0'},
      architecture:{input_modalities:['text'],output_modalities:['embeddings']},
      supported_parameters:['dimensions','encoding_format'],endpoints:['/v1/embeddings']
    };
  const embeddingList=path==='/v1/embeddings/models';
  if(path==='/v1/tools'||path.startsWith('/v1/tools/')){
    if(req.method!=='GET')return reply({error:'Use GET'},405,{Allow:'GET'});
    const clock={
      slug:'datetime',type:'openrouter:datetime',name:'Datetime',
      description:'Read the current date and time in UTC or an IANA timezone.',
      parameters:{type:'object',properties:{timezone:{type:'string',default:'UTC'}},additionalProperties:false},
      endpoints:['/v1/chat/completions','/v1/responses','/v1/messages'],
      streaming:false,standalone_only:true
    };
    if(path==='/v1/tools')return reply({data:[clock]});
    if(path==='/v1/tools/datetime')return reply({data:clock});
    return reply({error:'Unknown hosted tool'},404);
  }
  if(path==='/v1/routers'||path==='/v1/routers/user'){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    let policy=null;
    if(path==='/v1/routers/user'){
      const {owner}=await requestOwner(req,env);
      if(!owner)return reply({error:'Workspace or client credentials required'},401);
      policy=await workspacePolicy(env.DB,owner.agency);
    }
    const candidates=selectRoutes({model:'channel/auto'},routes,null,undefined,policy).filter(route=>route.key);
    return reply({data:[{id:'channel/auto',strategy:'price',supported_cost_tiers:['low'],available:candidates.length>0,models:candidates.map(route=>route.id)}]});
  }
  if(path==='/v1/providers'||path==='/v1/providers/user'){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    let policy=null;
    if(path.endsWith('/user')){
      const {owner}=await requestOwner(req,env);
      if(!owner)return reply({error:'Workspace or client credentials required'},401);
      policy=await workspacePolicy(env.DB,owner.agency);
    }
    const names={...directProviderNames,openai:'OpenAI',anthropic:'Anthropic',google:'Google'};
    const providers=new Map();
    function addModel(provider,field,id){
      if(!providers.has(provider))providers.set(provider,{slug:provider,name:names[provider],models:[],embedding_models:[]});
      providers.get(provider)[field].push(id);
    }
    for(const [id,route] of routes){
      if(route.key && permitsModel(policy,id,route))addModel(route.provider,'models',id);
    }
    if(env.OPENAI_API_KEY && permitsModel(policy,embeddingModel,{provider:'openai'}))
      addModel('openai','embedding_models',embeddingModel);
    return reply({data:[...providers.values()]});
  }
  if(path==='/v1/endpoints/zdr'){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const data=[...routes].filter(([,route])=>route.key && route.zdr===true)
      .map(([id,route])=>({model_id:id,provider_name:route.provider}));
    return reply({data});
  }
  const singleModel=path.startsWith('/v1/model/');
  if(embeddingList||singleModel||path==='/v1/models'||path.startsWith('/v1/models/')){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const scoped=path==='/v1/models/user';
    let workspaceRules=null;
    if(scoped){
      const {owner}=await requestOwner(req,env);
      if(!owner)return reply({error:'Workspace or client credentials required'},401);
      workspaceRules=await workspacePolicy(env.DB,owner.agency);
    }
    const available=[...routes].filter(([id,route])=>route.key && permitsModel(workspaceRules,id,route)).map(([id,route])=>{
      const inputs=route.imageInput?['text','image']:['text'];
      const outputs=['text'];
      return {
      ...(route.processingRegion && {processing_regions:[route.processingRegion]}),
      id,qualified_id:route.provider+'/'+id,object:'model',owned_by:route.provider,input_modalities:inputs,output_modalities:outputs,
      architecture:{modality:inputs.join('+')+'->'+outputs.join('+'),input_modalities:inputs,output_modalities:outputs},
      pricing:{request:String(route.requestPriceUsd),prompt:(tokenRates[route.rateKey ?? route.provider].prompt/1e9).toFixed(9),completion:(tokenRates[route.rateKey ?? route.provider].completion/1e9).toFixed(9),
        ...(publishedTokenRate(route.rateKey ?? route.provider,'input_cache_read') === undefined ? {} : {input_cache_read:(tokenRates[route.rateKey ?? route.provider].cached/1e9).toFixed(9)})},
      anthropic_version:anthropicVersion,
      supported_hosted_tools:route.parameters?.includes('tools')?['openrouter:datetime']:[],
      ...(route.exclusiveSampling && {mutually_exclusive_parameters:[['temperature','top_p']]}),
      limits:requestLimits,...(route.parameters?.includes('tools')?{tool_limits:toolLimits}:{}),endpoints:['/v1/chat/completions','/v1/responses','/v1/messages'],supported_parameters:route.parameters??chatParameters
      };
    });
    const countOnly=path==='/v1/models/count';
    if(env.OPENAI_API_KEY && permitsModel(workspaceRules,embeddingModel,{provider:'openai'}))
      available.push({...embeddingEntry,id:embeddingModel,qualified_id:embeddingEntry.id,object:'model',
        input_modalities:embeddingEntry.architecture.input_modalities,output_modalities:embeddingEntry.architecture.output_modalities});
    if(embeddingList||path==='/v1/models'||scoped||countOnly){
      const params=new URL(req.url).searchParams;
      if(params.has('strict')){
        const strict=params.getAll('strict');
        if(strict.length!==1 || !['true','false'].includes(strict[0]))
          return reply({error:'Use one strict value: true or false'},400);
        if(strict[0]==='true'){
          const supported=new Set(['strict','min_content_bytes','min_completion_tokens','output_modalities','provider','providers','model_authors','q','zdr','enforce_distillable_text','data_collection','region','min_price','max_price','min_output_price','max_cached_input_price','max_output_price','input_modalities','endpoints','supported_parameters','supported_hosted_tools','response_format','sort','limit','offset']);
          for(const name of params.keys())if(!supported.has(name))return reply({error:'Unknown model filter: '+name},400);
          for(const name of ['q','sort'])if(params.getAll(name).length>1)
            return reply({error:'Supply only one '+name+' value in strict mode'},400);
        }
      }
      const values=name=>params.getAll(name).flatMap(value=>value.split(',').map(item=>item.trim()));
      const modalities=params.has('output_modalities')?values('output_modalities'):[embeddingList?'embeddings':params.has('endpoints')?'all':'text'];
      const providers=[...values('provider'),...values('providers')].map(value=>value.toLowerCase());
      const authors=values('model_authors').map(value=>value.toLowerCase());
      const search=params.get('q')?.trim().toLowerCase();
      const retention=params.getAll('zdr');
      const distillation=params.getAll('enforce_distillable_text');
      if(distillation.length>1 || (distillation.length && !['true','false'].includes(distillation[0])))
        return reply({error:'Use one enforce_distillable_text value: true or false'},400);
      const collection=params.getAll('data_collection');
      if(collection.length>1 || (collection.length && !['allow','deny'].includes(collection[0])))
        return reply({error:'Choose one data_collection value: allow or deny'},400);
      const regions=params.getAll('region');
      if(regions.length && (regions.length!==1 || !['uk','eu','us'].includes(regions[0])))
        return reply({error:'Choose one processing region: uk, eu or us'},400);
      if(retention.length && (retention.length!==1 || retention[0]!=='true'))
        return reply({error:'Use zdr=true or omit the filter'},400);
      const priceBounds={min_price:0,max_price:Infinity,min_output_price:0,max_output_price:Infinity,max_cached_input_price:Infinity};
      for(const field of Object.keys(priceBounds)){
        if(!params.has(field))continue;
        const raw=params.get(field).trim();
        if(params.getAll(field).length!==1 || !/^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(raw) || !Number.isFinite(Number(raw)))
          return reply({error:field+' requires one non-negative price in USD per million tokens'},400);
        priceBounds[field]=Number(raw);
      }
      if(priceBounds.min_price>priceBounds.max_price)return reply({error:'min_price exceeds max_price'},400);
      if(priceBounds.min_output_price>priceBounds.max_output_price)return reply({error:'min_output_price exceeds max_output_price'},400);
      const minimumLimits = {};
      for (const [filter, limit] of Object.entries({min_content_bytes:'max_content_bytes', min_completion_tokens:'max_completion_tokens'})) {
        if (!params.has(filter)) continue;
        const entries = params.getAll(filter);
        const value = Number(entries[0]);
        if (entries.length !== 1 || !/^\d+$/.test(entries[0]) || !Number.isSafeInteger(value))
          return reply({error:'Use one non-negative integer for '+filter},400);
        minimumLimits[limit] = value;
      }
      const inputs=values('input_modalities');
      const endpoints=values('endpoints');
      const responsesOnly=endpoints.length===1 && endpoints[0]==='/v1/responses';
      const parameters=values('supported_parameters').map(parameter=>{
        if(responsesOnly && parameter==='max_output_tokens')return 'max_tokens';
        if(endpoints.length===1 && endpoints[0]==='/v1/messages' && parameter==='stop_sequences')return 'stop';
        return parameter;
      });
      const formats=values('response_format');
      const messagesCompatible = !endpoints.includes('/v1/messages') || (
        parameters.every(parameter => ['max_tokens','temperature','top_p','stop','tools','tool_choice','parallel_tool_calls'].includes(parameter)) &&
        formats.every(format => format === 'text')
      );
      const formatCapability={text:null,json_object:'response_format',json_schema:'structured_outputs'};
      const hostedTools=values('supported_hosted_tools');
      const combinedSampling=parameters.includes('temperature') && parameters.includes('top_p');
      if(formats.some(format=>!Object.hasOwn(formatCapability,format)))
        return reply({error:'Use response_format=text, json_object or json_schema'},400);
      const data=available.filter(entry=>
        (!embeddingList || entry.id===embeddingModel) &&
        Object.entries(minimumLimits).every(([limit,value])=>entry.limits?.[limit]>=value) &&
        (!regions.length || entry.processing_regions?.includes(regions[0])) &&
        (!retention.length || routes.get(entry.id)?.zdr===true) &&
        (distillation[0]!=='true' || routes.get(entry.id)?.distillableText===true) &&
        (collection[0]!=='deny' || routes.get(entry.id)?.dataCollection==='deny') &&
        (!params.has('max_cached_input_price') || Number(entry.pricing.input_cache_read)*1e6<=priceBounds.max_cached_input_price) &&
        Number(entry.pricing.prompt)*1e6>=priceBounds.min_price &&
        Number(entry.pricing.prompt)*1e6<=priceBounds.max_price &&
        Number(entry.pricing.completion)*1e6>=priceBounds.min_output_price &&
        Number(entry.pricing.completion)*1e6<=priceBounds.max_output_price &&
        (!search || entry.qualified_id.toLowerCase().includes(search)) &&
        (!providers.length || providers.includes(entry.owned_by)) &&
        (!authors.length || authors.includes(entry.qualified_id.split('/')[0])) &&
        inputs.every(value=>value==='all'||entry.input_modalities.includes(value)) &&
        (modalities.includes('all')||modalities.some(value=>entry.output_modalities.includes(value))) &&
        hostedTools.every(tool=>entry.supported_hosted_tools?.includes(tool)) &&
        !(hostedTools.length && parameters.some(value=>value==='stream'||value==='stream_options')) &&
        parameters.every(value=>entry.supported_parameters.includes(value)) &&
        (!combinedSampling || !routes.get(entry.id)?.exclusiveSampling) &&
        formats.every(format=>format=== 'text' ? entry.output_modalities.includes('text') : entry.supported_parameters.includes(formatCapability[format])) &&
        !(parameters.some(p=>['stream','stream_options','stop'].includes(p)) && endpoints.includes('/v1/responses')) &&
        messagesCompatible && endpoints.every(value=>entry.endpoints.includes(value))
      );
      const sort=params.get('sort');
      if(sort!==null){
        if(!['pricing-low-to-high','pricing-high-to-low'].includes(sort))return reply({error:'Unsupported model sort'},400);
        const direction=sort==='pricing-low-to-high'?1:-1;

        const price=entry=>Number(entry.pricing.prompt)+Number(entry.pricing.completion);
        data.sort((a,b)=>direction*(price(a)-price(b))||a.id.localeCompare(b.id));
      }
      const listReply=rows=>embeddingList?reply({data:rows.map(()=>embeddingEntry)}):reply({object:'list',data:rows});
      if(!params.has('limit')&&!params.has('offset'))
        return countOnly?reply({data:{count:data.length}}):listReply(data);
      const page={offset:0,limit:500};
      for(const field of Object.keys(page)){
        if(!params.has(field))continue;
        const raw=params.get(field);
        const value=Number(raw);
        if(params.getAll(field).length!==1 || !/^\d+$/.test(raw) || !Number.isSafeInteger(value) ||
           (field==='limit' && (value<1 || value>1000)))return reply({error:'Use one non-negative integer offset and a limit from 1 to 1000'},400);
        page[field]=value;
      }
      if(countOnly)return reply({data:{count:data.length}});
      return listReply(data.slice(page.offset,page.offset+page.limit));
    }
    const listEndpoints=path.endsWith('/endpoints');
    if(singleModel){
      const slug=path.slice('/v1/model/'.length).replace(/%2f/gi,'/');
      const entry=available.find(model=>model.qualified_id===slug);
      return entry?reply({data:{...entry,id:slug,links:{details:'/v1/models/'+slug+'/endpoints'}}}):reply({error:'Unknown model'},404);
    }
    // SDKs may encode the slash inside a provider-qualified model identifier.
    const modelPath=(listEndpoints?path.slice(0,-'/endpoints'.length):path).replace(/%2f/gi,'/');
    const selected=available.find(entry=>modelPath==='/v1/models/'+entry.id || modelPath==='/v1/models/'+entry.qualified_id);
    if(selected && listEndpoints){
      const endpoint={provider_name:selected.owned_by,model_name:selected.id,
        quantization:routes.get(selected.id)?.quantization??'unknown',
        limits:selected.limits,...(selected.tool_limits?{tool_limits:selected.tool_limits}:{}),supported_parameters:selected.supported_parameters,pricing:selected.pricing};
      return reply({data:{id:selected.id,endpoints:[endpoint]}});
    }
    return selected?reply(selected):reply({error:'Unknown model'},404);
  }
  const keyManagement=path==='/v1/keys'||path.startsWith('/v1/keys/');
  if(!keyManagement&&!['/v1/auto-topup','/v1/logs','/v1/transactions','/v1/security/ips','/v1/checkout','/v1/embeddings/preview','/v1/embeddings','/v1/messages','/v1/responses','/v1/chat/completions','/v1/statement','/v1/clients','/v1/activity','/v1/key','/v1/generation','/v1/credits','/v1/presets','/v1/routing/preview','/v1/messages/preview','/v1/responses/preview','/v1/guardrails/providers','/v1/guardrails/workspace','/v1/routing/settings','/v1/support','/v1/workspace/external-users','/v1/auth/keys','/v1/auth/keys/exchange','/v1/batches','/v1/files','/v1/private-endpoints','/v1/containers','/v1/rankings','/v1/extractions','/v1/broadcasts/destinations','/scim/v2/Users'].includes(path)&&!path.startsWith('/v1/workspace/external-users/')&&!path.startsWith('/v1/presets/')&&!path.startsWith('/v1/guardrails/keys/')&&!path.startsWith('/v1/batches/')&&!path.startsWith('/v1/files/')&&!path.startsWith('/v1/private-endpoints/')&&!path.startsWith('/v1/containers/')&&!path.startsWith('/v1/broadcasts/destinations/')&&!path.startsWith('/scim/v2/Users/'))return reply({error:'Unknown endpoint'},404);
  const {key,keyDigest,owner}=await requestOwner(req,env);
  if(!owner)return reply({error:'Invalid client key'},401);
  if(path==='/scim/v2/Users'||path.startsWith('/scim/v2/Users/'))
    return owner.client===null?scimUsers(req,env.DB,owner.agency,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/checkout')return billing(req,env,owner);
  const {agency,client}=owner;
  if(path==='/v1/rankings')return rankings(req,env.DB,reply);
  if(path==='/v1/broadcasts/destinations'||path.startsWith('/v1/broadcasts/destinations/'))return client===null?broadcastDestinations(req,env.DB,agency,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/extractions')return client===null?reply({error:'Use a client key for billed extraction requests'},403):createExtraction(req,reply,payload=>gatewayFetch(new Request(new URL('/v1/chat/completions',req.url),{method:'POST',headers:req.headers,body:JSON.stringify(payload)}),env,ctx));
  if(path==='/v1/batches'||path.startsWith('/v1/batches/'))return batches(req,env.DB,agency,client,reply);
  if(path==='/v1/files'||path.startsWith('/v1/files/'))return workspaceFiles(req,env.DB,agency,client,reply);
  if(path==='/v1/private-endpoints'||path.startsWith('/v1/private-endpoints/'))return privateEndpoints(req,env.DB,agency,client,reply);
  if(path==='/v1/containers'||path.startsWith('/v1/containers/'))return executionArtifacts(req,env.DB,agency,client,reply);
  if(path==='/v1/auth/keys'||path==='/v1/auth/keys/exchange')
    return client===null?delegatedKeys(req,env.DB,agency,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/workspace/external-users'||path.startsWith('/v1/workspace/external-users/')){
    if(client!==null)return reply({error:'Workspace access required'},403);
    const prefix='/v1/workspace/external-users';
    if(path===prefix){
      if(req.method==='GET'){
        const {results}=await env.DB.prepare('SELECT id,external_id,name,created_at FROM workspace_external_users WHERE agency=? ORDER BY created_at,id').bind(agency).all();
        return reply({data:results});
      }
      if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
      const body=await req.json().catch(()=>null),externalId=typeof body?.external_id==='string'?body.external_id.trim():'',name=typeof body?.name==='string'?body.name.trim():'';
      if(!externalId||externalId.length>200||!name||name.length>80)return reply({error:'Supply an external_id (1 to 200 characters) and name (1 to 80 characters)'},400);
      const id=crypto.randomUUID();
      try{await env.DB.prepare('INSERT INTO workspace_external_users(id,agency,external_id,name) VALUES(?,?,?,?)').bind(id,agency,externalId,name).run();}
      catch(e){if(String(e).includes('UNIQUE constraint'))return reply({error:'External user already exists in this workspace'},409);throw e;}
      return reply({id,external_id:externalId,name},201);
    }
    const id=path.slice(prefix.length+1);
    if(!id||id.includes('/'))return reply({error:'Unknown external user'},404);
    if(req.method==='GET'){
      const record=await env.DB.prepare('SELECT id,external_id,name,created_at FROM workspace_external_users WHERE agency=? AND id=?').bind(agency,id).first();
      return record?reply({data:record}):reply({error:'Unknown external user'},404);
    }
    if(req.method==='PATCH'){
      const body=await req.json().catch(()=>null),name=typeof body?.name==='string'?body.name.trim():'';
      if(!name||name.length>80||Object.keys(body??{}).some(field=>field!=='name'))return reply({error:'Supply a name up to 80 characters'},400);
      const change=await env.DB.prepare('UPDATE workspace_external_users SET name=? WHERE agency=? AND id=?').bind(name,agency,id).run();
      return change.meta.changes?reply({id,name}):reply({error:'Unknown external user'},404);
    }
    if(req.method==='DELETE'){
      const change=await env.DB.prepare('DELETE FROM workspace_external_users WHERE agency=? AND id=?').bind(agency,id).run();
      return change.meta.changes?reply({id,deleted:true}):reply({error:'Unknown external user'},404);
    }
    return reply({error:'Use GET, PATCH or DELETE'},405);
  }
  if(path==='/v1/auto-topup')return client===null?manageTopup(req,env,agency):reply({error:'Workspace access required'},403);
  if(path==='/v1/logs'){
    if(client!==null)return reply({error:'Workspace access required'},403);
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const params=new URL(req.url).searchParams;
    const selectedClient=params.get('client');
    const days=params.get('days')??'1';
    if(!['1','7','30','90'].includes(days))return reply({error:'Unsupported date range'},400);
    const limit=Number(params.get('limit')??500);
    if(!Number.isInteger(limit)||limit<1||limit>500)return reply({error:'Use a page size from 1 to 500'},400);
    const cursor=params.get('cursor');
    let before=null;
    if(cursor!==null){
      before=await env.DB.prepare('SELECT recorded_at FROM reservations WHERE agency=? AND request=? AND (?3 IS NULL OR client=?3)').bind(agency,cursor,selectedClient).first();
      if(!before)return reply({error:'Invalid log cursor'},400);
    }
    const {results}=await env.DB.prepare(`SELECT r.request,r.recorded_at,r.client,u.model,a.title app,
      u.input_tokens,u.output_tokens,s.actual,
      CASE WHEN s.request IS NULL THEN 'Pending' WHEN u.request IS NULL THEN 'Released' ELSE 'Settled' END status
      FROM reservations r LEFT JOIN settlements s USING(request) LEFT JOIN openai_usage u USING(request)
      LEFT JOIN request_apps a USING(request) WHERE r.agency=? AND r.recorded_at>=datetime('now',?)
      AND (?3 IS NULL OR r.client=?3)
      AND (?4 IS NULL OR (r.recorded_at,r.request)<(?4,?5))
      ORDER BY r.recorded_at DESC,r.request DESC LIMIT ?6`).bind(agency,'-'+days+' days',selectedClient,before?.recorded_at??null,cursor,limit+1).all();
    const logs=results.slice(0,limit);
    return reply({logs,next_cursor:results.length>limit?logs.at(-1).request:null});
  }
  if(path==='/v1/transactions'){
    if(client!==null)return reply({error:'Workspace access required'},403);
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const {results}=await env.DB.prepare('SELECT recorded_at,credit_pence,fee_pence,paid_pence FROM topups WHERE agency=? ORDER BY recorded_at DESC LIMIT 100').bind(agency).all();
    return reply({transactions:results});
  }
  if(path==='/v1/security/ips'){
    if(client!==null)return reply({error:'Workspace access required'},403);
    if(req.method==='GET'){
      const row=await env.DB.prepare('SELECT addresses FROM workspace_ip_rules WHERE agency=?').bind(agency).first();
      return reply({addresses:JSON.parse(row?.addresses??'[]')});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const ips=(await req.json().catch(()=>null))?.addresses;
    if(!Array.isArray(ips)||ips.length>100||ips.some(ip=>!canonicalIP(ip)))return reply({error:'Enter individual IPv4 or IPv6 addresses'},400);
    if(ips.length)await env.DB.prepare('INSERT OR REPLACE INTO workspace_ip_rules VALUES(?,?)').bind(agency,JSON.stringify([...new Set(ips.map(canonicalIP))])).run();
    else await env.DB.prepare('DELETE FROM workspace_ip_rules WHERE agency=?').bind(agency).run();
    return reply({ok:true});
  }
  if(path==='/v1/key'){
    if(!key)return reply({error:'Use a bearer key to inspect its scope'},401);
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    return reply({data:{client,scope:client===null?'workspace':'client',is_management_key:client===null,expires_at:owner.expires_at==null?null:new Date(owner.expires_at*1000).toISOString()}});
  }
  if(path==='/v1/routing/settings')return client===null?manageRouting(req,env.DB,agency,routes,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/guardrails/workspace')return client===null?manageWorkspacePolicy(req,env.DB,agency,routes,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/guardrails/providers')return client===null?manageProviderRule(req,env.DB,agency,routes,reply):reply({error:'Workspace access required'},403);
  const keyGuard=path.match(/^\/v1\/guardrails\/keys\/([^/]+)$/);
  if(keyGuard)return client===null?manageKeyRule(req,env.DB,agency,keyGuard[1],routes,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/presets'||path.startsWith('/v1/presets/'))return client===null?presetManagement(req,env.DB,agency,routes,reply):reply({error:'Workspace access required'},403);
  if(keyManagement)return client===null?clientKeys(req,env.DB,agency,reply):reply({error:'Workspace access required'},403);
  if(path==='/v1/generation'){
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const id=new URL(req.url).searchParams.get('id');
    if(!id)return reply({error:'Supply a Channel request ID or completion ID'},400);
    const receipt=await env.DB.prepare(`SELECT r.request AS id,r.client,app.title AS app_title,r.recorded_at,s.recorded_at AS settled_at,u.provider_id,u.model,
      u.input_tokens,u.cached_tokens,u.output_tokens,u.usd_nano,u.fx_date,u.gbp_per_usd,e.eur_per_usd,e.micro_eur,s.actual AS micro_gbp,
      CASE WHEN s.request IS NULL THEN 'pending' WHEN u.request IS NULL THEN 'released' ELSE 'settled' END AS status,
      CASE WHEN s.request IS NULL THEN r.maximum ELSE 0 END AS held_micro_gbp,CASE WHEN json_extract(d.attempts,'$[#-1].outcome')='served' THEN json_extract(d.attempts,'$[#-1].provider') END AS serving_provider,d.attempts
      FROM reservations r LEFT JOIN settlements s USING(request) LEFT JOIN openai_usage u USING(request)
      LEFT JOIN request_apps app USING(request) LEFT JOIN request_eur_fx e USING(request) LEFT JOIN routing_decisions d USING(request)
      WHERE r.request IN (?, (SELECT request FROM openai_usage WHERE provider_id=? ORDER BY rowid DESC LIMIT 1)) AND r.agency=? AND (? IS NULL OR r.client=?) ORDER BY (r.request=?) DESC LIMIT 1`).bind(id,id,agency,client,client,id).first();
    if(!receipt)return reply({error:'Unknown request'},404);
    return reply({data:{...receipt,attempts:JSON.parse(receipt.attempts??'null')}});
  }
  if(path==='/v1/credits'){
    if(client!==null)return reply({error:'Workspace access required'},403);
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const wallet=await env.DB.prepare(`SELECT available AS available_micro_gbp, held AS held_micro_gbp, COALESCE((SELECT amount_micro_gbp FROM trial_grants WHERE agency=w.agency),0) AS trial_granted_micro_gbp,
      (SELECT COALESCE(SUM(s.actual),0) FROM reservations r JOIN settlements s USING(request)
       WHERE r.agency=w.agency) AS settled_usage_micro_gbp
      FROM wallets w WHERE agency=?`).bind(agency).first();
    return reply({currency:'GBP',...wallet});
  }
  if(path==='/v1/support'){
    if(client!==null)return reply({error:'Workspace access required'},403);
    if(req.method==='GET'){
      const id=new URL(req.url).searchParams.get('id');
      if(id!==null){
        const ticket=await env.DB.prepare('SELECT id,message,created_at FROM support_tickets WHERE agency=? AND id=?').bind(agency,id).first();
        return ticket?reply({ticket}):reply({error:'Unknown ticket'},404);
      }
      const {results}=await env.DB.prepare('SELECT id,created_at FROM support_tickets WHERE agency=? ORDER BY created_at DESC,id DESC LIMIT 100').bind(agency).all();
      return reply({tickets:results});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const body=await req.json().catch(()=>null);
    const message=typeof body?.message==='string'?body.message.trim():'';
    if(!message||message.length>2000)return reply({error:'Enter up to 2,000 characters.'},400);
    const id=crypto.randomUUID();
    await env.DB.prepare('INSERT INTO support_tickets(id,agency,message) VALUES(?,?,?)').bind(id,agency,message).run();
    return reply({id},201);
  }
  if(path==='/v1/activity'){
    if(client!==null)return reply({error:'Agency access required'},403);
    if(req.method!=='GET')return reply({error:'Use GET'},405);
    const params=new URL(req.url).searchParams;
    const month=params.get('month');
    if(month!==null && (params.getAll('month').length!==1 || !/^\d{4}-(0[1-9]|1[0-2])$/.test(month) || params.has('days')))
      return reply({error:'Supply one UTC month in YYYY-MM format without days'},400);
    const days=params.get('days')??'30';
    if(!['1','7','30','90','365'].includes(days))return reply({error:'Unsupported date range'},400);
    const grouping=params.get('group_by')??'model';
    const format=params.get('format')??'json';
    if(!['json','csv'].includes(format)||params.getAll('format').length>1)return reply({error:'Choose one activity format: json or csv'},400);
    const groups={
      client:[],
      model:['u.model','model',''],
      app:['app.title','app_title','LEFT JOIN request_apps app USING(request)'],
      provider:["CASE WHEN json_extract(d.attempts,'$[#-1].outcome')='served' THEN json_extract(d.attempts,'$[#-1].provider') END",'serving_provider','LEFT JOIN routing_decisions d USING(request)']
    };
    if(!Object.hasOwn(groups,grouping))return reply({error:'Choose model, app, provider or client for group_by'},400);
    const [dimension,column,join='']=groups[grouping];
    const projection=dimension?`,${dimension} AS ${column}`:'';
    const breakdown=dimension?`,${dimension}`:'';
    const selectedClient=params.get('client');
    const clientClause=selectedClient===null?'':' AND r.client=?';
    const scope=selectedClient===null?[agency]:[agency,selectedClient];
    const period=month===null?"s.recorded_at>=datetime('now',?)":"substr(s.recorded_at,1,7)=?";
    const [usage,wallet,history]=await env.DB.batch([
      env.DB.prepare(`SELECT substr(s.recorded_at,1,10) day,r.client${projection},count(*) requests,
        sum(s.actual) spend,sum(u.usd_nano) usd_nano,
        CASE WHEN count(e.micro_eur)=count(*) THEN sum(e.micro_eur) END micro_eur,
        sum(u.input_tokens) input,sum(u.output_tokens) output,sum(u.cached_tokens) cached
        FROM reservations r JOIN settlements s USING(request) JOIN openai_usage u USING(request)
        LEFT JOIN request_eur_fx e USING(request)
        ${join} WHERE r.agency=?${clientClause} AND ${period} GROUP BY day,r.client${breakdown} ORDER BY day DESC,r.client${breakdown}`).bind(...scope,month??'-'+days+' days'),
      env.DB.prepare('SELECT available,held FROM wallets WHERE agency=?').bind(agency),
      env.DB.prepare(`SELECT EXISTS(SELECT 1 FROM reservations r JOIN openai_usage u USING(request) WHERE r.agency=?${clientClause}) started`).bind(...scope)
    ]);
    if(format==='csv')return activityCsv(usage.results,column,month??days+'-days');
    return reply({...(month===null?{days:Number(days)}:{month}),group_by:grouping,usage:usage.results,wallet:wallet.results[0],started:!!history.results[0].started});
  }
  if(path==='/v1/clients'){
    if(client!==null)return reply({error:'Agency access required'},403);
    if(req.method==='GET'){
      const {results}=await env.DB.prepare('SELECT client FROM clients WHERE agency=? ORDER BY client').bind(agency).all();
      return reply({clients:results.map(row=>row.client)});
    }
    if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
    const input=await req.json().catch(()=>null);
    const name=typeof input?.name==='string'?input.name.trim():'';
    if(!name||name.length>80)return reply({error:'Enter a client name of 1–80 characters'},400);
    const raw='ch_'+Array.from(crypto.getRandomValues(new Uint8Array(32)),b=>b.toString(16).padStart(2,'0')).join('');
    const bytes=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(raw));
    const hash=Array.from(new Uint8Array(bytes),b=>b.toString(16).padStart(2,'0')).join('');
    try{await env.DB.batch([
      env.DB.prepare('INSERT INTO clients(agency,client) VALUES(?,?)').bind(agency,name),
      env.DB.prepare('INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)').bind(hash,agency,name)])}
    catch(e){if(String(e).includes('UNIQUE constraint'))return reply({error:'Client name already exists'},409);throw e;}
    return reply({client:name,key:raw},201);
  }
  if(path==='/v1/statement' && req.method==='GET'){
    const selected=client??new URL(req.url).searchParams.get('client');
    if(!selected)return reply({error:'Select a client'},400);
    const format=new URL(req.url).searchParams.get('format')??'json';
    if(!['json','csv'].includes(format) || new URL(req.url).searchParams.getAll("format").length > 1)return reply({error:'Choose json or csv'},400);
    const requestedMonths=new URL(req.url).searchParams.getAll('month');
    const month=requestedMonths[0]??new Date().toISOString().slice(0,7);
    if(requestedMonths.length>1||!/^\d{4}-(0[1-9]|1[0-2])$/.test(month))return reply({error:'Supply one UTC month in YYYY-MM format'},400);
    const {results}=await env.DB.prepare(`SELECT 'settled' AS status,0 AS held_micro_gbp,u.*,CASE WHEN json_extract(d.attempts,'$[#-1].outcome')='served' THEN json_extract(d.attempts,'$[#-1].provider') END AS serving_provider,app.title AS app_title,d.attempts AS routing_attempts,e.eur_per_usd,e.micro_eur,s.actual AS micro_gbp,s.recorded_at FROM reservations r JOIN settlements s USING(request) JOIN openai_usage u USING(request) LEFT JOIN request_apps app USING(request) LEFT JOIN request_eur_fx e USING(request) LEFT JOIN routing_decisions d USING(request) WHERE r.agency=? AND r.client=? AND substr(s.recorded_at,1,7)=? ORDER BY s.rowid DESC`).bind(agency,selected,month).all();
    const interrupted=await env.DB.prepare(interruptedStatement).bind(agency,selected,month).all();
    results.push(...interrupted.results);
    results.sort((a,b)=>b.recorded_at.localeCompare(a.recorded_at));
    if(format==='csv')return statementCsv(selected,month,results);
    const settled=results.filter(row=>row.status==='settled');
    return reply({client:selected,month,
      total_usd_nano:settled.reduce((sum,row)=>sum+row.usd_nano,0),
      total_micro_eur:settled.some(row=>row.micro_eur==null)?null:settled.reduce((sum,row)=>sum+row.micro_eur,0),
      total_micro_gbp:results.reduce((sum,row)=>sum+(row.micro_gbp??0),0),
      total_held_micro_gbp:results.reduce((sum,row)=>sum+row.held_micro_gbp,0),
      requests:results.map(row=>({...row,routing_attempts:JSON.parse(row.routing_attempts??"null")}))});
  }
  const responsesPreview=path==='/v1/responses/preview';
  const embeddingPreview=path==='/v1/embeddings/preview';
  const preview=embeddingPreview||responsesPreview||path==='/v1/messages/preview'||path==='/v1/routing/preview';
  if((!preview&&path!=='/v1/embeddings'&&path!=='/v1/messages'&&path!=='/v1/responses'&&path!=='/v1/chat/completions')||req.method!=='POST')return reply({error:'Method unavailable'},405);
  if(client===null)return reply({error:'Use a client key to request inference'},403);

  let body=await req.json().catch(()=>null);
  const title=req.headers.get('X-OpenRouter-Title')??req.headers.get('X-Title');
  if(title!==null && (!title.trim()||title.length>128||/[\x00-\x1f\x7f]/.test(title)))return reply({error:'App title must contain 1 to 128 printable characters'},400);
  if(embeddingPreview||path==='/v1/embeddings'){
    let request;
    try{request=embeddingRequest(body);}catch(error){return reply({error:error.message},400);}
    const route={id:embeddingModel,provider:'openai',key:env.OPENAI_API_KEY,query:queryEmbeddings};
    if(!permitsModel(await workspacePolicy(env.DB,agency),embeddingModel,route))
      return reply({error:'Workspace policy excludes this embedding model'},403);
    if(!route.key)return reply({error:'Provider unavailable'},503);
    const maximumHold=2000;
    if(embeddingPreview)return reply({model:request.model,provider:route.provider,input_count:request.input.length,
      dimensions:request.dimensions,encoding_format:request.encoding_format,pricing:embeddingEntry.pricing,maximum_hold_micro_gbp:maximumHold});
    return billed([route],request,maximumHold,{});
  }
  if(messagesRoute){
    const version=req.headers.get('anthropic-version');
    if(version!==null && version!==anthropicVersion)
      return reply({type:'error',error:{type:'invalid_request_error',message:'Channel supports anthropic-version '+anthropicVersion}},400);
    try{body=messagesRequest(body);}catch(error){return reply({type:'error',error:{type:'invalid_request_error',message:error.message}},400);}
  }
  if(responsesPreview||path==='/v1/responses'){
    try{body=responseRequest(body);}catch(error){return reply({error:error.message},400);}
  }
  if(typeof body?.model==='string' && body.model.startsWith('@preset/')){
    if(Object.hasOwn(body,'preset'))return reply({error:'Supply a preset once'},400);
    const {model,...fields}=body;
    body={...fields,preset:model.slice('@preset/'.length)};
  }
  if(body?.preset!==undefined){
    const {preset,...fields}=body;
    if(typeof preset!=='string'||!preset||preset.length>64)return reply({error:'Invalid preset'},400);
    if(['model','models','provider'].some(k=>Object.hasOwn(fields,k)))return reply({error:'Omit model, models and provider when using a preset'},400);
    const saved=await loadPreset(env.DB,agency,preset);
    if(!saved)return reply({error:'Unknown preset'},404);
    const config=JSON.parse(saved.config);
    if(config.max_tokens!==undefined && [fields.max_tokens,fields.max_completion_tokens].some(limit=>limit>config.max_tokens))
      return reply({error:'Requested output exceeds preset max_tokens'},400);
    body={...config,...fields};
    if(config.max_tokens!==undefined && fields.max_tokens===undefined && fields.max_completion_tokens!==undefined)
      body.max_tokens=fields.max_completion_tokens;
  }
  const streamOptions=body?.stream_options;
  if(streamOptions!==undefined && (body.stream!==true || !streamOptions || typeof streamOptions!=='object' ||
      Array.isArray(streamOptions) || Object.keys(streamOptions).some(key=>key!=='include_usage') ||
      (streamOptions.include_usage!==undefined && typeof streamOptions.include_usage!=='boolean')))
    return reply({error:'Use stream_options with stream:true and an optional boolean include_usage'},400);
  const limits=[body?.max_tokens,body?.max_completion_tokens].filter(value=>value!==undefined);
  if(limits.some(value=>!Number.isInteger(value)||value<1||value>requestLimits.max_completion_tokens)||new Set(limits).size>1)
    return reply({error:'Use an integer output limit from 1 to 256. If both token-limit fields are present they must match.'},400);
  const transforms=Array.isArray(body?.plugins)?body.plugins.filter(p=>p?.id==='context-compression'):[];
  if((responsesPreview||path==='/v1/responses'||messagesRoute) && body.tools?.some(tool=>tool?.type==='openrouter:datetime')){
    const target=new URL(req.url);
    target.pathname=preview?'/v1/routing/preview':'/v1/chat/completions';
    const response=await gatewayFetch(new Request(target,{method:'POST',headers:req.headers,body:JSON.stringify(body)}),env,ctx);
    if(!response.ok && messagesRoute)return reply(await response.json(),response.status,Object.fromEntries(response.headers));
    if(preview||!response.ok)return response;
    const completion=await response.json();
    const formatted=messagesRoute?messagesResult(completion):textResponse(completion,limits[0]??requestLimits.max_completion_tokens);
    if(completion.tool_receipts)formatted.tool_receipts=completion.tool_receipts;
    return reply(formatted,formatted.type==='error'?502:response.status,Object.fromEntries(response.headers));
  }
  if((path==='/v1/chat/completions'||path==='/v1/routing/preview') && Array.isArray(body.tools) && body.tools.some(tool=>tool?.type==='openrouter:datetime')){
    if(body.tools.length!==1||body.stream||!Array.isArray(body.messages))return reply({error:'Use datetime alone with non-streaming chat messages'},400);
    const clock=body.tools[0];
    if(Object.keys(clock).some(key=>!['type','parameters'].includes(key)))return reply({error:'Unknown datetime tool option'},400);
    try{datetimeResult(clock.parameters);}catch(error){return reply({error:error.message},400);}
    const invoke=payload=>gatewayFetch(new Request(req.url,{method:'POST',headers:req.headers,body:JSON.stringify(payload)}),env,ctx);
    const tools=[{type:'function',function:{name:'channel_datetime',description:'Read the current date and time.',parameters:{type:'object',properties:{},additionalProperties:false}}}];
    const first=await invoke({...body,tools});
    if(!first.ok)return first;
    if(preview){
      const plan=await first.json();
      return reply({...plan,hosted_tool:{type:'openrouter:datetime',timezone:clock.parameters?.timezone??'UTC',
        max_billable_model_calls:body.tool_choice==='none'?1:2,reservation_scope:'per_model_call'}});
    }
    const initial=await first.clone().json();
    const answer=initial.choices?.[0]?.message;
    if(initial.choices?.[0]?.finish_reason!=='tool_calls'||!answer?.tool_calls?.length)return first;
    if(body.tool_choice==='none')return reply({error:'Provider requested a disabled datetime tool',channel:initial.channel},502,{'x-should-retry':'false'});
    const results=[];
    for(const call of answer.tool_calls){
      if(call.function?.name!=='channel_datetime'||!call.id||!/^\{\s*\}$/.test(call.function.arguments?.trim()))
        return reply({error:'Invalid datetime call from provider',channel:initial.channel},502,{'x-should-retry':'false'});
      results.push({role:'tool',tool_call_id:call.id,content:JSON.stringify(datetimeResult(clock.parameters))});
    }
    const {tools:unused,tool_choice:choice,parallel_tool_calls:parallel,...followup}=body;
    const second=await invoke({...followup,messages:[...body.messages,answer,...results]});
    const final=await second.json();
    final.tool_receipts=[initial.channel,...(final.channel?[final.channel]:[])];
    if(!second.ok){
      final.failed_stage='datetime_followup';
      final.message='The initial model call completed and has a receipt in tool_receipts. '+(final.billing_status==='released'
        ? 'The follow-up hold was released with no additional charge.'
        : final.billing_status==='pending' ? 'The follow-up hold is pending reconciliation.' : 'Check the follow-up error before taking further action.');
    }
    return jsonReply(final,second.status,{...Object.fromEntries(second.headers),'x-should-retry':'false'});
  }
  let settings;
  try{settings=toolSettings(body);}catch(error){return reply({error:error.message},400);}
  if(['functions','function_call'].some(field=>body?.[field]!=null))
    return reply({error:'Use tools and tool_choice for client function calls.'},400);
  if(body?.plugins!=null && (!Array.isArray(body.plugins)||body.plugins.some(p=>!['context-compression','auto-router'].includes(p?.id))))
    return reply({error:'Unsupported plugin. Channel accepts context-compression and auto-router.'},400);
  if(transforms.length>1 || transforms.some(plugin=>
    Object.keys(plugin).some(field=>field!=='id' && field!=='enabled') ||
    (plugin.enabled!==undefined && typeof plugin.enabled!=='boolean')))
    return reply({error:'Supply context-compression once with an optional boolean enabled flag'},400);
  const compressionInfo={};
  const explain=preview || ['X-Channel-Metadata','X-OpenRouter-Metadata'].some(name=>req.headers.get(name)==='enabled');
  const retainedIndices=explain?[]:undefined;
  if (Array.isArray(body?.messages)) {
    const mediaTypes = new Set(['input_audio', 'video_url', 'file']);
    for (const message of body.messages) {
      if (!Array.isArray(message?.content)) continue;
      const media = message.content.find(part => mediaTypes.has(part?.type));
      if (media) return reply({error:`Unsupported content type '${media.type}'. Check the supported text and image input formats. Check /v1/models for callable input modalities.`},400);
    }
  }
  const history=hasToolHistory(body?.messages);
  let invalidImage;
  const compress=transforms.length===1 && transforms[0].enabled!==false;
  let invalidTools;
  const messages=history?toolHistory(body.messages,compress,retainedIndices,(code,error,details)=>{invalidTools={code,error,...details};return null;}):chatMessages(body?.messages,compress,retainedIndices,compressionInfo,(error,message_index)=>{invalidImage={error,message_index};});
  if(invalidImage)return reply(invalidImage,400);
  if(compressionInfo.error)return reply({error:compressionInfo.error},400);
  if(history && !messages)return reply(invalidTools??{error:"Invalid tool history. Check the turn order and provide one matching result per assistant call."},400);
  let plan;
  const decision=explain?{}:undefined;
  const policy=await workspacePolicy(env.DB,agency);
  if(keyDigest){
    const rule=await env.DB.prepare('SELECT allowed_providers FROM key_provider_rules WHERE digest=? AND agency=?').bind(keyDigest,agency).first();
    if(rule)policy.key_providers=JSON.parse(rule.allowed_providers);
  }
  try{plan=selectRoutes(body,routes,null,decision,policy);}catch(e){return reply({error:e.message},400);}
  if(req.headers.has('X-Channel-Fallback-Test')){
    const session=await sessionOwner(req,env);
    if(!session || session.agency!==agency || !key || client===null)return reply({error:'Use a client key in its signed-in owner workspace'},403);
    if(path!=='/v1/chat/completions' || body.stream || req.headers.get('X-Channel-Fallback-Test')!=='openai-429' ||
      plan.map(route=>route.provider).join(',')!=='openai,google' || plan.some(route=>!route.key))
      return reply({error:'Fallback test requires configured OpenAI then Google chat routes'},400);
    plan[0]={...plan[0],query:async()=>{throw Object.assign(new Error('Simulated OpenAI rate limit'),{
      status:429,retryable:true,unbilled:true,routeReason:'simulated_openai_429'
    });}};
  }
  if(body.stream!==undefined && typeof body.stream!=='boolean')return reply({error:'stream must be a boolean'},400);
  if(!messages)return reply({error:'Supply up to 31 alternating text turns starting and ending with user, optionally preceded by a system or developer instruction. For histories exceeding 31 turns or 4096 UTF-8 bytes, enable context-compression or shorten the input.'},400);
  if(!plan.length && body.model==='channel/free')return reply({error:'No free route is available',code:'no_free_route'},503);
  if(!plan.length)return reply({error:"Workspace policy excludes all eligible routes"},403);
  const configuredRoutes=plan.filter(route=>route.key);
  if(!configuredRoutes.length)return reply({error:'Provider unavailable'},503);
  const maximumHold=Math.max(...configuredRoutes.map(route=>route.hold));
  const outputLimit=limits[0]??requestLimits.max_completion_tokens;
  if(preview)return reply({routing_decision:decision,max_completion_tokens:outputLimit,
    routes:configuredRoutes.map(route=>({model:route.id,provider:route.provider})),
    maximum_hold_micro_gbp:maximumHold,
    retained_message_indices:retainedIndices,
    ...compressionInfo,messages_removed:body.messages.length-messages.length
  });
  if(explain)compressionInfo.retained_message_indices=retainedIndices;
  return billed(plan,messages,maximumHold,{limit:outputLimit,settings,explain,decision,compressionInfo,streamOptions});
  async function billed(plan,messages,maximumHold,{limit,settings,explain,decision,compressionInfo,streamOptions}){
  const fxResponse=await fetch('https://api.frankfurter.dev/v1/latest?base=USD&symbols=GBP,EUR',{cf:{cacheTtl:3600,cacheEverything:true}});
  if(!fxResponse.ok)return reply({error:'FX unavailable'},503);
  const fx=await fxResponse.json(),rate=fx.rates?.GBP,eurRate=fx.rates?.EUR;
  if(!(eurRate>0 && eurRate<2)||fx.base!=='USD'||!(rate>0&&rate<2)||!/^\d{4}-\d{2}-\d{2}$/.test(fx.date))return reply({error:'Invalid FX quote'},503);
  const id=crypto.randomUUID();
  try{await reserve(env.DB,id,agency,client,maximumHold,keyDigest);}catch(e){
    if(String(e).includes('key spend limit exceeded'))return reply({error:'This request exceeds the key spend limit.',code:'key_spend_limit_exceeded'},402);
    if(String(e).includes('insufficient credit'))return reply({error:'Insufficient available credit for this request. A workspace owner can top up in Credits.',code:'insufficient_credit',top_up_url:'https://app.example.com/workspace#credits'},402);
    throw e;
  }
  async function complete(onChunk){
    const {result,attempts,release,provider}=await dispatch(plan,messages,limit,body.response_format,body.temperature,body.stop,settings,onChunk,body.top_p);
  const audit=env.DB.prepare('INSERT INTO routing_decisions VALUES(?,?)').bind(id,JSON.stringify(attempts));
  const attribution=title===null?[]:[env.DB.prepare('INSERT INTO request_apps(request,title) VALUES(?,?)').bind(id,title.trim())];
  if(!result){
    const writes=[audit,...attribution];
    if(release)writes.push(env.DB.prepare('INSERT INTO settlements(request,actual) VALUES(?,0)').bind(id));
    await env.DB.batch(writes);
    const contacted=attempts.filter(attempt=>attempt.outcome!=='unconfigured');
    const rateLimited=release && contacted.length>0 && contacted.every(attempt=>attempt.status===429);
    const highDemand=release && contacted.at(-1)?.reason==='model_high_demand';
    const delays=(rateLimited||highDemand)?contacted.map(a=>a.retry_after_seconds).filter(Number.isSafeInteger):[];
    const retryHeaders=delays.length?{'Retry-After':String(Math.max(...delays))}:{};
    if(!release)retryHeaders['x-should-retry']='false';
    if(highDemand)return reply({error:'Google reports high demand for this model. Try again later.',code:'model_high_demand',
      request:id,attempts,billing_status:'released',message:'No charge.'},503,retryHeaders);
    return reply({error:rateLimited?'Provider rate limit reached':'Provider request failed',...(rateLimited?{code:'provider_rate_limited'}:{}),request:id,attempts,billing_status:release?'released':'pending',message:release?'No charge.':'Connection interrupted. Credit is temporarily held. Channel will release it automatically without charging for this request.'},rateLimited?429:502,retryHeaders);
  }
  const {data:providerData,input,cached,output,nano}=result;
  const data={...providerData,model:providerData.model??plan.find(route=>route.provider===provider)?.id};
  const actual=Math.round(nano*rate/1000),microEur=Math.round(nano*eurRate/1000);
  await env.DB.batch([
    audit,...attribution,
    env.DB.prepare('INSERT INTO openai_usage VALUES(?,?,?,?,?,?,?,?,?)').bind(id,data.id,data.model,input,cached,output,nano,rate,fx.date),
    env.DB.prepare('INSERT INTO request_eur_fx VALUES(?,?,?)').bind(id,eurRate,microEur),
    env.DB.prepare('INSERT INTO settlements(request,actual) VALUES(?,?)').bind(id,actual)
  ]);
  const usage={...data.usage,cost:nano/1e9,prompt_tokens_details:{...data.usage?.prompt_tokens_details,cached_tokens:cached}};
  if(path==='/v1/embeddings')return reply({...data,usage,channel:{request:id,provider,attempts,micro_gbp:actual,usd_nano:nano,micro_eur:microEur}});
  const completion={...data,provider,usage,channel:{request:id,provider,attempts,...(explain?{routing_decision:decision}:{}),...compressionInfo,messages_removed:body.messages.length-messages.length,micro_gbp:actual,usd_nano:nano,micro_eur:microEur}};
  if(path==='/v1/messages'){
    const message=messagesResult(completion);
    if(message.type==='error')return reply(message,502,{'x-should-retry':'false'});
    return reply(message);
  }
  return reply(path==='/v1/responses'?textResponse(completion,limit):completion);
  }
  if(!body.stream)return complete();
  let connected=true;
  const encoder=new TextEncoder();
  const responsesStream=path==='/v1/responses';
  const stream=new ReadableStream({
    start(controller){
      const send=value=>{
        if(connected)controller.enqueue(encoder.encode('data: '+value+'\n\n'));
      };
      const sendResponseEvent=(type,response)=>{
        if(connected)controller.enqueue(encoder.encode('event: '+type+'\ndata: '+JSON.stringify({type,response})+'\n\n'));
      };
      let responseText='';
      if(responsesStream){
        const created={id,object:'response',created_at:Math.floor(Date.now()/1000),status:'in_progress',
          error:null,incomplete_details:null,output:[],model:body.model,store:false};
        sendResponseEvent('response.created',created);
        sendResponseEvent('response.in_progress',created);
        const item={id:'msg_'+id,type:'message',role:'assistant',status:'in_progress',content:[]};
        sendResponseEvent('response.output_item.added',{...created,output_index:0,item});
        sendResponseEvent('response.content_part.added',{...created,output_index:0,item_id:item.id,content_index:0,
          part:{type:'output_text',text:'',annotations:[]}});
      }
      const work=(async()=>{
        try{
          const response=await complete(chunk=>{
            if(!chunk.choices.length)return;
            if(responsesStream){
              const delta=chunk.choices[0]?.delta?.content;
              if(typeof delta==='string'&&delta){
                responseText+=delta;
                if(connected)controller.enqueue(encoder.encode('event: response.output_text.delta\ndata: '+JSON.stringify({type:'response.output_text.delta',item_id:'msg_'+id,output_index:0,content_index:0,delta})+'\n\n'));
              }
            }else send(JSON.stringify(chunk));
          });
          const result=await response.json();
          if(response.ok){
            if(responsesStream){
              const finalText=result.output?.find(item=>item.type==='message')?.content?.find(part=>part.type==='output_text')?.text??responseText;
              if(connected)controller.enqueue(encoder.encode('event: response.output_text.done\ndata: '+JSON.stringify({type:'response.output_text.done',item_id:'msg_'+id,output_index:0,content_index:0,text:finalText})+'\n\n'));
              if(connected)controller.enqueue(encoder.encode('event: response.content_part.done\ndata: '+JSON.stringify({type:'response.content_part.done',item_id:'msg_'+id,output_index:0,content_index:0,part:{type:'output_text',text:finalText,annotations:[]}})+'\n\n'));
              const item={id:'msg_'+id,type:'message',role:'assistant',status:result.status==='completed'?'completed':'incomplete',
                content:[{type:'output_text',text:finalText,annotations:[]}]};
              if(connected)controller.enqueue(encoder.encode('event: response.output_item.done\ndata: '+JSON.stringify({type:'response.output_item.done',output_index:0,item})+'\n\n'));
              sendResponseEvent(result.status==='completed'?'response.completed':'response.incomplete',result);
            }else send(JSON.stringify({id:result.id,object:'chat.completion.chunk',created:result.created,
              model:result.model,choices:[],...(streamOptions?.include_usage===false?{}:{usage:result.usage}),channel:result.channel}));
          }else if(responsesStream)sendResponseEvent('response.failed',{id,status:'failed',error:result.error??result});
          else send(JSON.stringify(result));
          if(!responsesStream)send('[DONE]');
        }catch{
          if(responsesStream)sendResponseEvent('response.failed',{id,status:'failed',error:{message:'Stream interrupted. Check your statement.',request:id}});
          else send(JSON.stringify({error:'Stream interrupted. Check your statement.',request:id}));
        }finally{
          if(connected)controller.close();
        }
      })();
      ctx?.waitUntil(work);
    },
    cancel(){connected=false;}
  });
  return new Response(stream,{headers:{'Content-Type':'text/event-stream','Cache-Control':'no-store','X-Channel-Request-Id':id}});
  }
}};







