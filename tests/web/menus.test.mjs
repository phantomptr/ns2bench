// "Go to this text", agent runs and the crash catcher, against a make-believe console: its menus are
// drawn in a browser, sent to the engine as video, and moved by the presses the engine sends.
// Needs text recognition (macOS, or tesseract): skipped without.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:net';
import { createServer as httpServer } from 'node:http';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug', process.platform === 'win32' ? 'ns2bench.exe' : 'ns2bench');
const PORT = 7860 + (process.pid % 100), BASE = `http://127.0.0.1:${PORT}`, KEY = 'menukey123456';
let engine, home, browser, page, video, bridge, frame, glow, ocr = false, steady = false, opened = -1, presses = [], drawing = Promise.resolve();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(fn, ms = 20000) { const end = Date.now() + ms; for (;;) { try { const v = await fn(); if (v) return v; } catch { /* not yet */ } if (Date.now() > end) throw new Error('timed out'); await sleep(150); } }

const MENUS = {
  // a long list in a window of 7 rows, a thin border around the item
  list: { items: ['Airplane Mode', 'Screen Brightness', 'Screen Lock', 'Parental Controls', 'Internet', 'Data Management', 'Users', 'Profile Icons', 'Themes', 'Notifications', 'Sleep Mode', 'Controllers', 'Bluetooth Audio', 'Factory Reset'],
    move(m, d) { m.sel = Math.max(0, Math.min(this.items.length - 1, m.sel + (d === 'DOWN') - (d === 'UP'))); m.top = Math.max(Math.min(m.top ?? 0, m.sel), m.sel - 6); },
    html(m) { return `<h1>System Settings</h1><div class=col>${this.items.slice(m.top ?? 0, (m.top ?? 0) + 7).map((t, i) => `<div class="row ${i + (m.top ?? 0) === m.sel ? 'on' : ''}">${t}</div>`).join('')}</div>`; } },
  // two panes: the right one shows what the item on the left is about, and can be entered
  panes: { left: ['Internet', 'Users', 'Themes', 'System'], right: [['Internet Settings', 'Test Connection', 'Airplane Mode'], ['Add User', 'Skip Selection Screen', 'User Settings'], ['Basic White', 'Basic Black'], ['System Update', 'Console Nickname', 'Language', 'Region']],
    move(m, d) { m.in ??= -1; const n = m.in < 0 ? this.left.length : this.right[m.sel].length; const s = (d === 'DOWN') - (d === 'UP');
      if (d === 'RIGHT' && m.in < 0) m.in = 0; else if (d === 'LEFT') m.in = -1; else if (m.in < 0) m.sel = Math.max(0, Math.min(n - 1, m.sel + s)); else m.in = Math.max(0, Math.min(n - 1, m.in + s)); },
    html(m) { return `<h1>Options</h1><div class=two><div class=col>${this.left.map((t, i) => `<div class="row ${i === m.sel && (m.in ?? -1) < 0 ? 'on' : ''}">${t}</div>`).join('')}</div><div class=col>${this.right[m.sel].map((t, i) => `<div class="row ${i === m.in ? 'on' : ''}">${t}</div>`).join('')}</div></div>`; } },
  // icons in a row: only the name of the one in front is shown
  home: { items: ['Forest Quest', 'Kart Racing', 'Puzzle Tower', 'Space Farmer', 'Album Viewer'],
    move(m, d) { m.sel = Math.max(0, Math.min(this.items.length - 1, m.sel + (d === 'RIGHT') - (d === 'LEFT'))); },
    html(m) { return `<div class=name style="margin-left:${60 + m.sel * 220}px">${this.items[m.sel]}</div><div class=icons>${this.items.map((t, i) => `<div class="icon ${i === m.sel ? 'on' : ''}" style="background:hsl(${i * 70} 60% 45%)"></div>`).join('')}</div>`; } },
  // a grid of buttons, the one in front filled in
  grid: { items: ['Copy', 'Paste', 'Rename', 'Delete', 'Extract', 'Details', 'Refresh', 'Upload', 'Settings', 'About', 'Reboot', 'Exit'],
    move(m, d) { const c = m.sel % 4, r = m.sel >> 2; m.sel = Math.max(0, Math.min(2, r + (d === 'DOWN') - (d === 'UP'))) * 4 + Math.max(0, Math.min(3, c + (d === 'RIGHT') - (d === 'LEFT'))); },
    html(m) { return `<h1>File Browser</h1><div class=grid>${this.items.map((t, i) => `<div class="cell ${i === m.sel ? 'fill' : ''}">${t}</div>`).join('')}</div>`; } },
  // a start screen: HOME leads here, and A on its second item opens the file browser
  start: { items: ['Forest Quest', 'File Tools', 'Show More'], move(m, d) { m.sel = Math.max(0, Math.min(2, m.sel + (d === 'RIGHT') - (d === 'LEFT'))); },
    html(m) { return `<h1>12:45 PM</h1><div class=two>${this.items.map((t, i) => `<div class="row ${i === m.sel ? 'on' : ''}" style="width:300px;margin-left:40px">${t}</div>`).join('')}</div>`; } },
  // HOME with its row of round buttons: DOWN goes there, the name of the one in front is below it
  bar: { items: ['Online', 'News', 'Album', 'Controllers', 'System Settings', 'Power Menu'],
    move(m, d) { if (d === 'DOWN') m.in = 0; else if ((m.in ?? -1) >= 0) m.sel = (m.sel + (d === 'RIGHT') - (d === 'LEFT') + this.items.length) % this.items.length; },
    html(m) { return `<h1 style="margin-left:1000px">12:45 PM</h1><div style="position:absolute;top:580px;left:${200 + m.sel * 100}px;font-size:34px">${(m.in ?? -1) >= 0 ? this.items[m.sel] : ''}</div>`; } },
  error: { move() {}, html: () => '<div style="margin:200px 300px;font-size:34px">Error Code: 2168-0002<br><br>An error has occurred.<br><br>OK</div>' },
};
const CSS = `body{margin:0;width:1280px;height:720px;background:#2d2d2d;color:#fff;font:30px Helvetica,Arial,sans-serif;overflow:hidden}h1{font-size:34px;margin:24px 60px 18px;font-weight:500}
 .col{padding:0 60px}.row{height:64px;line-height:64px;padding:0 20px;margin:10px 0;width:520px;border-radius:6px;outline:1px solid #444}.on{outline:4px solid #19e0d0}.two{display:flex}.two .col{padding:0 0 0 50px}
 .name{font-size:32px;color:#19e0d0;margin-top:120px;height:50px}.icons{display:flex;gap:20px;margin:10px 60px}.icon{width:200px;height:200px;border-radius:8px}.grid{display:grid;grid-template-columns:repeat(4,270px);gap:24px;margin:30px 60px}.cell{height:110px;line-height:110px;text-align:center;background:#3a3a3a;border-radius:8px}.fill{background:#1666c0}`;
