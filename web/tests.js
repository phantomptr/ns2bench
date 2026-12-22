// The "Tests & clips" screen: record what you play as a test, run saved tests, see results
// (screenshots, the clip of what went wrong) and watch saved clips.
import { apiFetch, authURL } from './client.js';
import { language, t } from './i18n.js';
import { ask, toast } from './ui.js';

const $ = (s) => document.querySelector(s);
const dialog = $('#library'), bar = $('#run-bar'), video = $('#clip-video');
let mine = true;                 // this page is the person at the bench: it may record, save and delete
let draft = null;                // what the editor holds: {id, test, lines: Map(step -> screen lines), dirty}
let recording = false, running = false, finishing = false;

const el = (tag, props = {}, ...kids) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids.filter(Boolean));
  return e;
};
const own = (e) => { e.dataset.noI18n = ''; return e; };      // a name or other text of the person's
// What the engine answers here, for the translations (scripts/i18n.mjs reads this list).
export const ENGINE_SAYS = ['The Bridge isn’t connected, so there is nothing to record yet.', 'No text was found on the screen, so there is nothing to check here.',
  'The recording had already ended, so this screen is not in it.', 'No agent has done anything on the console yet.',
  'Another test is running: wait for it to finish, or stop it.', 'A test is being recorded: finish the recording first.'];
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
  const tab = { edit: 'tests', result: 'results' }[view] || view;
  for (const b of dialog.querySelectorAll('[data-lib]')) b.setAttribute('aria-pressed', String(b.dataset.lib === tab));
  if (!dialog.open) { document.activeElement?.blur(); dialog.showModal(); }
  dialog.scrollTop = 0;
}
// A recording or change that isn't saved is not thrown away by a stray Esc or click.
async function leave() {
  if (draft?.dirty && !await sure(t('Leave without saving?'), t('What you recorded or changed in this test will be lost.'), t('Leave without saving'))) return false;
  draft = null;
  return true;
}
/** A test in the editor that isn't saved yet (the page must not reload over it). */
export const unsaved = () => !!draft?.dirty;
addEventListener('beforeunload', (e) => { if (unsaved()) e.preventDefault(); });
const LOAD = { tests: loadTests, results: loadResults, clips: loadClips };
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
}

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
$('#test-record').onclick = run(async () => {
  await api('/api/record', { action: 'start' });
  recording = true;
  dialog.close();
  drawBar({ recording: { seconds: 0, presses: 0, checks: 0 } });
  play();
});
$('#run-check').onclick = run(async () => {
  const b = $('#run-check');
  b.disabled = true;
  try {
    await api('/api/record', { action: 'check' });
    toast(t('Noted: the test will check this screen. You pick the text it looks for when you finish.'), 'ok');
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
  edit({ test: { name: '', steps: r.steps }, checks: r.checks, dirty: true });
});
$('#run-cancel').onclick = run(async () => {
  if (!await sure(t('Throw this recording away?'), '', t('Throw away'))) return;
  finishing = true;
  try { await api('/api/record', { action: 'cancel' }); } finally { recording = false; setTimeout(() => { finishing = false; }, 1500); }
  drawBar({});
});

function drawBar({ test, recording: rec }) {
  bar.hidden = !test && !rec;
  const said = rec ? t('Recording') : test ? `${t('Testing:')} ${test.name}` : '';
  if ($('#run-said').textContent !== said) $('#run-said').textContent = said;
  if (bar.hidden) return;
  bar.classList.toggle('rec', !!rec);
  $('#run-check').hidden = !rec || !mine || !!rec.ended;
  $('#run-cancel').hidden = !rec || !mine;
  $('#run-stop').hidden = !!rec && !mine;
  $('#run-stop').textContent = rec ? t('Finish') : t('Stop');
  let text;
  if (rec?.ended === 'moved') text = t('The recording ended: the controller moved to another console.');
  else if (rec?.ended) text = t('The recording ended: five minutes is the longest it can be.');
  else if (rec) {
    text = `${t('Recording')} ${Math.floor(rec.seconds / 60)}:${String(rec.seconds % 60).padStart(2, '0')} · ${t('Presses:')} ${rec.presses}`;
    if (rec.checks) text += ` · ${t('Checks:')} ${rec.checks}`;
  } else text = `${t('Testing:')} ${test.name} · ${test.step}/${test.steps}`;
  if ($('#run-text').textContent !== text) $('#run-text').textContent = text;
}
/** Every status from the engine (one a second): what runs or records, whoever started it. */
export function updateTests(s, drive) {
  mine = drive;
  $('#test-record').hidden = $('#test-import').hidden = !mine;
  if (recording && !s.recording && !finishing) toast(t('The recording is gone: NS2Bench restarted, or another window ended it.'), 'warn');
  recording = !!s.recording;
  $('#test-agent').hidden = !mine || !s.agent_steps;
  if (document.activeElement !== $('#crash-catcher')) $('#crash-catcher').checked = !!s.crash_catcher;
  $('#crash-catcher').disabled = !mine;
  if (s.test || s.recording || !running) drawBar(s);
}
// In fullscreen only the console is shown: the bar goes with it.
const home = bar.parentElement;
document.addEventListener('fullscreenchange', () => {
  if (document.fullscreenElement === $('#console')) $('#console').append(bar); else home.prepend(bar);
});

// ------------------------------------------------------------ the editor
const START = 'start from the HOME Menu';
const isStart = (s) => s?.note === START;
const checkOf = (s) => ['expect_text', 'wait_text', 'expect_gone'].find((k) => k in s);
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
function edit({ id = null, test, checks = [], dirty = false }) {
  draft = { id, test, lines: new Map(checks.map((c) => [test.steps[c.step], c.lines])), dirty };
  $('#test-name').value = test.name || '';
  $('#test-home').checked = isStart(test.steps[0]);
  $('#test-json').open = false;
  typed = false;
  show('edit');
  drawSteps();
  $('#test-name').focus();
}
function checkRow(s, key) {
  const input = own(el('input', { value: s[key], ariaLabel: t('Text to look for') }));
  input.oninput = () => { s[key] = input.value; draft.dirty = true; drawJson(); };
  const seen = draft.lines.get(s);
  let pick = null;
  if (seen) {
    // everything that was on the screen then, to pick from
    pick = own(el('select', { ariaLabel: t('Text that was on the screen') }, ...[...new Set([s[key], ...seen])].map((l) => el('option', { value: l, textContent: l }))));
    pick.value = s[key];
    pick.onchange = () => { input.value = s[key] = pick.value; draft.dirty = true; drawJson(); };
  }
  return el('div', { className: 'lib-check' }, el('span', { textContent: key === 'expect_gone' ? t('The screen no longer shows') : t('The screen shows') }), input, pick);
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
  Object.assign(draft, { dirty: true, lines: new Map() });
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
$('#test-back').onclick = run(() => open('tests'));
async function saveTest() {
  takeJson();
  const name = $('#test-name').value.trim();
  if (!name) { $('#test-name').focus(); throw new Error(t('Give the test a name first.')); }
  // (a check left empty checks nothing)
  dropSteps(draft.test.steps.filter((s) => { const k = checkOf(s); return k && !String(s[k]).trim(); }));
  const { steps } = draft.test;
  const { id } = await api('/api/tests', { ...(draft.id ? { id: draft.id } : {}), test: { ...draft.test, name } });
  draft = null;
  toast(t('Test saved.'), 'ok');
  return { id, name, steps: steps.length };
}
$('#test-save').onclick = run(async () => { await saveTest(); await open('tests'); });
$('#test-save-run').onclick = run(async () => runTest(await saveTest()));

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
  const r = await api(`/api/reports/${encodeURIComponent(name)}`);
  const file = (f) => authURL(`/reports/${encodeURIComponent(name)}/${encodeURIComponent(f)}`);
  show('result');
  const steps = r.steps || [], files = r.screenshots || [];
  const telling = steps.filter((s) => !s.ok || checkOf(s.step) || s.step.expect_screen || s.step.navigate || s.step.ensure || s.step.probe);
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
    el('div', { className: 'field-row' },
      button(t('Save the log'), () => download(file('logs.txt'), `${name}-logs.txt`)),
      ...files.filter((f) => /\.(mp4|zip)$/.test(f)).map((f) => button(t('Save the clip'), () => download(file(f), `${name}-${f}`))),
      mine && button(t('Delete'), async () => {
        if (!await sure(t('Delete this result?'), r.name, t('Delete'))) return;
        await api('/api/reports/delete', { name });
        await open('results');
      })),
  ].filter(Boolean));
}
$('#result-back').onclick = run(() => open('results'));

