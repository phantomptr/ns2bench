// The console plugin (console/): its own server, built for this computer with a list in place of the console, and
// NS2Bench pressing buttons through it, beside a shared board that another console has. Linux only: elsewhere a second address of this computer is missing.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { connect, createServer } from 'node:net';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug/ns2bench'), host = join(root, 'console/build/plugin-host');
const skip = process.platform !== 'linux' || spawnSync('make', ['-C', join(root, 'console'), 'host']).status !== 0 || !existsSync(host) ? 'needs Linux, make and gcc' : false;
const PORT = 8180 + (process.pid % 100), BASE = `http://127.0.0.1:${PORT}`, UI = 'pluginkey123456', TOKEN = '0123456789abcdef0123', AT = '127.0.0.77';
let engine, plugin, board, home, browser, heard = [], onBoard = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(fn, ms, what) { const end = Date.now() + ms; for (;;) { try { const v = await fn(); if (v) return v; } catch { /* not yet */ } if (Date.now() > end) throw new Error(`waited for ${what}`); await sleep(100); } }
const status = async () => (await (await fetch(`${BASE}/api/status`)).json()).input;
const press = (buttons, q = '') => fetch(`${BASE}/api/press${q}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ buttons }) });
function console_(token = TOKEN) {
  plugin = spawn(host, ['7631', token], { stdio: ['ignore', 'pipe', 'inherit'] });
  plugin.stdout.on('data', (d) => heard.push(...String(d).split('\n').filter(Boolean)));
}
const page = { 'Content-Type': 'application/json', Origin: BASE, 'X-NS2Bench-UI': UI, 'X-NS2Bench-Source': 'ui' };
const consoles = async (body) => fetch(`${BASE}/api/consoles`, body && { method: 'POST', headers: page, body: JSON.stringify(body) });
const off = () => new Promise((r) => { plugin.on('exit', r); plugin.kill(); });

before(async () => {
  if (skip) return;
  home = mkdtempSync(join(tmpdir(), 'ns2bench-plugin-'));
  mkdirSync(join(home, '.ns2bench'));
  writeFileSync(join(home, '.ns2bench/plugin.token'), TOKEN); chmodSync(join(home, '.ns2bench/plugin.token'), 0o600);
  console_();
  board = createServer((c) => {
    let rest = '';
    c.on('error', () => {});
    c.on('data', (d) => {
      const lines = (rest + d).split('\n'); rest = lines.pop();
      for (const m of lines.map((l) => JSON.parse(l))) {
        if ('hello' in m) c.write('{"ok":"ready","udc":"configured","mode":"pro1","devices":["pad"],"log_seq":0}\n');
        if (m.ping) c.write(`{"pong":${m.ping},"udc":"configured","mode":"pro1"}\n`);
        if (m.pad?.[0]) onBoard.push(m.pad[0]);
      }
    });
  });
  await new Promise((r) => board.listen(0, '127.0.0.1', r));
  writeFileSync(join(home, 'config.json'), JSON.stringify({ server: { host: '127.0.0.1', port: PORT }, audio: { enabled: false }, video: { backend: 'none' }, input: { backend: 'hidd', host: '127.0.0.1', port: board.address().port, token_file: null } }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, NS2BENCH_CONFIG: join(home, 'config.json'), NS2BENCH_UI_KEY: UI }, stdio: 'ignore' });
  await until(async () => (await fetch(`${BASE}/api/health`)).ok, 30000, 'the engine');
  browser = await chromium.launch();
}, { timeout: 90000 });
after(async () => { await browser?.close(); engine?.kill(); plugin?.kill(); board?.close(); if (home) rmSync(home, { recursive: true, force: true, maxRetries: 5 }); setTimeout(() => process.exit(), 500).unref(); });

test('chosen for a console in Settings, it presses there; the board goes on in the other', { skip, timeout: 60000 }, async () => {
  const p = await browser.newPage(), errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${BASE}/?ui=${UI}`, { waitUntil: 'domcontentloaded' });   // (without a picture its stream never ends)
  await p.waitForFunction(() => window.__ns2benchPrefs === 'ready');
  assert.ok((await consoles({ action: 'add', name: 'One', model: 'switch1' })).ok);
  const list = (await (await consoles()).json()).consoles, two = list.find((c) => c.model === 'switch2').id, one = list.find((c) => c.name === 'One').id;
  assert.ok((await consoles({ action: 'controller', id: one })).ok);       // the board's cable is in the Switch 1
  await p.click('#btn-settings');
  await p.click('[data-tab="consoles"]');
  const card = p.locator(`#consoles-list [data-console="${two}"]`);
  assert.equal(await p.locator(`#consoles-list [data-console="${one}"] [data-field=controller] option[value=plugin]`).count(), 0);
  await card.locator('[data-field=controller]').selectOption('plugin');    // refused: where is it?
  await until(async () => /network address/.test(await card.textContent()) || /network address/.test(await p.textContent('#toasts')) || /network address/.test(await p.textContent('#settings')), 5000, 'the refusal');
  await card.locator('[data-field=ip]').fill(AT);
  await card.locator('[data-field=ip]').blur();
  await until(async () => (await (await consoles()).json()).consoles.find((c) => c.id === two).network_ip === AT, 5000, 'the address');
  await card.locator('[data-field=controller]').selectOption('plugin');
  await until(async () => (await (await consoles()).json()).consoles.find((c) => c.id === two).controller === 'plugin', 5000, 'the choice');
  await p.click('#settings-close');
  // picking a console is all it takes, back and forth
  await p.waitForSelector(`[data-console="${one}"] .controller-badge`);
  for (const [id, backend, at] of [[two, 'plugin', () => heard.includes('pad 4 8 128 128 128 128')], [one, 'hidd', () => onBoard.includes(4)], [two, 'plugin', () => heard.includes('pad 4 8 128 128 128 128')]]) {
    heard = []; onBoard = [];
    await p.click(`.console-thumb[data-console="${id}"], .console-chip[data-console="${id}"]`);
    await until(async () => { const i = await status(); return i.backend === backend && i.connected; }, 10000, `${backend} in use`);
    assert.equal((await press(['A'], `?console=${id}`)).status, 200);
    await until(at, 3000, 'the press');
    assert.ok(backend === 'plugin' ? onBoard.length === 0 : !heard.some((l) => /^pad [1-9]/.test(l)), 'pressed in the other console too');
    assert.equal((await press(['A'], `?console=${id === one ? two : one}`)).status, 409);
  }
  heard = [];
  assert.equal((await press(['HOME', 'UP'])).status, 200);
  await until(() => heard.includes('pad 4096 0 128 128 128 128') && heard.at(-1) === 'pad 0 8 128 128 128 128', 3000, 'the presses');
  // it is a Pro Controller and nothing else
  await until(() => p.locator('#seg-usb button[data-v="standard"]').isDisabled(), 5000, 'the page to say so');
  assert.deepEqual(errors, []);
  await p.close();
});

