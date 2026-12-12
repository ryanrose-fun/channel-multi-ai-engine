const heading = document.querySelector('#hero-phrase');
const phrases = [
  heading.textContent,
  'Multi-model jobs. One API.',
  'Automatic failover. One API.',
  'Faster & cheaper. One API.',
  'Your policies, enforced. One API.',
  'Built-in security controls. One API.'
];
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
let visible = false;
let index = 0;
let length = phrases[0].length;
let deleting = true;
let timer;

function advance() {
  length += deleting ? -1 : 1;
  heading.textContent = phrases[index].slice(0, length);
  let delay = deleting ? 25 : 55;
  if (length === 0) {
    index = (index + 1) % phrases.length;
    deleting = false;
    delay = 150;
  } else if (length === phrases[index].length) {
    deleting = true;
    delay = 2400;
  }
  timer = setTimeout(advance, delay);
}

function refresh() {
  clearTimeout(timer);
  if (reducedMotion.matches) {
    index = 0;
    length = phrases[0].length;
    deleting = true;
    heading.textContent = phrases[0];
  } else if (visible && !document.hidden) {
    timer = setTimeout(advance, deleting && length === phrases[index].length ? 2400 : 55);
  }
}

new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  refresh();
}).observe(heading.parentElement);
document.addEventListener('visibilitychange', refresh);
reducedMotion.addEventListener('change', refresh);
