const get = id => document.getElementById(id);
const title = s => s[0].toUpperCase() + s.slice(1);
const categories = ['text','image','video','speech','decisions','embeddings','rerank','transcription','audio'];
let models = [], category = 'all', limit = 60;
const selected = new Set();
const number = new Intl.NumberFormat();
const fields=['name','weekly_usage','prompt','completion','context_length','latency_ms','throughput_tps','created'];
const ascending=new Set(['name','prompt','completion','latency_ms']);
const ranges=[
  ['prompt','Maximum input price ($ per million tokens)',1000000],
  ['completion','Maximum output price ($ per million tokens)',1000000],
  ['latency_ms','Maximum latency (ms)',1],
  ['throughput_tps','Minimum throughput (tokens/s)',1]
];
let sortField='created', sortAscending=false;
function compare(a,b){
  const x=a[sortField],y=b[sortField];
  if(sortField==='name')return x.localeCompare(y)*(sortAscending?1:-1);
  const absent=v=>v==null||v<0;
  if(absent(x)||absent(y))return Number(absent(x))-Number(absent(y));
  return sortAscending?x-y:y-x;
}
function meetsThresholds(model){
  return ranges.every(([key,,scale])=>{
    const input=get('range-'+key);
    if(input.value==='')return true;
    const value=model[key];
    if(value==null||value<0)return false;
    return key==='throughput_tps'?value>=input.valueAsNumber:value*scale<=input.valueAsNumber;
  });
}
function price(value) {
  if (value == null || Number(value) < 0) return '—';
  return '$' + (Number(value)*1e6).toLocaleString('en-US',{maximumFractionDigits:5});
}
function draw() {
  const query = get('query').value.trim().toLowerCase();
  const matches = models.filter(m => (category==='all'||m.outputs.includes(category))
    && [...selected].every(input=>m.inputs.includes(input))
    && (!get('developer').value || m.id.split('/')[0]===get('developer').value)
    && (m.context_length||0)>=Number(get('minimum-context').value)
    && meetsThresholds(m)
    && (m.name+' '+m.id).toLowerCase().includes(query));
  matches.sort(compare);
  const fragment = document.createDocumentFragment();
  for(const m of matches.slice(0,limit)){
    const row=document.createElement('tr');
    const name=row.insertCell();
    const developer=m.id.split('/')[0].replace(/^~/,'');
    const badge=document.createElement('span');
    badge.className='model-logo';
    badge.setAttribute('aria-hidden','true');
    const initials=developer.slice(0,2).toUpperCase();
    badge.textContent=initials;
    if(Object.hasOwn(modelLogos,developer)){
      const image=document.createElement('img');
      image.alt=''; image.width=24; image.height=24; image.loading='lazy';
      image.onerror=()=>badge.replaceChildren(initials);
      image.src='/model-logos/'+modelLogos[developer];
      badge.replaceChildren(image);
    }
    const label=document.createElement('a');
    label.href='/model?id='+encodeURIComponent(m.id);
    label.textContent=m.name;
    label.title=m.id;
    name.append(badge,label);
    const age=m.created ? Math.max(0,Math.floor((Date.now()/1000-m.created)/86400))+'d ago' : '—';
    const compact=new Intl.NumberFormat('en',{notation:'compact',maximumFractionDigits:2});
    const usage=m.weekly_usage==null?'—':m.usage_unit==='hours'&&m.weekly_usage<1?'<1 hour':compact.format(m.weekly_usage)+' '+m.usage_unit;
    for(const value of [usage,price(m.prompt),price(m.completion),m.context_length?number.format(m.context_length):'—',m.latency_ms==null?'—':Math.round(m.latency_ms)+' ms',m.throughput_tps==null?'—':number.format(m.throughput_tps)+' t/s',age,'']){
      row.insertCell().textContent=value;
    }
    if(m.created)row.cells[7].title=new Date(m.created*1000).toISOString().slice(0,10);
    fragment.append(row);
  }
  get('rows').replaceChildren(fragment);
  get('total').textContent=matches.length+' models';
  get('status').textContent=matches.length?'Showing '+Math.min(limit,matches.length)+' of '+matches.length:'No models match these filters.';
  get('more').hidden=limit>=matches.length;
  for(const tab of get('tabs').children)tab.setAttribute('aria-pressed',String(tab.dataset.category===category));
}
function resetPage(){limit=60;draw()}
async function load(){
  const response=await fetch('/api/models');
  if(!response.ok) throw Error('Catalogue unavailable');
  models=await response.json();
  const field=document.createElement('fieldset');
  const legend=document.createElement('legend');legend.textContent='Input modalities';field.append(legend);
  for(const input of [...new Set(models.flatMap(m=>m.inputs))].sort()){
    const label=document.createElement('label'),box=document.createElement('input');
    box.type='checkbox';box.onchange=()=>{if(box.checked)selected.add(input);else selected.delete(input);resetPage()};
    label.append(box,title(input));field.append(label);
  }
  get('facets').append(field);
  function addSelect(id, labelText, options){
    const label=document.createElement('label'),select=document.createElement('select');
    select.id=id;select.onchange=resetPage;
    for(const [value,text] of options)select.add(new Option(text,value));
    label.className='select-filter';label.append(labelText,select);get('facets').append(label);
  }
  const developers=[...new Set(models.map(m=>m.id.split('/')[0]))].sort();
  addSelect('developer','Developer',[['','All developers'],...developers.map(d=>[d,d])]);
  addSelect('minimum-context','Context length',[['0','Any length'],['32000','32K or more'],['128000','128K or more'],['1000000','1M or more']]);
  for(const key of ['all',...new Set([...categories,...models.flatMap(m=>m.outputs)])]){
    const tab=document.createElement('button');tab.dataset.category=key;
    tab.textContent=title(key)+' '+(key==='all'?models.length:models.filter(m=>m.outputs.includes(key)).length);
    tab.onclick=()=>{category=key;resetPage()};get('tabs').append(tab);
  }
  for(const [key,text] of ranges){
    const label=document.createElement('label'), input=document.createElement('input');
    input.id='range-'+key;input.type='number';input.min='0';input.step='any';input.placeholder='Any';
    input.oninput=resetPage;label.className='select-filter';label.append(text,input);get('facets').append(label);
  }
  const headers=modelTable.tHead.rows[0].cells,order=get('order');
  order.replaceChildren();
  function changeSort(key,asc){
    sortField=key;sortAscending=asc;order.value=key+(asc?':asc':':desc');
    fields.forEach((field,i)=>headers[i].setAttribute('aria-sort',field===key?(asc?'ascending':'descending'):'none'));
    resetPage();
  }
  fields.forEach((key,i)=>{
    const header=headers[i],button=document.createElement('button');
    button.textContent=header.textContent;button.className='sort-column';
    button.onclick=()=>changeSort(key,key===sortField?!sortAscending:ascending.has(key));
    header.replaceChildren(button);
    for(const dir of ['asc','desc'])order.add(new Option(button.textContent+' '+(dir==='asc'?'↑':'↓'),key+':'+dir));
  });
  order.onchange=()=>{const [key,dir]=order.value.split(':');changeSort(key,dir==='asc')};
  changeSort('created',false);
  get('query').oninput=resetPage;get('more').onclick=()=>{limit+=60;draw()};
  if(matchMedia('(max-width:760px)').matches)document.querySelector('.filters details').open=false;
  if(new URLSearchParams(location.search).has('search'))get('query').focus();
  draw();
}
load().catch(()=>{get('total').textContent='Catalogue unavailable';get('status').textContent='Please reload to try again.'});




const modelTable=document.querySelector('.results table');
Array.from(modelTable.tHead.rows[0].cells).slice(1,-1).forEach((header,index)=>{
  const option=document.createElement('label'),box=document.createElement('input');
  box.type='checkbox';box.checked=true;
  box.onchange=()=>modelTable.classList.toggle('hide-column-'+(index+2),!box.checked);
  option.append(box,header.textContent);get('column-options').append(option);
});

