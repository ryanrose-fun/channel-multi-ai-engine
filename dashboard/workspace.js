import {playgroundFailure} from './playground-error.mjs';
const el=id=>document.getElementById(id);
const gbp=micro=>'£'+(micro/1e6).toFixed(6);
async function api(path,key,body,headers={}){
 const response=await fetch(path,{method:body?'POST':'GET',headers:{...headers,...(key?{Authorization:'Bearer '+key}:{}),'Content-Type':'application/json'},body:body?JSON.stringify(body):undefined,cache:'no-store'});
 const data=await response.json();if(!response.ok)throw Object.assign(Error(data.error||'Request failed'),{detail:data,http:response.status,retryBlocked:response.headers.get('x-should-retry')==='false'});return data;
}
async function clients(preferred){
 const data=await api('/v1/clients',el('agencyKey').value);
 el('clients').replaceChildren(...data.clients.map(c=>new Option(c,c)));
 el('keyClients').replaceChildren(...data.clients.map(c=>new Option(c,c)));
 if(preferred && data.clients.includes(preferred))el('clients').value=preferred;
}
function render(d){
 el('total').textContent=d.client+' · '+d.month+' · '+gbp(d.total_micro_gbp)+' model usage';
 el('rows').replaceChildren();for(const r of d.requests){const row=el('rows').insertRow();
 const tokens=[r.input_tokens,r.output_tokens].map(count=>count??'—').join(' / ');
 for(const v of [r.recorded_at,r.model,tokens,r.status==='pending'?'Pending · '+gbp(r.held_micro_gbp)+' held':r.status==='released'?'Hold released · £0 charged':gbp(r.micro_gbp)])row.insertCell().textContent=v;}
}
async function statement(){const c=el('clients').value;if(c)render(await api('/v1/statement?client='+encodeURIComponent(c),el('agencyKey').value));}
function on(id,event,fn){el(id).addEventListener(event,async e=>{e.preventDefault();const b=el(id).querySelector('button')||el(id);b.disabled=true;
 try{el('status').textContent='';await fn();}catch(err){el('status').textContent=err.message;}finally{b.disabled=false;}});}
async function openWorkspace(){
 await clients();await activity();if(!el('agencyKey').value){const account=await api('/v1/account/workspaces','');const w=account.workspaces.find(item=>item.agency===account.selected);el('workspace-selector').textContent=w?.name==='Default Workspace'?'Personal workspace':w?.name||'Workspaces';const name=w?.name==='Default Workspace'?'Personal':w?.name||'Workspace';el('side-name').textContent=name;el('side-avatar').textContent=Array.from(name)[0].toUpperCase();}if(window.parent!==window && new URLSearchParams(location.search).get('embed')==='1'){window.parent.postMessage('channel-signed-in','https://example.com');return;}el('workspace').hidden=false;el('access').hidden=true;el('logout').hidden=false;el('linkProviders').hidden=!!el('agencyKey').value;page(currentPage(),false);await statement();
 const order=new URL(location.href).searchParams.get('order');
 if(order){const result=await api('/v1/checkout?order='+encodeURIComponent(order),el('agencyKey').value);el('status').textContent='Payment '+result.state;await activity();page('credits');}
}
on('login','submit',openWorkspace);
function authMode(){
 const signup=location.hash==='#signup';
 el('authTitle').textContent=signup?'Create your Channel account':'Sign in to Channel';
 document.querySelectorAll('.auth-modes a').forEach(a=>a.setAttribute('aria-current',a.hash===(signup?'#signup':'#login')?'page':'false'));
 el('switchPrompt').textContent=signup?'Already have an account?':'New to Channel?';
 el('passwordHint').hidden=!signup;
 el('authSubmit').value=signup?'signup':'login';
 el('authSubmit').textContent=signup?'Create account':'Sign in';
 el('authSwitch').href=signup?'#login':'#signup';
 el('authSwitch').textContent=signup?'Sign in instead':'Create an account';
 el('password').autocomplete=signup?'new-password':'current-password';
 el('loginStatus').textContent='';
}
window.addEventListener('hashchange',authMode);
authMode();el('authSubmit').disabled=false;
el('account').addEventListener('submit',async e=>{
 e.preventDefault();const buttons=[...e.currentTarget.querySelectorAll('button')];buttons.forEach(b=>b.disabled=true);
 try{await api('/auth/'+el('authSubmit').value,'',{email:el('email').value,password:el('password').value});
 el('password').value='';el('agencyKey').value='';await openWorkspace();}
 catch(err){el('loginStatus').textContent=err.message;}finally{buttons.forEach(b=>b.disabled=false);}
});
on('logout','click',async()=>{await api('/auth/logout','',{});location.replace('/workspace');});
function quote(){const p=Math.round(Number(el('amount').value)*100),fee=Math.floor((p*45+500)/1000);el('quote').textContent='Credits £'+(p/100).toFixed(2)+' + 4.5% fee £'+(fee/100).toFixed(2)+' = £'+((p+fee)/100).toFixed(2);}
el('amount').oninput=quote;quote();
on('buy','submit',async()=>{const data=await api('/v1/checkout',el('agencyKey').value,{credit_pence:Math.round(Number(el('amount').value)*100)});location.assign(data.url);});
on('create','submit',async()=>{
 const name=el('name').value.trim();
 const existing=Array.from(el('keyClients').options).some(option=>option.value===name);
 const d=existing?await api('/v1/keys',el('agencyKey').value,{client:name}):await api('/v1/clients',el('agencyKey').value,{name});
 el('issued').textContent='Save this client key now. It is shown once.\n'+d.key;el('clientKey').value=d.key;el('key-search').value='';el('key-filter').value='';loadKeyList();await clients(d.client);await statement();});
