import {directSecrets} from './app/direct-routes.mjs';
import {reply} from './accounts.mjs';
const fee=p=>Math.floor((p*45+500)/1000);
export function unsafeSandbox(env){
  return env.REVOLUT_MODE==='sandbox' && Boolean(env.OPENAI_API_KEY || env.ANTHROPIC_API_KEY || env.GEMINI_API_KEY || directSecrets.some(name=>env[name]));
}
async function merchant(env,path,body){
  const base=env.REVOLUT_MODE==='sandbox'?'https://sandbox-merchant.revolut.com':'https://merchant.revolut.com';
  const r=await fetch(base+'/api/orders'+path,{method:body?'POST':'GET',headers:{Authorization:'Bearer '+env.REVOLUT_SECRET,'Revolut-Api-Version':'2026-10-06','Content-Type':'application/json'},body:body&&JSON.stringify(body)});
  if(!r.ok)throw Error('Merchant HTTP '+r.status);
  return r.json();
}
export async function reconcile(db,order,remote){
  if(remote.id!==order.provider_id||remote.currency!=='GBP'||remote.amount!==order.credit_pence+fee(order.credit_pence)||remote.merchant_order_data?.reference!==order.id)throw Error('Payment verification mismatch');
  if(remote.state==='completed'){
    await db.prepare('INSERT INTO topups(payment,agency,credit_pence,paid_pence) VALUES(?,?,?,?) ON CONFLICT(payment) DO NOTHING').bind('revolut:'+remote.id,order.agency,order.credit_pence,remote.amount).run();
  }
  return remote.state;
}
export async function billing(req,env,owner){
  if(owner.client!==null)return reply({error:'Workspace access required'},403);
  if(!env.REVOLUT_SECRET)return reply({error:'Card checkout is awaiting merchant activation.'},503);
  if(unsafeSandbox(env))return reply({error:'Sandbox checkout requires an isolated test deployment'},503);
  const url=new URL(req.url);
  if(req.method==='GET'){
    const order=await env.DB.prepare('SELECT * FROM checkout_orders WHERE id=? AND agency=?').bind(url.searchParams.get('order')||'',owner.agency).first();
    if(!order?.provider_id)return reply({error:'Unknown order'},404);
    const state=await reconcile(env.DB,order,await merchant(env,'/'+encodeURIComponent(order.provider_id)));
    return reply({state});
  }
  if(req.method!=='POST')return reply({error:'Use POST'},405);
  const p=(await req.json().catch(()=>null))?.credit_pence;
  if(!Number.isSafeInteger(p)||p<2000||p>100000)return reply({error:'Choose £20 to £1,000 in credits'},400);
  const id=crypto.randomUUID();
  await env.DB.prepare('INSERT INTO checkout_orders(id,agency,credit_pence) VALUES(?,?,?)').bind(id,owner.agency,p).run();
  const order=await merchant(env,'',{currency:'GBP',amount:p+fee(p),description:'Channel prepaid credits',merchant_order_data:{reference:id},redirect_url:url.origin+'/?order='+id});
  await env.DB.prepare('UPDATE checkout_orders SET provider_id=? WHERE id=?').bind(order.id,id).run();
  return reply({url:order.checkout_url,id});
}
export async function reconcilePending(env){
  if(!env.REVOLUT_SECRET || unsafeSandbox(env))return;
  const {results}=await env.DB.prepare("SELECT o.* FROM checkout_orders o WHERE provider_id IS NOT NULL AND resolved=0 ORDER BY checked_at,id LIMIT 20").all();
  for(const order of results){
    try{
      const state=await reconcile(env.DB,order,await merchant(env,'/'+encodeURIComponent(order.provider_id)));
      await env.DB.prepare('UPDATE checkout_orders SET checked_at=unixepoch(),resolved=? WHERE id=?').bind(['completed','failed','cancelled'].includes(state)?1:0,order.id).run();
    }catch{await env.DB.prepare('UPDATE checkout_orders SET checked_at=unixepoch() WHERE id=?').bind(order.id).run();}
  }
}
