// Keys and buttons of one's own, turbo, macros, the phone view, picture checks, comparing results,
// the plan and places: the real engine and page with a make-believe Bridge that notes every press.
import { test, before, after, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { createServer } from 'node:net';
import { mkdtempSync, rmSync, writeFileSync, readFileSync, existsSync, appendFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug', process.platform === 'win32' ? 'ns2bench.exe' : 'ns2bench');
const PORT = 7980 + (process.pid % 100), BASE = `http://127.0.0.1:${PORT}`, PHONE = PORT + 200, KEY = 'controlskey123';
let engine, home, browser, bridge, pads = [], downs = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(fn, ms = 20000, what = '') { const end = Date.now() + ms; for (;;) { try { const v = await fn(); if (v) return v; } catch { /* not yet */ } if (Date.now() > end) throw new Error(`timed out ${what}`); await sleep(60); } }
const A = 4, B = 2, X = 8;

before(async () => {
  bridge = createServer((s) => {
    let rest = '', was = 0;
    s.on('error', () => {});
    s.on('data', (d) => {
      const lines = (rest + d).split('\n'); rest = lines.pop();
      for (const l of lines) {
        const m = JSON.parse(l);
        if ('hello' in m) s.write('{"ok":"ready","udc":"configured","mode":"pro","devices":["pad"],"log_seq":0}\n');
        if (m.ping) s.write(`{"pong":${m.ping},"udc":"configured","mode":"pro"}\n`);
        if (!m.pad) continue;
        pads.push(m.pad);
        if (m.pad[0] & ~was) downs.push(m.pad[0] & ~was);
        was = m.pad[0];
      }
    });
  });
  await new Promise((r) => bridge.listen(0, '127.0.0.1', r));
  home = mkdtempSync(join(tmpdir(), 'ns2bench-controls-'));
  writeFileSync(join(home, 'config.json'), JSON.stringify({ server: { host: '127.0.0.1', port: PORT, phone_host: '127.0.0.1', phone_port: PHONE }, audio: { backend: 'none' }, schedule: { quiet_s: 1 },
    input: { backend: 'hidd', host: '127.0.0.1', port: bridge.address().port },
    video: { backend: 'ffmpeg', width: 640, height: 360, fps: 30, quality: 80, ffmpeg_input: ['-re', '-f', 'lavfi', '-i', 'testsrc2=size=640x360:rate=30,drawbox=x=0:y=260:w=160:h=100:color=white:t=fill'] } }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_CONFIG: join(home, 'config.json'), NS2BENCH_UI_KEY: KEY }, stdio: 'ignore' });
  await until(async () => { const h = await (await fetch(`${BASE}/api/health`)).json(); return h.video && h.input; }, 40000, 'the engine');
  browser = await chromium.launch();
}, { timeout: 90000 });
// (a page a failed test left open would go on holding what it held)
afterEach(async () => { await post('/api/test/stop', {}).catch(() => {}); for (const c of browser?.contexts() ?? []) await c.close(); });
after(async () => { await browser?.close(); engine?.kill(); bridge?.close(); if (home) rmSync(home, { recursive: true, force: true, maxRetries: 5 }); setTimeout(() => process.exit(), 500).unref(); });

async function open(opts = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 1000 }, ...opts });
  const p = await ctx.newPage(), errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${BASE}/?ui=${KEY}`);
  await p.waitForFunction(() => window.__ns2benchPrefs === 'ready' && /console ready/.test(document.querySelector('#pill-input')?.textContent), null, { timeout: 20000 });
  return { p, ctx, errors };
}
const settings = async (p, tab) => { if (!await p.isVisible('#settings')) await p.click('#btn-settings'); await p.click(`[data-tab="${tab}"]`); };
const drive = async (p) => { if (await p.isVisible('#settings')) await p.click('#settings-close'); await p.focus('#screen'); await sleep(100); pads = []; downs = []; };
const as = (who) => ({ 'Content-Type': 'application/json', ...(who === 'page' ? { Origin: BASE, 'X-NS2Bench-UI': KEY, 'X-NS2Bench-Source': 'ui' } : {}) });
// (choices are saved a moment after they are made: a page that is closed at once would lose them)
const kept = (ok) => until(async () => ok(await (await fetch(`${BASE}/api/prefs`)).json()), 5000, 'the choices to be saved');
const post = async (path, body, who = 'page') => { const r = await fetch(BASE + path, { method: 'POST', headers: as(who), body: JSON.stringify(body) }); return { status: r.status, body: await r.text().then((t) => { try { return JSON.parse(t); } catch { return t; } }) }; };

test('a key can be given to another button, and put back', async () => {
  const { p, ctx, errors } = await open();
  await settings(p, 'controls');
  await p.click('[data-bind="key A"]');
  await p.keyboard.press('KeyK');                                   // that is B's
  assert.equal(await p.textContent('[data-bind="key A"]'), 'K');
  assert.equal(await p.textContent('[data-bind="key B"]'), '—');
  assert.match(await p.textContent('#toasts'), /Not assigned any more: B/);
  // Esc leaves it as it was
  await p.click('[data-bind="key X"]');
  await p.keyboard.press('Escape');
  assert.equal(await p.textContent('[data-bind="key X"]'), 'I');
  assert.equal(await p.isVisible('#settings'), true, 'Esc was about the key, not the dialog');
  await drive(p);
  await p.keyboard.press('KeyK', { delay: 120 });
  await p.keyboard.press('KeyL', { delay: 120 });
  await sleep(200);
  assert.deepEqual(downs, [A]);
  assert.equal(await p.evaluate(() => document.querySelector('[data-b="A"] .kl').textContent), 'K', 'printed on the drawn button');
  // still so after a reload; then back to normal
  await p.reload();
  await p.waitForFunction(() => document.querySelector('[data-b="A"] .kl')?.textContent === 'K');
  await settings(p, 'controls');
  await p.click('#bind-reset');
  await p.click('#confirm-ok');
  assert.equal(await p.textContent('[data-bind="key B"]'), 'K');
  await drive(p);
  await p.keyboard.press('KeyL', { delay: 120 });
  await until(() => downs.length === 1);
  assert.deepEqual(downs, [A]);
  await kept((x) => !x['ns2bench.keys']);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('turbo presses again and again; a button that stays down is let go by the next press', async () => {
  const { p, ctx } = await open();
  await settings(p, 'controls');
  const way = (b, v) => p.locator('#bind-buttons .bind-row').filter({ has: p.locator(`[data-bind="key ${b}"]`) }).locator('select').selectOption(v);
  await way('A', 'turbo');
  await way('B', 'toggle');
  await drive(p);
  await p.keyboard.down('KeyL'); await sleep(1500); await p.keyboard.up('KeyL');
  await sleep(300);
  assert.ok(downs.length >= 5 && downs.length <= 12 && downs.every((d) => d === A), `about 9 presses of A in 1.5 s: ${downs}`);
  assert.equal(pads.at(-1)[0], 0);
  downs = [];
  await p.keyboard.press('KeyK', { delay: 100 });
  await sleep(500);
  const told = await p.evaluate(() => { const w = document.querySelector('#input-warning'); return w.hidden ? '' : w.textContent; });
  assert.equal(pads.at(-1)[0], B, `still down ${told} ${pads.slice(-6).map((x) => x[0])}`);
  await p.keyboard.press('KeyK', { delay: 100 });
  await until(() => pads.at(-1)[0] === 0, 3000, 'let go');
  await sleep(150);
  await p.keyboard.press('KeyK', { delay: 100 });
  await until(() => pads.at(-1)[0] === B, 3000, 'down again');
  await p.click('#btn-letgo');
  await until(() => pads.at(-1)[0] === 0, 3000, 'let go of everything');
  await settings(p, 'controls');
  await p.click('#bind-reset'); await p.click('#confirm-ok');
  await kept((x) => !x['ns2bench.buttonways']);
  await ctx.close();
});

test('a short press counts even while the page is too busy to draw', async () => {
  const { p, ctx } = await open();
  await settings(p, 'controls');
  await p.locator('#bind-buttons .bind-row').filter({ has: p.locator('[data-bind="key B"]') }).locator('select').selectOption('toggle');
  await drive(p);
  // (a frame only every 700 ms: the key is down and up again in between)
  await p.evaluate(() => { const raf = window.requestAnimationFrame.bind(window); window.requestAnimationFrame = (f) => setTimeout(() => raf(f), 700); });
  await sleep(200);
  await p.keyboard.press('KeyL', { delay: 40 });
  await until(() => downs.length === 1 && pads.at(-1)[0] === 0, 3000, 'A pressed and let go');
  assert.deepEqual(downs, [A]);
  await p.keyboard.press('KeyK', { delay: 40 });
  await until(() => pads.at(-1)[0] === B, 3000, 'B stays down');
  await p.keyboard.press('KeyK', { delay: 40 });
  await until(() => pads.at(-1)[0] === 0, 3000, 'B let go');
  await settings(p, 'controls');
  await p.click('#bind-reset'); await p.click('#confirm-ok');
  await kept((x) => !x['ns2bench.buttonways']);
  await ctx.close();
});

test('a gamepad button can be picked without pressing it on the console; what stays down does not come back by itself', async () => {
  const { p, ctx, errors } = await open();
  await p.evaluate(() => { const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })); window.pad = (i, on) => { buttons[i].pressed = on; }; navigator.getGamepads = () => [{ buttons, axes: [0, 0, 0, 0] }]; });
  // (the page reads a gamepad once per frame: two frames later it has seen the change, on a busy computer too)
  const pad = (i, on) => p.evaluate(([n, x]) => { window.pad(n, x); return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))); }, [i, on]);
  await settings(p, 'controls');
  downs = [];
  await p.click('[data-bind="pad X"]');
  await pad(0, true);                                                // that is B's
  await p.waitForFunction(() => document.querySelector('[data-bind="pad X"]').textContent === 'A / ✕');
  await sleep(300);
  assert.deepEqual(downs, [], 'nothing reached the console');
  await pad(0, false); await sleep(100);
  await pad(0, true); await until(() => downs.length === 1); await pad(0, false);
  assert.deepEqual(downs, [X]);
  // let go of while its button is still down: it stays let go
  await p.locator('#bind-buttons .bind-row').filter({ has: p.locator('[data-bind="key X"]') }).locator('select').selectOption('toggle');
  await p.click('#settings-close');
  await pad(0, true);
  await until(() => pads.at(-1)[0] === X);
  await p.click('#btn-letgo');
  await until(() => pads.at(-1)[0] === 0);
  await sleep(300);
  await pad(0, false); await sleep(300);
  assert.equal(pads.at(-1)[0], 0);
  await settings(p, 'controls');
  await p.click('#bind-reset'); await p.click('#confirm-ok');
  await kept((x) => !x['ns2bench.buttonways'] && !x['ns2bench.padbuttons']);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a macro: recorded, given a key, played, repeated until stopped, deleted', async () => {
  const { p, ctx, errors } = await open();
  await settings(p, 'controls');
  await p.click('#macro-record');
  await until(async () => p.isVisible('#run-stop'));
  assert.equal(await p.isVisible('#run-check'), false, 'a macro has no checks');
  await p.focus('#screen');
  await p.keyboard.press('KeyL', { delay: 100 }); await sleep(120);
  await p.keyboard.press('KeyK', { delay: 100 }); await sleep(200);
  await p.click('#run-stop');
  await p.waitForSelector('#test-name');
  assert.equal(await p.textContent('#test-save'), 'Save macro');
  assert.equal(await p.isVisible('#test-home'), false);
  await p.fill('#test-name', 'Jump twice');
  await p.click('#test-save');
  await p.waitForSelector('#macro-list .macro');
  await p.click('[data-bind="key macro:jump-twice"]');
  await p.keyboard.press('F6');
  if (process.env.SHOTS) await p.screenshot({ path: join(process.env.SHOTS, 'buttons.png') });
  await drive(p);
  await p.keyboard.press('F6', { delay: 60 });
  await until(() => downs.length === 2, 8000, 'the macro');
  assert.deepEqual(downs, [A, B]);
  await until(async () => !(await (await fetch(`${BASE}/api/status`)).json()).test);
  // until stopped, by the same key
  await settings(p, 'controls');
  await p.click('#macro-list button:has-text("Edit")');
  await p.selectOption('#macro-repeat', '0');
  await p.click('#test-save');
  await p.waitForSelector('#macro-list .macro');
  await drive(p);
  await p.keyboard.press('F6', { delay: 60 });
  await until(() => downs.length >= 5, 8000, 'three rounds');
  await p.waitForFunction(() => /Playing: Jump twice/.test(document.querySelector('#run-text').textContent), null, { timeout: 5000 });
  await sleep(300);
  await p.focus('#screen');
  await p.keyboard.press('F6', { delay: 60 });
  await until(async () => !(await (await fetch(`${BASE}/api/status`)).json()).test, 5000, 'stopped');
  const n = downs.length;
  await sleep(600);
  assert.equal(downs.length, n);
  // agents may play it (not without end), and not when they are blocked; only the page may change it
  downs = [];
  const r = await post('/api/macros/play', { id: 'jump-twice' }, 'agent');
  assert.equal(r.status, 200, JSON.stringify(r.body));
  assert.deepEqual([r.body.rounds, downs], [1, [A, B]]);
  assert.equal((await post('/api/macros', { macro: { name: 'x', steps: [{ press: ['A'] }] } }, 'agent')).status, 403);
  assert.equal((await post('/api/macros', { macro: { name: 'x', steps: [{ expect_text: 'x' }] } })).status, 400);
  await settings(p, 'controls');
  await p.click('#macro-list button:has-text("Delete")');
  await p.click('#confirm-ok');
  await p.waitForSelector('#macro-none:not([hidden])');
  assert.equal(await p.evaluate(() => localStorage.getItem('ns2bench.keys')), null, 'its key is free again');
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('the phone view: off by default, by its link only, and gone when turned off', async () => {
  await assert.rejects(fetch(`http://127.0.0.1:${PHONE}/phone`), 'nothing listens before it is turned on');
  assert.equal((await post('/api/phone', { on: true }, 'agent')).status, 403);
  const { p, ctx, errors } = await open();
  await settings(p, 'phone');
  await p.locator('#phone-on').check();
  await p.waitForSelector('#phone-link:not([hidden])');
  const link = await p.textContent('#phone-url');
  assert.ok(await p.evaluate(() => document.querySelector('#phone-qr img').naturalWidth > 100));
  const base = new URL(link).origin, code = new URL(link).searchParams.get('token');
  assert.equal((await fetch(`${BASE}/api/phone`).then((r) => r.json())).url, undefined, 'an agent is not told the link');
  // nothing but the phone page, and nothing without the code
  for (const [path, want] of [['/api/status', 403], ['/', 403], ['/api/logs', 403], ['/clips/x', 403]]) assert.equal((await fetch(`${base}${path}?token=${code}`)).status, want, path);
  assert.equal((await fetch(`${base}/stream.mjpg`)).status, 401);
  assert.equal((await fetch(`${base}/api/power/settings?token=${code}`, { method: 'POST', headers: { 'Content-Type': 'application/json', Origin: base }, body: '{}' })).status, 403);
  // on a phone, held sideways
  const phone = await browser.newContext({ viewport: { width: 844, height: 390 }, hasTouch: true, isMobile: true });
  const m = await phone.newPage();
  m.on('pageerror', (e) => errors.push(`phone: ${e}`));
  await m.goto(link);
  await until(() => m.evaluate(() => document.querySelector('#ph-state').textContent === '' && document.querySelector('#video').naturalWidth > 0), 15000, 'the picture on the phone');
  assert.ok(!m.url().includes(code), 'the code does not stay in the address');
  pads = []; downs = [];
  const a = await m.locator('[data-b="A"]').boundingBox();
  assert.ok(a.x + a.width <= 844 && a.y + a.height <= 390 && a.width >= 44, JSON.stringify(a));
  const t = await phone.newCDPSession(m);
  await t.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: a.x + a.width / 2, y: a.y + a.height / 2 }] });
  await until(() => downs.length === 1, 4000, 'the touch');
  await t.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await until(() => pads.at(-1)[0] === 0);
  assert.deepEqual(downs, [A]);
  // upright: the picture on top, everything within the screen
  await m.setViewportSize({ width: 390, height: 844 });
  await sleep(200);
  const box = async (s) => m.locator(s).boundingBox();
  const [scr, l, r] = [await box('#screen'), await box('#joy-left'), await box('#joy-right')];
  assert.ok(scr.y >= 0 && scr.y + scr.height <= l.y + 1 && l.x >= 0 && r.x + r.width <= 390.5 && l.x + l.width <= r.x && l.y + l.height <= 844, JSON.stringify([scr, l, r]));
  if (process.env.SHOTS) { await m.screenshot({ path: join(process.env.SHOTS, 'phone-tall.png') }); await m.setViewportSize({ width: 844, height: 390 }); await sleep(200); await m.screenshot({ path: join(process.env.SHOTS, 'phone-wide.png') }); }
  // watching only: the same link, no controller
  await p.locator('#phone-drive').uncheck();
  await until(() => m.evaluate(() => document.querySelector('#console').classList.contains('watch')), 12000, 'watching only');
  assert.equal((await fetch(`${base}/api/macros/play?token=${code}`, { method: 'POST', headers: { 'Content-Type': 'application/json', Origin: base }, body: '{}' })).status, 403);
  if (process.env.SHOTS) await p.screenshot({ path: join(process.env.SHOTS, 'phone-settings.png') });
  await p.locator('#phone-on').uncheck();
  await until(async () => fetch(`${base}/phone`).then(() => false, () => true), 8000, 'nothing listens any more');
  await until(() => m.evaluate(() => document.querySelector('#ph-state').textContent !== ''), 8000, 'the phone notices');
  assert.deepEqual(errors, []);
  await phone.close(); await ctx.close();
});

