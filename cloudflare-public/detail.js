const id=new URLSearchParams(location.search).get('id');
const overview=document.querySelector('#overview'), panel=document.querySelector('#panel');
const sections=['Providers','Pricing','Performance','Uptime','Benchmarks','Apps','Activity','Documentation','FAQ','Explore'];
const cache=new Map();
let model,record,revision=0;
const el=(tag,text)=>{const n=document.createElement(tag);if(text!=null)n.textContent=text;return n};
const link=(text,url)=>{const a=el('a',text);a.href=url;return a};
const fmt=(v,unit='')=>v==null||v===''||!Number.isFinite(Number(v))?'—':Number(v).toLocaleString('en',{maximumFractionDigits:5})+unit;
const money=v=>v==null||v<0?'—':'$'+fmt(v);
const perMillion=v=>v==null||v<0?'—':money(v*1e6);
const go=id=>'/model?id='+encodeURIComponent(id);
async function read(section='',range=''){
  const url='/api/model?'+new URLSearchParams({id,...section&&{section},...range&&{range}});
  if(!cache.has(url))cache.set(url,fetch(url).then(r=>{if(!r.ok)throw Error(r.status===404?'Model not found.':'Could not load these figures.');return r.json()}).catch(e=>{cache.delete(url);throw e}));
  return cache.get(url);
}
function facts(items){
  const grid=el('div');grid.className='facts';
  for(const [name,value] of items){const card=el('div');card.className='fact';card.append(el('small',name),el('strong',value));grid.append(card)}
  return grid;
}
function table(headers,rows){
  if(!rows.length)return el('p','No reported data for this model.');
  const wrap=el('div'),t=el('table'),h=t.createTHead().insertRow(),body=t.createTBody();wrap.className='scroll';
  headers.forEach(x=>h.append(el('th',x)));
  for(const values of rows){const row=body.insertRow();for(const value of values){const cell=row.insertCell();if(value instanceof Node)cell.append(value);else cell.textContent=value??'—'}}
  wrap.append(t);return wrap;
}
function selector(parent,label,choices,onchange){
  const wrapper=el('label',label+' '),select=el('select');
  for(const [key,text] of choices)select.add(new Option(text,key));
  select.onchange=onchange;wrapper.append(select);parent.append(wrapper);return select;
}
function chart(title,points,unit){
  const box=el('figure');box.className='chart';box.append(el('figcaption',title));
  const data=points.filter(p=>p[1]!=null&&Number.isFinite(+p[1])&&Number.isFinite(Date.parse(p[0]))).sort((a,b)=>Date.parse(a[0])-Date.parse(b[0]));
  if(!data.length){box.append(el('p','No history reported.'));return box}
  const x0=Date.parse(data[0][0]),x1=Date.parse(data.at(-1)[0]),values=data.map(p=>+p[1]),lo=Math.min(...values),hi=Math.max(...values);
  const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),line=document.createElementNS(ns,'polyline');
  svg.setAttribute('viewBox','0 0 700 160');svg.setAttribute('preserveAspectRatio','none');svg.setAttribute('aria-hidden','true');
  const coords=data.map(([date,v])=>[4+692*(Date.parse(date)-x0)/(x1-x0||1),150-140*(v-lo)/(hi-lo||1)]);
  line.setAttribute('points',coords.map(p=>p.join(',')).join(' '));line.setAttribute('fill','none');line.setAttribute('stroke','#00eff1');line.setAttribute('stroke-width','2');
  svg.append(line);if(data.length===1){const dot=document.createElementNS(ns,'circle');dot.setAttribute('cx',coords[0][0]);dot.setAttribute('cy',coords[0][1]);dot.setAttribute('r',4);dot.setAttribute('fill','#00eff1');svg.append(dot)}
  box.append(svg,el('small',data[0][0].slice(0,10)+' – '+data.at(-1)[0].slice(0,10)+' · Range '+fmt(lo,unit)+' – '+fmt(hi,unit)));return box;
}
function header(){
  document.title=model.name+' · Channel';const h=el('h1',model.name),logo=modelLogos[id.split('/')[0].replace(/^~/,'')];
  if(logo){const img=el('img');img.src='/model-logos/'+logo;img.alt='';h.prepend(img)}
  const copy=el('button','Copy ID');copy.onclick=async()=>{try{await navigator.clipboard.writeText(id);copy.textContent='Copied'}catch{copy.textContent='Select the ID to copy'}};
  overview.replaceChildren(h,el('code',id),copy,link('Compare','#explore'),link('API','#documentation'),link('Build a request','/?request='+encodeURIComponent(id)));
  if(model.hugging_face_id)overview.append(link('Model weights ↗','https://huggingface.co/'+model.hugging_face_id));
  overview.append(el('p',model.description),facts([['Modalities',(model.architecture?.input_modalities||[]).join(', ')+' → '+(model.architecture?.output_modalities||[]).join(', ')],['Input / output per 1M tokens',perMillion(model.pricing?.prompt)+' / '+perMillion(model.pricing?.completion)],['Context window',fmt(model.context_length,' tokens')],['Released',model.created?new Date(model.created*1000).toLocaleDateString('en-GB',{dateStyle:'medium'}):'—']]));
}
async function show(){
  const turn=++revision, section=sections.find(s=>s.toLowerCase()===location.hash.slice(1))||'Providers';
  for(const a of document.querySelectorAll('#sections a')){if(a.textContent===section)a.setAttribute('aria-current','page');else a.removeAttribute('aria-current')}
  const view=el('div');panel.replaceChildren(el('h2',section),view);
  view.textContent='Loading…';
  try{await render(section,view)}catch(e){view.replaceChildren(el('p',e.message));const retry=el('button','Retry');retry.onclick=show;view.append(retry)}
  if(turn!==revision)return;
}
async function render(section,v){
  v.replaceChildren();
  if(section==='Providers'||section==='Performance'){
    const [rows,history]=await Promise.all([read('providers'),read('providerUptime').catch(()=>({}))]),result=el('div');
    function uptime(key){const data=(history?.[key]||[]).filter(day=>day.uptime!=null&&day.judgedMinutes>0);const minutes=data.reduce((n,d)=>n+d.judgedMinutes,0);return minutes?fmt(data.reduce((n,d)=>n+d.uptime*d.judgedMinutes,0)/minutes,'%'):'—'}
    const q=selector(v,'Quantization',[['','All'],...Array.from(new Set(rows.map(r=>r.quantization).filter(Boolean)),x=>[x,x])],draw);
    const percentile=selector(v,'Percentile',['50','75','90','95','99'].map(x=>[x,'P'+x]),draw);
    function draw(){
      const filtered=rows.filter(r=>!q.value||r.quantization===q.value);
      result.replaceChildren(table(['Provider',...(section==='Providers'?['Listed prices','Quantization','Region','Uptime · 3 days']:[]),'Latency','Throughput','Requests sampled'],filtered.map(r=>[r.name,...(section==='Providers'?[(r.prices||[]).map(p=>p.sku_label+' '+money(p.price*p.displayMultiplier)+' '+p.unitLabel).join(' · '),r.quantization,r.region,uptime(r.id)]:[]),fmt(r.stats?.['p'+percentile.value+'_latency'],' ms'),fmt(r.stats?.['p'+percentile.value+'_throughput'],' tok/s'),fmt(r.stats?.request_count)])));
    }
    v.append(result);draw();
    if(section==='Performance')await performanceHistory(v,rows);
    return;
  }
  if(section==='Pricing'){
    const summary=await read('pricing');v.append(facts([['Weighted input / 1M',money(summary.weightedInputPrice)],['Weighted output / 1M',money(summary.weightedOutputPrice)]]));
    const chartBox=el('div');let serial=0;
    const mode=selector(v,'History',[['pricing','Effective'],['listed','Listed']],update);
    const side=selector(v,'Price',[['input','Input'],['output','Output']],update);
    const range=selector(v,'Period',['3m','1m','1w','3d','1y','all'].map(x=>[x,x]),update);
    async function update(){const run=++serial;try{const data=await read(mode.value,range.value);if(run!==serial)return;
      const series=mode.value==='listed'?(data.series||[]).map(s=>[s.providerName,(s[side.value]||[]).map(p=>[p.at,p.value])]):Object.entries(data.endpointNames||{}).map(([key,name])=>[name,(data[side.value+'ChartData']||[]).map(p=>[p.x,p.y?.[key]]).filter(p=>p[1]!=null)]);
      chartBox.replaceChildren();if(!series.length){chartBox.textContent='No price history reported.';return}
      const plot=el('div'),provider=selector(chartBox,'Provider',series.map(([n],i)=>[String(i),n]),draw);
      function draw(){const [name,points]=series[Number(provider.value)];plot.replaceChildren(chart(name+' · USD per million tokens',points,' USD'))}chartBox.append(plot);draw();
    }catch{if(run===serial)chartBox.textContent='Price history is temporarily unavailable.'}}
    v.append(chartBox,table(['Provider','Effective input / 1M','Effective output / 1M','Cache hit rate'],(summary.providerSummaries||[]).map(p=>[p.providerName,money(p.effectiveInputPrice),money(p.effectiveOutputPrice),p.cacheHitRate==null?'—':fmt(100*p.cacheHitRate,'%')])));
    await update();return;
  }
  if(section==='Uptime'){const d=await read('uptime');v.append(facts([['Uptime · 3 days',fmt(d.uptime,'%')],['Availability · 3 days',fmt(d.availability,'%')]]),chart('Availability · last 3 days',(d.hourly||[]).map(x=>[x.timestamp,x.availability]),'%'),chart('Availability · last 24 hours',(d.buckets||[]).map(x=>[x.timestamp,x.availability]),'%'),chart('Availability without routing',(d.buckets||[]).map(x=>[x.timestamp,x.availabilityWithoutRouting]),'%'));return}
  if(section==='Benchmarks'){const d=await read('benchmarks');v.append(table(['Provider','Benchmark','Score','Runs'],(d.scores||[]).map(x=>[x.display_name||x.provider_name,x.benchmark_type,fmt(x.score),fmt(x.run_count)])));return}
  if(section==='Apps'){v.append(table(['App','Requests','Tokens'],(await read('apps')).map(a=>[a.name,fmt(a.requests),fmt(a.tokens)])));return}
  if(section==='Activity'){const d=await read('activity'),rows=d.analytics||[];v.append(facts([['Weekly usage',fmt(record.weeklyUsage,' '+(record.unit||'tokens'))]]),chart('Requests by day',rows.map(x=>[x.date,x.count]),''),table(['Date','Requests','Input tokens','Output tokens'],rows.map(x=>[x.date.slice(0,10),fmt(x.count),fmt(x.total_prompt_tokens),fmt(x.total_completion_tokens)])));return}
  if(section==='Documentation'){v.append(el('p','Model identifier'),el('pre',id),el('h3','Supported parameters'),el('p',model.supported_parameters?.join(', ')||'No parameters reported.'),link('Channel API quickstart','/docs/quickstart'));return}
  if(section==='FAQ'){for(const [q,a] of [['What inputs does this model accept?',model.architecture?.input_modalities?.join(', ')],['What is the context window?',fmt(model.context_length,' tokens')],['Where do the figures come from?','The model catalogue is stored in Channel. Provider statistics, app activity and benchmarks are reported by OpenRouter.']]){const item=el('details');item.append(el('summary',q),el('p',a||'Unreported'));v.append(item)}return}
  const res=await fetch('/api/models');if(!res.ok)throw Error('Catalogue unavailable.');
  const models=(await res.json()).filter(m=>m.id!==id && m.outputs.some(x=>model.architecture?.output_modalities?.includes(x)));
  v.append(table(['Compare models','Context','Input / 1M','Output / 1M'],[model,...models].map(m=>[m.id===id?m.name:link(m.name,go(m.id)),fmt(m.context_length),perMillion(m.pricing?.prompt??m.prompt),perMillion(m.pricing?.completion??m.completion)])));
}
async function init(){
  record=await read();model=record.model;header();
  for(const section of sections)document.querySelector('#sections').append(link(section,'#'+section.toLowerCase()));
  window.addEventListener('hashchange',show);await show();
}
init().catch(e=>overview.replaceChildren(el('h1',e.message),link('Browse models','/models')));

