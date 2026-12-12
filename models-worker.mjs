import {modelDetail} from './model-detail.mjs';
import {refreshMetrics} from './model-metrics.mjs';
export default {
  async scheduled(event, env) {
    await refreshMetrics(env.DB, event.scheduledTime);
  },
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (path === '/llms.txt' || path === '/llms-full.txt') {
      if (!['GET','HEAD'].includes(request.method)) return new Response(null,{status:405,headers:{Allow:'GET, HEAD'}});
      const asset = new URL(request.url);
      asset.pathname = '/docs' + path;
      return env.ASSETS.fetch(new Request(asset, request));
    }
    if (path === '/docs' || path === '/docs/') return Response.redirect(new URL('/docs/quickstart', request.url), 302);
    if (['/app', '/app/', '/workspace', '/workspace/'].includes(path)) {
      if (!['GET', 'HEAD'].includes(request.method)) return new Response(null, {status:405, headers:{Allow:'GET, HEAD'}});
      const destination = path.startsWith('/workspace') ? '/workspace' : '/';
      return Response.redirect('https://app.example.com' + destination, 302);
    }
    if (path === '/api/policy-models') {
      if (request.method !== 'GET') return new Response(null, {status:405, headers:{Allow:'GET'}});
      try {
        const directories = await Promise.all(['models','endpoints/zdr'].map(async directory => {
          const response = await fetch('https://app.example.com/v1/' + directory);
          if (!response.ok) throw Error('Directory unavailable');
          const {data} = await response.json();
          if (!Array.isArray(data)) throw Error('Invalid directory');
          return data;
        }));
        return Response.json({models:directories[0], zdr:directories[1]}, {headers:{'Cache-Control':'public, max-age=60'}});
      } catch {
        return Response.json({error:'Policy directory unavailable'}, {status:503});
      }
    }
    if (path === "/api/model") return modelDetail(request,env);
    if (path !== "/api/models") return env.ASSETS.fetch(request);
    if (request.method !== "GET") return new Response(null, {status:405,headers:{Allow:"GET"}});
    const {results} = await env.DB.prepare(`
      SELECT m.id, weekly_usage, usage_unit, latency_ms, throughput_tps, name, context_length, json_extract(metadata,'$.created') AS created,
        json_extract(metadata,'$.architecture.input_modalities') AS inputs,
        json_extract(metadata,'$.architecture.output_modalities') AS outputs,
        json_extract(metadata,'$.pricing.prompt') AS prompt,
        json_extract(metadata,'$.pricing.completion') AS completion
      FROM openrouter_models m LEFT JOIN openrouter_model_metrics stats ON stats.id=m.id ORDER BY created DESC, m.id
    `).all();
    return Response.json(results.map(row => ({...row, inputs:JSON.parse(row.inputs)||[], outputs:JSON.parse(row.outputs)||[]})),
      {headers:{"Cache-Control":"public, max-age=300"}});
  }
};



