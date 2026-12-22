// The "Tests & clips" screen: record what you play as a test, run saved tests, see results
// (screenshots, the clip of what went wrong) and watch saved clips.
import { apiFetch, authURL } from './client.js';
import { language, t } from './i18n.js';
import { ask, toast } from './ui.js';
import { viewed } from './consoles.js';

const $ = (s) => document.querySelector(s);
const dialog = $('#library'), bar = $('#run-bar'), video = $('#clip-video');
let mine = true;                 // this page is the person at the bench: it may record, save and delete
let draft = null;                // what the editor holds: {id, test, seen: Map(step -> {lines, picture}), dirty, macro}
let forMacro = false;            // what is being recorded becomes a macro
let recording = false, running = false, finishing = false;

const el = (tag, props = {}, ...kids) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids.filter(Boolean));
  return e;
};
const own = (e) => { e.dataset.noI18n = ''; return e; };      // a name or other text of the person's
// What the engine answers here, for the translations (scripts/i18n.mjs reads this list).
export const ENGINE_SAYS = ['The Bridge isn’t connected, so there is nothing to record yet.',
  'The recording had already ended, so this screen is not in it.', 'No agent has done anything on the console yet.',
  'Another test is running: wait for it to finish, or stop it.', 'A test is being recorded: finish the recording first.',
  'NS2Bench doesn’t know the way here yet. Press HOME, go to this screen with the buttons, then remember it.', 'There is too little text on this screen to know it again.', 'Pick at least one day.'];
