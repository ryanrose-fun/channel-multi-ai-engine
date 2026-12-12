function base64url(bytes){
  let binary='';
  for(const byte of bytes)binary+=String.fromCharCode(byte);
  return btoa(binary).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'');
}
function validRedirect(value){
  if(typeof value!=='string'||value.length>2048)return false;
  try{
    const url=new URL(value);
    return url.protocol==='https:'&&!url.username&&!url.password&&!url.hash;
  }catch{return false}
}
export async function delegatedKeys(req,db,agency,reply){
  const path=new URL(req.url).pathname;
  if(req.method!=='POST')return reply({error:'Use POST'},405);
  const body=await req.json().catch(()=>null);
  if(path==='/v1/auth/keys'){
    if(!body||Object.keys(body).some(key=>!['challenge','challenge_method','redirect_uri'].includes(key))||
       body.challenge_method!=='S256'||typeof body.challenge!=='string'||! /^[A-Za-z0-9_-]{43}$/.test(body.challenge)||!validRedirect(body.redirect_uri))
      return reply({error:'Supply an S256 PKCE challenge and an HTTPS redirect_uri'},400);
    const code='c_'+Array.from(crypto.getRandomValues(new Uint8Array(32)),byte=>byte.toString(16).padStart(2,'0')).join('');
    const codeHash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(code));
    const codeDigest=Array.from(new Uint8Array(codeHash),byte=>byte.toString(16).padStart(2,'0')).join('');
    await db.prepare('INSERT INTO delegated_auth_codes(code_digest,agency,challenge,redirect_uri,expires_at) VALUES(?,?,?, ?,unixepoch()+300)')
      .bind(codeDigest,agency,body.challenge,body.redirect_uri).run();
    return reply({code,expires_in:300},201);
  }
  if(path==='/v1/auth/keys/exchange'){
    if(!body||Object.keys(body).some(key=>!['code','code_verifier','redirect_uri'].includes(key))||
       typeof body.code!=='string'||!/^c_[a-f0-9]{64}$/.test(body.code)||
       typeof body.code_verifier!=='string'||body.code_verifier.length<43||body.code_verifier.length>128||
       !/^[\x21-\x7e]+$/.test(body.code_verifier)||!validRedirect(body.redirect_uri))
      return reply({error:'Supply an authorization code, PKCE verifier and redirect_uri'},400);
    const codeHash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(body.code));
    const codeDigest=Array.from(new Uint8Array(codeHash),byte=>byte.toString(16).padStart(2,'0')).join('');
    const verifierHash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(body.code_verifier));
    if(base64url(new Uint8Array(verifierHash))!== (await db.prepare('SELECT challenge FROM delegated_auth_codes WHERE code_digest=? AND agency=? AND redirect_uri=? AND expires_at>unixepoch()').bind(codeDigest,agency,body.redirect_uri).first())?.challenge)
      return reply({error:'Invalid, expired or already exchanged authorization code'},400);
    const client='delegated-'+codeDigest.slice(0,24);
    const token='ch_'+Array.from(crypto.getRandomValues(new Uint8Array(32)),byte=>byte.toString(16).padStart(2,'0')).join('');
    const tokenHash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(token));
    const keyDigest=Array.from(new Uint8Array(tokenHash),byte=>byte.toString(16).padStart(2,'0')).join('');
    const results=await db.batch([
      db.prepare('INSERT OR IGNORE INTO clients(agency,client) SELECT agency,? FROM delegated_auth_codes WHERE code_digest=? AND agency=? AND redirect_uri=? AND expires_at>unixepoch() AND challenge=?')
        .bind(client,codeDigest,agency,body.redirect_uri,base64url(new Uint8Array(verifierHash))),
      db.prepare('INSERT INTO channel_keys(digest,agency,client) SELECT ?,agency,? FROM delegated_auth_codes WHERE code_digest=? AND agency=? AND redirect_uri=? AND expires_at>unixepoch() AND challenge=?')
        .bind(keyDigest,client,codeDigest,agency,body.redirect_uri,base64url(new Uint8Array(verifierHash))),
      db.prepare('DELETE FROM delegated_auth_codes WHERE code_digest=? AND agency=? AND redirect_uri=? AND expires_at>unixepoch() AND challenge=?')
        .bind(codeDigest,agency,body.redirect_uri,base64url(new Uint8Array(verifierHash)))
    ]);
    if(!results[1]?.meta?.changes)return reply({error:'Invalid, expired or already exchanged authorization code'},400);
    return reply({key:token,client,scope:'client'},200);
  }
  return reply({error:'Unknown delegated key endpoint'},404);
}
