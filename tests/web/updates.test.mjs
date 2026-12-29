// Settings → Updates through every state, with a stand-in for the desktop app's updater
// (native/crates/app/src/updates.rs) that answers as it does. The real engine serves the page.
//   node --test tests/web/updates.test.mjs
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug', process.platform === 'win32' ? 'ns2bench.exe' : 'ns2bench');
const PORT = 7850 + (process.pid % 100), BASE = `http://127.0.0.1:${PORT}`, UI = 'testuikey1234';
let engine, home, browser;

before(async () => {
  assert.ok(existsSync(exe), `build the engine first: ${exe}`);
  home = mkdtempSync(join(tmpdir(), 'ns2bench-upd-'));
  const cfg = join(home, 'config.json');
  writeFileSync(cfg, JSON.stringify({ server: { host: '127.0.0.1', port: PORT }, input: { backend: 'none' }, audio: { backend: 'none' }, video: { backend: 'none' } }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_CONFIG: cfg, NS2BENCH_UI_KEY: UI }, stdio: 'ignore' });
  for (let i = 0; ; i++) { if (await fetch(`${BASE}/api/status`).then((r) => r.ok, () => false)) break; assert.ok(i < 100, 'no engine'); await new Promise((r) => setTimeout(r, 200)); }
  browser = await chromium.launch();
});
after(async () => { await browser?.close(); engine?.kill(); if (home) rmSync(home, { recursive: true, force: true }); });

// fake: {password, manual, failed, checkFails, installFails, slow}; prefs: what the person set before
async function app(fake = {}, prefs = {}) {
  // (the engine keeps the page's settings: each test starts from its own)
  const clean = { 'ns2bench.update.skipped': '', 'ns2bench.update.notified': '', 'ns2bench.update.notifiedAt': '0', 'ns2bench.update.trayHint': '', 'ns2bench.update.quit': 'true', 'ns2bench.update.download2': 'true', 'ns2bench.lang': 'en', 'ns2bench.update.source': 'auto' };
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: 'en-US' }), p = await ctx.newPage(), errors = [];
  p.setDefaultTimeout(10000); p.on('pageerror', (e) => errors.push(String(e)));
  await p.addInitScript(({ fake, prefs, UI }) => {
    if (!sessionStorage.getItem('set')) { for (const [k, v] of Object.entries(prefs)) localStorage.setItem(k, v); sessionStorage.setItem('set', '1'); }
    window.__NS2BENCH_UI__ = UI;
    const st = { current_version: '0.0.1', latest_version: null, available: false, notes: '', message: '', downloaded: false, manual: false, password: !!fake.password, failed: fake.failed || null };
    let stop = null; window.fake = fake; window.calls = [];
    window.__TAURI__ = { core: { invoke: async (cmd, args) => {
      if (cmd !== 'update_action') return cmd === 'agent_action' ? [] : {};
      const a = args.action; if (a !== 'progress') window.calls.push(a);
      if (a === 'status') { const r = { ...st }; if (st.failed) st.failed = { ...st.failed, new: false }; return r; }
      if (a === 'progress') return { received: 5 * 1048576, total: 10 * 1048576 };
      if (a === 'cancel') { stop?.(); return {}; }
      if (a === 'check') { if (fake.checkFails) throw typeof fake.checkFails === 'string' ? fake.checkFails : 'offline'; Object.assign(st, { latest_version: '0.0.9', available: true, notes: '- new things', message: fake.manual ? 'Get it yourself' : 'Update available', manual: !!fake.manual, source: fake.source || 'GitHub' }); return { ...st }; }
      if (a === 'download') { const done = !fake.slow || await new Promise((r) => { stop = () => r(false); window.finish = () => r(true); }); st.downloaded = done; return { ...st }; }
      if (a === 'install') { if (fake.installFails) { if (fake.installFails !== 'closed') st.failed = { version: '0.0.9', reason: fake.installFails, new: false }; throw fake.installFails; } return { ...st, downloaded: false }; }
      return {};
    } } };
  }, { fake, prefs: { ...clean, ...prefs }, UI });
  // (what is saved on the computer wins over what a fresh browser holds; read anew at every load)
  writeFileSync(join(home, '.ns2bench', 'ui.json'), JSON.stringify({ ...clean, ...prefs }));
  await p.goto(`${BASE}/`, { waitUntil: 'domcontentloaded' }); // (the picture's stream never ends loading)
  await p.waitForFunction(() => window.calls?.includes('check'), null, { timeout: 15000 });
  await p.evaluate(() => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'updates' })));
  await p.waitForSelector('[data-pane="updates"]:not([hidden])');
  const title = (re) => p.waitForFunction((s) => new RegExp(s).test(document.querySelector('#update-title').textContent), re.source, { timeout: 8000 }).catch(async () => assert.match(await p.textContent('#update-title'), re));
  const buttons = () => p.$$eval('.update-card .field-row > *', (els) => els.filter((e) => !e.hidden).map((e) => e.textContent));
  const calls = () => p.evaluate(() => window.calls);
  return { p, title, buttons, calls, status: () => p.textContent('#update-status'), badge: () => p.$eval('#btn-update', (e) => e.classList.contains('badge')), done: async () => { assert.deepEqual(errors, []); await ctx.close(); } };
}

