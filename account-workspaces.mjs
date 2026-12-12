import {digest,sessionOwner,sessionToken,reply} from './accounts.mjs';

export async function accountWorkspaces(req,env,workspaceId=null){
  const account=await sessionOwner(req,env);
  if(!account || req.headers.has('Authorization'))return reply({error:'Sign in with your account'},401);
  if(workspaceId!==null && !['GET','PATCH'].includes(req.method))return reply({error:'Use GET or PATCH'},405);
  const db=env.DB, session=await digest(sessionToken(req));
  if(req.method==='GET'){
    const {results}=await db.prepare(`WITH owned AS (
      SELECT agency,'Default Workspace' name,email FROM members WHERE agency=?
      UNION ALL SELECT agency,name,NULL FROM account_workspaces WHERE account=?)
      SELECT owned.*, (SELECT COUNT(*) FROM channel_keys k WHERE k.agency=owned.agency AND client IS NOT NULL) keys,
      (SELECT COALESCE(SUM(actual),0) FROM settlements JOIN reservations USING(request) WHERE reservations.agency=owned.agency) spend
      FROM owned WHERE (?3 IS NULL OR owned.agency=?3)`).bind(account.agency,account.agency,workspaceId).all();
    if(workspaceId!==null)return results.length?reply({workspace:results[0]}):reply({error:'Unknown workspace'},404);
    const selected=await db.prepare('SELECT agency FROM workspace_selection WHERE session=?').bind(session).first();
    return reply({workspaces:results,selected:selected?.agency??account.agency});
  }
  const rename=workspaceId!==null && req.method==='PATCH';
  if(req.method!=='POST' && !rename)return reply({error:'Use GET or POST'},405);
  const body=await req.json().catch(()=>null);
  if(rename && (typeof body?.name!=='string' || Object.keys(body).length!==1))return reply({error:'Supply a workspace name'},400);
  if(typeof body?.name==='string'){
    const name=body.name.trim();
    if(!name||name.length>80||name==='Default Workspace')return reply({error:'Choose a distinct workspace name up to 80 characters'},400);
    const id=workspaceId??crypto.randomUUID();
    try{
      if(rename){
        if(id===account.agency)return reply({error:'The default workspace has a fixed name'},400);
        const updated=await db.prepare('UPDATE account_workspaces SET name=? WHERE agency=? AND account=?').bind(name,id,account.agency).run();
        return updated.meta.changes?reply({agency:id,name}):reply({error:'Unknown workspace'},404);
      }
      await db.batch([db.prepare('INSERT INTO wallets(agency) VALUES(?)').bind(id),
      db.prepare('INSERT INTO account_workspaces VALUES(?,?,?)').bind(id,account.agency,name)]);}
    catch(e){if(String(e).includes('UNIQUE constraint'))return reply({error:'Workspace name already exists'},409);throw e;}
    return reply({agency:id},201);
  }
  if(body?.agency===account.agency)await db.prepare('DELETE FROM workspace_selection WHERE session=?').bind(session).run();
  else{
    if(typeof body?.agency!=='string')return reply({error:'Select a workspace'},400);
    const change=await db.prepare('INSERT OR REPLACE INTO workspace_selection SELECT ?,agency FROM account_workspaces WHERE agency=? AND account=?').bind(session,body.agency,account.agency).run();
    if(!change.meta.changes)return reply({error:'Unknown workspace'},404);
  }
  return reply({ok:true});
}
