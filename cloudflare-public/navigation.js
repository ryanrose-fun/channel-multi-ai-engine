


const mainNav=document.getElementById('main-nav'), navToggle=document.getElementById('nav-toggle');
function closeNav(){
  mainNav.classList.remove('open');
  navToggle.setAttribute('aria-expanded','false');
  mainNav.querySelectorAll('details[open]').forEach(item=>item.open=false);
}
navToggle.onclick=()=>navToggle.setAttribute('aria-expanded',String(mainNav.classList.toggle('open')));
const infoCopy={'Talk to sales':'A sales contact is not yet available on this site.'};
mainNav.addEventListener('click',event=>{
  const item=event.target.closest('a, button');
  if(!item)return;
  closeNav();
  if(item.id==='nav-search'){if(document.getElementById('query'))document.getElementById('query').focus();else location.href='/models?search=1'}
  const hosting=item.getAttribute('href')==='/hosting'||item.dataset.info==='Hosting';
  if(hosting||item.dataset.info==='Community'){
    event.preventDefault();
    const name=hosting?'hosting':'community';
    let dialog=document.getElementById(name+'-dialog');
    if(!dialog){
      dialog=document.createElement('dialog');
      dialog.id=name+'-dialog';
      dialog.setAttribute('aria-labelledby',name+'-title');
      dialog.innerHTML=`<img src="/${hosting?'hosting-stack':'discord-community'}.png" width="${hosting?1721:1250}" height="${hosting?914:665}" alt="${hosting?'':'Discord'}"><form method="dialog"><button autofocus aria-label="Close ${name} popup">×</button></form><section><h2 id="${name}-title">${hosting?'Hosting is coming soon':'Coming soon to Discord'}</h2><p>${hosting?'Host your own models on Channel and use them through the same API.':'We’ll post the invite here when the Channel community opens.'}</p></section>`;

      if(hosting){
        const frame=document.createElement('div');
        frame.className='hosting-art';
        frame.append(dialog.querySelector('img'));
        dialog.prepend(frame);
      }
      document.body.append(dialog);
      dialog.addEventListener('click',e=>{if(e.target===dialog){const r=dialog.getBoundingClientRect();if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)dialog.close()}});
      dialog.addEventListener('close',()=>{(item.offsetWidth?item:navToggle).focus()});
    }
    dialog.showModal();
    return;
  }
  if(item.dataset.info){
    document.getElementById('nav-info-title').textContent=item.dataset.info;
    document.getElementById('nav-info-body').textContent=infoCopy[item.dataset.info];
    document.getElementById('nav-info').showModal();
  }
});
mainNav.querySelectorAll('summary').forEach(summary=>summary.onclick=()=>mainNav.querySelectorAll('details[open]').forEach(d=>{if(d!==summary.parentElement)d.open=false}));
document.addEventListener('pointerdown',event=>{if(!event.target.closest('header'))closeNav()});
document.addEventListener('keydown',event=>{
  if(event.key==='Escape')closeNav();
  if((event.metaKey||event.ctrlKey)&&event.key.toLowerCase()==='k'&&!document.querySelector('dialog[open]')){
    event.preventDefault();document.getElementById('nav-search').click();
  }
});
if(!/Mac|iPhone|iPad/.test(navigator.platform))document.querySelector('#nav-search kbd').textContent='Ctrl K';

document.querySelectorAll('[data-plan-info]').forEach(button=>{
  button.onclick=()=>{
    document.getElementById('nav-info-title').textContent=button.textContent;
    document.getElementById('nav-info-body').textContent=button.dataset.planInfo;
    document.getElementById('nav-info').showModal();
  };
});

const authDialog=document.querySelector('#account');
if(authDialog){
  const frame=authDialog.querySelector('iframe');
  document.querySelectorAll('a[href^="https://app.example.com/workspace"]').forEach(link=>{
    link.addEventListener('click',event=>{
      if(event.ctrlKey||event.metaKey||event.shiftKey||event.altKey)return;
      event.preventDefault();
      const url=new URL(link.href);url.searchParams.set('embed','1');
      frame.src=url.href;authDialog.showModal();
    });
  });
  authDialog.querySelector('[data-close-auth]').onclick=()=>authDialog.close();
  authDialog.addEventListener('close',()=>frame.removeAttribute('src'));
  window.addEventListener('message',e=>{
    if(authDialog.open && e.origin==='https://app.example.com' && e.source===frame.contentWindow && e.data==='channel-signed-in')location.assign('https://app.example.com/workspace');
  });
}

