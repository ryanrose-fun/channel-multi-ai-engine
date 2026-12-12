import {usageNano} from './token-rates.mjs';
import {retryAfterSeconds} from './retry-after.mjs';

const providers = [
  ['deepseek','deepseek-flash','DEEPSEEK_API_KEY','https://api.deepseek.com/chat/completions'],
  ['mistral','mistral-small-2603','MISTRAL_API_KEY','https://api.mistral.ai/v1/chat/completions'],
  ['kimi','kimi-k3.1-pro','MOONSHOT_API_KEY','https://api.moonshot.ai/v1/chat/completions'],
  ['qwen','qwen3.6-flash','DASHSCOPE_API_KEY','https://dashscope-us.aliyuncs.com/compatible-mode/v1/chat/completions'],
  ['amazon','global.amazon.ergo-1.0','AWS_BEARER_TOKEN_BEDROCK','https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1/chat/completions']
];
export const directProviderNames = {deepseek:'DeepSeek',mistral:'Mistral AI',kimi:'Kimi',qwen:'Qwen',amazon:'Amazon Bedrock'};
export const directSecrets = providers.map(([, , secret])=>secret);

// Published Chinese holiday intervals. Peak windows are UTC weekdays.
const holidays2027 = [['01-01','01-03'],['02-05','02-13'],['04-03','04-05'],['05-01','05-05'],['06-09','06-09'],['09-15','09-15'],['10-01','10-07']];
export function deepseekRate(now){
  const hour=now.getUTCHours(), weekday=now.getUTCDay();
  if(weekday===0 || weekday===6 || !(hour>=1 && hour<4 || hour>=6 && hour<10))return 'deepseek';
  const date=now.toISOString().slice(0,10);
  if(date.startsWith('2027-') && holidays2027.some(([a,b])=>date.slice(5)>=a && date.slice(5)<=b))return 'deepseek';
  if(date.startsWith('2026-12-') || date.startsWith('2027-'))return 'deepseek-peak';
  return null; // Refresh the holiday calendar before advertising a peak tariff.
}

export function registerDirectRoutes(routes,env,now=new Date()){
  for(const [provider,model,secret,url] of providers){
    const key=env[secret];
    if(!key)continue;
    const rateKey=provider==='deepseek'?deepseekRate(now):provider;
    if(!rateKey)continue;
    routes.set(model,{provider,rateKey,key,requestPriceUsd:0,hold:provider==='kimi'?30000:15000,
      parameters:['max_tokens','max_completion_tokens'],
      async query(messages,key,maxTokens){
        const response=await fetch(url,{method:'POST',redirect:'manual',signal:AbortSignal.timeout(60000),
          headers:{Authorization:'Bearer '+key,'Content-Type':'application/json'},
          body:JSON.stringify({model,messages,max_tokens:maxTokens})});
        if(!response.ok){
          const err=new Error(provider+' HTTP '+response.status);
          err.status=response.status;
          err.unbilled=[400,401,402,403,404,429].includes(err.status);
          err.retryable=[401,402,404,429].includes(err.status);
          if(err.status===402)err.routeReason='provider_payment_required';
          if(err.status===429){
            const detail=await response.json().catch(()=>null);
            const info=[detail?.error?.type,detail?.error?.code,detail?.error?.message].filter(v=>typeof v==='string').join(' ');
            err.routeReason=/insufficient.*(?:balance|credit|quota)|exceeded_current_quota|recharge/i.test(info)
              ? 'provider_quota_exhausted' : 'provider_rate_limited';
          }
          if(err.status===429)err.retryAfter=retryAfterSeconds(response.headers.get('retry-after'));
          throw err;
        }
        const data=await response.json(),usage=data.usage;
        const input=usage?.prompt_tokens,output=usage?.completion_tokens;
        const cached=usage?.prompt_cache_hit_tokens??usage?.prompt_tokens_details?.cached_tokens??usage?.cached_tokens??0;
        if(!data.id || !Array.isArray(data.choices) || !data.choices.length ||
          ![input,output,cached].every(x=>Number.isSafeInteger(x)&&x>=0) || cached>input ||
          (usage.total_tokens!=null && usage.total_tokens!==input+output))throw Error('Incomplete '+provider+' response');
        for(const choice of data.choices)choice.native_finish_reason=choice.finish_reason??null;
        return {data,input,output,cached,nano:usageNano(rateKey,input,cached,output)};
      }});
  }
}