test('switched in the main window, to the board and back', { skip, timeout: 40000 }, async () => {
  const p = await browser.newPage(), errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(`${BASE}/?ui=${UI}`, { waitUntil: 'domcontentloaded' });
  const list = async () => (await (await consoles()).json()).consoles;
  const two = (await list()).find((c) => c.model === 'switch2').id, one = (await list()).find((c) => c.name === 'One').id;
  const tile = (id) => p.click(`.console-thumb[data-console="${id}"], .console-chip[data-console="${id}"]`);
  const via = (v) => p.locator(`#seg-via [data-v="${v}"]`), on = async (v) => await via(v).getAttribute('aria-checked') === 'true';
  await tile(one);                                                       // a Switch 1 has no such choice
  await until(async () => (await p.textContent('#pc-name')) === 'One' && await p.locator('#via').isHidden(), 5000, 'no choice on a Switch 1');
  await tile(two);
  await until(async () => await p.locator('#via').isVisible() && await on('plugin'), 5000, 'the plugin shown as chosen');
  if (process.env.SHOT) await p.locator('#controller-card').screenshot({ path: process.env.SHOT });
  await via('board').click();
  await until(async () => (await list()).find((c) => c.id === two).controller === 'pro' && await on('board'), 5000, 'the board');
  await until(async () => (await status()).backend === 'hidd', 10000, 'the board in use');
  await via('plugin').click();
  await until(async () => (await list()).find((c) => c.id === two).controller === 'plugin' && await on('plugin'), 5000, 'the plugin');
  await until(async () => { const i = await status(); return i.backend === 'plugin' && i.connected; }, 10000, 'the plugin in use');
  heard = [];
  assert.equal((await press(['A'], `?console=${two}`)).status, 200);
  await until(() => heard.includes('pad 4 8 128 128 128 128'), 3000, 'the press');
  assert.deepEqual(errors, []);
  await p.close();
});