const fail = (e) => toast(t(e.message || String(e)), 'error');
function run(fn) { return async (ev) => { try { await fn(ev); } catch (e) { fail(e); } }; }
const button = (label, onclick, className = '') => el('button', { type: 'button', textContent: label, className, onclick: run(onclick) });
async function api(path, body) {
  const r = await apiFetch(path, body === undefined ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}
const when = (at) => (at ? new Date(at).toLocaleString(language(), { dateStyle: 'medium', timeStyle: 'short' }) : '');
const seconds = (ms) => `${(ms / 1000).toLocaleString(language(), { maximumFractionDigits: 1 })} s`;
const download = (href, name) => el('a', { href, download: name }).click();
const sure = (title, body, confirm) => ask({ title, body, confirm, destructive: true });

// ------------------------------------------------------------ the dialog and its views
function show(view) {
  for (const v of dialog.querySelectorAll('video')) v.pause();
  for (const p of dialog.querySelectorAll('[data-view]')) p.hidden = p.dataset.view !== view;
  const tab = { edit: 'tests', result: 'results', compare: 'results' }[view] || view;
  for (const b of dialog.querySelectorAll('[data-lib]')) b.setAttribute('aria-pressed', String(b.dataset.lib === tab));
  if (!dialog.open) { document.activeElement?.blur(); dialog.showModal(); }
  dialog.scrollTop = 0;
}
// A recording or change that isn't saved is not thrown away by a stray Esc or click.
async function leave() {
  if (draft?.dirty && !await sure(t('Leave without saving?'), draft.macro ? t('What you recorded or changed in this macro will be lost.') : t('What you recorded or changed in this test will be lost.'), t('Leave without saving'))) return false;
  draft = null;
  return true;
}
/** A test in the editor that isn't saved yet (the page must not reload over it). */
export const unsaved = () => !!draft?.dirty;
addEventListener('beforeunload', (e) => { if (unsaved()) e.preventDefault(); });
const LOAD = { tests: loadTests, results: loadResults, clips: loadClips, places: loadPlaces };
async function open(view = 'tests') {
  // (whatever closed the dialog over an unsaved test: that comes back first)
  if (draft?.dirty && !dialog.open) { show('edit'); return; }
  if (!await leave()) return;
  show(view);
  await LOAD[view]();
}
$('#btn-tests').onclick = run(() => open());
$('#library-close').onclick = run(async () => { if (await leave()) dialog.close(); });
dialog.addEventListener('cancel', (e) => { if (e.target !== dialog) return; e.preventDefault(); $('#library-close').click(); });
// Browsers let a page refuse Esc only so often, then close the dialog anyway: an unsaved test
// comes straight back. (Closed on purpose, there is no unsaved draft any more.)
dialog.addEventListener('close', () => { if (draft?.dirty) { $('#confirm').close(); show('edit'); } for (const v of dialog.querySelectorAll('video')) v.pause(); });
dialog.addEventListener('keydown', (e) => e.stopPropagation());
for (const b of dialog.querySelectorAll('[data-lib]')) b.onclick = run(() => open(b.dataset.lib));
document.addEventListener('ns2bench:tests', run((e) => open(e.detail || 'tests')));
document.addEventListener('ns2bench:clip', run(async (e) => { await open('clips'); await playClip(e.detail); }));

function fill(list, items, none) {
  list.replaceChildren(...items);
  if (!items.length) list.append(el('li', { className: 'hint', textContent: none }));
}
function badge(r) {
  const [sign, word, cls] = r.crash ? ['!', t('Crash'), 'bad'] : r.stopped ? ['–', t('Stopped'), ''] : r.passed ? ['✓', t('Passed'), 'ok'] : ['✕', t('Failed'), 'bad'];
  return el('span', { className: `lib-mark ${cls}`, textContent: `${sign} ${word}` });
}

// ------------------------------------------------------------ tests
async function loadTests() {
  const [{ tests }, { reports }] = await Promise.all([api('/api/tests'), api('/api/reports')]);
  const get = async (x) => (await api(`/api/tests/${encodeURIComponent(x.id)}`)).test;
  fill($('#lib-tests'), tests.map((x) => {
    const last = reports.find((r) => r.id === x.id && r.report);
    const info = x.steps == null ? t('This file is not a test NS2Bench can read.') : `${x.example ? `${t('Example')} · ` : ''}${t('Steps:')} ${x.steps}`;
    let result = null;
    if (last) { result = button('', () => openResult(last.name), 'linkish'); result.title = t('See the result'); result.append(badge(last)); }
    return el('li', {},
      el('div', { className: 'lib-what' }, own(el('b', { textContent: x.name })), el('small', { textContent: info })),
      result,
      el('div', { className: 'lib-actions' },
        x.steps && mine && button(t('Run'), () => runTest(x), 'primary'),
        x.steps && !x.example && mine && button(t('Edit'), async () => edit({ id: x.id, test: await get(x) })),
        x.steps && button(t('Export'), async () => {
          const url = URL.createObjectURL(new Blob([`${JSON.stringify(await get(x), null, 1)}\n`], { type: 'application/json' }));
          download(url, `${x.id}.json`);
          setTimeout(() => URL.revokeObjectURL(url), 10000);
        }),
        !x.example && mine && button(t('Delete'), async () => {
          if (!await sure(t('Delete this test?'), x.name, t('Delete'))) return;
          await api('/api/tests/delete', { id: x.id });
          await loadTests();
        })));
  }), '');
  $('#test-all').hidden = !mine || tests.filter((x) => x.steps && !x.example).length < 2;
  drawPlan(await api('/api/schedule'));
}

// ------------------------------------------------------------ tests that run by themselves
// (day 0 is Sunday; the week starts where the person's language starts it, or on Monday)
const dayName = (d, style) => new Date(2026, 11, 20 + d).toLocaleDateString(language(), { weekday: style });
function drawPlan(s) {
  $('#plan').hidden = !mine;
  let first = 1;
  try { const l = new Intl.Locale(language()); first = (l.getWeekInfo?.() ?? l.weekInfo)?.firstDay % 7; if (!(first >= 0)) first = 1; } catch { /* Monday */ }
  $('#plan-days').replaceChildren(...[0, 1, 2, 3, 4, 5, 6].map((i) => (i + first) % 7).map((d) => {
    const b = el('button', { type: 'button', textContent: dayName(d, 'short'), ariaLabel: dayName(d, 'long'), onclick: () => { b.setAttribute('aria-pressed', String(b.getAttribute('aria-pressed') !== 'true')); savePlan(); } });
    b.dataset.day = d;
    b.setAttribute('aria-pressed', String(s.days.includes(d)));
    return b;
  }));
  $('#plan-on').checked = s.on; $('#plan-time').value = s.time; $('#plan-wake').checked = s.wake; $('#plan-sleep').checked = s.sleep;
  $('#plan-sleep').disabled = !canSleep && !s.sleep;
  $('#plan-sleep').closest('label').title = canSleep ? '' : t('Needs HDMI-CEC (Settings → Devices → Power and wake)');
  $('#plan-sum').textContent = s.on ? ` · ${s.time}` : '';
  const l = s.last;
  $('#plan-last').textContent = !l ? '' : `${t('Last time:')} ${when(l.at)} · ${l.error ? l.error : `${t('Tests passed:')} ${l.passed}/${l.total}`}`;
}
const savePlan = run(async () => {
  const days = [...$('#plan-days').children].filter((b) => b.getAttribute('aria-pressed') === 'true').map((b) => Number(b.dataset.day));
  try { drawPlan(await api('/api/schedule', { on: $('#plan-on').checked, time: $('#plan-time').value || '03:00', days, wake: $('#plan-wake').checked, sleep: $('#plan-sleep').checked })); }
  catch (e) { drawPlan(await api('/api/schedule')); throw e; }
});
for (const s of ['#plan-on', '#plan-time', '#plan-wake', '#plan-sleep']) $(s).onchange = savePlan;

$('#test-agent').onclick = run(async () => {
  const r = await api('/api/agent_run', {});
  edit({ test: { name: '', steps: r.steps }, checks: r.checks, dirty: true });
});
$('#test-all').onclick = run(async () => {
  if (running) throw new Error(t('A test is already running.'));
  const { tests } = await api('/api/tests');
  const all = tests.filter((x) => x.steps && !x.example);
  dialog.close();
  running = true;
  let passed = 0, done = 0, stopped = false;
  try {
    for (const x of all) {
      drawBar({ test: { name: x.name, step: 0, steps: x.steps } });
      const r = await api('/api/test', { id: x.id });
      done++;
      passed += r.passed;
      if (r.stopped) { stopped = true; break; }        // (Stop is about all of them)
    }
  } finally { running = false; drawBar({}); }
  toast(`${t('Tests passed:')} ${passed}/${all.length}`, passed === all.length ? 'ok' : stopped ? 'info' : 'error', { label: t('See the results'), run: run(() => open('results')) });
});
$('#crash-catcher').onchange = run((e) => api('/api/crash_catcher', { on: e.target.checked }));

async function runTest(x) {
  if (running) throw new Error(t('A test is already running.'));
  dialog.close();
  running = true;
  drawBar({ test: { name: x.name, step: 0, steps: x.steps } });
  try {
    const r = await api('/api/test', { id: x.id });
    const name = r.dir.split(/[\\/]/).pop();
    const see = { label: t('See the result'), run: run(async () => { if (await leave()) await openResult(name); }) };
    toast(`${r.stopped ? t('Test stopped') : r.passed ? t('Test passed') : t('Test failed')}: ${x.name}`, r.stopped ? 'info' : r.passed ? 'ok' : 'error', see);
  } finally { running = false; drawBar({}); }
}

$('#test-import').onclick = () => $('#test-file').click();
$('#test-file').onchange = run(async (e) => {
  const f = e.target.files[0];
  const text = await f?.text();
  e.target.value = '';
  if (!f) return;
  let test = null;
  try { test = JSON.parse(text); } catch { /* said below */ }
  if (!Array.isArray(test?.steps)) throw new Error(t('This file is not a test NS2Bench can read.'));
  await api('/api/tests', { test: { ...test, name: test.name || f.name.replace(/\.json$/i, '') } });
  await loadTests();
});

// ------------------------------------------------------------ recording
const play = () => $('#screen').focus({ preventScroll: true });
async function startRecording(macro) {
  await api('/api/record', { action: 'start', macro });
  forMacro = macro;
  recording = true;
  dialog.close();
  drawBar({ recording: { seconds: 0, presses: 0, checks: 0 } });
  play();
}
$('#test-record').onclick = run(() => startRecording(false));
document.addEventListener('ns2bench:record-macro', run(async () => { if (await leave()) await startRecording(true); }));
document.addEventListener('ns2bench:macro', run(async (e) => { if (await leave()) edit({ id: e.detail.id, test: e.detail.macro, macro: true }); }));
$('#run-check').onclick = run(async () => {
  const b = $('#run-check');
  b.disabled = true;
  try {
    await api('/api/record', { action: 'check' });
    toast(t('Noted: the test will check this screen. You pick what it looks for when you finish.'), 'ok');
  } finally { b.disabled = false; play(); }
});
$('#run-stop').onclick = run(async () => {
  if (!recording) { await api('/api/test/stop', {}); return; }
  finishing = true;
  let r;
  try { r = await api('/api/record', { action: 'stop' }); } finally { recording = false; setTimeout(() => { finishing = false; }, 1500); }
  drawBar({});
  if (!r.steps.length) { toast(t('Nothing was recorded: no button was pressed.'), 'warn'); return; }
  if (document.fullscreenElement) await document.exitFullscreen().catch(() => {});
  edit({ test: { name: '', steps: r.steps }, checks: r.checks, dirty: true, macro: !!r.macro });
});
$('#run-cancel').onclick = run(async () => {
  if (!await sure(t('Throw this recording away?'), '', t('Throw away'))) return;
  finishing = true;
  try { await api('/api/record', { action: 'cancel' }); } finally { recording = false; setTimeout(() => { finishing = false; }, 1500); }
  drawBar({});
});

function drawBar({ test, recording: rec }) {
  bar.hidden = !test && !rec;
  const doing = test?.macro ? t('Playing:') : t('Testing:');
  const said = rec ? t('Recording') : test ? `${doing} ${test.name}` : '';
  if ($('#run-said').textContent !== said) $('#run-said').textContent = said;
  if (bar.hidden) return;
  bar.classList.toggle('rec', !!rec);
  $('#run-check').hidden = !rec || !mine || !!rec.ended || forMacro;
  $('#run-cancel').hidden = !rec || !mine;
  $('#run-stop').hidden = !!rec && !mine;
  $('#run-stop').textContent = rec ? t('Finish') : t('Stop');
  let text;
  if (rec?.ended === 'moved') text = t('The recording ended: the controller moved to another console.');
  else if (rec?.ended) text = t('The recording ended: five minutes is the longest it can be.');
  else if (rec) {
    text = `${t('Recording')} ${Math.floor(rec.seconds / 60)}:${String(rec.seconds % 60).padStart(2, '0')} · ${t('Presses:')} ${rec.presses}`;
    if (rec.checks) text += ` · ${t('Checks:')} ${rec.checks}`;
  } else text = `${doing} ${test.name} · ${test.step}/${test.steps}${test.round > 1 ? ` · ${test.round}×` : ''}`;
  if ($('#run-text').textContent !== text) $('#run-text').textContent = text;
}
/** Every status from the engine (one a second): what runs or records, whoever started it. */
export function updateTests(s, drive) {
  mine = drive;
  $('#test-record').hidden = $('#test-import').hidden = !mine;
  if (recording && !s.recording && !finishing) toast(t('The recording is gone: NS2Bench restarted, or another window ended it.'), 'warn');
  recording = !!s.recording;
  if (s.recording) forMacro = !!s.recording.macro;      // (also in a page that was reloaded meanwhile)
  $('#test-agent').hidden = !mine || !s.agent_steps;
  if (document.activeElement !== $('#crash-catcher')) $('#crash-catcher').checked = !!s.crash_catcher;
  $('#crash-catcher').disabled = !mine;
  if (s.test || s.recording || !running) drawBar(s);
  canSleep = !!s.power?.cec;
}
// In fullscreen only the console is shown: the bar goes with it.
const home = bar.parentElement;
document.addEventListener('fullscreenchange', () => {
  if (document.fullscreenElement === $('#console')) $('#console').append(bar); else home.prepend(bar);
});

// ------------------------------------------------------------ the editor
const START = 'start from the HOME Menu';
const isStart = (s) => s?.note === START;
const checkOf = (s) => ['expect_text', 'wait_text', 'expect_gone', 'expect_picture'].find((k) => k in s);
let canSleep = false;
const names = (v) => [].concat(v).join(' + ');

function describe(s, waits = true) {
  const wait = waits && s.wait_ms ? ` · ${t('then wait')} ${seconds(s.wait_ms)}` : '';
  const held = s.hold_ms ? ` · ${seconds(s.hold_ms)}` : '';
  if (s.press) return `${t('Press')} ${names(s.press)}${held}${wait}`;
  if (s.hold) return `${t('Hold')} ${names(s.hold)}${wait}`;
  if ('release' in s) return `${t('Let go')} ${names(s.release ?? [])}${wait}`;
  if (typeof s.stick === 'string') return `${/^l/i.test(s.stick) ? t('Left stick') : t('Right stick')} ${s.x ?? 0}, ${s.y ?? 0}${wait}`;
  if (s.key) return `${t('Key')} ${names([...[].concat(s.modifiers ?? []), s.key])}${held}${wait}`;
  if (s.mouse) return `${s.mouse.buttons ? t('Mouse button down') : t('Mouse')} ${s.mouse.dx || 0}, ${s.mouse.dy || 0}${wait}`;
  if (s.key_down) return `${t('Hold')} ${s.key_down}${wait}`;
  if (s.key_up) return `${t('Let go')} ${s.key_up}${wait}`;
  if (s.click) return `${t('Mouse click')} ${s.click}${wait}`;
  if (typeof s.type === 'string') return `${t('Type')} ${s.type}${wait}`;
  if (s.select) return `${t('Go to the item')} “${s.select}”${s.then ? ` · ${t('Press')} ${s.then}` : ''}`;
  if (s.wait_screen) return s.wait_screen === 'stable' ? t('Wait until the screen stops moving') : t('Wait until the screen changes');
  if ('expect_picture' in s) return t('The screen looks like the picture');
  if (checkOf(s)) return `${checkOf(s) === 'expect_gone' ? t('The screen no longer shows') : t('The screen shows')} “${s[checkOf(s)]}”`;
  if (s.navigate || s.ensure) return `${t('Go to')} ${s.navigate || s.ensure}`;
  if ('screenshot' in s) return t('Screenshot');
  const only = Object.keys(s).length === 1;
  if (only && s.wait_ms) return `${t('Wait')} ${seconds(s.wait_ms)}`;
  if (only && s.note) return String(s.note);
  return JSON.stringify(s);
}
// Moving a stick or the mouse is many small steps: one row for all of a movement.
function rows(steps) {
  const out = [];
  for (const s of steps) {
    // (a mouse button going down or up is a row of its own, to be seen and removed alone)
    const kind = s.stick ? 'stick' : s.mouse ? `mouse${s.mouse.buttons || 0}` : '';
    const last = out.at(-1);
    if (kind && last?.kind === kind) last.steps.push(s); else out.push({ kind, steps: [s] });
  }
  return out;
}
const MOST_ROWS = 400;

/** `checks`: from a recording, [{step (its number), lines (what was on the screen)}]. */
function edit({ id = null, test, checks = [], dirty = false, macro = false }) {
  draft = { id, test, seen: new Map(checks.map((c) => [test.steps[c.step], c])), dirty, macro };
  $('#test-name').value = test.name || '';
  $('#test-home').checked = isStart(test.steps[0]);
  // (a macro has no checks and starts from any screen)
  for (const s of ['#test-home', '#test-home-hint', '#test-add-check', '#test-add-look']) { const e = $(s); (e.closest('label.row') || e).hidden = macro; }
  $('#macro-fields').hidden = !macro;
  const repeat = test.repeat ?? 1;
  $('#macro-repeat').value = repeat > 1 ? 'many' : String(repeat);
  $('#macro-times').value = repeat > 1 ? repeat : 10;
  $('#macro-times-field').hidden = repeat < 2;
  $('#test-name-label').textContent = macro ? t('Name of the macro') : t('Name of the test');
  $('#test-save').textContent = macro ? t('Save macro') : t('Save test');
  $('#test-save-run').textContent = macro ? t('Save and play') : t('Save and run');
  $('#test-back').textContent = macro ? t('Back to macros') : t('Back to all tests');
  $('#test-json').open = false;
  typed = false;
  show('edit');
  drawSteps();
  $('#test-name').focus();
}
const WHOLE = '\u0000picture';
function checkRow(s, key) {
  const edited = () => { draft.dirty = true; drawJson(); };
  const seen = draft.seen.get(s);
  let pick = null;
  if (seen) {
    // everything that was on the screen then, to pick from, and the screen itself
    const text = key === 'expect_picture' ? null : s[key];
    const lines = [...new Set([...(text ? [text] : []), ...seen.lines])];
    pick = own(el('select', { ariaLabel: t('What to look for') }, ...(seen.picture ? [el('option', { value: WHOLE, textContent: t('The whole picture') })] : []), ...lines.map((l) => el('option', { value: l, textContent: l }))));
    pick.value = key === 'expect_picture' ? WHOLE : s[key];
    pick.onchange = () => {
      for (const k of ['expect_text', 'wait_text', 'expect_gone', 'expect_picture', 'region', 'tolerance', 'regex']) delete s[k];
      if (pick.value === WHOLE) s.expect_picture = seen.picture; else s.expect_text = pick.value;
      s.timeout_ms ??= 10000;
      edited();
      drawSteps();
    };
  }
  if (key === 'expect_picture') return pictureRow(s, pick, edited);
  const input = own(el('input', { value: s[key], ariaLabel: t('Text to look for') }));
  input.oninput = () => { s[key] = input.value; edited(); };
  return el('div', { className: 'lib-check' }, el('span', { textContent: key === 'expect_gone' ? t('The screen no longer shows') : t('The screen shows') }), input, pick);
}
/** A picture to compare with: how alike it has to be, and which part of it counts (drawn with the mouse). */
function pictureRow(s, pick, edited) {
  const strict = el('select', { ariaLabel: t('How alike') }, ...[[6, t('Exactly alike')], [12, t('Alike')], [25, t('Roughly alike')]].map(([v, l]) => el('option', { value: v, textContent: l })));
  const now = s.tolerance ?? 12;
  strict.value = now <= 6 ? 6 : now <= 12 ? 12 : 25;
  strict.onchange = () => { s.tolerance = Number(strict.value); edited(); };
  const img = el('img', { src: /^data:image\/jpeg;base64,/.test(s.expect_picture) ? s.expect_picture : '', alt: t('The picture to compare with'), draggable: false });
  const part = el('i');
  const frame = el('div', { className: 'lib-pic', title: t('Draw a box to compare only that part. Click to compare all of it.') }, img, part);
  const show = () => { part.hidden = !s.region; if (s.region) { const [x, y, w, h] = s.region; Object.assign(part.style, { left: `${x * 100}%`, top: `${y * 100}%`, width: `${w * 100}%`, height: `${h * 100}%` }); } };
  show();
  frame.onpointerdown = (e) => {
    if (e.button) return;
    const r = frame.getBoundingClientRect();
    const at = (ev) => [Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)), Math.max(0, Math.min(1, (ev.clientY - r.top) / r.height))];
    const from = at(e);
    frame.setPointerCapture(e.pointerId);
    e.preventDefault();
    frame.onpointermove = (ev) => {
      const to = at(ev), box = [Math.min(from[0], to[0]), Math.min(from[1], to[1]), Math.abs(to[0] - from[0]), Math.abs(to[1] - from[1])].map((v) => Math.round(v * 1000) / 1000);
      if (box[2] > 0.03 && box[3] > 0.03) s.region = box; else delete s.region;
      show();
    };
    frame.onpointerup = frame.onpointercancel = (ev) => { frame.onpointermove(ev); frame.onpointermove = frame.onpointerup = frame.onpointercancel = null; edited(); };
  };
  return el('div', { className: 'lib-check' }, el('span', { textContent: t('The screen looks like the picture') }), pick, strict, frame);
}
/** Take steps out; the pause after them stays, or everything that follows would come too early. */
function dropSteps(gone) {
  const all = draft.test.steps;
  for (const s of gone) {
    const i = all.indexOf(s), before = all[i - 1];
    if (i < 0) continue;
    if (before && s.wait_ms && !isStart(before)) before.wait_ms = Math.min(300000, (before.wait_ms || 0) + s.wait_ms);
    all.splice(i, 1);
  }
}
function waitField(s) {
  const input = own(el('input', { type: 'number', min: 0, max: 300, step: 0.1, value: (s.wait_ms || 0) / 1000, ariaLabel: t('Seconds to wait after this step') }));
  input.oninput = () => {
    const ms = Math.round(Math.max(0, Math.min(300, Number(input.value) || 0)) * 1000);
    if (ms) s.wait_ms = ms; else delete s.wait_ms;
    draft.dirty = true;
    drawJson();
  };
  return el('label', { className: 'lib-wait' }, el('span', { textContent: t('then wait') }), input, 's');
}
function drawSteps() {
  const box = $('#test-steps');
  const all = rows(draft.test.steps.filter((s) => !isStart(s)));
  box.replaceChildren(...all.slice(0, MOST_ROWS).map((r, i) => {
    const s = r.steps[0], key = r.steps.length === 1 && checkOf(s);
    const ms = r.steps.reduce((n, x) => n + (x.wait_ms || 0), 0);
    const what = key ? checkRow(s, key)
      : el('span', { textContent: r.steps.length > 1 ? `${r.kind === 'stick' ? t('Moving a stick') : r.kind === 'mouse0' ? t('Moving the mouse') : t('Dragging with the mouse')} · ${seconds(ms)}` : describe(s, false) });
    const remove = el('button', { type: 'button', className: 'lib-x', textContent: '×', title: t('Remove this step'), ariaLabel: t('Remove this step') });
    remove.onclick = () => {
      dropSteps(r.steps);
      draft.dirty = true;
      drawSteps();
      box.children[Math.min(i, box.children.length - 1)]?.querySelector('.lib-x')?.focus();
    };
    return el('li', { className: key ? 'check' : '' }, what, r.steps.length === 1 && waitField(s), remove);
  }));
  if (all.length > MOST_ROWS) box.append(el('li', { className: 'hint', textContent: `${t('More steps, not shown:')} ${all.length - MOST_ROWS}` }));
  drawJson();
}
function drawJson() { if (!typed && $('#test-json').open && draft) $('#test-text').value = JSON.stringify(draft.test.steps, null, 1); }
$('#test-json').ontoggle = drawJson;
let typed = false;                 // the JSON box has something the steps don't have yet
$('#test-text').oninput = () => { typed = true; draft.dirty = true; };
function takeJson() {
  if (!typed) return;
  let steps;
  try { steps = JSON.parse($('#test-text').value); } catch (e) { throw new Error(`${t('This is not valid JSON:')} ${e.message}`); }
  if (!Array.isArray(steps) || !steps.every((s) => s && typeof s === 'object')) throw new Error(t('The steps must be a list.'));
  typed = false;
  Object.assign(draft, { dirty: true, seen: new Map() });
  draft.test.steps = steps;
  $('#test-home').checked = isStart(steps[0]);
  drawSteps();
}
// (a moment later: the list changes its size, and a click on Save that left this box would miss)
$('#test-text').onchange = () => setTimeout(run(() => { if (draft && !$('[data-view="edit"]').hidden) takeJson(); }), 300);
$('#test-name').oninput = () => { draft.dirty = true; };
$('#test-home').onchange = (e) => {
  draft.dirty = true;
  draft.test.steps = draft.test.steps.filter((s) => !isStart(s));
  if (e.target.checked) draft.test.steps.unshift({ press: ['HOME'], hold_ms: 100, wait_ms: 2500, note: START });
  drawJson();
};
$('#test-add-check').onclick = () => {
  draft.test.steps.push({ expect_text: '', timeout_ms: 10000 });
  draft.dirty = true;
  drawSteps();
  $('#test-steps').lastElementChild.querySelector('input')?.focus();
};
$('#test-add-look').onclick = run(async () => {
  const mineNow = draft;
  const r = await api('/api/look', {});
  if (!draft || draft !== mineNow) return;               // (another test is open by now)
  const s = { expect_picture: r.picture, timeout_ms: 10000 };
  draft.test.steps.push(s);
  draft.seen.set(s, r);
  draft.dirty = true;
  drawSteps();
  $('#test-steps').lastElementChild.scrollIntoView({ block: 'nearest' });
});
$('#macro-repeat').onchange = $('#macro-times').oninput = () => {
  const v = $('#macro-repeat').value;
  $('#macro-times-field').hidden = v !== 'many';
  draft.test.repeat = v === 'many' ? Math.max(2, Math.min(1000, Math.round(Number($('#macro-times').value)) || 2)) : Number(v);
  draft.dirty = true;
};
const toMacros = () => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'controls' }));
$('#test-back').onclick = run(async () => {
  if (!draft?.macro) { await open('tests'); return; }
  if (await leave()) { dialog.close(); toMacros(); }
});
async function saveTest() {
  takeJson();
  const name = $('#test-name').value.trim();
  if (!name) { $('#test-name').focus(); throw new Error(draft.macro ? t('Give the macro a name first.') : t('Give the test a name first.')); }
  // (a check left empty checks nothing)
  dropSteps(draft.test.steps.filter((s) => { const k = checkOf(s); return k && !String(s[k]).trim(); }));
  const { steps } = draft.test, { macro } = draft;
  if (macro) {
    const { id } = await api('/api/macros', { ...(draft.id ? { id: draft.id } : {}), macro: { ...draft.test, name } });
    draft = null;
    document.dispatchEvent(new CustomEvent('ns2bench:macros'));
    toast(t('Macro saved. Give it a key in Settings → Buttons.'), 'ok');
    return { id, name, macro };
  }
  const { id } = await api('/api/tests', { ...(draft.id ? { id: draft.id } : {}), test: { ...draft.test, name } });
  draft = null;
  toast(t('Test saved.'), 'ok');
  return { id, name, steps: steps.length };
}
$('#test-save').onclick = run(async () => { const x = await saveTest(); if (x.macro) { dialog.close(); toMacros(); } else await open('tests'); });
$('#test-save-run').onclick = run(async () => { const x = await saveTest(); if (x.macro) { dialog.close(); await api('/api/macros/play', { id: x.id }); } else await runTest(x); });

