// NS2Bench on a pretend Switch 2 that sleeps, crashes, hangs and loses its controller board.
// Optional: it needs the console testbed (a separate project) and is skipped without it:
//   TESTBED_DIR=/path/to/console-testbed node --test tests/web/testbed.test.mjs
// Its menus are drawn look-alikes: this proves what NS2Bench does, not how well it reads a real screen.
import { test, before, after, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const DIR = process.env.TESTBED_DIR, NAME = 'ns2bench-tests';
const exe = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'native/target/debug/ns2bench');
const PORT = 7400 + (process.pid % 100), BASE = `http://127.0.0.1:${PORT}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, fn, ms = 40000) { const end = Date.now() + ms; for (;;) { try { const v = await fn(); if (v) return v; } catch { /* not yet */ } if (Date.now() > end) throw new Error(`timed out: ${what}`); await sleep(100); } }

const testbed = async (...words) => (await promisify(execFile)(join(DIR, 'testbed'), [...words, '--name', NAME], { cwd: DIR })).stdout;
const state = async () => JSON.parse(await testbed('state', '--json'));
const screen = async () => (await state()).screen;
const get = async (path) => (await fetch(BASE + path)).json();
const post = async (path, body) => { const r = await fetch(BASE + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); const text = await r.text(); try { return { status: r.status, body: JSON.parse(text) }; } catch { return { status: r.status, body: text }; } };
const press = async (button) => { const r = await post('/api/press', { buttons: [button] }); assert.equal(r.status, 200, JSON.stringify(r.body)); };
const healthy = async () => { const h = await get('/api/health'); return h.video && h.input; };
/** The buttons that reached the console since `from`, a length of its log. */
const log = () => testbed('log');
const pressed = async (from) => [...(await log()).slice(from).matchAll(/ ([A-Z]+): .* -> /g)].map((m) => m[1]);
async function go(route, where) {
  const r = await post('/api/navigate', { route });
  assert.ok(r.status === 200 && r.body.arrived, `${route}: ${r.status} ${JSON.stringify(r.body)}`);
  assert.ok((await screen()).startsWith(where), `${route}: the console shows ${await screen()}`);
}

const skip = DIR ? false : 'needs the console testbed (TESTBED_DIR)';
if (DIR) {
  before(async () => {
    await testbed('up', '--switch', '--ns2bench', exe, '--port', String(PORT));
    await until('NS2Bench has the picture and the board', healthy);
  }, { timeout: 120000 });
  // (each test starts awake, at HOME, with a picture and a board, whatever the one before it did)
  beforeEach(async () => {
    const s = await state();
    if (s.picture !== 'live') await testbed('picture', 'live');
    if (s.power !== 'on') await testbed('on');
    await testbed('picture-late', '0.09');
    await testbed('dims', '0');
    await until('all is well before the test', healthy);
    await testbed('press', 'home');
    await until('HOME', async () => (await screen()).startsWith('home'));
  }, { timeout: 60000 });
  after(() => testbed('down'), { timeout: 30000 });
}

test('the routes arrive where they say', { skip, timeout: 200000 }, async () => {
  await go('controllers', 'controllers');
  await go('system_settings', 'settings');
  await go('test_buttons', 'test_buttons');
  await go('home', 'home');
});

test('NetLoader opens from hbmenu; anywhere else nothing is pressed', { skip, timeout: 120000 }, async () => {
  const from = (await log()).length;
  const r = await post('/api/navigate', { route: 'netloader' });
  assert.ok(r.status !== 200 || !r.body.arrived, `it says it arrived: ${JSON.stringify(r.body)}`);
  assert.deepEqual(await pressed(from), []);
  // the pretend Switch opens hbmenu from its Album
  await testbed('press', 'down');
  for (let i = 0; !(await screen()).endsWith('/Album'); i++) { assert.ok(i < 10, await screen()); await testbed('press', 'right'); }
  await testbed('press', 'a');
  assert.equal(await screen(), 'hbmenu');
  await sleep(1000);
  await go('netloader', 'netloader');
});

test('asleep: nothing is pressed; the power button wakes it and the routes work again', { skip, timeout: 200000 }, async () => {
  await testbed('sleep');
  await until('NS2Bench sees that it sleeps', async () => JSON.stringify(await get('/api/status')).includes('asleep'));
  const from = (await log()).length;
  await post('/api/press', { buttons: ['A'] });
  assert.deepEqual(await pressed(from), []);
  const r = await post('/api/power', { action: 'wake' });
  assert.equal((await state()).power, 'on', JSON.stringify(r.body));
  await until('picture and board are back', healthy);
  await go('system_settings', 'settings');
});

test('an error screen becomes a result with its code', { skip, timeout: 120000 }, async () => {
  await press('B');
  await testbed('crash');
  const crash = await until('the result', async () => (await get('/api/reports')).reports.find((r) => r.crash && r.report), 60000);
  assert.match(crash.test, /2168-0002/);
  await press('A');
  await until('OK closes it', async () => (await screen()).startsWith('home'), 10000);
});

test('a hung console: a route does not claim to have arrived', { skip, timeout: 200000 }, async () => {
  await testbed('hang');
  const r = await post('/api/navigate', { route: 'controllers' });
  assert.ok(r.status !== 200 || !r.body.arrived, `it says it arrived: ${JSON.stringify(r.body)}`);
  await testbed('power-button');
  await until('picture and board are back', healthy);
  await go('home', 'home');
});

test('the board drops while a button is held: it is let go, and the next press counts once', { skip, timeout: 120000 }, async () => {
  const { logins } = (await state()).board, from = (await log()).length;
  assert.equal((await post('/api/hold', { buttons: ['X'] })).status, 200);
  await sleep(300);
  await testbed('board', 'drop');
  await until('everything is let go', async () => (await log()).slice(from).includes('everything let go'), 5000);
  await until('the board is back', async () => (await state()).board.logins > logins && healthy());
  await post('/api/release', {});
  await sleep(1500);
  const again = (await log()).length;
  await press('Y');
  await until('the next press', async () => (await pressed(again)).length > 0, 5000);
  assert.deepEqual(await pressed(again), ['Y']);
});

test('a board that restarts or refuses the login is noticed, and comes back by itself', { skip, timeout: 200000 }, async () => {
  const lost = async () => !(await get('/api/health')).input;
  await testbed('board', 'restart');
  await until('the restart is noticed', lost, 15000);
  await until('and it is back', healthy);
  await testbed('board', 'refuse');
  await until('the refused login is noticed', lost, 20000);
  await testbed('board', 'accept');
  await until('and it is back again', healthy, 60000);
});

test('no picture: a route is refused instead of pressed blindly', { skip, timeout: 200000 }, async () => {
  await testbed('picture', 'stopped');
  await until('the missing picture is noticed', async () => !(await get('/api/health')).video);
  const from = (await log()).length;
  const r = await post('/api/navigate', { route: 'controllers' });
  assert.notEqual(r.status, 200, JSON.stringify(r.body));
  assert.ok(!(await pressed(from)).includes('A'), 'nothing was chosen');
  await testbed('picture', 'live');
  await until('the picture is back', healthy, 60000);
  await go('controllers', 'controllers');
});

test('a late picture: the routes still open the right item', { skip, timeout: 200000 }, async () => {
  await testbed('picture-late', '1');
  await go('controllers', 'controllers');
  await go('system_settings', 'settings');
  await go('home', 'home');
});

test('a dimmed screen: a route wakes it first and still arrives', { skip, timeout: 200000 }, async () => {
  for (const [route, where] of [['controllers', 'controllers'], ['system_settings', 'settings'], ['home', 'home']]) {
    await testbed('dims', '5');
    await sleep(6000);
    await go(route, where);
  }
});
