import {selectRoutes} from './routing.mjs';

export async function manageRouting(req,db,agency,routes,reply){
  const models=[...routes].filter(([,r])=>r.key).map(([id])=>id);
  if(req.method==='GET'){
    const row=await db.prepare('SELECT config FROM workspace_routing WHERE agency=?').bind(agency).first();
    return reply({models,settings:JSON.parse(row?.config??'{}')});
  }
  if(req.method!=='POST')return reply({error:'Use GET or POST'},405);
  const data=await req.json().catch(()=>null);
  if(!data || !['','channel/auto',...models].includes(data.model) ||
    !['','price'].includes(data.sort) || typeof data.locked!=='boolean' ||
    !['','low'].includes(data.cost_tier) ||
    ![data.allowed_models,data.excluded_models].every(Array.isArray))
    return reply({error:'Check the routing settings.'},400);
  const {model,sort,locked,cost_tier,allowed_models,excluded_models}=data;
  const rule={id:'auto-router'};
  if(cost_tier)rule.cost_tier=cost_tier;
  if(allowed_models.length)rule.allowed_models=allowed_models;
  if(excluded_models.length)rule.excluded_models=excluded_models;
  try{
    const plan=selectRoutes({model:'channel/auto',plugins:[rule]},routes);
    if(!plan.some(r=>r.key))throw Error('No connected models match these lists.');
  }catch(e){return reply({error:e.message},400)}
  const settings={model,sort,locked,rule};
  await db.prepare('INSERT INTO workspace_routing(agency,config) VALUES(?,?) ON CONFLICT(agency) DO UPDATE SET config=excluded.config').bind(agency,JSON.stringify(settings)).run();
  return reply({settings});
}