on('chat','submit',async()=>{const key=el('clientKey').value;const drill=el('fallbackTest').checked;
 el('answer').textContent='';
 let d;
 try{d=await api('/v1/chat/completions',key,{...(drill?{models:['gpt-5.4-mini','gemini-3.5-flash-lite']}:{model:el('chat-model').value}),messages:[{role:'user',content:el('question').value}]},drill?{'X-Channel-Fallback-Test':'openai-429'}:{});}
 catch(error){el('answer').textContent=playgroundFailure(error,drill?'OpenAI / Google':el('chat-model').value);return;}
 el('answer').textContent=d.choices[0].message.content+'\n'+gbp(d.channel.micro_gbp);
 if(drill){el('fallbackTest').checked=false;el('answer').textContent+='\n'+d.channel.request+'\n'+d.channel.attempts.map(a=>[a.provider,a.model,a.outcome,a.status,a.reason].filter(Boolean).join(' · ')).join('\n');}
 const s=await api('/v1/statement',key);el('clients').value=s.client;render(s);await activity();});
async function clientRead(path){
 const key=el('clientKey').value.trim();
 if(!/^ch_[a-f0-9]{64}$/.test(key))throw Error('Enter a client key in the Playground.');
 const response=await fetch(path,{credentials:'omit',cache:'no-store',headers:{Authorization:'Bearer '+key}});
 const data=await response.json();
 if(!response.ok)throw Error(response.status+' � '+(data.error??'Request failed'));
 return data;
}
function clearClientReads(){
 el('client-statement-result').textContent='';
 el('client-receipt-result').textContent='';
}
el('clientKey').addEventListener('input',clearClientReads);
on('read-client-statement','click',async()=>{
 const out=el('client-statement-result');
 try{const s=await clientRead('/v1/statement');out.textContent=[s.client+' � '+gbp(s.total_micro_gbp),...s.requests.map(r=>[r.request,r.status,gbp(r.micro_gbp??0)].join(' � '))].join('\n');}
 catch(e){out.textContent=e.message;}
});
on('read-client-receipt','click',async()=>{
 const out=el('client-receipt-result');
 try{const {data:r}=await clientRead('/v1/generation?id='+encodeURIComponent(el('lookup-receipt').value.trim()));out.textContent=[r.client,r.id,gbp(r.micro_gbp??0)].join(' � ');}
 catch(e){out.textContent=e.message;}
});
on('clients','change',statement);on('refresh','click',statement);