// ------------------------------------------------------------ clips
video.onerror = () => { if (video.getAttribute('src')) cannotPlay(); };
function closeVideo() { video.pause(); video.removeAttribute('src'); video.load(); video.hidden = true; video.dataset.name = ''; }
async function loadClips() {
  const clips = await api('/api/clips');
  if (!clips.some((c) => c.name === video.dataset.name)) closeVideo();
  const file = (c) => authURL(`/clips/${encodeURIComponent(c.name)}`);
  fill($('#lib-clips'), clips.map((c) => el('li', {},
    el('div', { className: 'lib-what' }, own(el('b', { textContent: c.name })), el('small', { textContent: `${c.mb} MB` })),
    el('div', { className: 'lib-actions' },
      c.name.endsWith('.mp4') && button(t('Play'), async () => {
        video.dataset.name = c.name;
        video.src = file(c);
        video.hidden = false;
        video.scrollIntoView({ block: 'nearest' });
        await video.play().catch(() => {});         // (its own error message says why)
      }, 'primary'),
      button(t('Save'), () => download(file(c), c.name)),
      mine && button(t('Delete'), async () => {
        if (!await sure(t('Delete this clip?'), c.name, t('Delete'))) return;
        if (video.dataset.name === c.name) closeVideo();
        await api('/api/clips/delete', { name: c.name });
        await loadClips();
      })))), t('No clips yet. Save clip keeps the last 30 seconds of picture and sound.'));
}