let state = { menu: 'list', sel: 0 }, lag = 0;   // lag: the picture comes that many ms late
const draw = () => (drawing = drawing.then(async () => { const late = lag; await page.setContent(`<style>${CSS}</style>${MENUS[state.menu].html(state)}`); const a = await page.screenshot({ type: 'jpeg', quality: 85 });
  // (a console's highlight glows)
  await page.addStyleTag({ content: '.on{outline-color:#12a89c}' }); const b = await page.screenshot({ type: 'jpeg', quality: 85 });
  const out = () => { frame = a; glow = b; }; if (late) setTimeout(out, late); else out(); }));
const show = async (menu, sel = 0) => { state = { menu, sel }; presses = []; await draw(); await sleep(700); };
const chosen = () => { const m = MENUS[state.menu]; return state.menu === 'panes' && (state.in ?? -1) >= 0 ? m.right[state.sel][state.in] : (m.left ?? m.items)[state.sel]; };

before(async () => {
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  await draw();
  video = httpServer((_, res) => { const t = setInterval(() => res.write(Date.now() % 1200 < 600 ? frame : glow), 66); res.on('close', () => clearInterval(t)); });
  await new Promise((r) => video.listen(0, '127.0.0.1', r));
  let hat = 8, buttons = 0;
  bridge = createServer((s) => {
    let rest = '';
    s.on('error', () => {});
    s.on('data', (d) => {
      const lines = (rest + d).split('\n'); rest = lines.pop();
      for (const l of lines) {
        const m = JSON.parse(l);
        if ('hello' in m) s.write('{"ok":"ready","udc":"configured","mode":"pro","devices":["pad"],"log_seq":0}\n');
        if (m.ping) s.write(`{"pong":${m.ping},"udc":"configured"}\n`);
        if (!m.pad) continue;
        const dir = { 0: 'UP', 2: 'RIGHT', 4: 'DOWN', 6: 'LEFT' }[m.pad[1]];
        if (m.pad[1] !== hat && dir) { presses.push(dir); MENUS[state.menu].move(state, dir); setTimeout(draw, 60); }
        if (m.pad[0] & ~buttons & 4) { presses.push('A'); if (state.menu === 'start' && state.sel === 1) { state = { menu: 'grid', sel: 0 }; setTimeout(draw, 60); }
          if (state.menu === 'bar') { opened = state.sel; state = { menu: MENUS.bar.items[state.sel] === 'System Settings' ? 'list' : 'error', sel: 0 }; setTimeout(draw, 60); } }
        if (m.pad[0] & ~buttons & 4096) { presses.push('HOME'); state = { menu: 'start', sel: 0 }; setTimeout(draw, 60); }
        hat = m.pad[1]; buttons = m.pad[0];
      }
    });
  });
  await new Promise((r) => bridge.listen(0, '127.0.0.1', r));
  home = mkdtempSync(join(tmpdir(), 'ns2bench-menus-'));
  writeFileSync(join(home, 'config.json'), JSON.stringify({ server: { host: '127.0.0.1', port: PORT }, audio: { backend: 'none' }, input: { backend: 'hidd', host: '127.0.0.1', port: bridge.address().port },
    video: { backend: 'ffmpeg', width: 1280, height: 720, fps: 15, quality: 85, ffmpeg_input: ['-f', 'mjpeg', '-framerate', '15', '-i', `http://127.0.0.1:${video.address().port}/`] } }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_CONFIG: join(home, 'config.json'), NS2BENCH_UI_KEY: KEY }, stdio: 'ignore' });
  const health = await until(async () => { const h = await (await fetch(`${BASE}/api/health`)).json(); return h.video && h.input && h; });
  // (the Mac's reader is compiled on first use)
  if (health.ocr) ocr = await until(async () => (await (await fetch(`${BASE}/api/ocr`)).json()).text?.includes('System Settings'), 90000).catch(() => false);
  steady = ocr && (await (await fetch(`${BASE}/api/ocr`)).json()).engine === 'vision';
}, { timeout: 150000 });
after(async () => { engine?.kill(); video?.closeAllConnections(); video?.close(); bridge?.close(); await browser?.close(); if (home) rmSync(home, { recursive: true, force: true }); setTimeout(() => process.exit(), 500).unref(); });