el('workspace-menu').onclick=()=>{const menu=el('workspace-menu');menu.setAttribute('aria-expanded',String(menu.getAttribute('aria-expanded')!=='true'))};
async function loadChatModels(){
 const select=el('chat-model');
 const {data}=await api('/v1/models/user',el('agencyKey').value);
 const current=select.value;
 const models=data.filter(m=>m.endpoints?.includes('/v1/chat/completions'));
 select.replaceChildren(...models.map(m=>new Option(m.id,m.id)));
 if(models.some(m=>m.id===current))select.value=current;
}
function currentPage(){
 const id=location.hash.slice(1);
 return el(id)?.classList.contains('page')?id:'activity';
}
window.addEventListener('hashchange',()=>{
 if(!el('workspace').hidden)page(currentPage(),false);
});
function page(id,remember=true){
 if(id==='routing')loadRouting();
 if(id==='keys')loadKeyList();
 if(remember&&location.hash!=='#'+id)history.pushState(null,'','#'+id);
 if(id==='chatPanel')loadChatModels().catch(e=>el('status').textContent=e.message);
 el('workspace-menu').setAttribute('aria-expanded','false');
 if(['workspaces','settings','security','credits'].includes(id))loadAccountPage(id).catch(e=>el('status').textContent=e.message);
 if(id==='logs')loadLogs().catch(e=>el('status').textContent=e.message);
 if(id==='hosting')listHosted().catch(e=>el('host-status').textContent=e.message);
 if(id==='policies'){loadPolicy();loadPrivacy().catch(e=>el('status').textContent=e.message)}
 for(const panel of document.querySelectorAll('.page'))panel.hidden=panel.id!==id;
 for(const button of document.querySelectorAll('#nav > button[data-page], #more button[data-page]'))button.setAttribute('aria-current',button.dataset.page===id?'page':'false');
 el('heading').textContent=id==='workspaces'?'Workspaces':document.querySelector('#nav [aria-current="page"]').textContent;
}
for(const button of document.querySelectorAll('[data-page]'))button.onclick=()=>page(button.dataset.page);
let overviewDays=30,latestOverview=0,overviewLogs=[];
const dayLabel=day=>new Intl.DateTimeFormat('en-GB',{day:'numeric',month:'short',timeZone:'UTC'}).format(new Date(day));
async function activity(){
 const version=++latestOverview,key=el('agencyKey').value,days=overviewDays;
 const [d,logs]=await Promise.all([api('/v1/activity?group_by=model&days='+days,key),api('/v1/logs?days='+days,key)]);
 if(version!==latestOverview)return;
 overviewLogs=logs.logs;
 const sum=k=>d.usage.reduce((n,r)=>n+r[k],0),tokens=sum('input')+sum('output');
 const dates=Array.from({length:days},(_,i)=>new Date(Date.now()-(days-1-i)*86400000).toISOString().slice(0,10));
 // A rolling 24-hour window can include settlements from yesterday.
 for(const r of d.usage)if(r.day<dates[0])dates.unshift(r.day);
 el('period-summary').textContent=dayLabel(dates[0])+' to '+dayLabel(dates.at(-1))+' '+dates.at(-1).slice(0,4)+', UTC, settled usage in GBP';
 el('wallet').textContent='Available '+gbp(d.wallet.available)+' · Reserved '+gbp(d.wallet.held);
 el('cache-rate').textContent='Cached input '+(sum('input')?(100*sum('cached')/sum('input')).toFixed(1)+'%':'—');
 el('metrics').replaceChildren();
 el('side-balance').textContent=el('overview-credit').textContent=gbp(d.wallet.available);
 const spend=sum('spend');
 const cards=[
   ['Model spend',gbp(spend),'Settled usage in GBP',row=>row.spend],
   ['Requests',sum('requests'),'Settled requests',row=>row.requests],
   ['Tokens',tokens,sum('input')+' in, '+sum('output')+' out',row=>row.input+row.output],
   ['Cost per 1M tokens',tokens?'£'+(spend/tokens).toFixed(2):'—','Blended input and output',null]
 ];
 const buckets=new Map(dates.map(day=>[day,[]]));
 for(const row of d.usage)buckets.get(row.day).push(row);
 for(const [label,value,detail,metric] of cards){
   const card=document.createElement('article'), v=document.createElement('strong'), note=document.createElement('small'), bars=document.createElement('div');
   card.textContent=label; v.textContent=value; note.textContent=detail;
   bars.className='metric-trend'; bars.setAttribute('aria-hidden','true');
   const values=Array.from(buckets.values(),rows=>{
     if(metric)return rows.reduce((n,row)=>n+metric(row),0);
     const count=rows.reduce((n,row)=>n+row.input+row.output,0);
     return count?rows.reduce((n,row)=>n+row.spend,0)/count:0;
   });
   const max=Math.max(...values);
   for(const n of values){
     const bar=document.createElement('i');
     bar.style.height=(max?n/max*100:0)+'%';
     bars.append(bar);
   }
   card.append(v,note,bars);el('metrics').append(card);
 }
 for(const [field,id] of [['model','model-breakdown'],['client','client-breakdown']]){
   const totals=new Map(),list=el(id);list.replaceChildren();
   for(const row of d.usage){
     const name=row[field]||'Unattributed';
     totals.set(name,(totals.get(name)||0)+row.spend);
   }
   if(!totals.size)list.textContent='No settled usage in this period.';
   for(const [name,amount] of [...totals].sort((a,b)=>b[1]-a[1])){
     const line=document.createElement('div'),label=document.createElement('span'),value=document.createElement('span');
     label.textContent=name;value.textContent=gbp(amount);
     line.append(label,value);list.append(line);
   }
 }
 const daily=new Map();
 for(const r of d.usage)daily.set(r.day,(daily.get(r.day)||0)+r.spend);
 const peak=Math.max(1,...daily.values());
 el('spend-bars').replaceChildren(...dates.map(day=>{
 const n=daily.get(day)||0,bar=document.createElement('span');bar.title=day+' · '+gbp(n);bar.setAttribute('aria-label',bar.title);bar.className=n?'has-spend':'';bar.style.height=Math.max(3,n*100/peak)+'%';return bar;
 }));
 el('spend-axis').replaceChildren(...[...new Set([dates[0],dates[Math.floor((dates.length-1)/2)],dates.at(-1)])].map(day=>{const label=document.createElement('span');label.textContent=dayLabel(day);return label}));
 const body=el('latest-requests');body.replaceChildren();
 for(const r of overviewLogs.slice(0,5)){const row=body.insertRow();for(const value of [r.recorded_at,r.client,r.model,r.input_tokens==null?'—':r.input_tokens+' / '+r.output_tokens,r.actual==null?'—':gbp(r.actual)])row.insertCell().textContent=value??'—'}
 if(!body.rows.length){const cell=body.insertRow().insertCell();cell.colSpan=5;cell.textContent='No requests in this period.'}
 el('first-request').textContent=d.started?'✓  First request sent':'Send your first request from the playground.';
}
for(const button of document.querySelectorAll('[data-days]'))button.onclick=()=>{
 overviewDays=Number(button.dataset.days);
 for(const other of button.parentElement.children)other.setAttribute('aria-pressed',String(other===button));
 activity().catch(e=>el('status').textContent=e.message);
};
document.querySelector('#nav [data-page="activity"]').addEventListener('click',()=>activity().catch(e=>el('status').textContent=e.message));

