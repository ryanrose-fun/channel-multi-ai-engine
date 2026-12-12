import assert from 'node:assert/strict';
import {selectRoutes,dispatch} from './routing.mjs';
const fail=async()=>{throw Object.assign(Error('rate limit'),{status:429,unbilled:true,retryable:true})};
// An adapter's retry hint alone cannot establish whether the first provider billed.
const ambiguousRetry=await dispatch([
  {id:'primary',provider:'p1',key:'test',query:async()=>{throw Object.assign(Error('connection dropped'),{retryable:true})}},
  {id:'secondary',provider:'p2',key:'test',query:async()=>assert.fail('Unexpected second dispatch')}
],[]);
assert.equal(ambiguousRetry.release,false);
assert.deepEqual(ambiguousRetry.attempts.map(attempt=>attempt.outcome),['uncertain']);
const routes=new Map([['a',{provider:'p1',key:'test',query:fail}],['b',{provider:'p2',key:'test',query:async()=>({ok:true})}]]);
assert.throws(()=>selectRoutes({model:'a',provider:{sort:{by:'price',partition:'invalid'}}},routes,[]),/Supported provider sort/);
assert.deepEqual(selectRoutes({model:'a',provider:{sort:'price'}},routes,[]),[]);
assert.deepEqual(selectRoutes({model:'p1/a',models:['a','p2/b']},routes).map(r=>r.id),['a','b']);
assert.throws(()=>selectRoutes({models:['a','p1/a']},routes));
assert.throws(()=>selectRoutes({model:'p2/a'},routes));
assert.deepEqual(selectRoutes({models:['p1/a:floor','b:floor']},routes).map(r=>r.id),['a','b']);
assert.throws(()=>selectRoutes({models:['a','p1/a:floor']},routes));
assert.equal(selectRoutes({model:'a:nitro'},routes)[0].id,'a');
assert.throws(()=>selectRoutes({model:'a:free'},routes));
assert.deepEqual(selectRoutes({models:['p1/a:nitro','b:nitro']},routes,['p2']).map(r=>r.id),['b']);
assert.throws(()=>selectRoutes({models:['a','p1/a:nitro']},routes));
const plan=policy=>selectRoutes({models:['a','b'],provider:policy},routes);
for(const [order,canRetry] of [[['p1','p2'],true],[['p1'],false]]){
  const decision={};
  const selected=selectRoutes({models:['a','b'],provider:{order,allow_fallbacks:false}},routes,null,decision);
  assert.equal(decision.can_try_another_provider,canRetry);
  const outcome=await dispatch(selected,[]);
  assert.deepEqual(outcome.attempts.map(attempt=>attempt.provider),order);
}
assert.equal((await dispatch(plan({}),[])).provider,'p2');
assert.deepEqual(plan({only:['p2']}).map(r=>r.id),['b']);
assert.deepEqual(plan({order:['p2']}).map(r=>r.id),['b','a']);
assert.equal((await dispatch(plan({allow_fallbacks:false}),[])).attempts.length,1);
assert.throws(()=>plan({only:[]}));
assert.deepEqual(plan({ignore:[]}),plan({}));
assert.deepEqual(plan({order:['p1'],only:['p1','p2'],ignore:['p1']}).map(r=>r.id),['b']);
assert.throws(()=>plan({only:['p2'],ignore:['p2']}),/No eligible provider/);
assert.throws(()=>plan({ignore:['unknown']}),/Invalid provider ignore/);
const exhausted=await dispatch(plan({ignore:['p2']}),[]);
assert.deepEqual(exhausted.attempts.map(r=>r.provider),['p1']);
assert.equal(exhausted.release,true);
assert.throws(()=>plan({zdr:true}),/No eligible provider/);
assert.throws(()=>plan({zdr:"true"}),/must be boolean/);
assert.deepEqual(plan({zdr:false}),plan({}));
assert.deepEqual(plan({data_collection:'allow'}),plan({}));
assert.throws(()=>plan({data_collection:'deny'}),/No eligible provider/);
assert.throws(()=>plan({data_collection:true}),/allow or deny/);
const privateRoutes=new Map([['a',{...routes.get('a'),dataCollection:'deny'}],['b',{...routes.get('b'),dataCollection:'allow'}]]);
const privatePlan=selectRoutes({models:['a','b'],provider:{data_collection:'deny'}},privateRoutes);
assert.deepEqual((await dispatch(privatePlan,[])).attempts.map(a=>a.provider),['p1']);
const retentionRoutes=new Map(routes);
assert.deepEqual(plan({quantizations:['unknown']}),plan({}));
assert.throws(()=>plan({quantizations:['fp16']}),/No eligible provider/);
assert.throws(()=>plan({quantizations:'fp8'}),/quantizations list/);
const precisionRoutes=new Map(routes).set('b',{...routes.get('b'),quantization:'mxfp8'});
for(const level of ['fp8','mxfp8']){
  assert.deepEqual(selectRoutes({models:['a','b'],provider:{quantizations:[level]}},precisionRoutes).map(r=>r.id),['b']);
}
assert.deepEqual(plan({enforce_distillable_text:false}),plan({}));
assert.throws(()=>plan({enforce_distillable_text:'true'}),/must be boolean/);
assert.throws(()=>plan({enforce_distillable_text:true}),/No eligible provider/);
const distillableRoutes=new Map(routes).set('b',{...routes.get('b'),distillableText:true});
const distillablePlan=selectRoutes({models:['a','b'],provider:{enforce_distillable_text:true}},distillableRoutes);
assert.deepEqual(distillablePlan.map(r=>r.id),['b']);
const regionalRoutes=new Map([['a',{...routes.get('a'),processingRegion:'uk'}],['b',{...routes.get('b'),processingRegion:'us'}]]);
const regionalPlan=selectRoutes({models:['a','b'],provider:{region:'uk'}},regionalRoutes);
assert.deepEqual(regionalPlan.map(route=>route.id),['a']);
assert.deepEqual((await dispatch(regionalPlan,[])).attempts.map(attempt=>attempt.provider),['p1']);
assert.throws(()=>selectRoutes({model:'channel/auto',provider:{region:'eu'}},regionalRoutes),/No eligible provider/);
retentionRoutes.set('b',{...routes.get('b'),zdr:true});
assert.deepEqual(selectRoutes({models:['a','b'],provider:{zdr:true}},retentionRoutes).map(r=>r.id),['b']);
assert.deepEqual(selectRoutes({models:['a','b'],provider:{zdr:true}},retentionRoutes,['p1']),[]);
assert.equal((await dispatch([{...routes.get('a'),id:'a',query:async()=>{throw Error('timeout')}},...plan({})],[])).release,false);
console.log('Passed routing order, only, disabled fallback, policy validation, rate limit and ambiguous failure checks');
const pricedProviders=['anthropic','openai','google'];
const pricedRoutes=new Map(pricedProviders.map(provider=>[provider,{provider,key:'fixture',query:fail}]));
const pricePlan=provider=>selectRoutes({models:pricedProviders,provider},pricedRoutes);
const feeRoutes=new Map(pricedRoutes);
feeRoutes.set('openai',{...feeRoutes.get('openai'),requestPriceUsd:0});
feeRoutes.set('google',{...feeRoutes.get('google'),requestPriceUsd:0.01});
const feePlan=request=>selectRoutes({models:pricedProviders,provider:{max_price:{request}}},feeRoutes).map(r=>r.id);
assert.deepEqual(feePlan(0),['openai']);
assert.deepEqual(feePlan(0.01),['openai','google']);
assert.throws(()=>feePlan(-0.01),/non-negative/);
const priceDecision={};
const globalPrice={by:'price',partition:'none'};
selectRoutes({models:pricedProviders,provider:{sort:globalPrice,ignore:['anthropic']}},pricedRoutes,null,priceDecision);
assert.equal(priceDecision.price_basis,'one_uncached_input_token_plus_one_output_token');
assert.deepEqual(priceDecision.price_comparison,[
  {model:'google',provider:'google',input_usd_nano_per_token:250,output_usd_nano_per_token:1500},
  {model:'openai',provider:'openai',input_usd_nano_per_token:750,output_usd_nano_per_token:4500}
]);
assert.deepEqual(pricePlan({sort:'price'}).map(r=>r.id),pricedProviders);
assert.deepEqual(pricePlan({sort:'price',allow_fallbacks:false}).map(r=>r.id),['anthropic']);
assert.deepEqual(pricePlan({sort:globalPrice}).map(r=>r.id),['google','openai','anthropic']);
assert.deepEqual(pricePlan({sort:globalPrice,order:['openai']}).map(r=>r.id),['openai','google','anthropic']);
assert.deepEqual(pricePlan({sort:globalPrice,allow_fallbacks:false}).map(r=>r.id),['google']);
assert.deepEqual(pricePlan({max_price:{input_cache_read:0.025}}).map(r=>r.provider),['google']);
assert.deepEqual(pricePlan({max_price:{input_cache_read:0.075}}).map(r=>r.provider),['openai','google']);
assert.throws(()=>pricePlan({max_price:{input_cache_read:0}}),/No eligible provider/);
const limited=await dispatch(pricePlan({sort:'price',ignore:['google'],max_price:{completion:4.5}}),[]);
assert.deepEqual(limited.attempts.map(r=>r.provider),['openai']);
assert.throws(()=>pricePlan({sort:'latency'}),/Supported provider sort/);
const mixed=new Map([['a',{...routes.get('a'),parameters:['tools']}],['b',{...routes.get('b'),parameters:[]}]]);
const required={models:['a','b'],tools:[],provider:{require_parameters:true}};
assert.deepEqual(selectRoutes(required,mixed).map(r=>r.id),['a']);
assert.deepEqual((await dispatch(selectRoutes(required,mixed),[])).attempts.map(r=>r.provider),['p1']);
assert.throws(()=>selectRoutes(required,routes),/No eligible provider/);
assert.throws(()=>selectRoutes({...required,provider:{require_parameters:false}},routes),/No eligible provider/);
assert.throws(()=>plan({require_parameters:'true'}),/boolean/);
assert.throws(()=>selectRoutes({model:'a',plugins:[{id:'web'}],provider:{require_parameters:true}},routes),/plugin/);
const formats=new Map([['a',{...routes.get('a'),parameters:['response_format']}],['b',routes.get('b')]]);
const objectRequest={models:['b','a'],response_format:{type:'json_object'}};
assert.deepEqual(selectRoutes(objectRequest,formats).map(r=>r.id),['a']);
assert.throws(()=>selectRoutes({...objectRequest,models:['b']},formats),/No eligible/);
assert.throws(()=>selectRoutes({...objectRequest,response_format:{type:'json_schema'}},formats),/response_format/);
const strictFormat={type:'json_schema',json_schema:{name:'case',strict:true,schema:{type:'object',additionalProperties:false}}};
formats.set('c',{...routes.get('a'),parameters:['structured_outputs','response_format']});
assert.deepEqual(selectRoutes({models:['a','c'],response_format:strictFormat},formats).map(r=>r.id),['c']);
assert.throws(()=>selectRoutes({model:'a',response_format:strictFormat},formats),/No eligible/);
const restrictedOrder={order:['openai'],allow_fallbacks:false};
const explicitDecision={};
const explicitPlan=selectRoutes({models:['a','b'],provider:{order:['p1','p2'],allow_fallbacks:false}},routes,null,explicitDecision);
assert.equal(explicitDecision.max_provider_attempts,2);
assert.equal(explicitDecision.fallbacks_allowed,false);
const recovered=await dispatch(explicitPlan,[]);
assert.deepEqual(recovered.attempts.map(item=>[item.provider,item.outcome]),[['p1','unavailable'],['p2','served']]);
assert.deepEqual(selectRoutes({models:pricedProviders,provider:restrictedOrder},pricedRoutes,['google']),[]);
assert.throws(()=>pricePlan({...restrictedOrder,ignore:['openai']}),/No eligible provider/);
assert.deepEqual(pricePlan(restrictedOrder).map(r=>r.provider),['openai']);
assert.deepEqual((await dispatch(selectRoutes({models:pricedProviders},pricedRoutes,['google']),[])).attempts.map(r=>r.provider),['google']);