async function performanceHistory(parent,providers){
  const metrics=[
    ['throughput','Throughput · P50',' tok/s',1],
    ['e2e','End-to-end latency · P50',' s',0.001],
    ['toolErrors','Tool call error rate','%',1],
    ['structuredErrors','Structured output error rate','%',1]
  ];
  const names=new Map(providers.map(p=>[p.id,p.name]));
  const area=el('div');area.className='history-grid';
  const controls=el('div');parent.prepend(controls,area);
  const period=selector(controls,'History',[['1w','Past week'],['3d','Past 3 days']],draw);
  async function draw(){
    area.replaceChildren();
    await Promise.all(metrics.map(async ([key,title,unit,scale])=>{
      const card=el('section');area.append(card);card.append(el('h3',title),el('p','Loading history…'));
      try{
        const rows=await read(key,period.value),series=new Map();
        for(const {x,y} of rows){
          const timestamp=Date.parse(x.replace(' ','T').replace(/(T[0-9:]+)$/,'$1Z'));
          if(!Number.isFinite(timestamp))continue;
          for(const [provider,value] of Object.entries(y||{})){
            if(!Number.isFinite(value)||value<0)continue;
            if(!series.has(provider))series.set(provider,[]);
            series.get(provider).push([new Date(timestamp).toISOString(),value*scale]);
          }
        }
        card.lastChild.remove();
        if(!series.size){card.append(el('p','No observations in this period.'));return}
        const options=Array.from(series.keys(),k=>[k,names.get(k)||k]).sort((a,b)=>a[1].localeCompare(b[1]));
        const provider=selector(card,'Endpoint',options,plot),body=el('div');card.append(body);
        function plot(){body.replaceChildren(chart(provider.selectedOptions[0].textContent,series.get(provider.value),unit))}
        plot();
      }catch{card.lastChild.remove();card.append(el('p','History could not be loaded.'),Object.assign(el('button','Retry'),{onclick:draw}))}
    }));
  }
  await draw();
}