openWorkspace().catch(err=>{if(err.message!=='Invalid client key')el('status').textContent=err.message;});


fetch('/auth/providers').then(r=>r.json()).then(available=>{
  document.querySelectorAll('[data-oauth]').forEach(link=>{if(link.dataset.start){if(available[link.dataset.oauth]){link.href=link.dataset.start;link.removeAttribute('aria-disabled');link.querySelector('small').remove()}}else link.hidden=!available[link.dataset.oauth]});
}).catch(()=>{});
const authErrors={link:'Sign in with your existing account, then link this provider in your workspace.',conflict:'This provider cannot be linked to this workspace.',email:'A verified primary email address is required.',expired:'Your sign-in expired. Please try again.',cancelled:'Sign-in cancelled.',retry:'Sign-in could not finish. Please try again.',unavailable:'This sign-in option is currently unavailable.'};
const reason=new URL(location.href).searchParams.get('auth_error');
if(Object.hasOwn(authErrors,reason)){el('loginStatus').textContent=authErrors[reason];el('status').textContent=authErrors[reason];}
if(window.parent!==window && new URLSearchParams(location.search).get('embed')==='1'){
  document.documentElement.classList.add('embedded-auth');
  document.querySelectorAll('[data-oauth],.auth-brand').forEach(link=>link.target='_top');
}

for(const b of document.querySelectorAll('[data-dialog]'))b.onclick=()=>{el('more').open=false;el(b.dataset.dialog).showModal()};
el('check-service').onclick=async()=>{
 el('more').open=false;el('service').showModal();el('service-result').textContent='Checking workspace API…';
 try{await api('/v1/activity?days=1',el('agencyKey').value);el('service-result').textContent='Workspace API and usage database reachable.'}
 catch{el('service-result').textContent='Unable to reach your workspace activity.'}
};
on('ticket-form','submit',async()=>{
 const result=await api('/v1/support',el('agencyKey').value,{message:el('ticket-message').value});
 el('ticket-result').textContent='Ticket saved · '+result.id;el('ticket-message').value='';
});
function applyTheme(){
 const value=el('theme').value;
 document.body.classList.toggle('light',value==='light'||(value==='system'&&matchMedia('(prefers-color-scheme: light)').matches));
}
el('theme').value=localStorage.getItem('channel-theme')||'dark';applyTheme();
el('theme').onchange=()=>{localStorage.setItem('channel-theme',el('theme').value);applyTheme()};
matchMedia('(prefers-color-scheme: light)').addEventListener('change',applyTheme);
document.addEventListener('click',e=>{if(!el('more').contains(e.target))el('more').open=false});
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&el('more').open){el('more').open=false;el('more').querySelector('summary').focus()}});

