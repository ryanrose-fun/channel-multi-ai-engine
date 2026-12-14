use super::catalogue::{formatted, formatter, modes};
use super::*;
use serde_json::{Value as V, json};
use std::{cell::RefCell, collections::HashSet, rc::Rc};
use web_sys::{HtmlTemplateElement, MouseEvent, Node, ShadowRoot, ShadowRootInit, ShadowRootMode};

const IDS: [&str; 7] = [
    "models",
    "apps",
    "routing",
    "reliability",
    "usage",
    "policies",
    "guide",
];
const PAL: [&str; 4] = ["#00F0F0", "#42F519", "#FFCA0A", "#FF2447"];
const RED: &str = "#FF5A74";
const WHITE: &str = "#F5F5F5";
fn string(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &V) -> f64 {
    v.as_f64().unwrap_or_default()
}
fn array(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn prefix(v: &V, n: usize) -> String {
    string(v).chars().take(n).collect()
}
thread_local! {
static DATA:V=serde_json::from_str(include_str!("demos.json")).unwrap();
static LOGOS:V=serde_json::from_str(include_str!("logos.json")).unwrap();
static COMPACT:js_sys::Function=formatter(Some("en"),r#"{"notation":"compact","maximumFractionDigits":1}"#);
static USD:js_sys::Function=formatter(Some("en-US"),r#"{"style":"currency","currency":"USD","maximumFractionDigits":4}"#);
static PRICE:js_sys::Function=formatter(Some("en-US"),r#"{"style":"currency","currency":"USD","maximumFractionDigits":3}"#);
static COUNT:js_sys::Function=formatter(Some("en-GB"),"{}");
}
fn logo(k: &str) -> String {
    LOGOS.with(|v| {
        v[k].as_str()
            .map(|name| format!("/model-logos/{name}"))
            .unwrap_or_default()
    })
}
fn count(n: f64) -> String {
    COUNT.with(|f| formatted(f, n))
}
fn pill(on: bool) -> V {
    if on {
        json!({"bg":"#FFFFFF","tx":"#000000","edge":"#FFFFFF"})
    } else {
        json!({"bg":"transparent","tx":"#BDBDBD","edge":"#2A2A2A"})
    }
}
fn fixed(n: f64, digits: usize) -> String {
    format!("{n:.digits$}")
}

// Bind only text and attributes from the static template. Catalogue data never becomes markup.
struct Binding {
    node: Node,
    key: Option<String>,
    parts: Vec<(String, String)>,
    last: Option<String>,
}
fn path(key: &str, scope: &[(String, String)]) -> String {
    let (first, rest) = key.split_once('.').unwrap_or((key, ""));
    let base = scope
        .iter()
        .rev()
        .find(|(k, _)| k == first)
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| format!("/{first}"));
    if rest.is_empty() {
        base
    } else {
        format!("{base}/{}", rest.replace('.', "/"))
    }
}
fn expr(value: &str, scope: &[(String, String)]) -> String {
    path(
        value.trim_start_matches("{{").trim_end_matches("}}").trim(),
        scope,
    )
}
impl Binding {
    fn new(node: &Node, key: Option<String>, value: &str, scope: &[(String, String)]) -> Self {
        let mut parts = vec![];
        let mut tail = value;
        while let Some((before, after)) = tail.split_once("{{") {
            let (name, rest) = after.split_once("}}").unwrap();
            parts.push((before.into(), path(name.trim(), scope)));
            tail = rest;
        }
        parts.push((tail.into(), String::new()));
        Self {
            node: node.clone(),
            key,
            parts,
            last: None,
        }
    }
    fn update(&mut self, v: &V) {
        let mut out = String::new();
        for (plain, p) in &self.parts {
            out.push_str(plain);
            if !p.is_empty()
                && let Some(val) = v.pointer(p)
            {
                match val {
                    V::Null => (),
                    V::String(t) => out.push_str(t),
                    _ => out.push_str(&val.to_string()),
                }
            }
        }
        if self.last.as_ref() == Some(&out) {
            return;
        }
        if let Some(k) = &self.key {
            attr(self.node.unchecked_ref(), k, &out)
        } else {
            self.node.set_node_value(Some(&out))
        }
        self.last = Some(out);
    }
}
fn compile(
    node: &Node,
    parent: &Node,
    scope: &mut Vec<(String, String)>,
    v: &V,
    bindings: &mut Vec<Binding>,
) {
    let children = node.child_nodes();
    let descend =
        |destination: &Node, scope: &mut Vec<(String, String)>, bindings: &mut Vec<Binding>| {
            for i in 0..children.length() {
                compile(&children.item(i).unwrap(), destination, scope, v, bindings)
            }
        };
    if node.node_type() == Node::TEXT_NODE {
        let cloned = node.clone_node().unwrap();
        let value = node.node_value().unwrap_or_default();
        if value.contains("{{") {
            bindings.push(Binding::new(&cloned, None, &value, scope))
        }
        parent.append_child(&cloned).unwrap();
        return;
    }
    let Some(e) = node.dyn_ref::<Element>() else {
        return;
    };
    match e.local_name().as_str() {
        "sc-if" => {
            if let Some(t) = v.pointer(&expr(&e.get_attribute("value").unwrap(), scope))
                && (t.as_bool() == Some(true) || !string(t).is_empty())
            {
                descend(parent, scope, bindings)
            }
        }
        "sc-for" => {
            let p = expr(&e.get_attribute("list").unwrap(), scope);
            let name = e.get_attribute("as").unwrap();
            for i in 0..v.pointer(&p).map(array).unwrap_or_default().len() {
                scope.push((name.clone(), format!("{p}/{i}")));
                descend(parent, scope, bindings);
                scope.pop();
            }
        }
        _ => {
            let cloned = e.clone_node().unwrap().unchecked_into::<Element>();
            for name in e.get_attribute_names().iter() {
                let key = name.as_string().unwrap();
                let value = e.get_attribute(&key).unwrap();
                if value.contains("{{") {
                    cloned.remove_attribute(&key).unwrap();
                    let target = if key == "onclick" {
                        "data-action".to_string()
                    } else {
                        key
                    };
                    bindings.push(Binding::new(&cloned, Some(target), &value, scope));
                }
            }
            descend(&cloned, scope, bindings);
            parent.append_child(&cloned).unwrap();
        }
    }
}

#[derive(Default)]
struct Demo {
    still: bool,
    t: usize,
    ty: usize,
    tab: usize,
    models: Option<Vec<V>>,
    error: bool,
    wf: usize,
    runs: usize,
    wt: usize,
    fast: bool,
    race_hold: usize,
    choice: [usize; 2],
    down: [bool; 3],
    provider_hold: usize,
    failover: bool,
    ft: usize,
    rules: [bool; 4],
    task: usize,
}
impl Demo {
    fn new(still: bool) -> Self {
        Self {
            still,
            t: if still { 120 } else { 0 },
            ty: if still { 9999 } else { 0 },
            choice: [0, 1],
            down: [true, false, false],
            failover: true,
            rules: [false, false, false, true],
            ..Default::default()
        }
    }
    fn catalogue(&self, d: &V) -> V {
        let models = self.models.as_deref().unwrap_or_default();
        let categories = array(&d["categories"]);
        let tabs=categories.iter().enumerate().map(|(i,label)|{
let mode=string(label).to_lowercase();
let n=if self.models.is_none(){String::new()}else{models.iter().filter(|m|modes(m,"outputs").any(|o|o==mode)).count().to_string()};
json!({"icon":d["icons"][i],"label":label,"count":n,"on":i==self.tab,"pick":format!("tab:{i}")})
}).collect::<Vec<_>>();
        let mode = string(&categories[self.tab]).to_lowercase();
        let cards=models.iter().filter(|m|modes(m,"outputs").any(|o|o==mode)).take(6).map(|m|{
let id=string(&m["id"]);let provider=id.split('/').next().unwrap_or_default();let src=logo(provider);
let usage=m["weekly_usage"].as_f64();
json!({"id":id,"name":string(&m["name"]).rsplit(": ").next(),"href":format!("/model?id={}",String::from(js_sys::encode_uri_component(id))),"logo":src,"noLogo":src.is_empty(),"initial":provider.chars().take(2).collect::<String>().to_uppercase(),"volume":usage.map(|v|COMPACT.with(|f|formatted(f,v))).unwrap_or("—".into()),"unit":if usage.is_some(){format!("{} / week",m["usage_unit"].as_str().unwrap_or("uses"))}else{"No usage data".into()}})
}).collect::<Vec<_>>();
        json!({"tabs":tabs,"catalogueCards":cards,"emptyCatalogue":cards.is_empty(),"catalogueStatus":if self.error{"Catalogue unavailable."}else if self.models.is_none(){"Loading models…"}else{"No models in this category."}})
    }
    fn workflow(&self, d: &V) -> V {
        let flows = array(&d["flows"]);
        let flow = &flows[self.wf];
        let steps = array(&flow["steps"]);
        let n = steps.len();
        let phase = if self.still {
            n * 16
        } else {
            (self.t - self.wt) % ((n + 1) * 16)
        };
        let idx = phase / 16;
        let list = flows
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let a = array(&f["steps"]);
                let distinct = a
                    .iter()
                    .map(|s| string(&s["model"]))
                    .collect::<HashSet<_>>()
                    .len();
                let mut p = pill(i == self.wf);
                if i != self.wf {
                    p["edge"] = json!("#242424")
                }
                p["name"] = f["name"].clone();
                p["sub"] = json!(format!("{} steps · {distinct} models", a.len()));
                p["pick"] = json!(format!("wf:{i}"));
                p["on"] = json!(i == self.wf);
                p
            })
            .collect::<Vec<_>>();
        let step_views=steps.iter().enumerate().map(|(i,s)|{
let provider=&d["workflowProviders"][string(&s["model"]).split('-').next().unwrap()];
let phase_name=if i==idx{"running"}else if i<idx{"done"}else{"waiting"};
let meta=if i<idx{format!("{} s · ${}",fixed(num(&s["ms"])/1000.,1),fixed(num(&s["cost"]),3))}else if i==idx{"running…".into()}else{"waiting".into()};
let out=if i<idx{string(&s["out"]).into()}else if i==idx{prefix(&s["out"],phase%16*6)}else{String::new()};
json!({"provider":provider[1],"logo":logo(string(&provider[0])),"phase":phase_name,"task":s["task"],"model":s["model"],"why":s["why"],"stat":format!("STEP {} · {}",i+1,phase_name.to_uppercase()),"meta":meta,"out":out})
}).collect::<Vec<_>>();
        let sum = |key: &str| steps.iter().map(|s| num(&s[key])).sum::<f64>();
        let cost = sum("cost");
        let premium = sum("prem");
        let runs = [1, 1000, 10000];
        let options=runs.iter().enumerate().map(|(i,&num)|{
let text=count(num as f64);json!({"text":text,"label":format!("{text} run{}",if i==0{""}else{"s"}),"active":self.runs==i,"pick":format!("runs:{i}")})
}).collect::<Vec<_>>();
        let price = |v: f64| USD.with(|f| formatted(f, v * runs[self.runs] as f64));
        let status = if idx < n {
            format!("step {} of {n} · {}", idx + 1, string(&steps[idx]["model"]))
        } else {
            format!(
                "done in {} s · one key · one bill",
                fixed(sum("ms") / 1000., 1)
            )
        };
        json!({"wfList":list,"wfSteps":step_views,"wfNote":flow["note"],"wfStatus":status,"runOptions":options,"runLabel":options[self.runs]["label"],"wfPrem":price(premium),"wfTotal":price(cost),"wfDifference":price(premium-cost),"wfSaving":format!("{}%",((1.-cost/premium)*100.).round())})
    }
    fn compare(&self) -> V {
        let pool = [
            (
                "DeepSeek V4.1 Flash 1017",
                "deepseek",
                "DeepSeek V4.1",
                0.02_f64,
                8406_f64,
            ),
            ("Z.ai GLM 5.3 Flash", "z-ai", "GLM 5.3 Flash", 0.15, 617.),
            ("Claude Opus 5.5", "anthropic", "Claude Opus 5.5", 4., 2552.),
            ("GPT-6 Luna", "openai", "GPT-6 Luna", 0.10, 1102.),
            ("Tencent Hy4 flash", "tencent", "Hy4 flash", 0.07, 565.),
            ("Kimi K3.1 Pro", "moonshotai", "Kimi K3.1 Pro", 0.253, 799.),
        ];
        let fast = if self.still || self.t < self.race_hold {
            self.fast
        } else {
            self.t / 65 % 2 == 1
        };
        let [a, b] = self.choice.map(|i| pool[i]);
        let same = self.choice[0] == self.choice[1];
        let cost_winner = usize::from(a.3 > b.3);
        let speed_winner = usize::from(a.4 > b.4);
        let winner = if fast { speed_winner } else { cost_winner };
        let arena=self.choice.iter().enumerate().map(|(lane,&index)|{
let (name,slug,short,cost,lat)=pool[index];let c=PAL[index%4];let won=!same&&winner==lane;
let progress=(((self.t*100) as f64%(a.4.max(b.4)*1.6+1000.))/(lat*1.6)).min(1.);
let head=(progress*35.).round() as usize;
let dots=(0..36).map(|j|if j==head{json!({"c":c,"o":1,"sz":"9px","glow":format!("0 0 14px {c}")})}else if j<head{json!({"c":c,"o":0.2+0.6*j as f64/head as f64,"sz":"4px","glow":"none"})}else{json!({"c":"#3A3A3A","o":0.6,"sz":"3px","glow":"none"})}).collect::<Vec<_>>();
let segments=|x:f64|(0..10).map(|i|json!({"c":if (i as f64)<(x*10.).round(){c}else{"#222222"}})).collect::<Vec<_>>();
let badge=if !won{"—"}else if fast{"fastest"}else{"cheapest"};
json!({"tag":if lane==0{"model a"}else{"model b"},"name":name,"short":short,"logo":logo(slug),"c":c,"lat":count(lat),"cost":PRICE.with(|f|formatted(f,cost)),
"sSegs":segments(1.-((lat-400.)/1100.).clamp(0.,1.)),"vSegs":segments(1.-(cost.log10()+2.)/2.),"lane":dots,
"badge":badge,"badgeEdge":if won{"#4A4A4A"}else{"#1E1E1E"},"badgeTx":if won{WHITE}else{"#555555"},
"bg":if won{"linear-gradient(160deg, #181818, #0A0A0A 70%)"}else{"#0A0A0A"},"edge":if won{c}else{"#182034"},
"glow":if won{format!("0 0 60px {c}33")}else{"none".into()},"op":if same||won{"1"}else{"0.6"},"finish":if progress>=1.{format!("{} s",fixed(lat/1000.,2))}else{"…".into()}})
}).collect::<Vec<_>>();
        let options = |n: usize| {
            pool.iter()
                .enumerate()
                .map(|(i, m)| {
                    let active = i == self.choice[n];
                    let mut p = pill(active);
                    p["name"] = json!(m.2);
                    p["logo"] = json!(logo(m.1));
                    p["on"] = json!(active);
                    p["pick"] = json!(format!("choice{n}:{i}"));
                    p
                })
                .collect::<Vec<_>>()
        };
        let pair = [a, b];
        let cheap = pair[cost_winner];
        let quick = pair[speed_winner];
        let verdict = if same {
            "Pick two different models.".into()
        } else if cost_winner == speed_winner {
            format!("{} is both cheaper and faster.", cheap.2)
        } else {
            format!(
                "{} is {}× cheaper. {} is {}× faster.",
                cheap.2,
                fixed(quick.3 / cheap.3, 1),
                quick.2,
                fixed(cheap.4 / quick.4, 1)
            )
        };
        let cost = pill(!fast);
        let speed = pill(fast);
        json!({"arena":arena,"poolA":options(0),"poolB":options(1),"verdict":verdict,"costOn":!fast,"fastOn":fast,"costBg":cost["bg"],"costTx":cost["tx"],"fastBg":speed["bg"],"fastTx":speed["tx"],"setCost":"race:0","setFast":"race:1"})
    }
    fn outages(&self) -> [bool; 3] {
        if self.still || self.t < self.provider_hold {
            self.down
        } else {
            [self.t / 70 % 2 == 1, false, false]
        }
    }
    fn serving(&self) -> Option<usize> {
        self.outages()
            .into_iter()
            .take(if self.failover { 3 } else { 1 })
            .position(|d| !d)
    }
    fn reliability(&self) -> V {
        let names = ["OpenAI", "Anthropic", "Google"];
        let down = self.outages();
        let fo = self.failover;
        let serving = self.serving();
        let failing = serving.is_none();
        let failed = if failing {
            ((self.t - self.ft) as f64 * 6.4).floor()
        } else {
            0.
        };
        let provs=names.iter().enumerate().map(|(i,name)|{
let d=down[i];let active=serving==Some(i);let color=if d{PAL[3]}else if active{PAL[i]}else{"#4A4A4A"};
json!({"name":name,"logo":logo(&name.to_lowercase()),"status":if d{"down"}else if active{"serving"}else if fo{"standby"}else{"not in use"},
"dot":color,"dotGlow":if active||d{format!("0 0 10px {color}")}else{"none".into()},"stTx":if d{RED}else if active{"#D0D0D0"}else{"#6A6A6A"},
"ecg":if d{"M0 40 H300".into()}else{ecg(self.t*6,if active{1.}else{0.3})},"line":if d{RED}else if active{WHITE}else{"#4A4A4A"},"dash":if d{"6 6"}else{"0"},
"share":if active{"100%"}else{"0%"},"btn":if d{"Restore"}else{"Cut provider"},"pick":format!("provider:{i}")})
}).collect::<Vec<_>>();
        let stats = json!([{"label":"requests sent","value":count(1240.+(self.t as f64*6.4).floor()),"c":WHITE},{"label":"failed requests","value":count(failed),"c":if failed>0.{RED}else{WHITE}},{"label":"delivery rate","value":if failing{"0%"}else{"100%"},"c":if failing{RED}else{WHITE}}]);
        let shares=(0..40).map(|i|json!({"c":PAL[serving.unwrap_or(3)],"o":if failing{0.5}else{0.25+0.75*(0.5+0.5*((self.t as f64-i as f64)*0.5).sin())}})).collect::<Vec<_>>();
        let route = serving
            .map(|i| {
                format!(
                    "Sending 100% of traffic to {}{}",
                    names[i],
                    if i == 0 { "" } else { " · failover active" }
                )
            })
            .unwrap_or("No healthy provider is receiving traffic. Requests are failing.".into());
        json!({"provs":provs,"stats":stats,"shares":shares,"routeText":route,"routeColor":if failing{RED}else{"#BDBDBD"},"foOn":fo,"foBg":if fo{"#FFFFFF"}else{"#2A2A2A"},"foDot":if fo{"#000000"}else{"#8A8A8A"},"foKnob":if fo{"22px"}else{"4px"},"toggleFo":"fo:0"})
    }
    fn usage(&self, d: &V) -> V {
        let names = [
            "DeepSeek V4.1 Flash",
            "GLM 5.3 Flash",
            "Claude Opus 5.5",
            "GPT-6 Luna",
        ];
        let colors = [PAL[0], PAL[1], PAL[3], PAL[2]];
        let seq = array(&d["seq"]);
        let n = 5 + self.t / 10 % 48;
        let mut sums = [48., 36., 12., 24.];
        let mut total = 120.;
        for k in 0..=n {
            let q = &seq[k % seq.len()];
            let amount = num(&q[2]);
            sums[num(&q[0]) as usize] += amount;
            total += amount
        }
        let tape=(0..6).map(|j|{
let k=n-j;let q=&seq[k%seq.len()];let i=num(&q[0]) as usize;let secs=k*7+3;
json!({"time":format!("13:{:02}:{:02}",12+secs/60,secs%60),"model":names[i],"c":colors[i],"tokens":count(num(&q[1])),"price":format!("${:.2}",num(&q[2])),"o":(1.-j as f64*0.14).max(0.3)})
}).collect::<Vec<_>>();
        let mut budget = vec![];
        for (i, sum) in sums.iter().enumerate() {
            budget.extend(std::iter::repeat_n(
                json!({"c":colors[i]}),
                (sum / 5.).round() as usize,
            ))
        }
        budget.resize(40, json!({"c":"#1E1E1E"}));
        let legend = (0..4)
            .map(|i| json!({"name":names[i],"c":colors[i]}))
            .collect::<Vec<_>>();
        json!({"tape":tape,"legend":legend,"budget":budget,"spend":format!("${total:.2}"),"left":format!("${:.2}",200.-total)})
    }
    fn policies(&self, d: &V) -> V {
        let mods = array(&d["mods"]);
        let [zdr, tools, eu, block] = self.rules;
        let reason = |m: &V| {
            if zdr && m["zdr"] != true {
                "no zero data retention"
            } else if tools && m["tools"] != true {
                "no tool calling"
            } else if eu && m["eu"] != true {
                "not hosted in the EU"
            } else if block && m["ds"] == true {
                "provider blocked"
            } else {
                ""
            }
        };
        let eligible = (0..mods.len())
            .filter(|&i| reason(&mods[i]).is_empty())
            .collect::<Vec<_>>();
        let next = eligible.get(self.t / 25 % eligible.len().max(1)).copied();
        let cards=mods.iter().enumerate().map(|(i,m)|{
let why=reason(m);let ok=why.is_empty();let nx=next==Some(i);let provider=string(&m["prov"]).to_lowercase();
json!({"name":m["name"],"prov":m["prov"],"logo":logo(if provider=="mistral"{"mistralai"}else{&provider}),
"icon":if ok{"✓"}else{"×"},"iconC":if ok{"#43ff00"}else{"#ff243f"},"nameC":if ok{WHITE}else{"#555555"},
"reason":if ok{"meets every rule"}else{why},"reasonC":if ok{"#6A6A6A"}else{RED},"tag":if nx{"← next request"}else if ok{"eligible"}else{"blocked"},"tagC":if nx{"#FFFFFF"}else{"#5A5A5A"},
"bg":if nx{"linear-gradient(160deg, #181818, #0C0C0C)"}else{"#0A0A0A"},"edge":if nx{"#4A4A4A"}else{"#1A1A1A"},"glow":if nx{"0 0 44px rgba(255,255,255,0.08)"}else{"none"}})
}).collect::<Vec<_>>();
        let rules=array(&d["ruleDefs"]).iter().enumerate().map(|(i,r)|{
let on=self.rules[i];
json!({"label":r[1],"desc":r[2],"on":on,"sw":if on{"#FFFFFF"}else{"#2A2A2A"},"dot":if on{"#000000"}else{"#8A8A8A"},"knob":if on{"20px"}else{"4px"},"edge":if on{"#4A4A4A"}else{"#1C1C1C"},"pick":format!("rule:{i}")})
}).collect::<Vec<_>>();
        let line = next
            .map(|i| format!("next request → {}", string(&mods[i]["name"])))
            .unwrap_or("no eligible model".into());
        json!({"rules":rules,"cards":cards,"nextLine":line,"countLine":format!("{} of 6 models eligible",eligible.len())})
    }
    fn guide(&self, d: &V) -> V {
        let tasks = array(&d["tasks"]);
        let task = &tasks[self.task];
        let req = &task["req"];
        let res = &task["res"];
        let n = string(req).chars().count();
        let m = string(res).chars().count();
        let progress = if self.still {
            self.ty
        } else {
            self.ty % (n + m + 184)
        };
        let rs = progress.saturating_sub(n + 24);
        let done = rs >= m;
        let trace=[("1 · policy checked",progress>n+2,"allowed providers only"),("2 · model chosen",progress>n+12,string(&task["model"])),("3 · streaming",rs>0,if done{"complete"}else{"tokens arriving"}),("4 · billed",done,string(&task["usage"]))].map(|(step,on,value)|json!({"step":step,"value":if on{value}else{"waiting"},"dot":if on{"#FFFFFF"}else{"#2A2A2A"},"glow":if on{"0 0 14px #FFFFFF"}else{"none"},"line":if on{"#6A6A6A"}else{"#222222"},"labelC":if on{"#8A8A8A"}else{"#444444"},"valC":if on{WHITE}else{"#444444"}}));
        let options = tasks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut p = pill(i == self.task);
                p["title"] = t["title"].clone();
                p["on"] = json!(i == self.task);
                p["pick"] = json!(format!("task:{i}"));
                p
            })
            .collect::<Vec<_>>();
        json!({"tasks":options,"typed":prefix(req,progress),"streamed":prefix(res,rs),"trace":trace})
    }
    fn action(&mut self, action: &str) -> Option<usize> {
        let (key, value) = action.split_once(':')?;
        let i = value.parse::<usize>().ok()?;
        Some(match key {
            "tab" if i < 9 => {
                self.tab = i;
                0
            }
            "wf" if i < 5 => {
                self.wf = i;
                self.wt = self.t;
                1
            }
            "runs" if i < 3 => {
                self.runs = i;
                1
            }
            "race" => {
                self.fast = i == 1;
                self.race_hold = self.t + 130;
                2
            }
            "choice0" | "choice1" if i < 6 => {
                self.choice[usize::from(key == "choice1")] = i;
                2
            }
            "provider" if i < 3 => {
                self.down = self.outages();
                self.down[i] = !self.down[i];
                self.provider_hold = self.t + 140;
                self.ft = self.t;
                3
            }
            "fo" => {
                self.failover = !self.failover;
                self.ft = self.t;
                3
            }
            "rule" if i < 4 => {
                self.rules[i] = !self.rules[i];
                5
            }
            "task" if i < 3 => {
                self.task = i;
                self.ty = if self.still { 9999 } else { 0 };
                6
            }
            _ => return None,
        })
    }
}
fn ecg(offset: usize, amp: f64) -> String {
    let mut path = String::new();
    for x in (0..=300).step_by(3) {
        let q = (x + offset) % 100;
        let y = match q {
            20..=22 => 40. - (q - 20) as f64 * 7. * amp,
            23..=26 => 40. - 21. * amp + (q - 23) as f64 * 10.75 * amp,
            27..=30 => 40. + 22. * amp - (q - 27) as f64 * 5.5 * amp,
            _ => 40. + (x as f64 * 0.2).sin() * 1.5,
        };
        path.push_str(&format!("{}{x} {y:.1} ", if x == 0 { "M" } else { "L" }))
    }
    path
}