// ------------------------------------------------------------ results
async function loadResults() {
  const { reports } = await api('/api/reports');
  fill($('#lib-results'), reports.filter((r) => r.report).map((r) => el('li', {},
    el('button', { type: 'button', className: 'lib-row', onclick: run(() => openResult(r.name)) },
      badge(r), own(el('b', { textContent: r.test || r.name })), el('small', { textContent: `${when(r.at)} · ${seconds((r.duration_s || 0) * 1000)}` })))),
  t('No results yet. Run a test and its result appears here.'));
}
const cannotPlay = () => toast(t('This video can’t be played here. Save it and open it in another app.'), 'warn');
async function openResult(name) {
  const [r, { reports }] = await Promise.all([api(`/api/reports/${encodeURIComponent(name)}`), api('/api/reports')]);
  // other runs of this test, to compare with
  const others = r.crash ? [] : reports.filter((x) => x.report && !x.crash && x.name !== name && (r.id ? x.id === r.id : x.test === r.name));
  const file = (f) => authURL(`/reports/${encodeURIComponent(name)}/${encodeURIComponent(f)}`);
  show('result');
  const steps = r.steps || [], files = r.screenshots || [];
  const telling = steps.filter((s) => !s.ok || checkOf(s.step) || s.step.expect_screen || s.step.navigate || s.step.ensure || s.step.probe);
  const pick = others.length > 0 && own(el('select', { ariaLabel: t('Compare with another run') }, el('option', { value: '', textContent: t('Compare with another run…') }), ...others.map((x) => el('option', { value: x.name, textContent: `${when(x.at)} · ${x.passed ? t('Passed') : t('Failed')}` }))));
  if (pick) pick.onchange = run(() => { const other = pick.value; pick.value = ''; return other ? openCompare(...[name, other].sort()) : null; });
  const line = (s) => el('li', { className: s.ok ? '' : s.optional ? 'hint' : 'failed' },
    el('span', { textContent: `${s.n}. ${s.ok ? '✓' : '✕'} ${describe(s.step)}` }), !s.ok && s.detail && own(el('small', { textContent: s.detail })));
  const all = el('details', {}, el('summary', { textContent: r.crash ? t('The last inputs') : t('All steps') }));
  all.ontoggle = () => { if (all.children.length === 1) all.append(el('ol', { className: 'lib-steps' }, ...steps.slice(0, 2000).map(line))); };
  $('#lib-result').replaceChildren(...[
    el('div', { className: 'lib-title' }, badge(r), own(el('h3', { textContent: r.name }))),
    el('p', { className: 'hint', textContent: `${when(r.at)}${r.crash ? '' : ` · ${seconds((r.duration_s || 0) * 1000)} · ${t('Steps run:')} ${steps.length}/${r.total ?? steps.length}`}` }),
    r.text && own(el('pre', { textContent: r.text })),
    telling.length && el('ol', { className: 'lib-steps' }, ...telling.slice(0, 200).map(line)),
    ...files.filter((f) => f.endsWith('.mp4')).map((f) => el('figure', {},
      el('video', { src: file(f), controls: true, preload: 'metadata', playsInline: true, onerror: cannotPlay }), el('figcaption', { textContent: r.crash ? t('The 30 seconds before the error') : t('The moments before it failed') }))),
    el('div', { className: 'lib-shots' }, ...files.filter((f) => f.endsWith('.jpg')).map((f) => own(el('figure', {},
      el('img', { src: file(f), loading: 'lazy', alt: f }), el('figcaption', { textContent: f }))))),
    all,
    el('div', { className: 'field-row wrap' }, pick,
      button(t('Save the log'), () => download(file('logs.txt'), `${name}-logs.txt`)),
      ...files.filter((f) => /\.(mp4|zip)$/.test(f)).map((f) => button(t('Save the clip'), () => download(file(f), `${name}-${f}`))),
      mine && button(t('Delete'), async () => {
        if (!await sure(t('Delete this result?'), r.name, t('Delete'))) return;
        await api('/api/reports/delete', { name });
        await open('results');
      })),
  ].filter(Boolean));
}
$('#result-back').onclick = $('#compare-back').onclick = run(() => open('results'));