test('a picture check, a part of it, and two results compared', async () => {
  const { p, ctx, errors } = await open();
  const look = (await post('/api/look', {})).body;
  assert.match(look.picture, /^data:image\/jpeg;base64,/);
  assert.equal((await post('/api/look', {}, 'agent')).status, 403);
  await p.click('#btn-tests');
  assert.equal((await post('/api/tests', { test: { name: 'Looks right', steps: [{ press: ['A'], wait_ms: 100 }] } })).status, 200);
  await p.click('[data-lib="tests"]');
  await p.click('li:has-text("Looks right") button:has-text("Edit")');
  await p.click('#test-add-look');
  await p.waitForSelector('.lib-pic img');
  const b = await p.locator('.lib-pic').boundingBox();
  // (the white box at the bottom left)
  await p.mouse.move(b.x + 3, b.y + b.height * 0.78); await p.mouse.down(); await p.mouse.move(b.x + b.width * 0.2, b.y + b.height * 0.95, { steps: 4 }); await p.mouse.up();
  if (process.env.SHOTS) await p.screenshot({ path: join(process.env.SHOTS, 'picture-check.png') });
  await p.click('#test-save');
  await until(async () => (await (await fetch(`${BASE}/api/tests`)).json()).tests.find((x) => x.id === 'looks-right')?.steps === 2, 5000, 'saved');
  const id = 'looks-right';
  const saved = JSON.parse(readFileSync(join(home, '.ns2bench/tests', `${id}.json`)));
  const check = saved.steps.at(-1);
  assert.ok(check.region[2] > 0.05 && check.region[2] < 0.2, JSON.stringify(check.region));
  assert.equal((await (await fetch(`${BASE}/api/tests/${id}`)).json()).test.steps.at(-1).expect_picture, '(picture)', 'agents get no pictures');
  const first = (await post('/api/test', { id })).body;
  assert.equal(first.passed, true, JSON.stringify(first.steps));
  assert.ok(first.screenshots.some((f) => /check-2/.test(f)) && first.screenshots.some((f) => /end/.test(f)), first.screenshots.join());
  // another picture is another picture
  const black = 'data:image/jpeg;base64,' + await p.evaluate(() => { const c = document.createElement('canvas'); c.width = 256; c.height = 144; const x = c.getContext('2d'); x.fillRect(0, 0, 256, 144); return c.toDataURL('image/jpeg').split(',')[1]; });
  assert.equal((await post('/api/tests', { id, test: { ...saved, steps: [saved.steps[0], { ...check, expect_picture: black, timeout_ms: 500 }] } })).status, 200);
  const second = (await post('/api/test', { id })).body;
  assert.equal(second.passed, false);
  assert.match(second.steps.at(-1).detail, /different/);
  assert.ok(second.screenshots.some((f) => f.includes('expected')));
  const name = (r) => r.dir.split(/[\\/]/).pop();
  const c = await (await fetch(`${BASE}/api/compare?a=${name(first)}&b=${name(second)}`)).json();
  assert.equal(c.same, false);
  assert.deepEqual(c.steps.map((s) => s.n), [2]);
  assert.ok(c.pictures.some((x) => x.name === 'step 2' && x.a && x.b), 'the check that passed beside the one that failed');
  // on the page
  await p.click('[data-lib="results"]');
  await p.locator('#lib-results .lib-row').first().click();
  await p.selectOption('#lib-result select', { index: 1 });
  await p.waitForSelector('#lib-compare .lib-pair');
  assert.match(await p.textContent('#lib-compare'), /What is different comes first/);
  if (process.env.SHOTS) await p.screenshot({ path: join(process.env.SHOTS, 'compare.png') });
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('the plan is saved; a place needs a way there; a clip with buttons; smoothness', async () => {
  const { p, ctx, errors } = await open();
  await p.click('#btn-tests');
  await p.click('#plan summary');
  await p.fill('#plan-time', '04:30');
  await p.locator('#plan-days button[data-day="0"]').click();
  await p.locator('#plan-on').check();
  const plan = await until(async () => { const s = await (await fetch(`${BASE}/api/schedule`)).json(); return s.on && !s.days.includes(0) && s; });
  assert.equal(plan.time, '04:30');
  assert.deepEqual(plan.days, [1, 2, 3, 4, 5, 6]);
  if (process.env.SHOTS) await p.screenshot({ path: join(process.env.SHOTS, 'plan.png') });
  await p.locator('#plan-on').uncheck();
  assert.equal((await post('/api/schedule', { on: true, time: '04:30', days: [1] }, 'agent')).status, 403);
  await p.click('[data-lib="places"]');
  await p.fill('#place-name', 'Themes');
  await p.click('#place-add');
  await p.waitForFunction(() => /know the way here|can’t repeat/.test(document.querySelector('#toasts').textContent));
  await post('/api/press', { buttons: ['A'] }, 'agent');
  await sleep(300);
  const clip = await post('/api/clip', { seconds: 5, buttons: true });
  assert.equal(clip.status, 200, JSON.stringify(clip.body));
  assert.ok(existsSync(clip.body.path));
  // (the buttons are drawn under the picture: it is higher by a strip)
  const about = await new Promise((r) => execFile('ffmpeg', ['-hide_banner', '-i', clip.body.path], (e, out, err) => r(e?.code === 'ENOENT' ? '' : err)));
  if (about) assert.match(about, /640x418/, about);
  if (about && process.env.SHOTS) await new Promise((r) => execFile('ffmpeg', ['-y', '-ss', '4.6', '-i', clip.body.path, '-frames:v', '1', join(process.env.SHOTS, 'clip.png')], r));
  const s = await post('/api/smoothness', { seconds: 3 }, 'agent');
  assert.equal(s.status, 200, JSON.stringify(s.body));
  assert.ok(s.body.ok && s.body.fps > 10, JSON.stringify(s.body));
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('the plan runs the saved tests by itself, once', async () => {
  await post('/api/tests', { test: { name: 'Nightly', steps: [{ press: ['X'], wait_ms: 100 }] } });
  const { tests } = await (await fetch(`${BASE}/api/tests`)).json();
  for (const x of tests) if (!x.example && x.id !== 'nightly') await post('/api/tests/delete', { id: x.id });
  downs = [];
  const n = new Date(), time = `${String(n.getHours()).padStart(2, '0')}:${String(n.getMinutes()).padStart(2, '0')}`;
  writeFileSync(join(home, '.ns2bench/schedule.json'), JSON.stringify({ on: true, time, days: [0, 1, 2, 3, 4, 5, 6], wake: false, sleep: false }));
  const s = await until(async () => { const v = await (await fetch(`${BASE}/api/schedule`)).json(); return v.last && v; }, 40000, 'the plan');
  assert.deepEqual([s.last.passed, s.last.total, downs], [1, 1, [X]], JSON.stringify(s));
  await sleep(17000);
  assert.deepEqual(downs, [X], 'only once a day');
  await post('/api/schedule', { on: false, time, days: [1] });
});

const cli = (...args) => new Promise((r) => execFile(exe, args, { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_URL: BASE }, timeout: 60000 }, (e, out, err) => r({ code: e ? e.code ?? -1 : 0, out: out + err })));
test('the homebrew loop sends the file, runs the test and says how it went', async () => {
  const file = join(home, 'my app.nro'), sent = join(home, 'sent.txt');
  writeFileSync(file, 'NRO');
  writeFileSync(join(home, 'send.mjs'), 'import { appendFileSync, readFileSync } from "node:fs"; appendFileSync(process.argv[2], readFileSync(process.argv[3], "utf8") + "\\n"); if (process.argv[4]) process.exit(3);');
  const q = (s) => `"${s}"`;
  const send = `${q(process.execPath)} ${q(join(home, 'send.mjs'))} ${q(sent)} {}`;
  writeFileSync(join(home, 't.json'), JSON.stringify({ name: 'starts', steps: [{ press: ['X'] }] }));
  downs = [];
  const ok = await cli('dev', file, '--once', '--settle', '2', '--send', send, '--test', join(home, 't.json'));
  assert.equal(ok.code, 0, ok.out);
  assert.match(ok.out, /PASS starts/);
  assert.equal(readFileSync(sent, 'utf8').trim(), 'NRO');
  assert.deepEqual(downs, [X]);
  const bad = await cli('dev', file, '--once', '--settle', '2', '--send', `${send} fail`);
  assert.equal(bad.code, 1, bad.out);
  assert.match(bad.out, /failed/);
  // and by itself, when the file changes
  const loop = spawn(exe, ['dev', file, '--settle', '1', '--send', send], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_URL: BASE }, stdio: 'ignore' });
  try {
    await sleep(1500);
    appendFileSync(file, '2');
    await until(() => readFileSync(sent, 'utf8').trim().split('\n').at(-1) === 'NRO2', 15000, 'sent again');
  } finally { loop.kill(); }
});
