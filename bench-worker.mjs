import {reserve} from './ledger.mjs';

export default {
  async fetch(request, env) {
    const start = performance.now();
    if (!env.BENCH_KEY || request.headers.get('Authorization') !== 'Bearer ' + env.BENCH_KEY)
      return new Response(null, {status: 403});
    if (request.method !== 'POST') return new Response(null, {status: 405});
    const {agency, client, id} = await request.json();
    if (!/^synthetic-bench-[0-9a-f-]{36}-[0-4]$/.test(agency) ||
        !['a','b'].includes(client) || !Array.from({length:40}, (_,i)=>agency+'-'+i).includes(id))
      return new Response(null, {status: 400});
    try {
      await reserve(env.DB,id,agency,client,5_000_000);
      return Response.json({accepted:true, ms:performance.now()-start});
    } catch (error) {
      if (!String(error).includes('insufficient credit')) throw error;
      return Response.json({accepted:false, ms:performance.now()-start});
    }
  }
};
