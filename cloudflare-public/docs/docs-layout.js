const $ = selector => document.querySelector(selector);
const make = (tag, text) => Object.assign(document.createElement(tag), {textContent:text || ''});
const nav = $('body > nav'), sidebar = $('main > aside'), article = $('article');
const header = $('header'), links = [...nav.querySelectorAll('a')];
const current = links.find(a => a.pathname === location.pathname.replace(/(\.html|\/)$/, ''));
current?.setAttribute('aria-current','page');
const guide = make('div');
for (const link of links) guide.append(link.cloneNode(true));
sidebar.prepend(guide);
const toggle = make('button','Topics');
header.append(toggle);
toggle.className='topic-toggle';
toggle.onclick=()=>{sidebar.classList.toggle('visible');toggle.setAttribute('aria-expanded',sidebar.classList.contains('visible'))};
const panel=make('aside');
panel.className='assistant';
panel.setAttribute('aria-label','Documentation assistant');
const title=make('strong','✧  Assistant'), close=make('button','Close');
const output=make('div'), form=make('form'), input=make('input'), send=make('button','Search');
input.placeholder='Ask about the docs';input.setAttribute('aria-label',input.placeholder);
output.setAttribute('aria-live','polite');
const suggestions=make('div');suggestions.className='suggestions';
const data=()=>Promise.all(links.map(async a=>{
 const res=await fetch(a.href);if(!res.ok)return [];
 const doc=new DOMParser().parseFromString(await res.text(),'text/html');
 return [...doc.querySelectorAll('article section')].map(s=>({title:s.querySelector('h2,h3')?.textContent||a.textContent,url:a.pathname+'#'+s.id,body:s.querySelector('p,dd')?.textContent||''}));
}));
let cache;
async function search(query){
 const terms=query.toLowerCase().match(/[a-z0-9]+/g)?.filter(w=>w.length>2 && !['how','the','can','what','for','with','does','firstly'].includes(w))||[];
 try{
 const results=(await(cache??=data())).flat().map(r=>({...r,score:terms.reduce((n,t)=>n+(r.title.toLowerCase().includes(t)?4:0)+(r.body.toLowerCase().includes(t)?1:0),0)})).filter(r=>r.score).sort((a,b)=>b.score-a.score);
 output.replaceChildren(make('p',results.length?'From the Channel docs':'No matching section found.'));
 for(const r of results.slice(0,3)){const a=make('a',r.title);a.href=r.url;output.append(a,make('p',r.body));}
 }catch{cache=null;output.textContent='Could not load the docs. Please try again.'}
}
for(const q of ['Send my first request','Choose a model','Usage and billing']){const b=make('button',q);b.onclick=()=>{input.value=q;search(q)};suggestions.append(b)}
form.append(input,send);form.onsubmit=e=>{e.preventDefault();search(input.value)};
panel.append(title,close,output,suggestions,form);document.body.append(panel);
const ask=make('button','Ask Assistant');header.insertBefore(ask,header.querySelector('a:last-of-type'));
const setPanel=open=>{panel.hidden=!open;document.body.classList.toggle('with-assistant',open);ask.setAttribute('aria-expanded',open)};
ask.onclick=()=>{setPanel(panel.hidden);if(!panel.hidden)input.focus()};close.onclick=()=>{setPanel(false);ask.focus()};
setPanel(matchMedia('(min-width:1200px)').matches);
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!panel.hidden)close.click()});
const copy=make('button','Copy page');copy.className='copy-page';article.prepend(copy);
copy.onclick=async()=>{try{await navigator.clipboard.writeText(article.innerText.replace(/^Copy page\s*/,''));copy.textContent='Copied';setTimeout(()=>copy.textContent='Copy page',1200)}catch{copy.textContent='Copy unavailable'}};
function decorate(pre,label,existingCopy){
 const raw=pre.textContent;
 const box=make('div'),tools=make('div'),copy=existingCopy||make('button','Copy');
 box.className='snippet';tools.className='tools';
 if(!existingCopy)copy.onclick=async()=>{try{await navigator.clipboard.writeText(raw);copy.textContent='Copied'}catch{copy.textContent='Select text to copy'}};
 tools.append(make('span',label),copy);pre.before(box);box.append(tools,pre);pre.replaceChildren();
 const tokens=/(?<string>"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`[^`]*`)|(?<comment>\/\/.*|#\s.*)|(?<key>\b(?:import|from|as|const|let|async|await|function|return|if|else|throw|new|try|except|with|package|func|defer|use|fn|mut|int|class|include)\b)|(?<num>\b\d+(?:\.\d+)?\b)|(?<param>\b\w+(?=\s*[:=]))/g;
 raw.split('\n').forEach((line,i)=>{
  const row=make('span');row.className='code-line';row.dataset.line=i+1;
  let end=0;
  for(const m of line.matchAll(tokens)){row.append(line.slice(end,m.index));const tok=make('span',m[0]);tok.className='tok-'+Object.keys(m.groups).find(k=>m.groups[k]!==undefined);row.append(tok);end=m.index+m[0].length}
  row.append(line.slice(end));pre.append(row);
 });
}
function styleBlocks(root){
 for(const pre of root.querySelectorAll('pre')){
 if(pre.closest('.snippet'))continue;
 const sample=pre.closest('#sample'),heading=sample&&pre.previousElementSibling,copy=sample&&pre.nextElementSibling;
 decorate(pre,heading?.textContent||'Code',copy?.tagName==='BUTTON'?copy:null);
 if(heading?.tagName==='H3')heading.remove();
 }
}
styleBlocks(article);
if($('#sample'))new MutationObserver(()=>styleBlocks($('#sample'))).observe($('#sample'),{childList:true});
const findButton=make('button','Search docs');
header.insertBefore(findButton,ask);
const findDialog=make('dialog'),findInput=make('input'),matches=make('div'),dismiss=make('button','Close');
findDialog.setAttribute('aria-label','Search documentation');findInput.placeholder='Search documentation';findInput.setAttribute('aria-label','Search documentation');
findDialog.append(findInput,dismiss,matches);document.body.append(findDialog);
async function findDocs(){
 const q=findInput.value.trim().toLowerCase();
 let rows=links.map(a=>({title:a.textContent,url:a.href,body:''}));
 if(q){try{rows.push(...(await(cache??=data())).flat())}catch{cache=null}}
 if(q!==findInput.value.trim().toLowerCase())return;
 matches.replaceChildren();
 for(const r of rows.filter(r=>(r.title+' '+r.body).toLowerCase().includes(q)).slice(0,12)){const a=make('a',r.title);a.href=r.url;a.onclick=()=>findDialog.close();matches.append(a)}
 if(!matches.childElementCount)matches.textContent='No matching sections.';
}
findButton.onclick=()=>{findDialog.showModal();findInput.focus();findDocs()};
dismiss.onclick=()=>findDialog.close();findInput.oninput=findDocs;
document.addEventListener('keydown',e=>{if((e.ctrlKey||e.metaKey)&&e.key==='k'){e.preventDefault();findButton.click()}});
