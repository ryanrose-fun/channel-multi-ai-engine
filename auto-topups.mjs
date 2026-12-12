import {reply} from './accounts.mjs';
import {reconcile} from './billing.mjs';

import {unsafeSandbox} from './billing.mjs';
const enabled=env=>Boolean(env.REVOLUT_SECRET)&&!unsafeSandbox(env);
async function merchant(env,path,body,method){
 const host=env.REVOLUT_MODE==='sandbox'?'sandbox-merchant.revolut.com':'merchant.revolut.com';
 const response=await fetch('https://'+host+'/api/'+path,{method:method??(body?'POST':'GET'),headers:{Authorization:'Bearer '+env.REVOLUT_SECRET,'Content-Type':'application/json','Revolut-Api-Version':'2026-10-06'},body:body&&JSON.stringify(body)});
 if(!response.ok)throw Error('Payment service returned '+response.status);
 return response.status===204?null:response.json();
}
export async function manageTopup(req,env,agency){
 const db=env.DB;
 const row=await db.prepare('SELECT * FROM auto_topups WHERE agency=?').bind(agency).first();
 if(req.method==='GET')return reply({available:enabled(env),card:row?.last_four??null,enabled:!!row?.enabled,threshold:row?.threshold_pence??500,amount:row?.credit_pence??2000,status:row?.status??''});
 if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
 const body=await req.json().catch(()=>null);
 if(body?.action==='disable'){
   await db.prepare('UPDATE auto_topups SET enabled=0 WHERE agency=?').bind(agency).run();return reply({ok:true});
 }
 if(!enabled(env))return reply({error:'Card payments are awaiting merchant activation.'},503);
 try{
 if(body?.action==='setup'){
   let customer=row?.customer;
   if(!customer){
     const member=await db.prepare('SELECT email FROM members WHERE agency=coalesce((SELECT account FROM account_workspaces WHERE agency=?1),?1)').bind(agency).first();
     if(!member)return reply({error:'Account sign-in required'},403);
     const result=await merchant(env,'customers',{email:member.email});
     await db.prepare('INSERT INTO auto_topups(agency,customer) VALUES(?,?) ON CONFLICT(agency) DO NOTHING').bind(agency,result.id).run();
     customer=(await db.prepare('SELECT customer FROM auto_topups WHERE agency=?').bind(agency).first()).customer;
   }
   const order=await merchant(env,'orders',{amount:0,currency:'GBP',customer:{id:customer},description:'Authorise a card for Channel auto top-ups'});
   await db.prepare('UPDATE auto_topups SET setup_order=? WHERE agency=?').bind(order.id,agency).run();
   return reply({token:order.token,mode:env.REVOLUT_MODE==='sandbox'?'sandbox':'prod'});
 }
 if(body?.action==='confirm'&&row?.setup_order){
   const order=await merchant(env,'orders/'+row.setup_order);
   if(order.state!=='completed'||order.customer?.id!==row.customer)return reply({error:'Card authorisation is pending. Refresh after verification.'},409);
   const methods=await merchant(env,'customers/'+row.customer+'/payment-methods');
   const method=methods.find(m=>m.type==='card'&&m.saved_for==='merchant'&&order.payments?.some(p=>p.payment_method?.id===m.id));
   if(!method)return reply({error:'No merchant-authorised card on this order'},409);
   await db.prepare('UPDATE auto_topups SET method=?,last_four=?,setup_order=NULL,enabled=0 WHERE agency=? AND setup_order=?').bind(method.id,method.card?.card_last_four??method.last_four??'saved',agency,row.setup_order).run();
   return reply({ok:true});
 }
 if(body?.action==='enable'&&row?.method){
   if(!Number.isSafeInteger(body.threshold)||body.threshold<1||body.threshold>100000||!Number.isSafeInteger(body.amount)||body.amount<2000||body.amount>100000)return reply({error:'Choose a threshold up to £1,000 and a top-up of £20–£1,000'},400);
   const change=await db.prepare("UPDATE auto_topups SET threshold_pence=?,credit_pence=?,enabled=1,status='' WHERE agency=? AND pending IS NULL").bind(body.threshold,body.amount,agency).run();
   if(!change.meta.changes)return reply({error:'A top-up is pending. Retry after it settles.'},409);
   return reply({ok:true});
 }
 return reply({error:'Save a card before enabling automatic payments'},400);
 }catch{return reply({error:'Payment service unavailable. Check your payment status before retrying.'},502)}
}
export async function runTopups(env){
 if(!enabled(env))return;
 const db=env.DB;
 const {results}=await db.prepare(`SELECT t.* FROM auto_topups t JOIN wallets w USING(agency)
 WHERE pending IS NOT NULL OR (enabled=1 AND available+held<threshold_pence*10000) ORDER BY pending IS NULL,agency LIMIT 40`).all();
 for(const t of results){
   try{
     if(t.pending){
       const order=await db.prepare('SELECT * FROM checkout_orders WHERE id=? AND agency=?').bind(t.pending,t.agency).first();
       if(!order?.provider_id)continue;
       const remote=await merchant(env,'orders/'+order.provider_id);
       const state=await reconcile(db,order,remote);
       if(['completed','cancelled','failed'].includes(state))await db.prepare('UPDATE auto_topups SET pending=NULL,status=?,enabled=CASE WHEN ? THEN enabled ELSE 0 END WHERE agency=? AND pending=?').bind(state,Number(state==='completed'),t.agency,t.pending).run();
       continue;
     }
     const id=crypto.randomUUID(),p=t.credit_pence;
     const lock=await db.prepare(`UPDATE auto_topups SET pending=?,status='Processing' WHERE agency=? AND enabled=1 AND pending IS NULL AND method=? AND credit_pence=? AND threshold_pence=? AND EXISTS(SELECT 1 FROM wallets WHERE agency=? AND available+held<?)`).bind(id,t.agency,t.method,p,t.threshold_pence,t.agency,t.threshold_pence*10000).run();
     if(!lock.meta.changes)continue;
     const order=await merchant(env,'orders',{currency:'GBP',amount:p+Math.floor((p*45+500)/1000),customer:{id:t.customer},description:'Channel automatic credit top-up',merchant_order_data:{reference:id}});
     await db.prepare('INSERT INTO checkout_orders(id,agency,credit_pence,provider_id) VALUES(?,?,?,?)').bind(id,t.agency,p,order.id).run();
     await merchant(env,'orders/'+order.id+'/payments',{saved_payment_method:{type:'card',id:t.method,initiator:'merchant'}});
   }catch{await db.prepare("UPDATE auto_topups SET enabled=0,status='Payment requires review' WHERE agency=?").bind(t.agency).run()}
 }
}