async function loadPolicy(){
 const fields=el('policy-fields'), lists=el('policy-lists'), status=el('policy-status');
 fields.disabled=true;lists.replaceChildren();status.textContent='Loading policy…';el('policy-preview').textContent='';
 try{
  const key=el('agencyKey').value;
  const [saved,catalogue,zdr]=await Promise.all([api('/v1/guardrails/workspace',key),api('/v1/models'),api('/v1/endpoints/zdr')]);
  const readers={};
  for(const [name,known] of [['providers',catalogue.data.map(m=>m.owned_by)],['models',catalogue.data.map(m=>m.id)]]){
   const group=document.createElement('fieldset'),legend=document.createElement('legend');legend.textContent='Allowed '+name;group.append(legend);
   function checkbox(text,checked){const label=document.createElement('label'),input=document.createElement('input');input.type='checkbox';input.checked=checked;label.append(input,' '+text);group.append(label);return input}
   const all=checkbox('Allow all, including future '+name,saved[name]===null);
   const options=[...new Set([...known,...(saved[name]||[])])].map(value=>[value,checkbox(value,saved[name]===null || saved[name].includes(value))]);
   function sync(){for(const [,input] of options)input.disabled=all.checked}
   all.onchange=sync;sync();lists.append(group);
   readers[name]=()=>all.checked?null:options.filter(([,input])=>input.checked).map(([value])=>value);
  }
  el('policy-zdr').checked=saved.zdr;el('policy-tools').checked=saved.tools;
  const read=()=>({providers:readers.providers(),models:readers.models(),zdr:el('policy-zdr').checked,tools:el('policy-tools').checked});
  function preview(){const p=read();const eligible=catalogue.data.filter(m=>!saved.blocked?.includes(m.owned_by)&&(!p.providers||p.providers.includes(m.owned_by))&&(!p.models||p.models.includes(m.id))&&(!p.tools||m.supported_parameters.includes('tools'))&&(!(p.zdr||saved.account_zdr)||zdr.data.some(e=>e.model_id===m.id&&e.provider_name===m.owned_by)));el('policy-preview').textContent=eligible.length?'Eligible models · '+eligible.map(m=>m.id).join(', '):'No eligible models. Saving this policy will block inference.'}
  fields.onchange=()=>{preview();status.textContent='Unsaved changes.'};preview();
  el('policy-form').onsubmit=async event=>{event.preventDefault();fields.disabled=true;try{await api('/v1/guardrails/workspace',key,read());status.textContent='Workspace policy saved.'}catch(e){status.textContent=e.message}finally{fields.disabled=false}};
  fields.disabled=false;status.textContent='';
 }catch(e){status.textContent=e.message}
}
async function hostingRequest(path,method='GET',payload){
 const headers={};if(el('agencyKey').value)headers.Authorization='Bearer '+el('agencyKey').value;
 const binary=payload instanceof Blob;
 if(payload&&!binary)headers['Content-Type']='application/json';
 const res=await fetch('/v1/hosting'+path,{method,headers,body:binary?payload:JSON.stringify(payload)});
 if(!res.ok){const error=await res.json().catch(()=>({}));throw Error(error.error||'Hosting request failed.')}
 return res.json();
}
async function listHosted(){
 const {models}=await hostingRequest('');
 const list=el('host-list');list.replaceChildren();
 for(const model of models){
   const row=document.createElement('p'),remove=document.createElement('button');
   row.textContent=model.filename+' · '+(model.state==='stored'?'Stored privately':'Incomplete upload')+' ';
   remove.textContent='Remove';remove.onclick=async()=>{
     if(!confirm('Remove '+model.filename+' from your workspace?'))return;
     remove.disabled=true;try{await hostingRequest('/'+model.id,'DELETE');await listHosted()}catch(e){el('host-status').textContent=e.message;remove.disabled=false}
   };row.append(remove);list.append(row);
 }
}
el('host-form').onsubmit=async event=>{
 event.preventDefault();const input=el('host-file'),file=input.files[0],button=event.currentTarget.querySelector('button'),status=el('host-status');
 if(!file)return;
 button.disabled=input.disabled=true;
 try{
   if(await file.slice(0,4).text()!=='GGUF')throw Error('Choose a GGUF model file.');
   const {id,partSize}=await hostingRequest('','POST',{filename:file.name,bytes:file.size});
   const parts=[];
   for(let offset=0;offset<file.size;offset+=partSize){
     status.textContent='Uploading '+Math.floor(100*offset/file.size)+'%';
     parts.push(await hostingRequest('/'+id+'/parts/'+(parts.length+1),'PUT',file.slice(offset,offset+partSize)));
   }
   await hostingRequest('/'+id+'/complete','POST',{parts});status.textContent='Model stored privately.';input.value='';
 }catch(e){status.textContent=e.message}
 finally{button.disabled=input.disabled=false;await listHosted().catch(()=>{})}
};

