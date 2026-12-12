// Public release checks, with an optional authenticated preview. No inference requests.
const api='https://app.example.com/v1';
const docs='https://example.com/docs';
const checks=[
  ['Routing guide explains permitted fallback attempts',docs+'/routing',{},
    async res=>res.ok && (await res.text()).includes('routing_decision.can_try_another_provider')],
  ['Claude catalogue and published quickstart agree on the Messages version',api+'/models?provider=anthropic',{},
    async res=>{
      if(!res.ok)return false;
      const {data}=await res.json();
      const guide=await fetch(docs+'/quickstart',{signal:AbortSignal.timeout(15000)});
      if(!guide.ok)return false;
      const html=await guide.text();
      const example=html.match(/id="first-claude-message"[\s\S]*?<pre><code>([\s\S]*?)<\/code>/)?.[1];
      const model=example?.match(/model\s*=\s*'([^']+)'/)?.[1];
      const version=example?.match(/'anthropic-version'\s*=\s*'([^']+)'/)?.[1];
      const limit=Number(example?.match(/max_tokens\s*=\s*(\d+)/)?.[1]);
      return Boolean(version && limit>0 && data.some(entry=>entry.id===model &&
        entry.endpoints.includes('/v1/messages') && entry.anthropic_version===version &&
        entry.limits.max_completion_tokens>=limit));
    }],
  ['Public quickstart includes both client migration examples',docs+'/quickstart',{},
    async res=>{
      const page=await res.text();
      return res.ok && ['migrate-openai-client','first-claude-message'].every(id=>page.includes('id="'+id+'"'));
    }],
  ['Downloadable guide includes the PowerShell Messages example',docs+'/llms-full.txt',{},
    async res=>{
      if(!res.ok)return false;
      const guide=await res.text();
      const section=guide.match(/^## Send a Claude Messages request from PowerShell\r?\n([\s\S]*?)(?=^## |(?![\s\S]))/m)?.[1] ?? '';
      const preview=section.indexOf('Invoke-RestMethod @params -Uri "$base/preview"');
      return section.includes("$base = 'https://app.example.com/v1/messages'") &&
        preview>=0 && section.indexOf('$answer = Invoke-RestMethod @params -Uri $base')>preview;
    }],
  ['Preview requires a client key',api+'/embeddings/preview',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'},
    async res=>res.status===401 && /key/i.test((await res.json()).error)],
  ['Embedding discovery rejects an invalid privacy filter',api+'/embeddings/models?data_collection=invalid',{},
    async res=>res.status===400 && /data_collection/.test((await res.json()).error)],
  ['Public index links to the embedding preview',docs+'/llms.txt',{},
    async res=>res.ok && (await res.text()).includes('api-reference#preview-an-embedding-batch')]
];
if(process.env.CHANNEL_API_KEY){
  const body={model:'channel/auto',plugins:[{id:'auto-router',cost_tier:'low'}],max_tokens:64,
    messages:[{role:'user',content:'Summarise the order in one sentence.'}]};
  checks.push(['Authenticated low-cost preview reconciles every candidate estimate',api+'/routing/preview',{
    method:'POST',redirect:'error',headers:{Authorization:'Bearer '+process.env.CHANNEL_API_KEY,'Content-Type':'application/json'},
    body:JSON.stringify(body)
  },async res=>{
    if(!res.ok)return false;
    const {routes,routing_decision:d}=await res.json();
    const input=Math.ceil(Buffer.byteLength(JSON.stringify(body.messages))/4);
    return d?.cost_tier==='low' && d.estimated_input_tokens===input && d.output_token_budget===body.max_tokens &&
      routes?.length>0 && d.can_try_another_provider===(new Set(routes.map(route=>route.provider)).size>1) &&
      d.price_comparison?.length===routes.length && d.price_comparison.every((row,index)=>
        row.model===routes[index].model && row.provider===routes[index].provider &&
        Number.isFinite(row.estimated_cost_usd_nano) && row.estimated_cost_usd_nano===
          input*row.input_usd_nano_per_token+body.max_tokens*row.output_usd_nano_per_token);
  }]);
}else console.log('SKIP authenticated low-cost preview (CHANNEL_API_KEY unavailable)');
await Promise.all(checks.map(async ([name,url,options,verify])=>{
  try{
    const response=await fetch(url,{...options,signal:AbortSignal.timeout(15000)});
    if(!await verify(response))throw Error('unexpected response (HTTP '+response.status+')');
    console.log('PASS',name);
  }catch(error){
    console.error('FAIL',name,error.message);
    process.exitCode=1;
  }
}));

