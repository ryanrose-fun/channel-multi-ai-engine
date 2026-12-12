import {cookie,digest,random,reply,sessionOwner} from './accounts.mjs';

const providers={
  google:{auth:'https://accounts.google.com/o/oauth2/v2/auth',token:'https://oauth2.googleapis.com/token',scope:'openid email'},
  github:{auth:'https://github.com/login/oauth/authorize',token:'https://github.com/login/oauth/access_token',scope:'read:user user:email'}
};
const base='https://app.example.com';
const ticketCookie=(value,age)=>'__Host-channel-oauth='+value+'; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age='+age;
function redirect(url,clear=false){
  const headers=new Headers({Location:url,'Cache-Control':'no-store','Referrer-Policy':'no-referrer'});
  if(clear)headers.append('Set-Cookie',ticketCookie('',0));
  return new Response(null,{status:303,headers});
}
async function json(url,options){
  const r=await fetch(url,options);
  if(!r.ok)throw Error('Provider unavailable');
  return r.json();
}
async function identity(provider,token){
  const headers={Authorization:'Bearer '+token,Accept:'application/json','User-Agent':'Channel-Auth'};
  if(provider==='google'){
    const user=await json('https://openidconnect.googleapis.com/v1/userinfo',{headers});
    return {subject:user.sub,email:user.email_verified===true?user.email:null};
  }
  const user=await json('https://api.github.com/user',{headers});
  const emails=await json('https://api.github.com/user/emails',{headers});
  return {subject:Number.isSafeInteger(user.id)?String(user.id):null,email:emails.find(e=>e.primary&&e.verified)?.email};
}
export async function oauth(req,env){
  const url=new URL(req.url);
  if(req.method!=='GET')return reply({error:'Use GET'},405);
  const configured=p=>Boolean(env[p.toUpperCase()+'_CLIENT_ID']&&env[p.toUpperCase()+'_CLIENT_SECRET']);
  if(url.pathname==='/auth/providers')return reply(Object.fromEntries(Object.keys(providers).map(p=>[p,configured(p)])));
  const match=url.pathname.match(/^\/auth\/oauth\/(google|github)\/(start|callback)$/);
  if(!match)return reply({error:'Unknown provider'},404);
  const [,provider,action]=match,spec=providers[provider];
  const fail=reason=>redirect(base+'/workspace?auth_error='+reason,true);
  if(!configured(provider))return fail('unavailable');
  const client=env[provider.toUpperCase()+'_CLIENT_ID'],callback=base+'/auth/oauth/'+provider+'/callback';
  const owner=await sessionOwner(req,env);
  if(action==='start'){
    const state=random(32),verifier=random(32);
    const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(verifier));
    const challenge=btoa(String.fromCharCode(...new Uint8Array(hash))).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'');
    const dest=new URL(spec.auth);
    dest.search=new URLSearchParams({response_type:'code',scope:spec.scope,client_id:client,redirect_uri:callback,state,code_challenge:challenge,code_challenge_method:'S256'});
    const result=redirect(dest.toString());
    result.headers.append('Set-Cookie',ticketCookie([provider,state,verifier,owner?.agency||'guest'].join('.'),600));
    return result;
  }
  const ticket=(req.headers.get('Cookie')||'').match(/(?:^|; )__Host-channel-oauth=([^;]+)/)?.[1]?.split('.');
  if(!ticket||ticket[0]!==provider||ticket[1]!==url.searchParams.get('state')||ticket[3] !== (owner?.agency||'guest'))return fail('expired');
  if(!url.searchParams.get('code'))return fail('cancelled');
  try{
    const data=await json(spec.token,{method:'POST',headers:{Accept:'application/json'},body:new URLSearchParams({grant_type:'authorization_code',client_id:client,client_secret:env[provider.toUpperCase()+'_CLIENT_SECRET'],code:url.searchParams.get('code'),redirect_uri:callback,code_verifier:ticket[2]})});
    if(!data.access_token)return fail('expired');
    const user=await identity(provider,data.access_token);
    if(!user.subject||!user.email)return fail('email');
    const email=user.email.trim().toLowerCase(),db=env.DB;
    const known=await db.prepare('SELECT agency FROM oauth_identities WHERE provider=? AND subject=?').bind(provider,user.subject).first();
    const statements=[];
    let agency=known?.agency;
    if(agency&&owner&&owner.agency!==agency)return fail('conflict');
    if(!agency){
      const member=await db.prepare('SELECT agency FROM members WHERE email=?').bind(email).first();
      if(member&&member.agency!==owner?.agency)return fail('link');
      if(owner&&member?.agency!==owner.agency)return fail('conflict');
      agency=member?.agency||crypto.randomUUID();
      if(!member){
        statements.push(db.prepare('INSERT INTO wallets(agency) VALUES(?)').bind(agency),db.prepare('INSERT INTO members(email,agency,salt,verifier) VALUES(?,?,?,?)').bind(email,agency,random(16),random(32)));
      }
      statements.push(db.prepare('INSERT INTO oauth_identities(provider,subject,agency) VALUES(?,?,?)').bind(provider,user.subject,agency));
    }
    const session=random(32),age=604800;
    statements.push(db.prepare('INSERT INTO sessions VALUES(?,?,unixepoch()+?)').bind(await digest(session),agency,age));
    await db.batch(statements);
    const result=redirect(base+'/workspace',true);
    result.headers.append('Set-Cookie',cookie(session,age));
    return result;
  }catch{return fail('retry')}
}