/** Two runs side by side, the older one first (their names start with the time). */
async function openCompare(a, b) {
  const c = await api(`/api/compare?a=${encodeURIComponent(a)}&b=${encodeURIComponent(b)}`);
  show('compare');
  const file = (name, f) => authURL(`/reports/${encodeURIComponent(name)}/${encodeURIComponent(f)}`);
  const head = (label, x) => el('div', {}, el('b', { textContent: label }), badge(x), own(el('small', { textContent: `${when(x.at)} · ${seconds((x.duration_s || 0) * 1000)}` })));
  const said = (x) => (!x ? t('not run') : `${x.ok ? '✓' : '✕'} ${x.ok ? '' : x.detail || ''}`);
  const shot = (name, f) => (f ? el('img', { src: file(name, f), loading: 'lazy', alt: '' }) : el('div', { className: 'lib-none', textContent: t('No picture in this run') }));
  const pictures = [...c.pictures].sort((x, y) => (y.difference ?? 999) - (x.difference ?? 999));
  $('#lib-compare').replaceChildren(...[
    own(el('h3', { textContent: c.b.name })),
    el('div', { className: 'lib-pair' }, head(t('Before'), c.a), head(t('After'), c.b)),
    el('p', { className: 'hint', textContent: c.same ? t('Nothing is different: the same steps passed and the pictures look alike.') : t('What is different comes first.') }),
    c.steps.length > 0 && el('ol', { className: 'lib-steps' }, ...c.steps.map((s) => el('li', { className: s.b?.ok ? '' : 'failed' }, el('span', { textContent: `${s.n}. ${describe(s.step)}` }), own(el('small', { textContent: `${t('Before')}: ${said(s.a)} · ${t('After')}: ${said(s.b)}` }))))),
    ...pictures.map((p) => el('figure', { className: p.changed === false ? '' : 'changed' }, el('div', { className: 'lib-pair' }, shot(a, p.a), shot(b, p.b)),
      el('figcaption', { textContent: p.a && p.b ? (p.changed ? t('Looks different') : t('Looks the same')) : t('Only in one of the two') }))),
  ].filter(Boolean));
}

