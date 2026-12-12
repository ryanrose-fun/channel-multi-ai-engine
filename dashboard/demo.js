if(new URL(location.href).searchParams.has('order')) location.replace('/workspace'+location.search);
const screens=[
 ['Welcome to Channel','Try the journey from sign-up to your first statement. All figures in this demo are simulated.',[],'Create demo account'],
 ['Your workspace','Your account is ready. Add credits to fund your first request.',[['Available credit','£0.00']],'Buy credits'],
 ['Card checkout','Confirm a sample top-up using the demo card.',[['Model credits','£20.00'],['Channel fee · 4.5%','£0.90'],['Card total','£20.90']],'Confirm demo payment'],
 ['Payment received','Your wallet is funded. Give your first application its own key.',[['Available credit','£20.00'],['Fee paid at top-up','£0.90']],'Create API key'],
 ['Your first API key','The demo key is ready for the example application.',[['Application','First app'],['Example key','demo_first_app']],'Try a request'],
 ['Ask OpenAI','What is the SI unit of electric current?',[['Model','GPT-5.4 mini'],['Application','First app']],'Send demo question'],
 ['The ampere (A).','Your sample request is complete.',[['Input / output tokens','21 / 16'],['Model cost','£0.000068']],'View statement'],
 ['Client statement','First app · Demo activity',[['Completed requests','1'],['Model usage','£0.000068'],['Remaining credits','£19.999932'],['Additional card charge','£0.00']],'Start again']
];
const labels=['Account','Workspace','Credits','Credits','Keys','Chat','Chat','Statement'];
const el=id=>document.getElementById(id);
let step=Number(sessionStorage.channelDemoStep)||0;
function render(){
 if(!Number.isInteger(step)||!screens[step])step=0;
 const [title,copy,rows,next]=screens[step];
 el('steps').textContent='Step '+(step+1)+' of '+screens.length+' · '+labels[step];
 el('title').textContent=title;el('copy').textContent=copy;el('next').textContent=next;
 el('details').replaceChildren(...rows.map(([label,value])=>{const row=document.createElement('div'),dt=document.createElement('dt'),dd=document.createElement('dd');dt.textContent=label;dd.textContent=value;row.append(dt,dd);return row;}));
 sessionStorage.channelDemoStep=String(step);
}
el('next').onclick=()=>{step=(step+1)%screens.length;render();};
el('restart').onclick=()=>{step=0;render();};
render();
