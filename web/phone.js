// The phone view (phone.html): the live picture with the drawn controller under your thumbs, a
// gamepad if one is connected, the sound, your macros. It asks the engine for nothing else.
import { apiFetch, authURL } from './client.js';
import { initI18n, t } from './i18n.js';
import { actionOfPad, isMacro } from './keys.js';
import { BIT, DPAD, mountPad } from './pad.js';
import { toast } from './ui.js';

const $ = (s) => document.querySelector(s);
const consoleEl = $('#console'), img = $('#video');
const pad = mountPad($('#joy-left'), $('#joy-right'));
let ws, drive = false, status = null, seen = 0, last = '', macroPads = new Set();

// ------------------------------------------------------------ size
function fit() {
  const w = innerWidth, h = innerHeight, watch = consoleEl.classList.contains('watch');
  const px = watch ? Math.min(h, w * 9 / 16) : w > h ? Math.min(h - 4, w / 2.1769)
    // upright: below the picture and the bar, and both halves within the width
    : Math.min(h - w * 9 / 16 - 76, w / (0.29 * 2.24));
  consoleEl.style.setProperty('--h', `${Math.max(120, Math.floor(px))}px`);
}
addEventListener('resize', fit);
fit();

// ------------------------------------------------------------ picture
let fails = 0;
const picture = () => { if (!document.hidden) img.src = authURL(`/stream.mjpg?width=960&fps=30&r=${Date.now()}`); };
img.addEventListener('load', () => { fails = 0; });
img.addEventListener('error', () => setTimeout(picture, Math.min(10000, 1000 * ++fails)));
document.addEventListener('visibilitychange', () => { if (document.hidden) { letGo(); img.removeAttribute('src'); } else picture(); });
picture();

// ------------------------------------------------------------ controller
const axis = (v) => Math.max(0, Math.min(255, Math.round(128 + Math.max(-1, Math.min(1, v)) * 127.5)));
function state() {
  let buttons = 0, dpad = 0;
  const press = (n) => { if (n in BIT) buttons |= 1 << BIT[n]; else if (n in DPAD) dpad |= DPAD[n]; };
  const s = pad.state();
  s.held.forEach(press);
  const sticks = [...s.sticks], pressed = new Set();
  for (const g of navigator.getGamepads?.() ?? []) {
    if (!g) continue;
    g.buttons.forEach((b, i) => { const a = b.pressed && actionOfPad(i); if (!a) return; if (isMacro(a)) pressed.add(a.slice(6)); else press(a); });
    g.axes.slice(0, 4).forEach((v, i) => { if (Math.abs(v) > 0.12) sticks[i] += v; });
  }
  for (const id of pressed) if (!macroPads.has(id)) play(id);
  macroPads = pressed;
  return { t: 'state', buttons, dpad, sticks: sticks.map(axis), mods: 0, keynames: [] };
}
const NOTHING = JSON.stringify({ t: 'state', buttons: 0, dpad: 0, sticks: [128, 128, 128, 128], mods: 0, keynames: [] });
const ready = () => drive && ws?.readyState === WebSocket.OPEN && status?.input?.connected && performance.now() - seen < 3500;
function letGo() { pad.release(); if (ws?.readyState === WebSocket.OPEN && drive) ws.send(NOTHING); last = NOTHING; }
function tick() {
  const s = state(), text = JSON.stringify(s);
  if (text !== last) {
    if (ready()) { ws.send(text); last = text; }
    else if (text !== NOTHING) { pad.release(); if (last !== 'told') { last = 'told'; toast(whyNot(), 'warn'); } }
    else last = text;
    // (what is held here, at once; what else is held, from the engine)
    pad.highlight([s.buttons | (status?.input?.pad?.[0] ?? 0), status?.input?.pad?.[1] ?? 8, ...s.sticks]);
  }
  requestAnimationFrame(tick);
}
pad.onPress((_, who) => { if (who === 'you') navigator.vibrate?.(8); });
pad.onMacro(() => {});
addEventListener('blur', letGo);
addEventListener('contextmenu', (e) => e.preventDefault());
// (held for long: said again every second, or the engine takes the phone for gone and lets go)
setInterval(() => { if (last && last !== NOTHING && last !== 'told' && ready()) ws.send(last); }, 1000);