test('the console restarts: it comes back, and the buttons still go there', { skip, timeout: 60000 }, async () => {
  const was = (await (await consoles()).json()).controller_on;
  const p = await browser.newPage();
  await p.goto(`${BASE}/?ui=${UI}`, { waitUntil: 'domcontentloaded' });
  await until(async () => /Console plugin \d+ ms/.test(await p.textContent('#chain')), 10000, 'the plugin in the panel');
  await off();
  await until(async () => !(await status()).connected, 8000, 'the plugin to be gone');
  await until(async () => /start the plugin again/.test(await p.textContent('#chain-why')), 5000, 'the panel to say what to do');
  assert.doesNotMatch(await p.textContent('#chain') + await p.textContent('#chain-why'), /board/i);
  await p.close();
  await sleep(1500);
  console_();
  await until(async () => (await status()).connected, 15000, 'the plugin to be back');
  await sleep(2500);
  assert.equal((await (await consoles()).json()).controller_on, was);
  heard = [];
  assert.equal((await press(['B'])).status, 200);
  await until(() => heard.includes('pad 2 8 128 128 128 128'), 3000, 'the press');
});

test('a program that takes one controller only: said at once, and over when it closes', { skip, timeout: 40000 }, async () => {
  const p = await browser.newPage();
  await p.goto(`${BASE}/?ui=${UI}`, { waitUntil: 'domcontentloaded' });
  assert.equal((await press(['A'])).status, 200);
  plugin.kill('SIGUSR1');
  await sleep(200);
  for (let i = 0; i < 2; i++) {
    const r = await press(['HOME']);
    assert.equal(r.status, 409);
    assert.match(await r.text(), /sent NS2Bench's controller away/);
  }
  await until(async () => /only one controller/.test(await p.textContent('#chain-why')), 5000, 'the panel to say it');
  plugin.kill('SIGUSR1');
  await sleep(200);
  heard = [];
  assert.equal((await press(['A'])).status, 200);
  await until(() => heard.includes('pad 4 8 128 128 128 128'), 3000, 'the press');
  await until(async () => !/only one controller/.test(await p.textContent('#chain-why')), 5000, 'the panel to forget it');
  await p.close();
});

test('a look whether it is up is no refused login; a wrong key is', { skip, timeout: 30000 }, async () => {
  const refused = async () => (JSON.stringify(await (await fetch(`${BASE}/api/logs?limit=500`)).json()).match(/a login was refused/g) || []).length;
  const knock = (text) => new Promise((r) => { const c = connect(7631, '127.0.0.1', () => c.end(text)); c.on('error', r); c.on('close', r); c.resume(); });
  const was = await refused();
  await knock('');
  await sleep(1500);
  assert.equal(await refused(), was);
  await knock('{"hello":"another-key-0123456789"}\n');
  await until(async () => await refused() === was + 1, 5000, 'the refusal in the log');
});

test('a script can’t choose it, or where its key goes', { skip }, async () => {
  const c = (await (await consoles()).json()).controller_on;
  const r = await fetch(`${BASE}/api/consoles`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ action: 'update', id: c, network_ip: '127.0.0.78' }) });
  assert.equal(r.status, 403);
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
