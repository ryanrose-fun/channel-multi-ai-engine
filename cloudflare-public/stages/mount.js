/* Compile the supplied stage markup once. Only named values and dotted fields
   are resolved, including the event handlers supplied by HomepageStages. */
function binding(source){
  const parts=source.split(/({{\s*[\w.]+\s*}})/g).map(part=>{
    if(!part.startsWith('{{'))return part;
    const fields=part.slice(2,-2).trim().split('.');
    return scope=>fields.reduce((value,field)=>value?.[field],scope);
  });
  if(parts.length===3&&!parts[0]&&!parts[2])return parts[1];
  return scope=>parts.map(part=>typeof part==='function'?part(scope):part).join('');
}
function compileStage(node){
  if(node.nodeType===Node.TEXT_NODE)return binding(node.textContent);
  const tag=node.localName;
  const children=[...node.childNodes].filter(n=>n.nodeType===1||n.nodeType===3).map(compileStage);
  if(tag==='sc-if'){
    const visible=binding(node.getAttribute('value'));
    return scope=>visible(scope)?children.map(child=>child(scope)):null;
  }
  if(tag==='sc-for'){
    const rows=binding(node.getAttribute('list')),name=node.getAttribute('as');
    return scope=>(rows(scope) ?? []).map((row,index)=>React.createElement(React.Fragment,{key:index},...children.map(child=>child({...scope,[name]:row}))));
  }
  const names={viewbox:'viewBox',class:'className',onclick:'onClick','stroke-width':'strokeWidth','stroke-linecap':'strokeLinecap'};
  const props=[...node.attributes].map(({name,value})=>{
    if(name==='style'){
      const css=value.split(';').filter(s=>s.includes(':')).map(s=>{
        const colon=s.indexOf(':');
        return [s.slice(0,colon).trim().replace(/-([a-z])/g,(_,c)=>c.toUpperCase()),binding(s.slice(colon+1).trim())];
      });
      return [name,scope=>Object.fromEntries(css.map(([key,read])=>[key,read(scope)]))];
    }
    return [names[name]||name,binding(value)];
  });
  return scope=>React.createElement(tag,Object.fromEntries(props.map(([name,read])=>[name,read(scope)])),...children.map(child=>child(scope)));
}
const renderTemplate=compileStage(document.getElementById('stage-template').content.firstElementChild);
const stageRoot=document.getElementById('homepage-stages').attachShadow({mode:'open'});
const sheet=document.createElement('link');
sheet.rel='stylesheet';sheet.href='/stages/stages.css?v=run-count-1';
const mount=document.createElement('div');stageRoot.append(sheet,mount);
ReactDOM.createRoot(mount).render(React.createElement(HomepageStages));
stageRoot.addEventListener('click',event=>{
  if(event.target.closest('[data-key-link]')&&!event.ctrlKey&&!event.metaKey){
    event.preventDefault();document.querySelector('.hero-actions a.cta').click();
  }
});
function scrollToStage(){
  const target=stageRoot.getElementById(location.hash.slice(1));
  if(target)target.scrollIntoView();
}
window.addEventListener('hashchange',scrollToStage);
window.addEventListener('load',scrollToStage);
document.addEventListener('click',event=>{
  const link=event.target.closest?.('a[href^="#"]');
  if(link?.hash===location.hash)scrollToStage();
});