test('downloads by itself, then one button restarts into it', async () => {
  const a = await app();
  await a.title(/NS2Bench 0\.0\.9 is ready/);
  assert.deepEqual(await a.buttons(), ['Restart now', 'Check now', 'Skip this version']);
  assert.match(await a.status(), /Installed 0\.0\.1 · Latest 0\.0\.9 · It installs when you quit/);
  assert.equal(await a.badge(), true);
  if (process.env.SHOT) await a.p.screenshot({ path: process.env.SHOT });
  await a.p.click('#update-install');
  await a.p.waitForFunction(() => window.calls.includes('install'));
  assert.equal(await a.p.isVisible('#confirm'), false);
  await a.done();
});

test('Cancel stops a download, and it does not start again by itself', async () => {
  const a = await app({ slow: true });
  await a.title(/Downloading NS2Bench 0\.0\.9/);
  assert.deepEqual(await a.buttons(), ['Cancel']);
  await a.p.waitForFunction(() => /50%/.test(document.querySelector('#update-bytes').textContent));
  await a.p.click('#update-cancel');
  await a.title(/0\.0\.9 is available/);
  assert.deepEqual(await a.buttons(), ['Download update', 'Check now', 'Skip this version']);
  await a.p.evaluate(() => dispatchEvent(new Event('focus')));
  await a.p.waitForTimeout(500);
  assert.equal((await a.calls()).filter((c) => c === 'download').length, 1);
  await a.p.click('#update-download');
  await a.p.waitForFunction(() => window.calls.filter((c) => c === 'download').length === 2);
  await a.p.evaluate(() => window.finish());
  await a.title(/is ready/);
  await a.done();
});

test('a skipped version is not offered or installed on quit until asked again', async () => {
  const a = await app();
  await a.title(/is ready/);
  await a.p.click('#update-skip');
  await a.title(/You skipped NS2Bench 0\.0\.9/);
  assert.deepEqual(await a.buttons(), ['Check now', 'Offer it again']);
  assert.equal(await a.badge(), false);
  assert.equal((await a.calls()).at(-1), 'quit_install_off');
  await a.p.click('#update-skip');
  await a.title(/is ready/);
  assert.equal((await a.calls()).at(-1), 'quit_install_on');
  await a.done();
});

test('a .deb asks for the password: only the button installs, and closing the prompt changes nothing', async () => {
  const a = await app({ password: true, installFails: 'closed' });
  await a.title(/is ready/);
  assert.match(await a.status(), /asks for your password/);
  assert.equal(await a.p.isDisabled('#update-auto-quit'), true);
  assert.equal((await a.buttons())[0], 'Install and restart');
  await a.p.click('#update-install');
  await a.p.waitForFunction(() => window.calls.includes('install'));
  await a.title(/is ready/);
  assert.equal((await a.buttons())[0], 'Install and restart');
  await a.done();
});

