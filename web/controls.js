// Settings → Buttons: which key or gamepad button does what, turbo, macros and their keys.
import { apiFetch } from './client.js';
import { t } from './i18n.js';
import * as keys from './keys.js';
import { ask, toast } from './ui.js';

const $ = (s) => document.querySelector(s);
const pane = $('[data-pane="controls"]');
const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids.filter(Boolean)); return e; };
const own = (e) => { e.dataset.noI18n = ''; return e; };
async function api(path, body) {
  const r = await apiFetch(path, body === undefined ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}
const run = (fn) => async (e) => { try { await fn(e); } catch (x) { toast(t(x.message || String(x)), 'error'); } };

const SIGNS = { PLUS: '+', MINUS: '−' };
const nameOf = (a) => SIGNS[a] ?? ({ UP: t('Up'), DOWN: t('Down'), LEFT: t('Left'), RIGHT: t('Right'), CAPTURE: t('Capture'),
  LSTICK: t('Left stick press'), RSTICK: t('Right stick press'), 'left:up': t('Left stick up'), 'left:down': t('Left stick down'), 'left:left': t('Left stick left'), 'left:right': t('Left stick right'),
  'right:up': t('Right stick up'), 'right:down': t('Right stick down'), 'right:left': t('Right stick left'), 'right:right': t('Right stick right') })[a] ?? a;
let macros = [];
/** The name of a button, a stick direction or a macro. */
export function actionName(a) { return keys.isMacro(a) ? macros.find((m) => m.id === a.slice(6))?.name ?? t('a macro') : nameOf(a); }

// ------------------------------------------------------------ waiting for a key or a gamepad button
let waiting = null, settling = false;
const anyDown = () => [...navigator.getGamepads?.() ?? []].some((g) => g?.buttons.some((b) => b.pressed));
/** A gamepad button is being picked (or the picked one is still down): it is not for the console. */
export function picking() { if (settling && !anyDown()) settling = false; return !!waiting || settling; }
function wait(kind, action, button) {
  waiting?.stop();
  const label = button.textContent;
  button.textContent = kind === 'key' ? t('Press a key…') : t('Press a button…');
  button.classList.add('waiting');
  let frame = 0;
  const stop = () => { cancelAnimationFrame(frame); removeEventListener('keydown', key, true); removeEventListener('pointerdown', away, true); button.classList.remove('waiting'); button.textContent = label; waiting = null; };
  const take = (code) => {
    stop();
    settling = kind === 'pad';
    const lost = keys.bind(kind, action, code);
    draw();
    pane.querySelector(`[data-bind="${CSS.escape(`${kind} ${action}`)}"]`)?.focus();
    if (lost) toast(`${t('Not assigned any more:')} ${actionName(lost)}`, 'warn');
  };
  const key = (e) => {
    e.preventDefault(); e.stopImmediatePropagation();
    if (e.code === 'Escape') stop();
    else if (kind === 'key' && e.code && !e.repeat) take(e.code);
  };
  const away = (e) => { if (e.target !== button) stop(); };
  addEventListener('keydown', key, true);
  addEventListener('pointerdown', away, true);
  if (kind === 'pad') {
    // (a button that is down already is let go first)
    const down = () => [...navigator.getGamepads?.() ?? []].flatMap((g) => (g ? g.buttons.flatMap((b, i) => (b.pressed ? [i] : [])) : []));
    let before = new Set(down());
    const look = () => { const now = down(); const n = now.find((i) => !before.has(i)); if (n !== undefined) { take(n); return; } before = new Set(now); frame = requestAnimationFrame(look); };
    look();
  }
  waiting = { stop };
}

function cell(kind, action) {
  const code = keys.bound(kind, action);
  const b = own(el('button', { type: 'button', className: 'bind', textContent: code === null ? '—' : kind === 'key' ? keys.capOf(code) : keys.padCapOf(code) }));
  b.dataset.bind = `${kind} ${action}`;
  b.setAttribute('aria-label', `${actionName(action)}, ${kind === 'key' ? t('Keyboard') : t('Gamepad')}: ${code === null ? t('nothing') : b.textContent}`);
  b.onclick = () => wait(kind, action, b);
  const clear = code !== null && own(el('button', { type: 'button', className: 'lib-x', textContent: '×', title: t('Remove'), ariaLabel: `${t('Remove')}: ${b.textContent}`, onclick: () => { keys.bind(kind, action, null); draw(); } }));
  return el('span', { className: 'bind-cell' }, b, clear);
}
function way(button) {
  const s = el('select', { ariaLabel: `${actionName(button)}: ${t('How it works')}` }, ...[['', t('Normal')], ['turbo', t('Turbo')], ['toggle', t('Stays down')]].map(([v, l]) => el('option', { value: v, textContent: l })));
  s.value = keys.wayOf(button);
  s.onchange = () => { keys.setWay(button, s.value); $('#bind-reset').disabled = !keys.changed(); };
  return s;
}
const row = (action, last) => el('div', { className: 'bind-row' }, own(el('b', { textContent: actionName(action) })), cell('key', action), action in STICK ? el('span') : cell('pad', action), last);
const STICK = Object.fromEntries(keys.STICKS.map((a) => [a, true]));

function draw() {
  waiting?.stop();
  $('#bind-buttons').replaceChildren(...keys.BUTTONS.map((b) => row(b, way(b))));
  $('#bind-sticks').replaceChildren(...keys.STICKS.map((a) => row(a)));
  $('#turbo-speed').value = keys.turboSpeed();
  $('#bind-reset').disabled = !keys.changed();
  const act = (label, fn, cls = '') => el('button', { type: 'button', textContent: label, className: cls, onclick: run(fn) });
  $('#macro-list').replaceChildren(...macros.map((m) => {
    const info = [m.steps == null ? t('This file can’t be read.') : `${t('Steps:')} ${m.steps}`, m.repeat === 0 ? t('until you stop it') : m.repeat > 1 ? `${m.repeat}×` : ''];
    return el('div', { className: 'macro' }, row(`macro:${m.id}`),
      el('div', { className: 'lib-actions' }, el('small', { className: 'hint', textContent: info.filter(Boolean).join(' · ') }),
        m.steps && act(t('Play'), () => { $('#settings').close(); return playMacro(m.id); }, 'primary'),
        m.steps && act(t('Edit'), async () => {
          const { macro } = await api(`/api/macros/${encodeURIComponent(m.id)}`);
          $('#settings').close();
          document.dispatchEvent(new CustomEvent('ns2bench:macro', { detail: { id: m.id, macro } }));
        }),
        act(t('Delete'), async () => {
          if (!await ask({ title: t('Delete this macro?'), body: m.name, confirm: t('Delete'), destructive: true })) return;
          await api('/api/macros/delete', { id: m.id });
          await loadMacros();
        })));
  }));
  $('#macro-none').hidden = macros.length > 0;
}
async function loadMacros() {
  macros = (await api('/api/macros')).macros;
  keys.keepMacros(new Set(macros.map((m) => m.id)));
  if (!pane.hidden) draw();
}

// ------------------------------------------------------------ playing
let playing = null;                // the macro the engine plays now
/** The running test or macro, from the engine's status. */
export function nowPlaying(test) { playing = test?.macro ? test : null; }
/** Play a macro. While one plays, its key stops it (so an endless one ends), another's replaces it. */
async function playMacro(id) {
  if (playing) {
    const same = playing.id === id;
    // (what the page knows can be a second old: when nothing played any more, this press starts it)
    const { running } = await api('/api/test/stop', {});
    if (same && running) return;
    if (running) await new Promise((r) => setTimeout(r, 250));
  }
  playing = { id };
  try { await api('/api/macros/play', { id }); } finally { playing = null; }
}
export const startMacro = run((id) => playMacro(id));

$('#turbo-speed').onchange = (e) => { keys.setTurboSpeed(e.target.value); $('#bind-reset').disabled = !keys.changed(); };
$('#bind-reset').onclick = run(async () => {
  if (!await ask({ title: t('Put every key and button back?'), body: t('Turbo is turned off too. Your macros stay.'), confirm: t('Put back') })) return;
  keys.resetKeys();
  draw();
});
$('#macro-record').onclick = () => { $('#settings').close(); document.dispatchEvent(new CustomEvent('ns2bench:record-macro')); };
document.addEventListener('ns2bench:pane', (e) => { waiting?.stop(); if (e.detail === 'controls') { draw(); run(loadMacros)(); } });
document.addEventListener('ns2bench:macros', run(loadMacros));
document.addEventListener('ns2bench:language', () => { if (!pane.hidden) draw(); });
$('#settings').addEventListener('close', () => waiting?.stop());
// (quietly: an engine that is still starting is asked again when the pane opens)
loadMacros().catch(() => {});