async function loadAccountPage(id){
 const key=el('agencyKey').value;
 if(id==='security'){
   const [rules,keys]=await Promise.all([api('/v1/security/ips',key),api('/v1/keys',key)]);
   el('allowed-ips').value=rules.addresses.join('\n');
   renderKeySafety(keys.data);
   return;
 }
 if(id==='credits'){
   await loadAuto();
   const {transactions}=await api('/v1/transactions',key);
   el('transactions').replaceChildren(...transactions.map(t=>{
     const row=document.createElement('p');
     row.textContent=t.recorded_at+' UTC · £'+(t.credit_pence/100).toFixed(2)+' credit · £'+(t.paid_pence/100).toFixed(2)+' paid';
     return row;
   }));
   if(!transactions.length)el('transactions').textContent='No payments yet.';
   return;
 }
 if(key){el('new-workspace').hidden=true;el('workspace-list').textContent='Sign in with your account to manage workspaces.';return}
 const {workspaces,selected}=await api('/v1/account/workspaces','');
  if(id==='settings')await profileChart();
 el('profile-email').textContent=workspaces.find(w=>w.email)?.email??'';
 const current=workspaces.find(w=>w.agency===selected);
 el('profile-summary').textContent=current?current.name+' · '+gbp(current.spend)+' lifetime spend · '+current.keys+' active client keys':'';
 el('workspace-list').replaceChildren(...workspaces.map(w=>{
   const row=document.createElement('article'),title=document.createElement('strong'),summary=document.createElement('p'),button=document.createElement('button');
   title.textContent=w.name;summary.textContent=w.keys+' keys · '+gbp(w.spend)+' spent';
   button.textContent=w.agency===selected?'Current workspace':'Open workspace';button.disabled=w.agency===selected;
   button.onclick=async()=>{try{await api('/v1/account/workspaces','',{agency:w.agency});location.replace('/workspace')}catch(e){el('status').textContent=e.message}};
   row.append(title,summary,button);return row;
 }));
}
on('new-workspace','submit',async()=>{
 await api('/v1/account/workspaces','',{name:el('workspace-name').value});el('workspace-name').value='';await loadAccountPage('workspaces');
});
on('ip-form','submit',async()=>{
 const addresses=el('allowed-ips').value.split(/\s+/).filter(Boolean);
 await api('/v1/security/ips',el('agencyKey').value,{addresses});el('status').textContent='IP allowlist saved.';
});
async function loadLogs(){
 const {logs}=await api('/v1/logs?days='+el('log-days').value,el('agencyKey').value);
 const body=el('request-log');body.replaceChildren();
 for(const entry of logs){
   const row=body.insertRow();
   for(const value of [entry.recorded_at,entry.client,entry.model,entry.app,entry.input_tokens,entry.output_tokens,entry.actual==null?null:gbp(entry.actual),entry.status])row.insertCell().textContent=value??'—';
 }
 if(!logs.length){const cell=body.insertRow().insertCell();cell.colSpan=8;cell.textContent='No requests in this period.'}
}
on('log-days','change',loadLogs);
async function loadPrivacy(){
 const form=el('account-privacy');form.hidden=true;
 if(el('agencyKey').value)return;
 const settings=await api('/v1/account/privacy','');
 el('global-zdr').checked=settings.zdr;
 form.querySelectorAll('[data-block]').forEach(input=>input.checked=settings.blocked.includes(input.dataset.block));
 form.hidden=false;
}
on('account-privacy','submit',async()=>{
 await api('/v1/account/privacy','',{zdr:el('global-zdr').checked,blocked:[...document.querySelectorAll('[data-block]:checked')].map(i=>i.dataset.block)});
 await loadPolicy();el('status').textContent='Account privacy saved.';
});
function renderKeySafety(keys){
 const now=Date.now()/1000;
 const active=keys.filter(k=>!k.disabled&&(!k.expires_at||k.expires_at>now));
 el('security-keys').textContent=active.length+' active · '+active.filter(k=>!k.expires_at).length+' without expiry · '+active.filter(k=>k.last_seen&&k.last_seen<now-90*86400).length+' idle over 90 days';
 el('key-safety').replaceChildren(...keys.map(k=>{
   const row=document.createElement('article'),name=document.createElement('strong'),detail=document.createElement('p');
   name.textContent=k.client+' · '+k.id.slice(-8);
   detail.textContent=(k.expires_at?'Expiry '+new Date(k.expires_at*1000).toLocaleDateString():'No expiry')+' · '+(k.last_seen?'Last authenticated '+new Date(k.last_seen*1000).toLocaleDateString():'No recorded use');
   row.append(name,detail);
   if(active.includes(k)){
     const days=document.createElement('input'),button=document.createElement('button');
     days.type='number';days.min=1;days.max=365;days.value=30;days.setAttribute('aria-label','Days until expiry for '+k.client);button.textContent='Set expiry';
     button.onclick=async()=>{try{await api('/v1/keys/'+k.id,el('agencyKey').value,{days:Number(days.value)});await loadAccountPage('security')}catch(e){el('status').textContent=e.message}};
     row.append(days,button);
   }
   return row;
 }));
}
async function profileChart(){
 const days=Number(el('profile-days').value);
 const data=await api('/v1/activity?days=365',el('agencyKey').value);
 const metric=el('profile-metric').value,totals=new Map();
 for(const r of data.usage)totals.set(r.day,(totals.get(r.day)||0)+(metric==='tokens'?r.input+r.output:r[metric]));
 const max=Math.max(1,...totals.values()),chart=el('profile-chart');
 chart.replaceChildren();
 for(let i=days-1;i>=0;i--){
   const day=new Date(Date.now()-86400000*i).toISOString().slice(0,10),n=totals.get(day)||0,bar=document.createElement('span');
   bar.title=day+' · '+(metric==='spend'?gbp(n):n+' '+metric);
   bar.setAttribute('aria-label',bar.title);bar.style.height=Math.max(2,100*n/max)+'%';chart.append(bar);
 }
 const calendar=el('profile-calendar');calendar.replaceChildren();
 for(let i=364;i>=0;i--){
   const day=new Date(Date.now()-86400000*i).toISOString().slice(0,10),n=totals.get(day)||0,cell=document.createElement('span');
   cell.title=day+' · '+(metric==='spend'?gbp(n):n+' '+metric);
   cell.style.opacity=n?String(.4+.6*n/max):'.09';calendar.append(cell);
 }
 const cutoff=new Date(Date.now()-(days-1)*86400000).toISOString().slice(0,10),models=new Map();
 for(const r of data.usage.filter(r=>r.day>=cutoff))models.set(r.model,(models.get(r.model)||0)+(metric==='tokens'?r.input+r.output:r[metric]));
 const top=el('profile-models');top.replaceChildren();
 for(const [model,value] of [...models].sort((a,b)=>b[1]-a[1]).slice(0,5)){
   const row=document.createElement('p');row.textContent=model+' · '+(metric==='spend'?gbp(value):value+' '+metric);top.append(row);
 }
 if(!models.size)top.textContent='No usage in this period.';

}
on('profile-days','change',profileChart);
on('profile-metric','change',profileChart);
function autoQuote(){
 const p=Math.round(Number(el('auto-amount').value)*100);
 el('auto-charge').textContent='Each charge including the 4.5% fee: £'+((p+Math.floor((p*45+500)/1000))/100).toFixed(2);
}
el('auto-amount').oninput=autoQuote;
async function loadAuto(){
 const t=await api('/v1/auto-topup',el('agencyKey').value);
 el('auto-controls').disabled=!t.available;
 el('auto-enable').disabled=!t.card;
 el('auto-disable').hidden=!t.enabled;
 el('auto-threshold').value=t.threshold/100;el('auto-amount').value=t.amount/100;autoQuote();
 el('auto-info').textContent=!t.available?'Card payments are awaiting merchant activation.':[(t.card?'Saved card · '+t.card:'No saved card'),t.enabled?'On':'Off',t.status].filter(Boolean).join(' · ');
}
on('save-card','click',async()=>{
 const key=el('agencyKey').value,setup=await api('/v1/auto-topup',key,{action:'setup'});
 const {default:checkout}=await import('./checkout-sdk/index.js');
 const instance=await checkout(setup.token,setup.mode);
 await new Promise((resolve,reject)=>instance.payWithPopup({savePaymentMethodFor:'merchant',onSuccess:resolve,onCancel:()=>reject(Error('Card setup cancelled')),onError:reject}));
 await api('/v1/auto-topup',key,{action:'confirm'});await loadAuto();
});
on('auto-form','submit',async()=>{
 await api('/v1/auto-topup',el('agencyKey').value,{action:'enable',threshold:Math.round(Number(el('auto-threshold').value)*100),amount:Math.round(Number(el('auto-amount').value)*100)});
 await loadAuto();
});
on('auto-disable','click',async()=>{await api('/v1/auto-topup',el('agencyKey').value,{action:'disable'});await loadAuto()});
let searchKeys=[];
function showWorkspaceResults(){
 const q=el('workspace-query').value.trim().toLowerCase(),list=el('workspace-results');list.replaceChildren();
 function result(label,action){
   if(!label.toLowerCase().includes(q))return;
   const button=document.createElement('button');button.textContent=label;
   button.onclick=()=>{el('workspace-search').close();action()};list.append(button);
 }
 for(const item of document.querySelectorAll('#nav > [data-page],#more [data-page],#nav>a:not(.side-brand)')){
   result(item.textContent,()=>item.dataset.page?page(item.dataset.page):location.assign(item.href));
 }
 if(q){
   for(const k of searchKeys)result('Key · '+k.client,()=>page('security'));
   for(const r of overviewLogs)if(list.childElementCount<20)result('Request · '+r.client+' · '+(r.model||r.status)+' · '+r.recorded_at,()=>{el('log-days').value=String(overviewDays);page('logs')});
 }
 if(!list.childElementCount)list.textContent='No matching pages, keys or recent requests.';
}
el('find-workspace').onclick=async()=>{
 el('workspace-query').value='';el('workspace-search').showModal();el('workspace-query').focus();showWorkspaceResults();
 try{searchKeys=(await api('/v1/keys',el('agencyKey').value)).data;showWorkspaceResults()}catch{searchKeys=[]}
};
el('workspace-query').oninput=showWorkspaceResults;
document.addEventListener('keydown',event=>{
 if((event.ctrlKey||event.metaKey)&&event.key.toLowerCase()==='k'&&!el('workspace').hidden&&!document.querySelector('dialog[open]')){event.preventDefault();el('find-workspace').click()}
});

