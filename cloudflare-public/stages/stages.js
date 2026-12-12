const workflowProviders = {
  gpt: ['openai','OpenAI'], embeddings: ['openai','OpenAI'],
  ministral: ['mistralai','Mistral AI'], claude: ['anthropic','Anthropic'],
  deepseek: ['deepseek','DeepSeek'], speech: ['elevenlabs','ElevenLabs']
};
class HomepageStages extends React.Component {
  constructor(props) {
    super(props);
    this.state = { t: 0, ty: 0, tab: 'Text', cmode: 'cost', ca: 0, cb: 1, dn: [true, false, false], failover: true, ft: 0,
      wf: 0, runs: 1, wt: 0, zdr: false, tools: false, eu: false, block: true, task: 0 };
  }
  componentDidMount() {
    const loadModels = async url => {
      const response = await fetch(url);
      if (!response.ok) throw Error('Catalogue request failed');
      const models = await response.json();
      if (!Array.isArray(models) || !models.length) throw Error('Empty catalogue');
      return models.sort((a,b) => (b.weekly_usage ?? -1) - (a.weekly_usage ?? -1));
    };
    loadModels('/api/models').catch(() => loadModels('/stages/catalogue-snapshot.json'))
      .then(models => this.setState({models})).catch(() => this.setState({catalogueError:true}));
    const still = typeof window !== 'undefined' && window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    this.still=still; if (still) { this.setState({ t: 120, ty: 9999 }); return; }
    const guide = document.getElementById('homepage-stages').shadowRoot.querySelector('#guide');
    this.guideObserver = new IntersectionObserver(entries => {
      if (entries.some(entry => entry.isIntersecting)) this.setState({ty: 0});
    });
    this.guideObserver.observe(guide);
    this.timer = setInterval(() => this.setState({ t: this.state.t + 1, ty: this.state.ty + 4 }), 100);
  }
  componentWillUnmount() { clearInterval(this.timer); this.guideObserver?.disconnect(); }
  renderVals() {
    const s = this.state, t = s.t;
    const C = '#00F0F0', G = '#42F519', Y = '#FFCA0A', R = '#FF2447', RT = '#FF5A74', WH = '#F5F5F5';
    const pal = [C, G, Y, R];
    const pill = (on) => ({ bg: on ? '#FFFFFF' : 'transparent', tx: on ? '#000000' : '#BDBDBD', edge: on ? '#FFFFFF' : '#2A2A2A' });
    const segs = (n, filled, onC, offC) => Array.from({ length: n }, (_, i) => ({ c: i < filled ? onC : offC }));

    // 01 catalogue
    if (!this.catalogue || this.catalogue.models !== s.models || this.catalogue.tab !== s.tab) {
      const models = s.models || [];
      const categories = ['Text','Image','Video','Speech','Transcription','Embeddings','Rerank','Decisions','Audio'];
      const icons = ["M4 5h16M12 5v15M8 20h8","M3 4h18v16H3z M4 17l5-5 4 4 3-3 5 5 M15 8h1","M3 6h12v12H3z M15 10l6-3v10l-6-3","M4 10v4 M8 6v12 M12 3v18 M16 7v10 M20 10v4","M9 5a3 3 0 016 0v7a3 3 0 01-6 0z M5 12a7 7 0 0014 0 M12 19v3","M12 2l8 5-8 5-8-5z M4 8v8l8 5 8-5V8 M12 12v9","M7 20V4 M3 8l4-4 4 4 M17 4v16 M13 16l4 4 4-4","M12 2l9 10-9 10-9-10z M9 12l2 2 4-5","M3 11v2 M7 7v10 M11 4v16 M15 8v8 M19 6v12"];
      const tabs = categories.map((label,index) => ({
        icon:icons[index],
        label, count: s.models ? models.filter(m => m.outputs.includes(label.toLowerCase())).length : '',
        on: label === s.tab, pick: () => this.setState({tab: label})
      }));
      const format = new Intl.NumberFormat('en', {notation:'compact', maximumFractionDigits:1});
      const cards = models.filter(m => m.outputs.includes(s.tab.toLowerCase())).slice(0,6).map(m => {
        const provider = m.id.split('/')[0], logo = modelLogos[provider];
        return {id:m.id, name:m.name.split(': ').pop(), href:'/model?id='+encodeURIComponent(m.id),
          logo:logo && '/model-logos/'+logo, noLogo:!logo, initial:provider.slice(0,2).toUpperCase(),
          volume:m.weekly_usage == null ? '—' : format.format(m.weekly_usage),
          unit:m.weekly_usage == null ? 'No usage data' : (m.usage_unit || 'uses')+' / week'};
      });
      this.catalogue = {models:s.models, tab:s.tab, tabs, cards};
    }

    // 02 pipelines
    const flows = [
      { name: 'Document to report', note: 'Reading 40 pages is cheap work. Writing the report is not.', steps: [
        { task: 'Read the PDF', model: 'gpt-5.4-nano', why: 'fast and cheap for long reading', out: '40 pages read. 212 figures found.', cost: 0.003, prem: 0.09, ms: 900 },
        { task: 'Extract key facts', model: 'ministral-3-14b', why: 'EU hosted, good for private data', out: 'Revenue up 12%. Two supplier risks. Launch moved to March.', cost: 0.004, prem: 0.05, ms: 1100 },
        { task: 'Write the report', model: 'claude-sonnet-5.5', why: 'strongest writing for the draft', out: 'Q4 saw steady growth, but two supplier risks need attention before the March launch.', cost: 0.041, prem: 0.08, ms: 4200 },
        { task: 'Check every figure', model: 'gpt-5.4-mini', why: 'a quick second pair of eyes', out: 'All 9 figures match the source. 1 typo fixed.', cost: 0.006, prem: 0.04, ms: 1300 } ] },
      { name: 'Support inbox', note: 'Most tickets need sorting and lookup. Only the reply needs polish.', steps: [
        { task: 'Triage and tag', model: 'gpt-5.4-nano', why: 'instant labels at tiny cost', out: 'Billing · duplicate charge · urgent', cost: 0.001, prem: 0.03, ms: 400 },
        { task: 'Find the answer', model: 'embeddings-3', why: 'search the help centre by meaning', out: 'Matched: "Refunds for duplicate charges" (94%)', cost: 0.0004, prem: 0.02, ms: 300 },
        { task: 'Draft the reply', model: 'claude-sonnet-5.5', why: 'warm, clear tone for customers', out: 'Hi Sam, thanks for flagging this. We found the duplicate charge and have refunded it.', cost: 0.018, prem: 0.05, ms: 2400 },
        { task: 'Strip personal data', model: 'ministral-3-14b', why: 'runs on EU hosting', out: 'Card ending removed. Email kept for sending.', cost: 0.002, prem: 0.03, ms: 700 } ] },
      { name: 'Contract review', note: 'A hard judgement call is worth a top model. The rest is not.', steps: [
        { task: 'Extract the clauses', model: 'ministral-3-14b', why: 'reliable structured output', out: '31 clauses found. 4 renewal and liability terms.', cost: 0.006, prem: 0.12, ms: 1500 },
        { task: 'Flag the risks', model: 'claude-opus-5.5', why: 'best reasoning for edge cases', out: 'Clause 14 caps liability below the contract value. Auto renewal gives only 7 days notice.', cost: 0.11, prem: 0.11, ms: 6800 },
        { task: 'Summarise for the client', model: 'gpt-5.4-mini', why: 'plain English at low cost', out: 'Two points need negotiating: the liability cap and the renewal notice period.', cost: 0.007, prem: 0.05, ms: 1200 } ] },
      { name: 'Sales call', note: 'Speech, summaries and form filling each have a specialist.', steps: [
        { task: 'Transcribe the call', model: 'speech-to-text-2', why: 'built for audio, priced by the minute', out: '38 minutes transcribed, 2 speakers.', cost: 0.02, prem: 0.14, ms: 3100 },
        { task: 'Summarise the call', model: 'deepseek-v4.1-flash', why: 'very low cost for bulk text', out: 'Buyer wants a pilot in January and needs sign off from finance.', cost: 0.002, prem: 0.06, ms: 1000 },
        { task: 'Update the CRM', model: 'gpt-5.4-nano', why: 'fills fields in a flash', out: 'Stage: pilot. Close date: 30 Jan. Owner: Sam.', cost: 0.001, prem: 0.03, ms: 380 },
        { task: 'Write the follow up', model: 'claude-sonnet-5.5', why: 'personal, persuasive writing', out: 'Thanks for your time today. As promised, here is a short plan for the January pilot.', cost: 0.015, prem: 0.04, ms: 2200 } ] },
      { name: 'Invoice processing', note: 'Pull data cheaply. Only escalate the odd ones.', steps: [
        { task: 'Read the invoice', model: 'gpt-5.4-nano', why: 'cheap vision and text', out: 'Supplier, date, 14 line items, total £2,480.', cost: 0.002, prem: 0.06, ms: 600 },
        { task: 'Match to the order', model: 'ministral-3-8b', why: 'simple matching, nothing more needed', out: 'Matched PO-1182. 1 price difference.', cost: 0.001, prem: 0.03, ms: 500 },
        { task: 'Explain the difference', model: 'claude-sonnet-5.5', why: 'clear note for the finance team', out: 'Line 9 is £40 higher than the order. Supplier added freight. Approve or query.', cost: 0.012, prem: 0.04, ms: 2000 } ] }
    ];
    const FL = flows[s.wf], N = FL.steps.length, per = 16, cyc = (N + 1) * per;
    const cc = this.still ? N * per : Math.max(0, t - s.wt) % cyc, idx = Math.floor(cc / per), tk = cc % per;
    const wfSteps = FL.steps.map((st, i) => {
      const col = pal[i % 4], on = i === idx, done = i < idx;
      const [slug,provider] = workflowProviders[st.model.split('-')[0]] || [];
      const logo = modelLogos[slug];
      return { provider, logo: logo && '/model-logos/'+logo, phase: on ? 'running' : done ? 'done' : 'waiting', task: st.task, model: st.model, why: st.why, c: on || done ? col : '#4A4D5E', dotGlow: on ? '0 0 12px ' + col : 'none',
        nameC: on || done ? '#FFFFFF' : '#6E7184', modelC: on || done ? '#E4E6F0' : '#5A5D70',
        stat: 'STEP ' + (i + 1) + ' · ' + (done ? 'DONE' : on ? 'RUNNING' : 'WAITING'), statC: on || done ? col : '#4A4D5E', topC: on || done ? col : '#1E2436',
        meta: done ? (st.ms / 1000).toFixed(1) + ' s · $' + st.cost.toFixed(3) : on ? 'running…' : 'waiting',
        out: done ? st.out : on ? st.out.slice(0, tk * 6) : '',
        bg: on ? 'linear-gradient(180deg, ' + col + '1F, #080B12 70%)' : done ? 'linear-gradient(180deg, ' + col + '10, #080B12 70%)' : '#080B12',
        edge: on ? col : done ? col + '55' : '#182034', glow: on ? '0 0 40px ' + col + '33' : 'none' };
    });
    const sumK = (k) => FL.steps.reduce((a, b) => a + b[k], 0), tc = sumK('cost'), tp = sumK('prem'), tm = sumK('ms');
    const runOptions = [1,1000,10000].map(runs => ({
      text: runs.toLocaleString('en-US'), label: runs.toLocaleString('en-US') + (runs===1?' run':' runs'),
      active: runs===s.runs, pick: () => this.setState({runs})
    }));
    const runPrice = value => (value*s.runs).toLocaleString('en-US',{style:'currency',currency:'USD',maximumFractionDigits:4});
    const wfList = flows.map((f, i) => Object.assign({ name: f.name, sub: f.steps.length + ' steps · ' + new Set(f.steps.map(x => x.model)).size + ' models', on: s.wf === i,
      pick: () => this.setState({ wf: i, wt: this.still?s.t-120:s.t }) }, { bg: s.wf === i ? '#FFFFFF' : 'transparent', tx: s.wf === i ? '#000000' : '#BDBDBD', edge: s.wf === i ? '#FFFFFF' : '#242424' }));

    // 03 compare
    const pool = [
      { name: 'DeepSeek V4.1 Flash 1017', logo: '/model-logos/'+modelLogos['deepseek'], short: 'DeepSeek V4.1', cost: 0.02, lat: 8406, col: C },
      { name: 'Z.ai GLM 5.3 Flash', logo: '/model-logos/'+modelLogos['z-ai'], short: 'GLM 5.3 Flash', cost: 0.15, lat: 617, col: G },
      { name: 'Claude Opus 5.5', logo: '/model-logos/'+modelLogos['anthropic'], short: 'Claude Opus 5.5', cost: 4, lat: 2552, col: Y },
      { name: 'GPT-6 Luna', logo: '/model-logos/'+modelLogos['openai'], short: 'GPT-6 Luna', cost: 0.10, lat: 1102, col: R },
      { name: 'Tencent Hy4 flash', logo: '/model-logos/'+modelLogos['tencent'], short: 'Hy4 flash', cost: 0.07, lat: 565, col: C },
      { name: 'Kimi K3.1 Pro', logo: '/model-logos/'+modelLogos['moonshotai'], short: 'Kimi K3.1 Pro', cost: 0.253, lat: 799, col: G }
    ];
    const cm = t < s.raceHoldUntil || this.still ? s.cmode : Math.floor(t/65)%2 ? "speed" : "cost", A = pool[s.ca], B = pool[s.cb], dist = A === B;
    let winI = -1;
    if (!dist) { if (cm === 'cost') winI = A.cost <= B.cost ? 0 : 1; else winI = A.lat <= B.lat ? 0 : 1; }
    const arena = [A, B].map((m, i) => {
      const xn = (Math.log10(m.cost) + 2) / 2, spd = 1 - Math.min(1, Math.max(0, (m.lat - 400) / 1100)), cheap = 1 - xn;
      const wn = winI === i, lose = winI >= 0 && winI !== i, p = Math.min(1, ((t * 100) % (Math.max(A.lat,B.lat)*1.6+1000)) / (m.lat * 1.6)), head = Math.round(p * 35);
      const lane = Array.from({ length: 36 }, (_, j) => j === head ? { c: m.col, o: 1, sz: '9px', glow: '0 0 14px ' + m.col }
        : j < head ? { c: m.col, o: 0.2 + 0.6 * (j / Math.max(1, head)), sz: '4px', glow: 'none' } : { c: '#3A3A3A', o: 0.6, sz: '3px', glow: 'none' });
      return { tag: i === 0 ? 'model a' : 'model b', name: m.name, logo: m.logo, short: m.short, c: m.col, lat: m.lat.toLocaleString('en-GB'), cost: '$' + m.cost.toLocaleString('en-US',{minimumFractionDigits:2,maximumFractionDigits:3}),
        sSegs: segs(10, Math.round(spd * 10), m.col, '#222222'), vSegs: segs(10, Math.round(cheap * 10), m.col, '#222222'), lane,
        badge: wn ? (cm === 'cost' ? 'cheapest' : 'fastest') : '—', badgeEdge: wn ? '#4A4A4A' : '#1E1E1E', badgeTx: wn ? '#F5F5F5' : '#555555',
        bg: wn ? 'linear-gradient(160deg, #181818, #0A0A0A 70%)' : '#0A0A0A', edge: wn ? m.col : '#182034',
        glow: wn ? '0 0 60px ' + m.col + '33' : 'none', op: lose ? '0.6' : '1', finish: p >= 1 ? (m.lat / 1000).toFixed(2) + ' s' : '…' };
    });
    const poolPills = (sel, key) => pool.map((m, i) => Object.assign({ name: m.short, logo: m.logo, on: sel === i, pick: () => this.setState({ [key]: i }) }, pill(sel === i)));
    let verdict = 'Pick two different models.';
    if (!dist) {
      const ch = A.cost <= B.cost ? [A, B] : [B, A], fa = A.lat <= B.lat ? [A, B] : [B, A];
      verdict = ch[0] === fa[0] ? ch[0].short + ' is both cheaper and faster.'
        : ch[0].short + ' is ' + (ch[1].cost / ch[0].cost).toFixed(1) + '× cheaper. ' + fa[0].short + ' is ' + (fa[1].lat / fa[0].lat).toFixed(1) + '× faster.';
    }

    // 04 reliability
    const pn = ['OpenAI', 'Anthropic', 'Google'], pcol = [C, G, Y];
    const dn = t < s.providerHoldUntil || this.still ? s.dn : [Math.floor(t/70)%2===1,false,false], fo = s.failover;
    const serving = fo ? dn.findIndex(d => !d) : 0;
    const failing = serving < 0 || dn[serving];
    const ecg = (off, amp) => {
      let d = '';
      for (let x = 0; x <= 300; x += 3) {
        const q = ((x + off) % 100 + 100) % 100; let y = 40 + Math.sin(x * 0.2) * 1.5;
        if (q >= 20 && q < 23) y = 40 - (q - 20) * 7 * amp;
        else if (q >= 23 && q < 27) y = 40 - 21 * amp + (q - 23) * 10.75 * amp;
        else if (q >= 27 && q < 31) y = 40 + 22 * amp - (q - 27) * 5.5 * amp;
        d += (x === 0 ? 'M' : 'L') + x + ' ' + y.toFixed(1) + ' ';
      }
      return d;
    };
    const failed = failing ? Math.max(0, Math.floor((t - s.ft) * 6.4)) : 0;
    const provs = pn.map((nm, i) => {
      const d = dn[i], sv = serving === i && !d;
      return { name: nm, logo: "/model-logos/"+modelLogos[nm.toLowerCase()], status: d ? 'down' : sv ? 'serving' : (fo ? 'standby' : 'not in use'),
        dot: d ? R : sv ? pcol[i] : '#4A4A4A', dotGlow: d ? '0 0 10px ' + R : sv ? '0 0 10px ' + pcol[i] : 'none', stTx: d ? RT : sv ? '#D0D0D0' : '#6A6A6A',
        ecg: d ? 'M0 40 H300' : ecg(t * 6, sv ? 1 : 0.3), line: d ? RT : sv ? '#F5F5F5' : '#4A4A4A', dash: d ? '6 6' : '0',
        share: sv && !failing ? '100%' : '0%', btn: d ? 'Restore' : 'Cut provider',
        pick: () => this.setState({ providerHoldUntil:t+140, dn: dn.map((v, j) => j === i ? !v : v), ft: s.t }) };
    });
    const stats = [
      { label: 'requests sent', value: (1240 + Math.floor(t * 6.4)).toLocaleString('en-GB'), c: '#F5F5F5' },
      { label: 'failed requests', value: failed.toLocaleString('en-GB'), c: failed > 0 ? RT : '#F5F5F5' },
      { label: 'delivery rate', value: failing ? '0%' : '100%', c: failing ? RT : '#F5F5F5' }
    ];
    const shares = Array.from({ length: 40 }, (_, j) => ({ c: failing ? R : pcol[serving], o: failing ? 0.5 : 0.25 + 0.75 * (0.5 + 0.5 * Math.sin(t * 0.5 - j * 0.5)) }));
    const routeText = failing ? 'No healthy provider is receiving traffic. Requests are failing.'
      : 'Sending 100% of traffic to ' + pn[serving] + (serving !== 0 ? ' · failover active' : '');

    // 05 cost
    const prov = [{ n: 'DeepSeek V4.1 Flash', c: C }, { n: 'GLM 5.3 Flash', c: G }, { n: 'Claude Opus 5.5', c: R }, { n: 'GPT-6 Luna', c: Y }];
    const seq = [[0, 840, 0.04], [2, 2100, 0.92], [3, 530, 0.11], [1, 1200, 0.07], [0, 3300, 0.06], [3, 760, 0.15], [2, 1500, 0.64], [1, 410, 0.03], [0, 980, 0.02], [3, 2400, 0.48], [2, 880, 0.37], [1, 1750, 0.1]];
    const n = 5 + Math.floor(t / 10) % 48, base = [48, 36, 12, 24];
    const sums = base.slice(); let total = 120;
    for (let k = 0; k <= n; k++) { const q = seq[k % 12]; sums[q[0]] += q[2]; total += q[2]; }
    const tape = Array.from({ length: 6 }, (_, j) => { const k = n - j; if (k < 0) return { time: '', model: '', tokens: '', price: '', c: '#000', o: 0 };
      const q = seq[k % 12], secs = (k * 7 + 3) % 60, mins = 12 + Math.floor((k * 7 + 3) / 60);
      return { time: '13:' + String(mins).padStart(2, '0') + ':' + String(secs).padStart(2, '0'), model: prov[q[0]].n, c: prov[q[0]].c, tokens: q[1].toLocaleString('en-GB'), price: '$' + q[2].toFixed(2), o: Math.max(0.3, 1 - j * 0.14) }; });
    const budget = []; let used = 0;
    sums.forEach((v, i) => { const cnt = Math.round(v / 200 * 40); for (let k = 0; k < cnt && budget.length < 40; k++) budget.push({ c: prov[i].c }); used += cnt; });
    while (budget.length < 40) budget.push({ c: '#1E1E1E' });
    const legend = prov.map(p => ({ name: p.n, c: p.c }));

    // 06 control
    const mods = [
      { name: 'gpt-5.4-mini', prov: 'OpenAI', zdr: true, tools: true, eu: false, ds: false },
      { name: 'claude-haiku-4-5', prov: 'Anthropic', zdr: true, tools: true, eu: false, ds: false },
      { name: 'gemini-3.1-flash-lite', prov: 'Google', zdr: false, tools: true, eu: false, ds: false },
      { name: 'ministral-3-14b', prov: 'Mistral', zdr: true, tools: true, eu: true, ds: false },
      { name: 'ministral-3-8b', prov: 'Mistral', zdr: true, tools: false, eu: true, ds: false },
      { name: 'deepseek-v4.1-flash', prov: 'DeepSeek', zdr: false, tools: true, eu: false, ds: true }
    ];
    const reasonOf = (m) => { if (s.zdr && !m.zdr) return 'no zero data retention'; if (s.tools && !m.tools) return 'no tool calling'; if (s.eu && !m.eu) return 'not hosted in the EU'; if (s.block && m.ds) return 'provider blocked'; return ''; };
    const okIdx = mods.map((m, i) => i).filter(i => !reasonOf(mods[i]));
    const nextI = okIdx.length ? okIdx[Math.floor(t / 25) % okIdx.length] : -1;
    const cards = mods.map((m, i) => {
      const r = reasonOf(m), ok = !r, nx = i === nextI;
      const provider = m.prov === 'Mistral' ? 'mistralai' : m.prov.toLowerCase();
      return { name: m.name, prov: m.prov, logo: '/model-logos/'+modelLogos[provider], icon: ok ? '✓' : '×', iconC: ok ? '#43ff00' : '#ff243f', nameC: ok ? '#F5F5F5' : '#555555',
        reason: ok ? 'meets every rule' : r, reasonC: ok ? '#6A6A6A' : RT, tag: nx ? '← next request' : ok ? 'eligible' : 'blocked', tagC: nx ? '#FFFFFF' : '#5A5A5A',
        bg: nx ? 'linear-gradient(160deg, #181818, #0C0C0C)' : '#0A0A0A', edge: nx ? '#4A4A4A' : '#1A1A1A', glow: nx ? '0 0 44px rgba(255,255,255,0.08)' : 'none' };
    });
    const ruleDefs = [['zdr', 'Require zero data retention', 'Providers must not store your prompts'], ['tools', 'Require tool calling', 'Models must support function calls'],
      ['eu', 'EU hosting only', 'Requests stay on EU infrastructure'], ['block', 'Block DeepSeek', 'Never route to this provider']];
    const rules = ruleDefs.map(([key, label, desc]) => { const on = s[key];
      return { label, desc, on, sw: on ? '#FFFFFF' : '#2A2A2A', dot: on ? '#000000' : '#8A8A8A', knob: on ? '20px' : '4px', edge: on ? '#4A4A4A' : '#1C1C1C', pick: () => this.setState({ [key]: !on }) }; });

    // 07 tasks
    const tasks = [
      { title: 'Meeting notes', model: 'ministral-3-14b', usage: '212 in · 58 out · $0.0004 · 640 ms',
        req: 'POST /v1/chat\nmodel: auto\npolicy: eu-only\n\nTurn this transcript into an action list:\n"Priya sends the revised quote on Friday. Sam books the depot visit. We confirm the launch date next call."',
        res: 'Actions\n1. Priya: send revised quote by Friday\n2. Sam: book the depot visit\n3. Team: confirm launch date on next call' },
      { title: 'Code review', model: 'claude-sonnet-5.5', usage: '348 in · 96 out · $0.0031 · 1.4 s',
        req: 'POST /v1/chat\nmodel: auto\nprefer: quality\n\nReview this change and draft feedback:\n- parseDate() now returns null on bad input\n- no test added',
        res: 'Looks good overall.\n1. Add a test for the null return.\n2. Check callers handle null before use.\n3. Consider a clearer error than null.' },
      { title: 'Support desk', model: 'gpt-5.4-mini', usage: '120 in · 44 out · $0.0002 · 520 ms',
        req: 'POST /v1/chat\nmodel: auto\nprefer: speed\n\nDraft a reply for a human to review:\n"My invoice shows two charges for November."',
        res: 'Hi, thanks for flagging this. I can see two November charges and have asked billing to check them. We will confirm within one working day.' }
    ];
    const T = tasks[s.task];
    const progress = this.still ? s.ty : s.ty % (T.req.length + T.res.length + 184);
    const rc = Math.min(T.req.length, progress);
    const rs = Math.max(0, Math.min(T.res.length, progress - T.req.length - 24));
    const sent = progress > T.req.length + 2, routed = progress > T.req.length + 12, streaming = rs > 0, done = rs >= T.res.length;
    const mk = (step, on, value) => ({ step, value: on ? value : 'waiting', dot: on ? '#FFFFFF' : '#2A2A2A', glow: on ? '0 0 14px #FFFFFF' : 'none', line: on ? '#6A6A6A' : '#222222', labelC: on ? '#8A8A8A' : '#444444', valC: on ? '#F5F5F5' : '#444444' });
    const trace = [mk('1 · policy checked', sent, 'allowed providers only'), mk('2 · model chosen', routed, T.model), mk('3 · streaming', streaming, done ? 'complete' : 'tokens arriving'), mk('4 · billed', done, T.usage)];
    const tasksOut = tasks.map((tk, i) => Object.assign({ title: tk.title, on: s.task === i, pick: () => this.setState({ task: i, ty: this.still?9999:0 }) }, pill(s.task === i)));

    return {
      tabs:this.catalogue.tabs, catalogueCards:this.catalogue.cards, emptyCatalogue:!this.catalogue.cards.length,catalogueStatus:s.catalogueError?'Catalogue unavailable.':!s.models?'Loading models…':'No models in this category.',
      wfList, wfSteps, wfNote: FL.note,
      wfStatus: idx < N ? 'step ' + (idx + 1) + ' of ' + N + ' · ' + FL.steps[idx].model : 'done in ' + (tm / 1000).toFixed(1) + ' s · one key · one bill',
      runOptions, runLabel: runOptions.find(option=>option.active).label,
      wfPrem: runPrice(tp), wfTotal: runPrice(tc), wfDifference: runPrice(tp-tc), wfSaving: Math.round((1-tc/tp)*100)+'%',
      costOn: cm === 'cost', fastOn: cm === 'speed',
      costBg: cm === 'cost' ? '#FFFFFF' : 'transparent', costTx: cm === 'cost' ? '#000000' : '#BDBDBD',
      fastBg: cm === 'speed' ? '#FFFFFF' : 'transparent', fastTx: cm === 'speed' ? '#000000' : '#BDBDBD',
      setCost: () => this.setState({ raceHoldUntil:t+130, cmode: 'cost' }), setFast: () => this.setState({ raceHoldUntil:t+130, cmode: 'speed' }),
      poolA: poolPills(s.ca, 'ca'), poolB: poolPills(s.cb, 'cb'), arena, verdict,
      stats, provs, shares, routeText, routeColor: failing ? RT : '#BDBDBD',
      foOn: fo, foBg: fo ? '#FFFFFF' : '#2A2A2A', foDot: fo ? '#000000' : '#8A8A8A', foKnob: fo ? '22px' : '4px', toggleFo: () => this.setState({ failover: !fo, ft: s.t }),
      spend: '$' + total.toFixed(2), left: '$' + (200 - total).toFixed(2), budget, legend, tape,
      rules, cards, nextLine: nextI >= 0 ? 'next request → ' + mods[nextI].name : 'no eligible model', countLine: okIdx.length + ' of 6 models eligible',
      tasks: tasksOut, typed: T.req.slice(0, rc), streamed: T.res.slice(0, rs), trace
    };
  }
  render(){return renderTemplate(this.renderVals())}
}
