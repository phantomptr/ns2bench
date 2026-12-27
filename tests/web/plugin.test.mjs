// The console plugin (console/): its own server, built for this computer with a list in place of the console, and
// NS2Bench pressing buttons through it. Linux only: elsewhere a second address of this computer is missing.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug/ns2bench'), host = join(root, 'console/build/plugin-host');
const skip = process.platform !== 'linux' || spawnSync('make', ['-C', join(root, 'console'), 'host']).status !== 0 || !existsSync(host) ? 'needs Linux, make and gcc' : false;
const PORT = 8180 + (process.pid % 100), BASE = `http://127.0.0.1:${PORT}`, UI = 'pluginkey123456', TOKEN = '0123456789abcdef0123', AT = '127.0.0.77';
let engine, plugin, home, browser, heard = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(fn, ms, what) { const end = Date.now() + ms; for (;;) { try { const v = await fn(); if (v) return v; } catch { /* not yet */ } if (Date.now() > end) throw new Error(`waited for ${what}`); await sleep(100); } }
const status = async () => (await (await fetch(`${BASE}/api/status`)).json()).input;
const press = (buttons, q = '') => fetch(`${BASE}/api/press${q}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ buttons }) });
function console_(token = TOKEN) {
  plugin = spawn(host, ['7631', token], { stdio: ['ignore', 'pipe', 'inherit'] });
  plugin.stdout.on('data', (d) => heard.push(...String(d).split('\n').filter(Boolean)));
}
const off = () => new Promise((r) => { plugin.on('exit', r); plugin.kill(); });

before(async () => {
  if (skip) return;
  home = mkdtempSync(join(tmpdir(), 'ns2bench-plugin-'));
  mkdirSync(join(home, '.ns2bench'));
  writeFileSync(join(home, '.ns2bench/plugin.token'), TOKEN); chmodSync(join(home, '.ns2bench/plugin.token'), 0o600);
  writeFileSync(join(home, 'config.json'), JSON.stringify({ server: { host: '127.0.0.1', port: PORT }, audio: { enabled: false }, video: { backend: 'none' }, input: { backend: 'none', host: '192.0.2.1' } }));
  console_();
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, NS2BENCH_CONFIG: join(home, 'config.json'), NS2BENCH_UI_KEY: UI }, stdio: 'ignore' });
  await until(async () => (await fetch(`${BASE}/api/health`)).ok, 30000, 'the engine');
  browser = await chromium.launch();
}, { timeout: 90000 });
after(async () => { await browser?.close(); engine?.kill(); plugin?.kill(); if (home) rmSync(home, { recursive: true, force: true, maxRetries: 5 }); setTimeout(() => process.exit(), 500).unref(); });

test('chosen in Settings, it presses; the board’s address is kept', { skip, timeout: 60000 }, async () => {
  const p = await browser.newPage(), errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${BASE}/?ui=${UI}`, { waitUntil: 'domcontentloaded' });   // (without a picture its stream never ends)
  await p.waitForFunction(() => window.__ns2benchPrefs === 'ready');
  await p.click('#btn-settings');
  await p.click('[data-tab="devices"]');
  await p.selectOption('#input-kind', 'plugin');
  assert.ok(await p.isHidden('#input-network') && await p.isHidden('#input-serial'));
  await p.fill('#input-plugin-host', AT);
  await p.click('#input-settings button[type=submit]');
  await p.waitForSelector('#input-check.ok', { timeout: 15000 });
  assert.equal((await status()).backend, 'plugin');
  heard = [];
  assert.equal((await press(['A'])).status, 200);
  assert.equal((await press(['HOME', 'UP'])).status, 200);
  await until(() => heard.includes('pad 4 8 128 128 128 128') && heard.includes('pad 4096 0 128 128 128 128'), 3000, 'the presses');
  await until(() => heard.at(-1) === 'pad 0 8 128 128 128 128', 3000, 'the buttons to be let go');
  // it is a Pro Controller and nothing else
  await p.click('#settings-close');
  assert.ok(await p.locator('#seg-usb button[data-v="standard"]').isDisabled());
  const saved = (await (await fetch(`${BASE}/api/input`)).json()).settings;
  assert.deepEqual([saved.plugin_host, saved.host], [AT, '192.0.2.1']);
  assert.deepEqual(errors, []);
  await p.close();
});

test('a script can’t send the key somewhere else', { skip }, async () => {
  const r = await fetch(`${BASE}/api/input`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ backend: 'plugin', plugin_host: '127.0.0.78' }) });
  assert.equal(r.status, 403);
});

test('the console restarts: it comes back, and the controller has not moved to another one', { skip, timeout: 60000 }, async () => {
  const page = { 'Content-Type': 'application/json', Origin: BASE, 'X-NS2Bench-UI': UI, 'X-NS2Bench-Source': 'ui' };
  const consoles = (body) => fetch(`${BASE}/api/consoles`, { method: 'POST', headers: page, body: JSON.stringify(body) });
  assert.ok((await consoles({ action: 'add', name: 'Other', model: 'switch2' })).ok);
  const list = await (await fetch(`${BASE}/api/consoles`)).json(), other = list.consoles.find((c) => c.name === 'Other').id;
  const looked = await consoles({ action: 'follow', id: other });
  assert.equal(looked.status, 409);
  assert.match(await looked.text(), /plugin inside/);
  await off();
  await until(async () => !(await status()).connected, 8000, 'the plugin to be gone');
  await sleep(1500);
  console_();
  await until(async () => (await status()).connected, 15000, 'the plugin to be back');
  await sleep(2500);
  assert.equal((await (await fetch(`${BASE}/api/consoles`)).json()).controller_on, list.controller_on);
  assert.equal((await press(['B'], `?console=${other}`)).status, 409);
  heard = [];
  assert.equal((await press(['B'])).status, 200);
  await until(() => heard.includes('pad 2 8 128 128 128 128'), 3000, 'the press');
});

test('silence lets go of everything; a wrong key is said', { skip, timeout: 60000 }, async () => {
  heard = [];
  assert.equal((await fetch(`${BASE}/api/hold`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ buttons: ['X'] }) })).status, 200);
  await until(() => heard.includes('pad 8 8 128 128 128 128'), 3000, 'the hold');
  engine.kill('SIGSTOP');
  await until(() => heard.at(-1) === 'pad 0 8 128 128 128 128', 3000, 'the buttons to be let go');
  engine.kill('SIGCONT');
  await off();
  console_('another-key-0123456789');
  await until(async () => /wrong token/.test((await status()).detail || ''), 15000, 'the reason');
});