// A retryable primary failure must never reach a workspace-blocked fallback.
{
 const calls=[];
 const pool=new Map([
   ['a',{provider:'openai',key:'test',parameters:['tools'],query:async()=>{calls.push('a');return fail()}}],
   ['b',{provider:'openai',key:'test',parameters:['tools'],query:async()=>{calls.push('b');return {}}}]
 ]);
 const policy={providers:['openai'],models:['a'],tools:true,zdr:false};
 for(const body of [{models:['a','b']},{model:'channel/auto'},{model:'openai/b'},{models:['b','a'],provider:{allow_fallbacks:false}}]){
   const candidates=selectRoutes(body,pool,null,{},policy);
   await dispatch(candidates,[]);
 }
 assert.deepEqual(calls,['a','a','a']);
 assert.deepEqual(selectRoutes({model:'a'},pool,null,{}, {...policy,zdr:true}),[]);
 assert.deepEqual(selectRoutes({model:'a'},pool,null,{}, {...policy,providers:[]}),[]);
 console.log('Blocked fallback received zero dispatches.');
}
const chunks=[];
let replacementCalls=0;
const interrupted=await dispatch([
  {id:'a',provider:'p1',key:'test',query:async(...args)=>{await args[7]('first');return fail();}},
  {id:'b',provider:'p2',key:'test',query:async()=>{replacementCalls++;}}
],[],32,undefined,undefined,undefined,undefined,chunk=>chunks.push(chunk));
assert.deepEqual(chunks,['first']);
assert.equal(replacementCalls,0);
assert.equal(interrupted.release,false);
assert.equal(interrupted.attempts[0].reason,'stream_started');

{
 const pool=new Map(['a','b'].map(id=>[id,{provider:'openai',key:'test'}]));
 const routing={model:'channel/auto',locked:true,rule:{id:'auto-router',allowed_models:['openai/*'],excluded_models:['openai/b']}};
 const policy={providers:null,models:null,routing};
 assert.deepEqual(selectRoutes({},pool,null,undefined,policy).map(r=>r.id),['a']);
 assert.throws(()=>selectRoutes({model:'channel/auto',plugins:[{id:'auto-router'}]},pool,null,undefined,policy),/overrides/);
 assert.equal(selectRoutes({model:'b'},pool,null,undefined,policy)[0].id,'b');
}