const post = async (path, body, page_ = false) => {
  const r = await fetch(BASE + path, { method: 'POST', headers: { 'Content-Type': 'application/json', ...(page_ ? { Origin: BASE, 'X-NS2Bench-UI': KEY, 'X-NS2Bench-Source': 'ui' } : {}) }, body: JSON.stringify(body) });
  const text = await r.text();
  assert.equal(r.status, 200, text);
  return JSON.parse(text);
};

for (const [menu, from, text, most] of [['list', 0, 'Users', 22], ['list', 2, 'Factory Reset', 32], ['list', 11, 'Airplane Mode', 64], ['panes', 0, 'Themes', 14], ['panes', 1, 'User Settings', 20], ['home', 0, 'Space Farmer', 28], ['grid', 0, 'Reboot', 20], ['grid', 11, 'Paste', 22]]) {
  test(`go to ${text} (${menu})`, async (t) => {
    if (!steady) return t.skip('needs the Mac’s text recognition');
    await show(menu, from);
    const r = await post('/api/select', { text, then: 'A' });
    await drawing;
    t.diagnostic(`${r.moves} moves, sure ${r.sure}: ${presses.join(' ')}`);
    if (!r.found || chosen() !== text) t.diagnostic((await (await fetch(`${BASE}/api/logs?contains=go%20to&limit=25&level=debug`)).json()).entries.filter((e) => e.text.includes(text)).map((e) => e.text.replace(/.*?: /, '')).join('\n'));
    assert.equal(r.found, true, JSON.stringify(r) + presses);
    assert.equal(chosen(), text);
    assert.equal(presses.at(-1), 'A');
    assert.ok(presses.length - 1 <= most, `${presses.length - 1} moves`);
  });
}

test('an item that is not there is said to be missing, and nothing is chosen', async (t) => {
  if (!steady) return t.skip('needs the Mac’s text recognition');
  await show('grid', 5);
  const r = await post('/api/select', { text: 'Nothing like it', then: 'A' });
  assert.equal(r.found, false);
  assert.ok(!presses.includes('A'), presses.join());
});

