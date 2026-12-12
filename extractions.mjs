function schemaError(schema,depth=0){
  if(depth>8||!schema||typeof schema!=='object'||Array.isArray(schema))return 'Supply a JSON Schema object';
  const allowed=new Set(['type','properties','required','additionalProperties','items','enum','description','title']);
  if(Object.keys(schema).some(key=>!allowed.has(key)))return 'Unsupported JSON Schema keyword';
  if(!['object','array','string','integer','number','boolean'].includes(schema.type))return 'Use a supported JSON Schema type';
  if(schema.type==='object'){
    if(!schema.properties||typeof schema.properties!=='object'||Array.isArray(schema.properties)||schema.additionalProperties!==false)
      return 'Object schemas require properties and additionalProperties:false';
    if(schema.required!==undefined&&(!Array.isArray(schema.required)||new Set(schema.required).size!==schema.required.length||schema.required.some(name=>typeof name!=='string'||!Object.hasOwn(schema.properties,name))))
      return 'Object schema required fields must name defined properties';
    for(const child of Object.values(schema.properties)){const error=schemaError(child,depth+1);if(error)return error;}
  }
  if(schema.type==='array'){
    if(!schema.items)return 'Array schemas require items';
    const error=schemaError(schema.items,depth+1);if(error)return error;
  }
  if(schema.enum!==undefined&&(!Array.isArray(schema.enum)||!schema.enum.length))return 'enum must be a non-empty array';
  return null;
}
function conforms(value,schema){
  if(schema.enum&&!schema.enum.some(item=>JSON.stringify(item)===JSON.stringify(value)))return false;
  if(schema.type==='object')return value!==null&&typeof value==='object'&&!Array.isArray(value)&&
    (schema.required??[]).every(key=>Object.hasOwn(value,key))&&Object.keys(value).every(key=>Object.hasOwn(schema.properties,key)&&conforms(value[key],schema.properties[key]));
  if(schema.type==='array')return Array.isArray(value)&&value.every(item=>conforms(item,schema.items));
  if(schema.type==='integer')return Number.isSafeInteger(value);
  if(schema.type==='number')return typeof value==='number'&&Number.isFinite(value);
  if(schema.type==='string')return typeof value==='string';
  if(schema.type==='boolean')return typeof value==='boolean';
  return false;
}
export async function createExtraction(req,reply,dispatch){
  if(req.method!=='POST')return reply({error:'Use POST'},405);
  const body=await req.json().catch(()=>null);
  if(!body||Object.keys(body).some(key=>!['model','input','schema','provider'].includes(key))||
    typeof body.model!=='string'||!body.model||typeof body.input!=='string'||!body.input.trim()||
    !body.schema||typeof body.schema!=='object'||Array.isArray(body.schema))
    return reply({error:'Supply model, non-empty input and a JSON Schema object'},400);
  const invalid=schemaError(body.schema);
  if(invalid)return reply({error:invalid},400);
  if(body.provider!==undefined&&(!body.provider||typeof body.provider!=='object'||Array.isArray(body.provider)))
    return reply({error:'provider must be an object'},400);
  const payload={model:body.model,messages:[{role:'user',content:body.input}],response_format:{
    type:'json_schema',json_schema:{name:'channel_extraction',strict:true,schema:body.schema}
  },...(body.provider!==undefined?{provider:body.provider}:{})};
  const response=await dispatch(payload);
  const result=await response.json();
  if(!response.ok)return reply(result,response.status,Object.fromEntries(response.headers));
  let output;
  try{output=JSON.parse(result.choices?.[0]?.message?.content??'');}catch{return reply({error:'The model returned invalid JSON',channel:result.channel},502,{'x-should-retry':'false'});}
  if(!conforms(output,body.schema))return reply({error:'The model output did not match the requested schema',channel:result.channel},502,{'x-should-retry':'false'});
  return reply({output,usage:result.usage,channel:result.channel},200,Object.fromEntries(response.headers));
}
