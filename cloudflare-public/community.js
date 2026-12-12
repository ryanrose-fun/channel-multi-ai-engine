(() => {
  const panels = {
    mission: ['Our mission', 'We want developers to be able to change models without rebuilding their apps, see what each step costs and decide where requests go.',
      'We plan to open up developer tools and integrations, recognise contributors and invite the community to help set our roadmap.']
  };
  const dialog = document.createElement('dialog');
  dialog.className = 'cc-dialog';
  dialog.setAttribute('aria-labelledby','cc-title');
  document.body.append(dialog);
  document.addEventListener('click', event => {
    const key = event.target.closest('[data-cc]')?.dataset.cc;
    if (!key) return;
    if (key === 'discord') {
      document.querySelector('#main-nav [data-info="Community"]').click();
      return;
    }
    const [title,...copy] = panels[key];
    dialog.innerHTML = '<h2 id="cc-title">'+title+'</h2>'+copy.map(text=>'<p>'+text+'</p>').join('')+
      '<form method="dialog"><button autofocus>Close</button></form>';
    dialog.showModal();
  });
})();