// ------------------------------------------------------------ status
function whyNot() {
  if (ws?.readyState !== WebSocket.OPEN) return t('No connection to NS2Bench. Reconnecting…');
  if (!drive) return t('This phone may only watch. Allow it to press buttons in Settings → Phone on the computer.');
  return t('The Bridge isn’t connected. Is the console on?');
}
function show() {
  const open = ws?.readyState === WebSocket.OPEN && status;
  const v = status?.video;
  const text = !open ? t('Connecting…') : v?.age_s == null || v.age_s > 4 ? t('No picture') : drive && !status.input?.connected ? t('Bridge offline') : '';
  if ($('#ph-state').textContent !== text) $('#ph-state').textContent = text;
  $('#ph-wake').hidden = !drive || !open || (status.input?.connected && v?.age_s != null && v.age_s < 4 && status.consoles?.find((c) => c.controller_here)?.power?.state !== 'asleep');
  consoleEl.classList.toggle('pro', status?.input?.usb_mode === 'pro');
  $('#ph-stop').hidden = !drive || !status?.test;
  if (consoleEl.classList.contains('watch') === drive) { consoleEl.classList.toggle('watch', !drive); fit(); }
}
let retry = 0;
function connect() {
  const sock = ws = new WebSocket(authURL('/ws').replace(/^http/, 'ws'));
  sock.onmessage = (e) => {
    if (sock !== ws) return;
    const m = JSON.parse(e.data);
    if (m.t === 'pad' && status?.input) { status.input.pad = m.pad; pad.highlight(m.pad, m.agent); }
    if (m.t !== 'status') return;
    const first = !status || drive !== m.drive;
    status = m.status; drive = m.drive; seen = performance.now(); retry = 0;
    if (first) loadMacros();
    show();
  };
  sock.onclose = () => { if (sock !== ws) return; pad.release(); last = ''; show(); setTimeout(connect, Math.min(8000, 700 * ++retry)); };
}

// ------------------------------------------------------------ macros and waking up
async function post(path, body) {
  const r = await apiFetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}
const run = (fn) => async () => { try { await fn(); } catch (e) { toast(t(e.message || String(e)), 'error'); } };
const play = (id) => run(() => post('/api/macros/play', { id }))();
async function loadMacros() {
  const s = $('#ph-macros');
  if (!drive) { s.hidden = true; return; }
  const list = await apiFetch('/api/macros').then((r) => (r.ok ? r.json() : { macros: [] })).catch(() => ({ macros: [] }));
  const macros = list.macros.filter((m) => m.steps);
  s.hidden = !macros.length;
  s.replaceChildren(new Option(t('Macros'), ''), ...macros.map((m) => { const o = new Option(m.name, m.id); o.dataset.noI18n = ''; return o; }));
}
$('#ph-macros').onchange = (e) => { const id = e.target.value; e.target.value = ''; if (id) play(id); };
$('#ph-stop').onclick = run(() => post('/api/test/stop', {}));
$('#ph-wake').onclick = run(async () => { const r = await post('/api/power', { action: 'wake' }); toast(r.ok ? t('The console is awake.') : t('The console did not wake. Its picture is still missing.'), r.ok ? 'ok' : 'warn'); });

// ------------------------------------------------------------ sound
// (audio worklets need https; a phone on the home network has plain http, so short buffers in a row)
let ctx = null, sound = null, at = 0;
function soundOff() { const s = sound; sound = null; s?.close(); ctx?.close(); ctx = null; $('#ph-sound').setAttribute('aria-pressed', 'false'); }
$('#ph-sound').onclick = run(async () => {
  if (ctx) { soundOff(); return; }
  ctx = new (window.AudioContext || window.webkitAudioContext)();
  await ctx.resume();
  at = 0;
  $('#ph-sound').setAttribute('aria-pressed', 'true');
  const sock = sound = new WebSocket(authURL('/audio').replace(/^http/, 'ws'));
  sock.binaryType = 'arraybuffer';
  let parts = [], have = 0;
  sock.onmessage = (e) => {
    if (typeof e.data === 'string' || !ctx) return;
    parts.push(new Int16Array(e.data)); have += e.data.byteLength / 4;
    if (have < 1920) return;                               // 40 ms
    const b = ctx.createBuffer(2, have, 48000), l = b.getChannelData(0), r = b.getChannelData(1);
    let n = 0;
    for (const p of parts) for (let i = 0; i + 1 < p.length; i += 2, n++) { l[n] = p[i] / 32768; r[n] = p[i + 1] / 32768; }
    parts = []; have = 0;
    const now = ctx.currentTime;
    // (behind, or too far ahead after a hiccup: start again close to now)
    if (at < now + 0.02 || at > now + 0.35) at = now + 0.1;
    const src = ctx.createBufferSource();
    src.buffer = b; src.connect(ctx.destination); src.start(at);
    at += b.duration;
  };
  sock.onclose = () => { if (sock === sound) soundOff(); };
});

initI18n().then(() => { connect(); show(); requestAnimationFrame(tick); });
