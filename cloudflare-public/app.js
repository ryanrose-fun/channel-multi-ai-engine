const byId = id => document.getElementById(id);
function element(tag,text,cls){
  const el=document.createElement(tag);
  el.textContent=text;
  if(cls)el.className=cls;
  return el;
}
const agentPrompt = `Add the Channel API to this project.

1. Read the Channel quickstart: https://example.com/docs/quickstart.
2. Read CHANNEL_API_KEY from the server environment. If it is missing, ask me to create a client key under Keys at https://app.example.com/workspace and set it locally. Never log, commit or expose the key to the browser.
3. Use an OpenAI-compatible client with the base URL https://app.example.com/v1, or send an authenticated POST to https://app.example.com/v1/chat/completions.
4. Choose a callable model ID from https://app.example.com/v1/models, such as gpt-5.4-mini if listed. Send a user message and read the assistant reply.
5. Add one working request end to end with error handling, and tell me how to run it.`;
const agentButton = byId('use-agent');
let agentFeedbackTimer;
if (agentButton) agentButton.onclick = async () => {
  try {
    await navigator.clipboard.writeText(agentPrompt);
    const label = agentButton.querySelector('span');
    label.textContent = 'Prompt copied';
    clearTimeout(agentFeedbackTimer);
    agentFeedbackTimer = setTimeout(() => { label.textContent = 'Use your agent'; }, 2200);
  } catch {
    window.prompt('Copy this prompt into your AI agent', agentPrompt);
  }
};

const promptWrap = document.createElement('div');
promptWrap.className = 'agent-wrap';
agentButton.before(promptWrap);
const preview = document.createElement('div');
preview.className = 'agent-preview';
preview.hidden = true;
const caption = element('div', 'Copies this prompt for your agent');
caption.id = 'agent-preview-label';
const previewText = element('pre', agentPrompt);
previewText.tabIndex = 0;
previewText.setAttribute('aria-labelledby', caption.id);
preview.append(caption, previewText);
promptWrap.append(agentButton, preview);
function openPreview() { preview.hidden = false; }
promptWrap.addEventListener('pointerenter', openPreview);
promptWrap.addEventListener('pointerleave', () => {
  if (!promptWrap.contains(document.activeElement)) preview.hidden = true;
});
promptWrap.addEventListener('focusin', openPreview);
promptWrap.addEventListener('focusout', event => {
  if (!promptWrap.contains(event.relatedTarget)) preview.hidden = true;
});
agentButton.addEventListener('click', openPreview);
document.addEventListener('pointerdown', event => {
  if (!promptWrap.contains(event.target)) preview.hidden = true;
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !preview.hidden) {
    if (preview.contains(document.activeElement)) agentButton.focus();
    preview.hidden = true;
  }
});

const requestedModel = new URL(location.href).searchParams.get('request');
if (requestedModel) {
  byId('preview-title').textContent = requestedModel;
  byId('code').textContent = JSON.stringify({model: requestedModel, messages: [{role:'user', content:'Hello'}]}, null, 2);
  byId('copy').onclick = () => navigator.clipboard.writeText(byId('code').textContent);
  byId('request').showModal();
}