let directoryKeys = [];
let directoryVersion = 0;
const keyDate = new Intl.DateTimeFormat('en-GB', {dateStyle:'medium',timeStyle:'short'});
async function loadKeyList() {
  const version = ++directoryVersion;
  directoryKeys = [];
  el('key-list').replaceChildren();
  el('key-count').textContent = 'Loading keys…';
  try {
    const result = await api('/v1/keys', el('agencyKey').value);
    if (version !== directoryVersion) return;
    directoryKeys = result.data;
    renderKeyList();
  } catch (error) {
    if (version === directoryVersion) el('key-count').textContent = error.message;
  }
}
function renderKeyList() {
  const query = el('key-search').value.trim().toLowerCase();
  const filter = el('key-filter').value;
  const body = el('key-list');
  body.replaceChildren();
  for (const key of directoryKeys) {
    const expired = key.expires_at && key.expires_at <= Date.now()/1000;
    const status = expired ? 'Expired' : key.disabled ? 'Disabled' : 'Active';
    const suffix = key.id.slice(-8);
    if (filter && status !== filter) continue;
    if (!key.client.toLowerCase().includes(query) && !suffix.includes(query)) continue;
    const row = body.insertRow();
    const client = row.insertCell();
    const code = document.createElement('code');
    code.textContent = suffix;
    client.append(key.client,code);
    const badge = row.insertCell();
    badge.textContent = status;
    badge.dataset.state = status;
    row.insertCell().textContent = key.expires_at ? keyDate.format(key.expires_at*1000) : 'No expiry';
    row.insertCell().textContent = key.last_seen ? keyDate.format(key.last_seen*1000) : 'Never';
    row.insertCell().textContent = key.limit_micro_gbp == null ? 'No limit' : gbp(key.limit_micro_gbp);
    const actions = row.insertCell();
    if (expired) { actions.textContent = '—'; continue; }
    const toggle = document.createElement('button');
    toggle.textContent = key.disabled ? 'Enable' : 'Disable';
    toggle.onclick = async () => {
      const action = toggle.textContent;
      if (!confirm(action+' the key for '+key.client+' ('+suffix+')?')) return;
      toggle.disabled = true;
      try {
        await api('/v1/keys/'+key.id,el('agencyKey').value,{disabled:!key.disabled});
        await loadKeyList();
      } catch (error) {
        el('key-count').textContent = error.message;
        toggle.disabled = false;
      }
    };
    actions.append(toggle);
  }
  const count = body.rows.length;
  el('key-count').textContent = count ? count+(count===1?' key':' keys') : directoryKeys.length?'No matching keys.':'No API keys yet.';
}
el('key-search').oninput = renderKeyList;
el('key-filter').onchange = renderKeyList;
document.querySelector('.key-cta').addEventListener('click',()=>{
  el('key-create').open = true;
  el('name').focus();
});