// ------------------------------------------------------------ clips
video.onerror = () => { if (video.getAttribute('src')) cannotPlay(); };
function closeVideo() { video.pause(); video.removeAttribute('src'); video.load(); video.hidden = true; video.dataset.name = ''; }
async function playClip(name) {
  video.dataset.name = name;
  video.src = authURL(`/clips/${encodeURIComponent(name)}`);
  video.hidden = false;
  video.scrollIntoView({ block: 'nearest' });
  await video.play().catch(() => {});         // (its own error message says why)
}
const clipButtons = $('#clip-buttons');
try { clipButtons.checked = localStorage.getItem('ns2bench.clipbuttons') === 'true'; } catch { /* private mode */ }
clipButtons.onchange = () => { try { localStorage.setItem('ns2bench.clipbuttons', String(clipButtons.checked)); } catch { /* private mode */ } };
async function loadClips() {
  const clips = await api('/api/clips');
  if (!clips.some((c) => c.name === video.dataset.name)) closeVideo();
  const file = (c) => authURL(`/clips/${encodeURIComponent(c.name)}`);
  fill($('#lib-clips'), clips.map((c) => el('li', {},
    el('div', { className: 'lib-what' }, own(el('b', { textContent: c.name })), el('small', { textContent: `${c.mb} MB` })),
    el('div', { className: 'lib-actions' },
      c.name.endsWith('.mp4') && button(t('Play'), () => playClip(c.name), 'primary'),
      button(t('Save'), () => download(file(c), c.name)),
      mine && button(t('Delete'), async () => {
        if (!await sure(t('Delete this clip?'), c.name, t('Delete'))) return;
        if (video.dataset.name === c.name) closeVideo();
        await api('/api/clips/delete', { name: c.name });
        await loadClips();
      })))), t('No clips yet. Save clip keeps the last 30 seconds of picture and sound.'));
}

