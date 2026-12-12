import {retryAfterSeconds} from './retry-after.mjs';
import {validateProviderLists} from '../provider-lists.mjs';

export const embeddingModel = 'text-embedding-3-small';
// Standard input pricing in USD nanodollars per token ($0.02 per million).
export const embeddingInputRate = 20;
export const embeddingLimits=Object.freeze({max_inputs:64,max_input_bytes:32768,max_dimensions:1536});

export function embeddingRequest(body) {
  if (![embeddingModel, 'openai/'+embeddingModel].includes(body?.model))
    throw Error('Select the text-embedding-3-small model');
  if (Object.keys(body).some(key => !['model','input','dimensions','encoding_format','provider'].includes(key)))
    throw Error('Unsupported embedding request field');
  if(body.provider!==undefined){
    const policy=body.provider;
    if(!policy || typeof policy!=='object' || Array.isArray(policy) ||
       Object.keys(policy).some(key=>!['data_collection','zdr','region','max_price','only','ignore'].includes(key)))
      throw Error('Embedding provider options are data_collection, zdr, region, max_price, only and ignore');
    if(policy.region!==undefined){
      if(!['uk','eu','us'].includes(policy.region))throw Error('Choose one processing region: uk, eu or us');
      // The only configured upstream is the global OpenAI embeddings endpoint.
      throw Error('No embedding route meets the requested processing region');
    }
    validateProviderLists(policy,new Set(['openai','anthropic','google']),['only','ignore']);
    if((policy.only && !policy.only.includes('openai')) || policy.ignore?.includes('openai'))
      throw Error('No eligible embedding provider');
    if(policy.max_price!==undefined){
      const ceiling=policy.max_price;
      const rates={prompt:embeddingInputRate/1000,completion:0,request:0};
      if(!ceiling || typeof ceiling!=='object' || Array.isArray(ceiling) || !Object.keys(ceiling).length ||
          Object.entries(ceiling).some(([key,value])=>!Object.hasOwn(rates,key) || !Number.isFinite(value) || value<0))
        throw Error('Use non-negative numeric prompt, completion or request ceilings for embeddings');
      if(Object.entries(ceiling).some(([key,value])=>rates[key]>value))
        throw Error('No embedding route meets the requested price');
    }
    if(policy.data_collection!==undefined && !['allow','deny'].includes(policy.data_collection))
      throw Error('data_collection must be allow or deny');
    if(policy.zdr!==undefined && typeof policy.zdr!=='boolean')throw Error('zdr must be boolean');
    if(policy.data_collection==='deny' || policy.zdr===true)
      throw Error('No embedding route meets the requested data policy');
  }
  const inputs = Array.isArray(body.input) ? body.input : [body.input];
  if (!inputs.length || inputs.length > embeddingLimits.max_inputs || inputs.some(value => typeof value !== 'string' || !value.trim()))
    throw Error('Supply one to '+embeddingLimits.max_inputs+' non-empty text inputs');
  const encoder = new TextEncoder();
  if (inputs.reduce((bytes,value) => bytes+encoder.encode(value).length,0) > embeddingLimits.max_input_bytes)
    throw Error('Embedding inputs exceed '+embeddingLimits.max_input_bytes+' UTF-8 bytes');
  const dimensions = body.dimensions === undefined ? embeddingLimits.max_dimensions : body.dimensions;
  if (!Number.isInteger(dimensions) || dimensions < 1 || dimensions > embeddingLimits.max_dimensions)
    throw Error('Choose one to '+embeddingLimits.max_dimensions+' dimensions');
  if (body.encoding_format !== undefined && !['float','base64'].includes(body.encoding_format))
    throw Error('Use float or base64 encoding');
  return {model:embeddingModel,input:inputs,dimensions,encoding_format:body.encoding_format ?? 'float'};
}

export async function queryEmbeddings(request, apiKey) {
  const response = await fetch('https://api.openai.com/v1/embeddings',{
    method:'POST',signal:AbortSignal.timeout(60000),
    headers:{Authorization:'Bearer '+apiKey,'Content-Type':'application/json'},
    body:JSON.stringify({...request,encoding_format:'float'})
  });
  if (!response.ok) {
    const error = new Error('Embedding provider returned HTTP '+response.status);
    error.status = response.status;
    error.unbilled = [400,401,402,403,404,429].includes(response.status);
    if (response.status === 429) error.retryAfter = retryAfterSeconds(response.headers.get('retry-after'));
    throw error;
  }
  const result = await response.json();
  const count = request.input.length;
  if (result.model !== request.model || !Array.isArray(result.data) || result.data.length !== count)
    throw Error('Incomplete embedding response');
  const data = [...result.data].sort((a,b) => a.index-b.index);
  for (const [index,item] of data.entries()) {
    if (item?.index !== index || !Array.isArray(item.embedding) || item.embedding.length !== request.dimensions ||
        !item.embedding.every(Number.isFinite)) throw Error('Invalid embedding vector');
    item.object='embedding';
    if (request.encoding_format === 'base64') {
      const bytes = new Uint8Array(request.dimensions * 4);
      const view = new DataView(bytes.buffer);
      item.embedding.forEach((value, offset) => view.setFloat32(offset * 4, value, true));
      item.embedding = btoa(String.fromCharCode(...bytes));
    }
  }
  const tokens = result.usage?.prompt_tokens;
  if (!Number.isSafeInteger(tokens) || tokens < 1 || result.usage.total_tokens !== tokens)
    throw Error('Incomplete embedding usage');
  const id = response.headers.get('x-request-id');
  if (!id) throw Error('Missing embedding provider request ID');
  const nano = tokens * embeddingInputRate;
  if (!Number.isSafeInteger(nano)) throw Error('Invalid embedding charge');
  return {
    data:{id,object:'list',model:request.model,data,usage:{prompt_tokens:tokens,total_tokens:tokens}},
    input:tokens,cached:0,output:0,nano
  };
}
