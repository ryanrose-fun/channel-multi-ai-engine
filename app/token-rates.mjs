// Channel billing rates in USD nanodollars per token.
export const tokenRates = {
  deepseek: {prompt:150, cached:3, completion:600},
  'deepseek-peak': {prompt:300, cached:6, completion:1200},
  mistral: {prompt:150, cached:15, completion:600},
  kimi: {prompt:2000, cached:200, completion:10000},
  qwen: {prompt:250, cached:25, completion:1500},
  amazon: {prompt:1000, cached:30, completion:3000},
  openai: {prompt:750, cached:75, completion:4500},
  anthropic: {prompt:1000, cached:0, completion:5000},
  'gemini-3.5-flash-lite': {prompt:300, cached:30, completion:2500},
  google: {prompt:250, cached:25, completion:1500}
};
export function usageNano(provider,input,cached,output){
  const rate=tokenRates[provider];
  return (input-cached)*rate.prompt+cached*rate.cached+output*rate.completion;
}
export function publishedTokenRate(provider,field){
  const rate=tokenRates[provider];
  if(field==='input_cache_read')return provider==='anthropic'?undefined:rate?.cached;
  return rate?.[field];
}
export function routePrice(provider){
  const rate=tokenRates[provider];
  return rate.prompt+rate.completion;
}