// ------------------------------------------------------------ places
async function loadPlaces() {
  const { places } = await api('/api/routes');
  const model = viewed()?.model;
  $('#place-form').hidden = !mine;
  fill($('#lib-places'), places.filter((p) => !model || !p.model || p.model === model).map((p) => el('li', {},
    el('div', { className: 'lib-what' }, own(el('b', { textContent: p.name })), el('small', { textContent: `${t('Presses from HOME:')} ${p.presses}` })),
    el('div', { className: 'lib-actions' },
      mine && button(t('Go there'), async () => {
        dialog.close();
        toast(`${t('Going to')} ${p.name}…`);
        const r = await api('/api/navigate', { route: p.name });
        toast(r.arrived ? `${t('Arrived:')} ${p.name}` : `${t('This doesn’t look like the place:')} ${p.name}`, r.arrived ? 'ok' : 'warn');
      }, 'primary'),
      mine && button(t('Delete'), async () => {
        if (!await sure(t('Forget this place?'), p.name, t('Delete'))) return;
        await api('/api/places/delete', { name: p.name, model: p.model });
        await loadPlaces();
      })))), t('No places yet.'));
}
$('#place-form').onsubmit = (e) => { e.preventDefault(); run(async () => {
  const name = $('#place-name').value.trim();
  if (!name) { $('#place-name').focus(); return; }
  const b = $('#place-add');
  b.disabled = true;
  try { await api('/api/places', { name }); } finally { b.disabled = false; }
  $('#place-name').value = '';
  toast(`${t('Remembered:')} ${name}`, 'ok');
  await loadPlaces();
})(); };