test('an update that did not install is told at the next start, and tried again only when asked', async () => {
  const a = await app({ failed: { version: '0.0.9', reason: 'disk full', new: true } });
  await a.title(/0\.0\.9 didn’t install/);
  await a.p.waitForFunction(() => /didn’t install.*You still have 0\.0\.1/.test(document.querySelector('#toasts').textContent));
  await a.p.waitForFunction(() => !document.querySelector('#update-install').hidden);
  assert.match(await a.status(), /disk full/);
  assert.deepEqual(await a.buttons(), ['Try again', 'Download page', 'Check now', 'Skip this version']);
  assert.ok(!(await a.calls()).includes('install'));
  await a.p.click('#update-install');
  await a.p.waitForFunction(() => window.calls.includes('install'));
  await a.done();
});

test('an install that fails while the app is open says why and offers another try', async () => {
  const a = await app({ installFails: 'folder is read-only' });
  await a.title(/is ready/);
  await a.p.click('#update-install');
  await a.title(/didn’t install/);
  assert.equal((await a.status()).match(/folder is read-only/g).length, 1);
  assert.equal((await a.buttons())[0], 'Try again');
  await a.done();
});

test('offline: said in the pane without a toast; a copy that cannot update itself gets the page', async () => {
  const a = await app({ checkFails: true });
  await a.title(/Couldn’t check for updates/);
  assert.deepEqual(await a.buttons(), ['Download page', 'Check now']);
  assert.ok(!/offline/.test(await a.p.textContent('#toasts')));
  await a.done();
  const b = await app({ manual: true });
  await b.title(/is available/);
  assert.deepEqual(await b.buttons(), ['Download page', 'Check now', 'Skip this version']);
  assert.ok(!(await b.calls()).includes('download'));
  await b.done();
});

test('closed to the tray with an update waiting: told once', async () => {
  const a = await app();
  await a.title(/is ready/);
  await a.p.evaluate(() => document.dispatchEvent(new CustomEvent('ns2bench:to-tray')));
  await a.p.waitForFunction(() => localStorage.getItem('ns2bench.update.trayHint') === '0.0.9');
  await a.done();
});

test('where updates come from: chosen in Settings, kept, and said when it was SourceForge', async () => {
  const a = await app({ source: 'SourceForge' });
  await a.title(/is ready/);
  assert.match(await a.status(), /from SourceForge$/);
  assert.ok((await a.calls()).indexOf('source_auto') < (await a.calls()).indexOf('check'), 'told before the first check');
  await a.p.selectOption('#update-source', 'sourceforge');
  await a.p.waitForFunction(() => window.calls.lastIndexOf('check') > window.calls.indexOf('source_sourceforge') && window.calls.includes('source_sourceforge'));
  assert.equal(await a.p.evaluate(() => localStorage.getItem('ns2bench.update.source')), 'sourceforge');
  await a.done();
  const b = await app({}, { 'ns2bench.update.source': 'github' });
  await b.title(/is ready/);
  assert.equal(await b.p.inputValue('#update-source'), 'github');
  assert.ok((await b.calls()).includes('source_github') && !(await b.calls()).includes('source_auto'));
  assert.doesNotMatch(await b.status(), /SourceForge/);
  await b.done();
});

test('no answer from anywhere: plain words, and the download page that may still open', async () => {
  const a = await app({ checkFails: 'No answer from GitHub or SourceForge (GitHub did not answer)' });
  await a.title(/Couldn’t check for updates/);
  assert.match(await a.status(), /Neither GitHub nor SourceForge answered/);
  assert.deepEqual(await a.buttons(), ['Download page', 'Check now']);
  assert.match(await a.p.getAttribute('#update-page', 'href'), /^https:\/\/sourceforge\.net\//);
  await a.done();
});