struct View {
    demo: Demo,
    shadow: ShadowRoot,
    templates: Vec<Element>,
    bindings: [Vec<Binding>; 7],
}
impl View {
    fn update(&mut self, i: usize, rebuild: bool) {
        let s = &self.demo;
        let data = DATA.with(|d| match i {
            0 => s.catalogue(d),
            1 => s.workflow(d),
            2 => s.compare(),
            3 => s.reliability(),
            4 => s.usage(d),
            5 => s.policies(d),
            _ => s.guide(d),
        });
        let bindings = &mut self.bindings[i];
        if rebuild {
            let section = self.shadow.get_element_by_id(IDS[i]).unwrap();
            let focus = self
                .shadow
                .active_element()
                .filter(|e| section.contains(Some(e)))
                .and_then(|e| e.get_attribute("data-action"));
            bindings.clear();
            let tmp = doc().create_document_fragment();
            compile(&self.templates[i], &tmp, &mut vec![], &data, bindings);
            for b in bindings {
                b.update(&data)
            }
            section.replace_with_with_node_1(&tmp).unwrap();
            if let Some(action) = focus
                && let Some(button) = self
                    .shadow
                    .query_selector(&format!("[data-action='{action}']"))
                    .unwrap()
            {
                super::focus(&button)
            }
        } else {
            for b in bindings {
                b.update(&data)
            }
        }
    }
    fn click(&mut self, action: &str) {
        if let Some(i) = self.demo.action(action) {
            self.update(i, i == 0 || action.starts_with("wf:"))
        }
    }
    fn tick(&mut self) {
        self.demo.t += 1;
        self.demo.ty += 4;
        let t = self.demo.t;
        for i in [1, 2, 3, 6] {
            self.update(i, false)
        }
        if t % 10 == 0 {
            self.update(4, false)
        }
        if t % 25 == 0 {
            self.update(5, false)
        }
    }
}
async fn models(path: &str) -> Option<Vec<V>> {
    let r = JsFuture::from(win().fetch_with_str(path))
        .await
        .ok()?
        .dyn_into::<web_sys::Response>()
        .ok()?;
    if !r.ok() {
        return None;
    }
    let body = JsFuture::from(r.text().ok()?).await.ok()?.as_string()?;
    let mut items: Vec<V> = serde_json::from_str(&body).ok()?;
    let usage = |v: &V| v["weekly_usage"].as_f64().unwrap_or(-1.);
    items.sort_by(|a, b| usage(b).total_cmp(&usage(a)));
    (!items.is_empty()).then_some(items)
}
fn scroll(root: &ShadowRoot) {
    let hash = win().location().hash().unwrap_or_default();
    if let Some(target) = root.get_element_by_id(hash.trim_start_matches('#')) {
        target.scroll_into_view()
    }
}
pub fn start() {
    let template = get("#stage-template")
        .unchecked_into::<HtmlTemplateElement>()
        .content();
    let root = template
        .first_element_child()
        .unwrap()
        .clone_node_with_deep(true)
        .unwrap()
        .unchecked_into::<Element>();
    let templates = IDS
        .iter()
        .map(|id| {
            let section = root.query_selector(&format!("#{id}")).unwrap().unwrap();
            let placeholder = el("section", "");
            placeholder.set_id(id);
            section.replace_with_with_node_1(&placeholder).unwrap();
            section
        })
        .collect();
    let shadow = get("#homepage-stages")
        .attach_shadow(&ShadowRootInit::new(ShadowRootMode::Open))
        .unwrap();
    let sheet = el("link", "");
    attr(&sheet, "rel", "stylesheet");
    attr(&sheet, "href", "/stages/stages.css?v=run-count-1");
    let mount = el("div", "");
    append(&mount, &[&root]);
    shadow.append_child(&sheet).unwrap();
    shadow.append_child(&mount).unwrap();
    let still = home::motion().matches();
    let mut view = View {
        demo: Demo::new(still),
        shadow: shadow.clone(),
        templates,
        bindings: Default::default(),
    };
    for i in 0..7 {
        view.update(i, true)
    }
    let state = Rc::new(RefCell::new(view));
    let st = state.clone();
    on(&shadow, "click", move |ev| {
        let Some(target) = ev.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return;
        };
        if let Some(a) = target
            .closest("[data-action]")
            .unwrap()
            .and_then(|e| e.get_attribute("data-action"))
        {
            st.borrow_mut().click(&a)
        }
        if target.closest("[data-key-link]").unwrap().is_some() {
            let mouse = ev.unchecked_into::<MouseEvent>();
            if !mouse.ctrl_key() && !mouse.meta_key() {
                mouse.prevent_default();
                get(".hero-actions a.cta")
                    .unchecked_into::<HtmlElement>()
                    .click()
            }
        }
    });
    for name in ["hashchange", "load"] {
        let root = shadow.clone();
        on(&win(), name, move |_| scroll(&root))
    }
    let root = shadow.clone();
    on(&doc(), "click", move |ev| {
        if let Some(a) = ev
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest("a[href^='#']").ok().flatten())
            && a.get_attribute("href") == win().location().hash().ok()
        {
            scroll(&root)
        }
    });
    if !still {
        let st = state.clone();
        home::observe(
            &shadow.get_element_by_id("guide").unwrap(),
            move |visible| {
                if visible {
                    st.borrow_mut().demo.ty = 0
                }
            },
        );
        let st = state.clone();
        let timer = Closure::<dyn FnMut()>::new(move || st.borrow_mut().tick());
        win()
            .set_interval_with_callback_and_timeout_and_arguments_0(
                timer.as_ref().unchecked_ref(),
                100,
            )
            .unwrap();
        timer.forget();
    }
    spawn_local(async move {
        let loaded = match models("/api/models").await {
            Some(m) => Some(m),
            None => models("/stages/catalogue-snapshot.json").await,
        };
        let mut v = state.borrow_mut();
        v.demo.error = loaded.is_none();
        v.demo.models = loaded;
        v.update(0, true)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_failover_and_automatic_recovery() {
        let mut s = Demo::new(false);
        assert_eq!(s.serving(), Some(0));
        s.action("provider:0");
        assert_eq!(s.serving(), Some(1));
        s.action("fo:0");
        assert_eq!(s.serving(), None);
        s.action("fo:0");
        s.action("provider:1");
        assert_eq!(s.serving(), Some(2));
        s.action("provider:2");
        assert_eq!(s.serving(), None);
        s.t = 140;
        assert_eq!(s.serving(), Some(0));
    }

    #[test]
    fn policy_intersection_and_block_reasons() {
        let mut s = Demo::new(true);
        DATA.with(|d| {
            assert_eq!(s.policies(d)["countLine"], "5 of 6 models eligible");
            for key in ["rule:0", "rule:1", "rule:2"] {
                s.action(key);
            }
            let v = s.policies(d);
            assert_eq!(v["countLine"], "1 of 6 models eligible");
            assert_eq!(v["nextLine"], "next request → ministral-3-14b");
            assert_eq!(v["cards"][4]["reason"], "no tool calling");
        });
    }

    #[test]
    fn task_change_resets_stream_unless_motion_is_reduced() {
        DATA.with(|d| {
            for still in [true, false] {
                let mut s = Demo::new(still);
                s.ty = 400;
                s.action("task:2");
                let v = s.guide(d);
                assert_eq!(
                    v["streamed"],
                    if still {
                        d["tasks"][2]["res"].clone()
                    } else {
                        json!("")
                    }
                );
                assert_eq!(
                    v["trace"][3]["value"],
                    if still {
                        d["tasks"][2]["usage"].clone()
                    } else {
                        json!("waiting")
                    }
                );
            }
        });
    }

    #[test]
    fn nested_fields_resolve_to_current_iteration() {
        let scope = vec![
            ("m".into(), "/arena/1".into()),
            ("x".into(), "/arena/1/lane/30".into()),
        ];
        assert_eq!(expr("{{ x.c }}", &scope), "/arena/1/lane/30/c");
        assert_eq!(expr("{{ m.short }}", &scope), "/arena/1/short");
    }
}