test('what an agent did becomes a test that plays without it', async (t) => {
  if (!steady) return t.skip('needs the Mac’s text recognition');
  await post('/api/agent_run', { action: 'clear' }, true);
  await show('grid', 0);
  await post('/api/press', { buttons: ['RIGHT'] });
  await sleep(900);
  await post('/api/select', { text: 'Settings' });
  const refused = await fetch(`${BASE}/api/agent_run`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' });
  assert.equal(refused.status, 403, 'only for the page');
  const run = await post('/api/agent_run', {}, true);
  assert.deepEqual(run.steps.map((s) => ['press', 'wait_screen', 'select', 'expect_text'].find((k) => k in s)), ['press', 'wait_screen', 'select', 'expect_text']);
  await show('grid', 0);
  const r = await post('/api/test', { test: { name: 'from an agent', steps: run.steps } }, true);
  assert.equal(r.passed, true, JSON.stringify(r.steps));
  await drawing;
  assert.equal(chosen(), 'Settings');
});

test('a place is remembered with the way to it, and found again', async (t) => {
  if (!ocr) return t.skip('no text recognition');
  await show('list', 3);
  const lost = await fetch(`${BASE}/api/places`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"name": "Nowhere"}' });
  assert.equal(lost.status, 400, 'the way from HOME is not known');
  for (const b of ['HOME', 'RIGHT', 'A']) { await post('/api/press', { buttons: [b] }); await sleep(500); await drawing; }
  const r = await post('/api/places', { name: 'File browser' });
  assert.equal(r.presses, 2);
  await show('list', 3);
  const go = await post('/api/navigate', { route: 'file BROWSER' });
  assert.equal(go.arrived, true, JSON.stringify(go));
  assert.deepEqual([state.menu, presses], ['grid', ['HOME', 'RIGHT', 'A']]);
  // already there: nothing is pressed
  await sleep(500);
  presses = [];
  assert.equal((await post('/api/navigate', { route: 'File browser' })).already, true);
  assert.deepEqual(presses, []);
  assert.deepEqual((await (await fetch(`${BASE}/api/routes`)).json()).places.map((p) => p.name), ['File browser']);
  // not under a stick, and deleting is for the page
  await post('/api/stick', { stick: 'left', x: 1, y: 0, hold_ms: 100 });
  assert.match(await (await fetch(`${BASE}/api/places`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"name": "x"}' })).text(), /stick/);
  await post('/api/places/delete', { name: 'File browser' }, true);
});

test('going to a text is refused where reading is not steady', async (t) => {
  if (!ocr || steady) return t.skip('only without the Mac’s text recognition');
  const r = await fetch(`${BASE}/api/select`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"text": "Users", "then": "A"}' });
  assert.ok(r.status >= 400);
  assert.match(await r.text(), /macOS only/);
});

test('a route opens the right item although the picture comes late', { timeout: 90000 }, async (t) => {
  if (!ocr) return t.skip('needs text recognition');
  for (const late of [0, 800]) {
    await show('bar');
    lag = late; opened = -1;
    const r = await fetch(`${BASE}/api/navigate`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ route: 'system_settings' }) });
    const text = await r.text();
    lag = 0;
    t.diagnostic(`${late} ms late: ${presses.join(' ')}`);
    assert.equal(MENUS.bar.items[opened], 'System Settings', `${late} ms late: ${text} ${presses}`);
    assert.equal(JSON.parse(text).arrived, true, text);
    await sleep(1000);
  }
});

test('an error screen is kept with its clip and the inputs before it', async (t) => {
  if (!ocr) return t.skip('no text recognition');
  await post('/api/press', { buttons: ['B'] });
  await show('error');
  const found = await until(async () => (await (await fetch(`${BASE}/api/reports`)).json()).reports.find((r) => r.crash && r.report), 25000);
  assert.match(found.test, /Error 2168-0002/);
  const rep = await (await fetch(`${BASE}/api/reports/${found.name}`)).json();
  assert.ok(rep.screenshots.includes('01-error-screen.jpg') && rep.screenshots.some((f) => f.startsWith('before-the-error')), rep.screenshots.join());
  assert.ok(rep.steps.some((s) => s.step.press?.includes('B')), JSON.stringify(rep.steps));
});
