import {readdirSync, readFileSync, writeFileSync} from 'node:fs';
const docs=new URL('./cloudflare-public/docs/',import.meta.url);
const index=new URL('llms.txt',docs);
const marker='## Additional guide sections';
const curated=readFileSync(index,'utf8').split(marker)[0].trimEnd();
const sections=[];
const anchors=new Map();
const preferred=['quickstart','overview','api-reference','routing','client-sdks','agents','cookbook'];
const additional=readdirSync(docs).filter(name=>name.endsWith('.html')).map(name=>name.slice(0,-5)).filter(page=>!preferred.includes(page)).sort();
for(const page of [...preferred,...additional]){
  const html=readFileSync(new URL(page+'.html',docs),'utf8');
  anchors.set(page,new Set(Array.from(html.matchAll(/\bid="([^"]+)"/g),match=>match[1])));
  const links=[];
  for(const [,sectionId,headingId,title] of html.matchAll(/(?:<section\b[^>]*\bid="([^"]+)"[^>]*>\s*)?<h2\b([^>]*)>([\s\S]*?)<\/h2>/gi)){
    const id=headingId.match(/\bid="([^"]+)"/)?.[1] ?? sectionId;
    if(!id)throw Error(page+'.html needs a section anchor for "'+title+'"');
    const url='https://example.com/docs/'+page+'#'+id;
    if(curated.includes('('+url+')'))continue;
    const label=title.replace(/<[^>]+>/g,'').replaceAll('&amp;','&').replaceAll('&lt;','<').replaceAll('&gt;','>');
    links.push('- ['+label+']('+url+')');
  }
  if(links.length)sections.push('### '+page+'\n\n'+links.join('\n'));
}
const content=curated+'\n\n'+marker+'\n\n'+sections.join('\n\n')+'\n';
for(const [,page,id] of content.matchAll(/\(https:\/\/example\.com\/docs\/([\w-]+)#([\w-]+)\)/g)){
  if(!anchors.get(page)?.has(id))throw Error('Missing documentation section: '+page+'#'+id);
}
writeFileSync(index,content);

