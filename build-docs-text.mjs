import {readdirSync, readFileSync, writeFileSync} from 'node:fs';
import {dirname, extname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import vm from 'node:vm';

const root=dirname(fileURLToPath(import.meta.url));
const docs=join(root,'cloudflare-public','docs');
const base='https://example.com/docs/';

function decodeEntities(text){
  return text.replace(/&(#(?:x[\da-f]+|\d+)|[a-z]+);/gi,(match,entity)=>{
    if(entity[0]==='#'){
      const hex=entity[1]?.toLowerCase()==='x';
      const point=Number.parseInt(entity.slice(hex?2:1),hex?16:10);
      return Number.isFinite(point)?String.fromCodePoint(point):match;
    }
    return ({amp:'&',lt:'<',gt:'>',quot:'"',apos:"'",nbsp:'\u00a0',copy:'©',reg:'®',trade:'™',pound:'£',euro:'€',mdash:'—',ndash:'–',hellip:'…',lsquo:'‘',rsquo:'’',ldquo:'“',rdquo:'”'})[entity.toLowerCase()]??match;
  });
}

function codeBlock(text,language=''){
  const runs=[...text.matchAll(/`+/g)].map(match=>match[0].length);
  const fence='`'.repeat(Math.max(3,...runs.map(size=>size+1)));
  return `${fence}${language}\n${text}${text.endsWith('\n')?'':'\n'}${fence}`;
}

function extractGuide(html,pageUrl){
  const output=[];let active=false,skipDepth=0,pre=null,link='';
  const tokens=html.match(/<!--[\s\S]*?-->|<![^>]*>|<\/?[a-z][^>]*>|[^<]+|</gi)??[];
  for(const token of tokens){
    if(token.startsWith('<!--')||/^<!/.test(token))continue;
    const tag=token.match(/^<\/?([a-z][\w:-]*)\b([^>]*)>$/i);
    if(!tag){if(active&&!skipDepth){const data=decodeEntities(token);(pre===null?output:pre).push(data);}continue;}
    const closing=token.startsWith('</');
    const name=tag[1].toLowerCase();
    if(!closing){
      const attrs=Object.fromEntries([...tag[2].matchAll(/([\w:-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g)].map(m=>[m[1].toLowerCase(),decodeEntities(m[2]??m[3]??m[4]??'')]));
      if(name==='main')active=true;
      if(['aside','script','style','nav'].includes(name))skipDepth++;
      if(!active||skipDepth)continue;
      if(name==='pre')pre=[];
      else if(pre!==null){if(name==='br')pre.push('\n');}
      else if(/^h[1-4]$/.test(name))output.push(`\n\n${'#'.repeat(Number(name[1]))} `);
      else if(['p','dd','dt','tr','li','br'].includes(name))output.push('\n');
      else if(['th','td'].includes(name))output.push(' | ');
      else if(name==='a')link=new URL(attrs.href??'',pageUrl).href;
    }else{
      if(['aside','script','style','nav'].includes(name)){skipDepth=Math.max(0,skipDepth-1);continue;}
      if(skipDepth)continue;
      if(name==='pre'&&pre!==null){output.push(`\n\n${codeBlock(pre.join(''))}\n`);pre=null;}
      if(name==='main')active=false;
      if(active&&name==='a'&&link){output.push(` (${link})`);link='';}
    }
  }
  return output.join('').trim();
}

const preferred=['quickstart','overview','routing','api-reference','client-sdks','agents','cookbook'];
const pages=[...preferred,...readdirSync(docs,{withFileTypes:true}).filter(entry=>entry.isFile()&&extname(entry.name)==='.html').map(entry=>entry.name.slice(0,-5)).filter(page=>!preferred.includes(page)).sort()];
const sections=[];
for(const page of pages){
  const pageUrl=base+page;
  sections.push(`${pageUrl}\n${extractGuide(readFileSync(join(docs,`${page}.html`),'utf8'),pageUrl)}`);
  if(page==='agents'){
    const example=join(docs,'stock-lookup.mjs');
    sections.push(`## Runnable stock lookup\nstock-lookup.mjs\n${codeBlock(readFileSync(example,'utf8'),'javascript')}`);
  }
  if(page==='quickstart'){
    const script=readFileSync(join(docs,'samples.js'),'utf8').split('const tabs=document.querySelector',1)[0];
    const samples=vm.runInNewContext(`(()=>{${script}\n;return samples})()`,{}, {timeout:1000});
    if(Object.keys(samples).length!==7)throw new Error(`Expected 7 quickstart language samples; found ${Object.keys(samples).length}`);
    const languages={'.rs':'rust','.py':'python','.cpp':'cpp','.ts':'typescript','.sh':'bash','.go':'go'};
    for(const [name,sample] of Object.entries(samples)){
      const formats={code:languages[extname(sample.file)],build:'cmake'};
      const parts=[['setup','Setup'],['code',sample.file],['build','CMakeLists.txt'],['run','Run']].filter(([key])=>sample[key]).map(([key,label])=>`${label}\n${codeBlock(sample[key],formats[key]??'')}`);
      sections.push(`## ${name}\n${parts.join('\n\n')}`);
    }
  }
}
const text=sections.join('\n\n')+'\n';
const output=join(docs,'llms-full.txt');
writeFileSync(output,text,'utf8');
console.log(`${text.length} characters from ${pages.length} guides and 7 language examples`);

