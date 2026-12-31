// Settings → About: everyone who supported the project, as a heart of stars and by name.
import { t } from './i18n.js';
import { drawStarHeart } from './starHeart.js';

const $ = (s) => document.querySelector(s);
let list = null, heart = null;

function draw() {
  const { names, anonymous } = list;
  const still = document.documentElement.dataset.motion === 'none' || matchMedia('(prefers-reduced-motion: reduce)').matches;
  const people = $('#about-names');
  people.replaceChildren(...names.map((n) => Object.assign(document.createElement('li'), { dir: 'auto', textContent: n })));
  $('#about-anon').textContent = anonymous ? t('…and %1 more who chose to stay anonymous. Thank you too.').replace('%1', () => anonymous) : '';
  $('#about-people').hidden = false;
  heart?.end();
  heart = drawStarHeart($('#about-heart'), { names, anonymous, rest: t('%1 supporters').replace('%1', () => names.length), still });
  people.onpointerover = (e) => { const li = e.target.closest('li'); if (li) heart.light([...people.children].indexOf(li)); };
  people.onpointerleave = () => heart.light(null);
}

document.addEventListener('ns2bench:pane', async (e) => {
  if (e.detail !== 'about') { heart?.end(); heart = null; return; }
  try {
    list ??= await fetch('/static/supporters.json').then((r) => { if (!r.ok) throw new Error(String(r.status)); return r.json(); });
    if (!$('[data-pane="about"]').hidden) draw();
  } catch { /* the thanks above still stand */ }
});
document.addEventListener('ns2bench:language', () => { if (heart) draw(); });
$('#settings').addEventListener('close', () => { heart?.end(); heart = null; });