const routerForm=el('router-form');
const routerFields=routerForm.querySelector('fieldset');
let routingVersion=0;
async function loadRouting(){
  const version=++routingVersion;
  routerFields.disabled=true;
  el('rt-status').textContent='Loading routing settings…';
  try{
    const {models,settings}=await api('/v1/routing/settings',el('agencyKey').value);
    if(version!==routingVersion)return;
    const rule=settings.rule??{};
    el('rt-model').replaceChildren(new Option('Require an explicit model',''),new Option('Auto Router','channel/auto'),...models.map(id=>new Option(id,id)));
    if(settings.model && settings.model!=='channel/auto' && !models.includes(settings.model))
      el('rt-model').add(new Option(settings.model+' (unavailable)',settings.model));
    el('rt-model').value=settings.model??'';
    el('rt-sort').value=settings.sort??'';
    el('rt-lock').checked=!!settings.locked;
    el('rt-cost').value=rule.cost_tier??'';
    el('rt-allow').value=(rule.allowed_models??[]).join('\n');
    el('rt-exclude').value=(rule.excluded_models??[]).join('\n');
    el('rt-status').textContent='';
    routerFields.disabled=false;
  }catch(e){if(version===routingVersion)el('rt-status').textContent=e.message}
}
routerForm.onsubmit=async event=>{
  event.preventDefault();
  const version=++routingVersion;
  const list=id=>el(id).value.split(/[,\n]/).map(v=>v.trim()).filter(Boolean);
  routerFields.disabled=true;
  el('rt-status').textContent='Saving…';
  try{
    await api('/v1/routing/settings',el('agencyKey').value,{
      model:el('rt-model').value,sort:el('rt-sort').value,locked:el('rt-lock').checked,
      cost_tier:el('rt-cost').value,allowed_models:list('rt-allow'),excluded_models:list('rt-exclude')
    });
    if(version===routingVersion)el('rt-status').textContent='Routing settings saved.';
  }catch(e){if(version===routingVersion)el('rt-status').textContent=e.message}
  finally{if(version===routingVersion)routerFields.disabled=false}
};

