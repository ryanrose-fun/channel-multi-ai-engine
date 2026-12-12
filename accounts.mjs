export const reply=(body,status=200,headers={})=>Response.json(body,{status,headers:{'Cache-Control':'no-store',...headers}});
const hex=bytes=>Array.from(new Uint8Array(bytes),b=>b.toString(16).padStart(2,'0')).join('');
const random=n=>hex(crypto.getRandomValues(new Uint8Array(n)));
const encode=value=>new TextEncoder().encode(value);
const digest=async value=>hex(await crypto.subtle.digest('SHA-256',encode(value)));
const cookieName='__Host-channel';
const cookie=(token,age)=>cookieName+'='+token+'; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age='+age;
const sessionToken=req=>(req.headers.get('Cookie')||'').match(/(?:^|; )__Host-channel=([0-9a-f]{64})(?:;|$)/)?.[1];

export async function sessionOwner(req,env){
  const token=sessionToken(req);
  if(!token)return null;
  return env.DB.prepare('SELECT agency,NULL client FROM sessions WHERE digest=? AND expires>unixepoch()').bind(await digest(token)).first();
}
async function verifier(password,salt){
  const key=await crypto.subtle.importKey('raw',encode(password),'PBKDF2',false,['deriveBits']);
  return hex(await crypto.subtle.deriveBits({name:'PBKDF2',hash:'SHA-256',salt:encode(salt),iterations:100000},key,256));
}
export async function auth(req,env,path){
  if(req.method!=='POST')return reply({error:'POST required'},405);
  if(path==='/auth/logout'){
    const token=sessionToken(req);
    if(token)await env.DB.prepare('DELETE FROM sessions WHERE digest=?').bind(await digest(token)).run();
    return reply({ok:true},200,{'Set-Cookie':cookie('',0)});
  }
  if(!['/auth/signup','/auth/login'].includes(path))return reply({error:'Unknown endpoint'},404);
  if(!(await env.AUTH_LIMIT.limit({key:req.headers.get('CF-Connecting-IP')||'local'})).success)return reply({error:'Try again in a minute'},429);
  const body=await req.json().catch(()=>null),email=String(body?.email||'').trim().toLowerCase(),password=body?.password;
  if(!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)||email.length>254||typeof password!=='string'||password.length>256||password.length<12)return reply({error:'Enter an email and a password of 12–256 characters'},400);
  let agency;const statements=[];
  if(path==='/auth/signup'){
    agency=crypto.randomUUID();const salt=random(16);
    statements.push(env.DB.prepare('INSERT INTO wallets(agency) VALUES(?)').bind(agency),
      env.DB.prepare('INSERT INTO members VALUES(?,?,?,?)').bind(email,agency,salt,await verifier(password,salt)));
  }else{
    const user=await env.DB.prepare('SELECT agency,salt,verifier FROM members WHERE email=?').bind(email).first();
    const supplied=await verifier(password,user?.salt||'00000000000000000000000000000000');
    if(!user||!crypto.subtle.timingSafeEqual(encode(user.verifier),encode(supplied)))return reply({error:'Invalid email or password'},401);
    agency=user.agency;
  }
  const token=random(32),age=604800;
  statements.push(env.DB.prepare('INSERT INTO sessions VALUES(?,?,unixepoch()+?)').bind(await digest(token),agency,age));
  try{await env.DB.batch(statements);}catch(e){if(String(e).includes('UNIQUE constraint'))return reply({error:'Account already exists. Sign in instead.'},409);throw e;}
  return reply({ok:true},200,{'Set-Cookie':cookie(token,age)});
}

export {cookie,digest,random,sessionToken};
