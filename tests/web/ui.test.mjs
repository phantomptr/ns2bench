// End-to-end UI test: the real engine with a synthetic video source, driven in
// headless Chromium. No console or input device needed.
//   cargo build -p ns2bench (in native/), then:
//   npm i --no-save --no-package-lock playwright@1.66.1 && npx playwright install chromium
//   node --test tests/web/
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug', process.platform === 'win32' ? 'ns2bench.exe' : 'ns2bench');
const PORT = 7650 + (process.pid % 200);
const BASE = `http://127.0.0.1:${PORT}`;
const UI_KEY = 'testuikey1234';
let engine, home, browser;

async function waitFor(fn, ms = 20000) {
  const end = Date.now() + ms;
  for (;;) {
    try { const v = await fn(); if (v) return v; } catch { /* not yet */ }
    if (Date.now() > end) throw new Error('timed out');
    await new Promise((r) => setTimeout(r, 200));
  }
}

before(async () => {
  assert.ok(existsSync(exe), `build the engine first: ${exe}`);
  home = mkdtempSync(join(tmpdir(), 'ns2bench-ui-'));
  const cfg = join(home, 'config.json');
  writeFileSync(cfg, JSON.stringify({
    server: { host: '127.0.0.1', port: PORT },
    input: { backend: 'none' }, audio: { backend: 'none' },
    video: { backend: 'ffmpeg', width: 640, height: 360, fps: 15, quality: 70,
      ffmpeg_input: ['-re', '-f', 'lavfi', '-i', 'testsrc2=size=640x360:rate=15'] },
  }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_CONFIG: cfg, NS2BENCH_UI_KEY: UI_KEY }, stdio: 'ignore' });
  await waitFor(async () => (await fetch(`${BASE}/api/status`)).ok);
  browser = await chromium.launch();
});

after(async () => {
  await browser?.close();
  engine?.kill();
  if (home) rmSync(home, { recursive: true, force: true });
});

async function page(opts = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, ...opts });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  p.on('console', (m) => { if (m.type() === 'error' && !/WebSocket|Failed to load resource/.test(m.text())) errors.push(m.text()); });
  // the link `ns2bench serve` prints: this browser is the person at the bench
  await p.goto(BASE + (opts.path || '/') + (opts.noKey ? '' : `${(opts.path || '').includes('?') ? '&' : '?'}ui=${UI_KEY}`));
  // saved choices from an earlier page are applied with one reload: wait until that is over
  await p.waitForFunction(() => window.__ns2benchPrefs === 'ready', null, { timeout: 15000 });
  return { p, errors, ctx };
}

/** Drag one console tile onto another. Now and then the browser the tests drive starts a drag and never ends
 *  it (1 in about 1300, and no mouse event reaches the page after that): only then, reload and drag again. */
async function dragTile(p, from, to) {
  for (let i = 0; i < 3; i++) {
    if (i) { await p.reload(); await p.waitForSelector('.console-tile >> nth=1'); }
    await p.evaluate(() => { window.dropped = false; document.addEventListener('drop', () => { window.dropped = true; }, { capture: true, once: true }); });
    await p.dragAndDrop(`.console-tile >> nth=${from}`, `.console-tile >> nth=${to}`);
    if (await p.waitForFunction(() => window.dropped, null, { timeout: 3000 }).then(() => true, () => false)) return;
  }
  throw new Error('no drop reached the page');
}

test('page loads without errors and video goes live', async () => {
  const { p, errors, ctx } = await page();
  await p.waitForFunction(() => document.querySelector('#pill-video')?.classList.contains('ok'), null, { timeout: 20000 });
  assert.match(await p.textContent('#pill-video'), /fps/);
  assert.match(await p.textContent('#pill-input'), /not set up/);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('every settings tab opens; status pills open the right tab', async () => {
  const { p, errors, ctx } = await page();
  await p.click('#btn-settings');
  for (const tab of ['devices', 'network', 'integrations', 'install', 'appearance', 'updates', 'help', 'about']) {
    await p.click(`[data-tab="${tab}"]`);
    assert.equal(await p.isVisible(`[data-pane="${tab}"]`), true, tab);
  }
  assert.match(await p.textContent('#about-version'), /^v\d+\.\d+\.\d+$/);
  await p.click('#settings-close');
  await p.click('#pill-input');
  await p.waitForSelector('[data-pane="devices"]:not([hidden])');
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('toolbar: notifications list, update and reconnect buttons, Thank you link', async () => {
  const { p, errors, ctx } = await page();
  // the engine's start-up notifications (if any) are listed; opening the bell marks them read
  await p.waitForFunction(() => document.querySelectorAll('#logview li').length > 0, null, { timeout: 10000 });
  await p.click('#btn-bell');
  assert.equal(await p.isVisible('#inbox'), true);
  await p.keyboard.press('Escape');
  assert.equal(await p.isVisible('#inbox'), false);
  assert.equal(await p.isVisible('#bell-count'), false);
  await p.click('#btn-update');
  await p.waitForSelector('[data-pane="updates"]:not([hidden])');
  await p.click('#settings-close');
  await p.click('#btn-refresh');
  await p.waitForFunction(() => document.querySelector('#pill-video')?.textContent.includes('fps'), null, { timeout: 15000 });
  assert.equal(await p.getAttribute('#btn-thanks', 'href'), 'https://ns2bench.phantomptr.com/#thanks');
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('themes apply and the toolbar toggle remembers light/dark choices', async () => {
  const { p, ctx } = await page({ colorScheme: 'dark' });
  await p.click('#btn-settings');
  await p.click('[data-tab="appearance"]');
  for (const t of ['light', 'peach', 'dark', 'oled']) {
    await p.click(`[data-theme-pick="${t}"]`);
    assert.equal(await p.getAttribute('html', 'data-theme'), t);
    assert.equal(await p.getAttribute(`[data-theme-pick="${t}"]`, 'aria-checked'), 'true');
  }
  await p.click('#settings-close');
  await p.click('#btn-theme');                                        // oled -> last light (peach)
  assert.equal(await p.getAttribute('html', 'data-theme'), 'peach');
  await p.click('#btn-theme');                                        // back to oled
  assert.equal(await p.getAttribute('html', 'data-theme'), 'oled');
  await ctx.close();
});

test('text size and accessibility settings apply and persist', async () => {
  const { p, ctx } = await page();
  await p.click('#btn-settings');
  await p.click('[data-tab="appearance"]');
  await p.click('[data-scale="1.25"]');
  assert.equal(await p.evaluate(() => document.documentElement.style.zoom), '1.25');
  await p.click('[data-motion="none"]');
  assert.equal(await p.getAttribute('html', 'data-motion'), 'none');
  for (const [box, attr, on] of [['#a11y-transparency', 'data-transparency', 'reduced'], ['#a11y-contrast', 'data-contrast', 'high'], ['#a11y-dyslexia', 'data-dyslexia', 'true']]) {
    await p.click(`label:has(${box})`);
    assert.equal(await p.getAttribute('html', attr), on, box);
  }
  await p.reload();
  assert.equal(await p.evaluate(() => document.documentElement.style.zoom), '1.25');
  assert.equal(await p.getAttribute('html', 'data-contrast'), 'high');
  await p.click('#btn-settings'); await p.click('[data-tab="appearance"]');
  await p.click('[data-scale="1"]'); await p.click('[data-motion="auto"]');
  assert.equal(await p.evaluate(() => document.documentElement.style.zoom), '');
  assert.equal(await p.getAttribute('html', 'data-motion'), null);
  await ctx.close();
});

test('languages translate the interface and switch back', async () => {
  const { p, ctx } = await page();
  await p.click('#btn-settings');
  await p.click('[data-tab="appearance"]');
  await p.selectOption('#lang-select', 'de');
  await p.waitForFunction(() => document.documentElement.lang === 'de');
  assert.equal((await p.textContent('#btn-settings')).trim(), 'Einstellungen');
  await p.selectOption('#lang-select', 'ja');
  await p.waitForFunction(() => document.documentElement.lang === 'ja');
  assert.equal((await p.textContent('#settings-title')).trim(), '設定');
  await p.selectOption('#lang-select', 'en');
  await p.waitForFunction(() => document.documentElement.lang === 'en');
  // the choice is saved by the engine before the next test opens a page
  for (let i = 0; (await (await fetch(`${BASE}/api/prefs`)).json())['ns2bench.lang'] !== 'en'; i++) {
    assert.ok(i < 50, 'English was not saved');
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.equal((await p.textContent('#btn-settings')).trim(), 'Settings');
  await ctx.close();
});

test('driving choices are limited to what the input device can do', async () => {
  const { p, ctx } = await page();
  await p.waitForFunction(() => document.querySelector('#pill-input')?.textContent.includes('Bridge'));
  // No Linux board: Pro Controller is unavailable; Controller + keyboard is the default.
  assert.equal(await p.getAttribute('#seg-usb [data-v=standard]', 'aria-checked'), 'true');
  assert.equal(await p.isDisabled('#seg-usb [data-v=pro]'), true);
  await p.click('#seg-kb [data-v=usb]');
  assert.equal(await p.getAttribute('#seg-kb [data-v=usb]', 'aria-checked'), 'true');
  await p.click('#seg-kb [data-v=pad]');
  assert.equal(await p.getAttribute('#seg-kb [data-v=pad]', 'aria-checked'), 'true');
  await ctx.close();
});

test('the fullscreen toolbar has every control', async () => {
  const { p, ctx } = await page();
  const acts = await p.$$eval('#fs-bar [data-fs]', (bs) => bs.map((b) => b.dataset.fs));
  assert.deepEqual(acts, ['pad', 'keys', 'sound', 'shot', 'clip', 'exit']);
  await ctx.close();
});

test('security: headers, cross-site and DNS-rebinding requests', async () => {
  const r = await fetch(`${BASE}/`);
  assert.equal(r.headers.get('x-frame-options'), 'DENY');
  assert.match(r.headers.get('content-security-policy'), /frame-ancestors 'none'/);
  const press = (headers) => fetch(`${BASE}/api/press`, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: '{"buttons":["A"]}' });
  assert.equal((await press({ origin: 'https://evil.example' })).status, 403);
  // Node's fetch sets Host from the URL; a raw request shows the rebinding check.
  const { request } = await import('node:http');
  const status = await new Promise((resolve, reject) => {
    const req = request({ host: '127.0.0.1', port: PORT, path: '/api/status', agent: false,
      headers: { host: `rebind.example:${PORT}`, connection: 'close' } }, (res) => { res.resume(); resolve(res.statusCode); });
    req.on('error', reject);
    req.end();
  });
  assert.equal(status, 403);
  // Scripts can't claim to be the person at the controls.
  const c = await fetch(`${BASE}/api/control`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"manual_only":false}' });
  assert.equal(c.status, 403);
});

test('choices are saved by the engine and come back in a fresh browser', async () => {
  const a = await page({ colorScheme: 'dark' });
  await a.p.click('#btn-settings');
  await a.p.click('[data-tab="appearance"]');
  await a.p.click('[data-theme-pick="peach"]');
  for (let i = 0; ; i++) {
    if ((await (await fetch(`${BASE}/api/prefs`)).json())['ns2bench.theme'] === 'peach') break;
    assert.ok(i < 50, 'the choice was not saved');
    await new Promise((r) => setTimeout(r, 100));
  }
  await a.ctx.close();
  // a different browser profile: nothing stored locally, the saved choice is applied
  const b = await page({ colorScheme: 'dark' });
  await b.p.waitForFunction(() => document.documentElement.dataset.theme === 'peach', null, { timeout: 10000 });
  await b.ctx.close();
  // scripts can't rewrite the page's preferences
  const r = await fetch(`${BASE}/api/prefs`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"ns2bench.theme":"\\"dark\\""}' });
  assert.equal(r.status, 403);
});

test('a page opened without the link from `ns2bench serve` can watch but is not the person at the bench', async () => {
  const { p, ctx } = await page({ noKey: true });
  await p.waitForFunction(() => document.querySelector('#pill-video')?.textContent.includes('fps'), null, { timeout: 15000 });
  // Block agents on is allowed for anyone; turning it off needs the key
  const on = await p.evaluate(async () => (await fetch('/api/control', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"manual_only":true}' })).status);
  assert.equal(on, 200);
  const off = await p.evaluate(async () => (await fetch('/api/control', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"manual_only":false}' })).status);
  assert.equal(off, 403);
  await ctx.close();
  const keyed = await page();
  const ok = await keyed.p.evaluate(async (k) => (await fetch('/api/control', { method: 'POST', headers: { 'content-type': 'application/json', 'X-NS2Bench-UI': k }, body: '{"manual_only":false}' })).status, UI_KEY);
  assert.equal(ok, 200);
  await keyed.ctx.close();
});

test('guidance: shortcuts, action search, confirm before installing, What’s new after an update', async () => {
  const { p, errors, ctx } = await page();
  await p.waitForFunction(() => document.querySelector('#pill-video')?.textContent.includes('fps'), null, { timeout: 15000 });
  assert.equal(await p.isVisible('#no-picture'), false);
  await p.keyboard.press('?');
  assert.equal(await p.isVisible('#shortcuts'), true);
  await p.keyboard.press('Escape');
  await p.keyboard.press('Control+k');
  await p.keyboard.type('agent');
  // the first hit is selected (its text is in whatever language an earlier test left)
  assert.equal(await p.locator('#palette-list li[aria-selected="true"]').count(), 1);
  await p.keyboard.press('Enter');
  await p.waitForSelector('[data-pane="integrations"]:not([hidden])');
  await p.waitForFunction(() => /\/mcp$/.test(document.querySelector('#mcp-url').textContent), null, { timeout: 5000 });
  // nothing is installed without saying what happens first
  await p.click('[data-tab="install"]');
  await p.fill('#board-host', 'board.example');
  await p.evaluate(() => { document.querySelector('#board-install').disabled = false; });
  await p.click('#board-install');
  await p.waitForSelector('#confirm[open]');
  await p.click('#confirm-cancel');
  await p.fill('#board-host', '');
  await p.click('#settings-close');
  // after an update (not a first install) the changes are shown once
  await p.evaluate(() => localStorage.setItem('ns2bench.lastSeenVersion', '0.0.1'));
  // saved by the engine before the reload reads it back
  for (let i = 0; (await (await fetch(`${BASE}/api/prefs`)).json())['ns2bench.lastSeenVersion'] !== '0.0.1'; i++) {
    assert.ok(i < 50, 'not saved');
    await new Promise((r) => setTimeout(r, 100));
  }
  await p.reload();
  await p.waitForSelector('#whatsnew[open]', { timeout: 10000 });
  assert.ok((await p.textContent('#whatsnew-body')).length > 50);
  // code inside bold text is code, not backticks
  assert.equal(await p.evaluate(async () => {
    const src = performance.getEntriesByType('resource').map((r) => r.name).find((n) => /\/settings\.js/.test(n)), el = document.createElement('div');
    (await import(src)).renderNotes(el, '- **`ns2bench send app.nro`** sends it');
    return el.innerHTML;
  }), '<ul><li><b><code>ns2bench send app.nro</code></b> sends it</li></ul>');
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('shared home network: pick an adapter, add consoles, get the console settings', async (t) => {
  if (process.platform === 'win32') { t.skip('the network helper runs on macOS and Linux'); return; }
  const list = await (await fetch(`${BASE}/api/network/interfaces`)).json();
  const iface = list.interfaces[0];
  if (!iface) { t.skip('no adapter with a private address on this machine'); return; }
  // a console address on the adapter's network that isn't this computer
  const [a, b, c, d] = iface.address.split('.').map(Number);
  const consoleIp = `${a}.${b}.${c}.${d === 250 ? 251 : 250}`;
  const { p, errors, ctx } = await page();
  // An earlier test leaves "What's new" due on the next load; it opens a moment after the page
  // (later on a slow machine). Close it whenever it opens.
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  await p.click('#btn-settings');
  await p.click('[data-tab="network"]');
  await p.selectOption('#network-topology', 'shared');
  await p.waitForSelector('#shared-setup:not([hidden])');
  // DHCP can't be turned on for a shared network
  assert.equal(await p.isDisabled('#network-dhcp'), true);
  await p.waitForFunction(() => document.querySelector('#shared-iface').options.length > 0);
  await p.selectOption('#shared-iface', iface.name);
  await p.fill('#shared-consoles', consoleIp);
  // Save waits for the three checks
  assert.equal(await p.isDisabled('#shared-save'), true);
  for (const box of await p.$$('.shared-check')) await box.check();
  assert.equal(await p.isDisabled('#shared-save'), false);
  await p.click('#shared-save');
  if (list.forwarding_off) {
    await p.waitForSelector('#shared-settings tr');
    const cells = await p.$$eval('#shared-settings tr td', (tds) => tds.map((td) => td.textContent));
    // console, IP, mask, gateway (itself), DNS (this computer)
    assert.deepEqual([cells[0], cells[1], cells[3], cells[4]], [consoleIp, consoleIp, consoleIp, iface.address]);
    const n = await (await fetch(`${BASE}/api/network`)).json();
    assert.equal(n.controls.topology, 'shared');
    assert.equal(n.controls.dhcp, false);
    assert.deepEqual(n.shared.consoles, [consoleIp]);
  } else {
    // a machine that forwards (Docker hosts often do) is refused, and says why
    await p.waitForFunction(() => /forwarding/i.test(document.body.textContent));
  }
  // a script without the page's key can't set it up
  const r = await fetch(`${BASE}/api/network/shared`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ interface: iface.name, consoles: [consoleIp] }) });
  assert.equal(r.status, 403);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a message shown over Settings can be closed with its ×', async () => {
  const { p, errors, ctx } = await page();
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  await p.click('#btn-settings');
  await p.evaluate(async () => (await import('/static/ui.js')).toast('test message', 'error'));
  await p.waitForSelector('.toast.error');
  await p.click('.toast.error .x');
  await p.waitForSelector('.toast.error', { state: 'detached', timeout: 3000 });
  // and once Settings is closed, a new one still shows and closes on the page
  await p.click('#settings-close');
  await p.evaluate(async () => (await import('/static/ui.js')).toast('second', 'error'));
  await p.click('.toast.error .x');
  await p.waitForSelector('.toast.error', { state: 'detached', timeout: 3000 });
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('shared home network: a console that is not on the picked adapter’s network is flagged before saving', async (t) => {
  if (process.platform === 'win32') { t.skip('the network helper runs on macOS and Linux'); return; }
  const list = await (await fetch(`${BASE}/api/network/interfaces`)).json();
  if (!list.interfaces[0]) { t.skip('no adapter with a private address on this machine'); return; }
  const { p, errors, ctx } = await page();
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  await p.click('#btn-settings');
  await p.click('[data-tab="network"]');
  await p.selectOption('#network-topology', 'shared');
  await p.waitForFunction(() => document.querySelector('#shared-iface').options.length > 0);
  await p.selectOption('#shared-iface', list.interfaces[0].name);
  await p.fill('#shared-consoles', '203.0.113.5');      // a documentation address: on no adapter
  for (const box of await p.$$('.shared-check')) await box.check();
  await p.waitForSelector('#shared-mismatch:not([hidden])');
  assert.match(await p.textContent('#shared-mismatch'), /203\.0\.113\.5/);
  assert.equal(await p.isDisabled('#shared-save'), true);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('several consoles: add one, switch the view, input only goes where the controller is', async () => {
  const { p, errors, ctx } = await page();
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  // one console: its tile and "+ Add console" are already under the picture, and the tile opens the form
  await p.waitForSelector('#console-bar:not([hidden]) .console-thumb[data-console]');
  assert.equal(await p.locator('.console-thumb[data-console]').count(), 1);
  assert.equal(await p.isHidden('#console-note'), true);
  await p.click('.console-thumb.add');
  await p.waitForSelector('#consoles-list .console-card');
  await p.waitForFunction(() => document.activeElement?.id === 'console-add-name');
  // only a name is needed (the card, address and colour can come later); colours are dots to click
  await p.fill('#console-add-name', 'Switch 1');
  await p.click('#console-add-color >> xpath=.. >> .swatch[data-color="#1edc00"]');
  assert.equal(await p.inputValue('#console-add-color'), '#1edc00');
  await p.click('#console-add');
  await p.waitForFunction(() => document.querySelectorAll('#consoles-list .console-card').length === 2);
  let list0 = await (await fetch(`${BASE}/api/consoles`)).json();
  const added = list0.consoles[1];
  assert.equal(added.color, '#1edc00');
  assert.ok(!added.video?.device, 'no card yet, and not the first console\'s');
  // its card, later (as its settings would; the test source stands in for a card)
  const set = await p.evaluate(async (id) => (await (await import('/static/client.js')).apiFetch('/api/video', { method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-NS2Bench-Console': id }, body: JSON.stringify({ device: 'test-card-2' }) })).status, added.id);
  assert.equal(set, 200);
  await p.evaluate(async (id) => (await import('/static/client.js')).apiFetch('/api/consoles', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'update', id, model: 'switch1', network_ip: '192.168.86.252' }) }), added.id);
  await p.click('#settings-close');
  // each tile opens its own settings
  await p.waitForSelector('.console-tile >> nth=1 >> .edit');
  await p.click('.console-tile >> nth=1 >> .edit');
  await p.waitForFunction((id) => document.activeElement?.closest('[data-console]')?.dataset.console === id, added.id);
  await p.click('#settings-close');
  // two tabs, the controller on the first
  await p.waitForSelector('#console-bar:not([hidden]) .console-thumb[data-console] >> nth=1', { timeout: 10000 });
  // each console's small live picture fills in, and 🎮 marks the one with the controller
  await p.waitForFunction(() => [...document.querySelectorAll('.console-thumb img')].every((i) => i.naturalWidth > 0), null, { timeout: 15000 });
  assert.equal(await p.locator('.console-thumb[data-console] >> nth=0 >> .controller-badge').count(), 1);
  const list = await (await fetch(`${BASE}/api/consoles`)).json();
  assert.equal(list.consoles.length, 2);
  const [first, second] = list.consoles;
  assert.equal(list.controller_on, first.id);
  assert.equal(second.model, 'switch1');
  // following off: watching another console leaves the shared controller where it is
  await p.evaluate(async (on) => (await import('/static/client.js')).apiFetch('/api/consoles', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'settings', controller_follows_view: on }) }), false);
  // watching the second: the drawn controller can't press there
  // (its video settings take a moment to load: until then the form still holds the first
  // console's values and must not be changeable, or they would be saved to this console)
  await p.route('**/api/video', async (route) => {
    if (route.request().method() === 'GET') await new Promise((r) => setTimeout(r, 1200));
    await route.continue();
  });
  await p.click('.console-thumb[data-console] >> nth=1');
  await p.waitForSelector('.console.input-elsewhere');
  await p.waitForFunction(() => document.querySelector('#v-fps').disabled && document.querySelector('#v-device').disabled);
  // the panel's video settings are this console's own (its card), not the first console's
  await p.waitForFunction(() => document.querySelector('#v-device').value === 'test-card-2' && !document.querySelector('#v-fps').disabled);
  await p.unroute('**/api/video');
  // a gamepad button held here is refused, and stays refused: nothing goes out a second later
  const leaked = await p.evaluate(async () => {
    let sent = 0;
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      try { const m = JSON.parse(data); if (m.t === 'state' && (m.buttons || m.dpad)) sent++; } catch { /* not ours */ }
      return send.call(this, data);
    };
    const real = navigator.getGamepads;
    Object.defineProperty(navigator, 'getGamepads', { configurable: true, writable: true, value: real });
    navigator.getGamepads = () => [{ buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: i === 0 })), axes: [0, 0, 0, 0] }];
    await new Promise((r) => setTimeout(r, 2600));
    const seen = document.querySelector('#pill-pad').textContent;
    navigator.getGamepads = real; WebSocket.prototype.send = send;
    return { sent, seen };
  });
  assert.match(leaked.seen, /1/, 'the page should have seen the test gamepad');
  assert.equal(leaked.sent, 0, 'a refused gamepad press was sent by the keep-alive');
  // a freshly loaded page saves video changes too (its form loads before the first status)
  await p.reload();
  await p.waitForFunction(() => !document.querySelector('#v-quality').disabled && document.querySelector('#v-device').value === 'test-card-2', null, { timeout: 15000 });
  await p.evaluate(() => { const q = document.querySelector('#v-quality'); q.value = String(Number(q.value) - 5); q.dispatchEvent(new Event('change')); });
  await p.waitForFunction(() => /Saved/.test(document.querySelector("#v-note").textContent), null, { timeout: 8000 });
  await p.waitForSelector('.console.input-elsewhere');
  assert.match(await p.textContent('#console-note'), /Switch 1/);
  // an agent pressing on the console without the controller is refused, with why
  const r = await fetch(`${BASE}/api/press`, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-NS2Bench-Console': second.id },
    body: JSON.stringify({ buttons: ['A'] }) });
  assert.equal(r.status, 409);
  assert.match(await r.text(), /plugged into/);
  // its own picture is there
  await waitFor(async () => (await fetch(`${BASE}/api/screenshot?console=${second.id}`)).ok);
  // the person moves the cable and says so
  await p.click('#console-note-actions button');
  await waitFor(async () => (await (await fetch(`${BASE}/api/consoles`)).json()).controller_on === second.id);
  await p.waitForFunction(() => !document.querySelector('.console').classList.contains('input-elsewhere'));
  // a script can't move the controller or add consoles: only the person at the page
  const w = await fetch(`${BASE}/api/consoles`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ action: 'controller', id: first.id }) });
  assert.equal(w.status, 403);
  // following on (the default): looking at another console says where the cable still is, and
  // moves nothing: a press would arrive in the wrong console. The person saying so moves it.
  await p.evaluate(async (on) => (await import('/static/client.js')).apiFetch('/api/consoles', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'settings', controller_follows_view: on }) }), true);
  const followed = p.waitForResponse((r) => r.url().endsWith('/api/consoles') && r.request().method() === 'POST' && /"follow"/.test(r.request().postData()));
  await p.click('.console-thumb[data-console] >> nth=0');
  const said = await followed;
  assert.equal(said.status(), 409);
  assert.match(await said.text(), /still plugged into .* move its cable to .*The controller is plugged in here/);
  assert.equal((await (await fetch(`${BASE}/api/consoles`)).json()).controller_on, second.id);
  if (await p.locator('#confirm[open]').count()) await p.click('#confirm-ok');
  await p.click('#console-note-actions button');
  await waitFor(async () => (await (await fetch(`${BASE}/api/consoles`)).json()).controller_on === first.id);
  // the pictures can be hidden: name chips, still one click to switch, remembered
  await p.click('.strip-toggle');
  await p.waitForSelector('.console-chip[data-console]');
  assert.equal(await p.locator('.console-thumb[data-console]').count(), 0);
  await p.click('.strip-toggle');
  await p.waitForSelector('.console-thumb[data-console]');
  // drag the first console onto the second: it lands after it; and back again
  const order = async () => (await (await fetch(`${BASE}/api/consoles`)).json()).consoles.map((c) => c.id);
  await dragTile(p, 0, 1);
  await waitFor(async () => (await order()).join() === [second.id, first.id].join());
  // (the page too, before the tiles are taken by their place again)
  await p.waitForFunction((id) => document.querySelector('.console-tile').dataset.console === id, second.id);
  await dragTile(p, 1, 0);
  await waitFor(async () => (await order()).join() === [first.id, second.id].join());
  // back to one console
  await p.click('.console-thumb[data-console] >> nth=0');
  await p.click('#btn-settings');
  await p.click('[data-tab="consoles"]');
  await p.waitForSelector('#consoles-list .console-card >> nth=1');
  await p.click('#consoles-list .console-card >> nth=1 >> button.danger');
  await p.waitForSelector('#confirm[open]');
  await p.click('#confirm-ok');
  await waitFor(async () => (await (await fetch(`${BASE}/api/consoles`)).json()).consoles.length === 1);
  await p.click('#settings-close');
  await p.waitForFunction(() => document.querySelectorAll('.console-thumb[data-console]').length === 1);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('clicks, keys and settings go where they were meant', async () => {
  const { p, errors, ctx } = await page();
  await p.waitForSelector('#log-sources .chip');
  // log filter chips stay the same elements while lines arrive (a replaced one loses its click)
  await p.evaluate(() => { window.chip = document.querySelector('#log-levels .chip.lvl-warn'); window.chip.focus(); });
  const before = Number(await p.textContent('#log-sources .chip .n'));
  for (let i = 0; i < 3; i++) await fetch(`${BASE}/api/control`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ screen_log: false }) });
  await p.waitForFunction((n) => Number(document.querySelector('#log-sources .chip .n').textContent) > n, before);
  assert.ok(await p.evaluate(() => window.chip.isConnected && document.activeElement === window.chip));
  // the "No picture" card's buttons are the page's: the console's keys and mouse leave them alone
  const taken = await p.evaluate(() => {
    document.querySelector('#no-picture').hidden = false;
    const b = document.querySelector('#no-picture-video');
    b.focus();
    return ['keydown', 'keyup'].map((type) => !b.dispatchEvent(new KeyboardEvent(type, { code: 'Tab', bubbles: true, cancelable: true })));
  });
  assert.deepEqual(taken, [false, false]);
  // one video setting changed: only that one is sent (another window may have changed the rest)
  await p.waitForFunction(() => !document.querySelector('#v-quality').disabled);
  const sent = p.waitForRequest((r) => r.url().endsWith('/api/video') && r.method() === 'POST');
  await p.evaluate(() => { const q = document.querySelector('#v-quality'); q.value = 75; q.dispatchEvent(new Event('input')); q.dispatchEvent(new Event('change')); });
  assert.deepEqual(JSON.parse((await sent).postData()), { quality: 75 });
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('top buttons: half span by default, full span from Appearance, remembered', async () => {
  const { p, errors, ctx } = await page();
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  // (relative to the Joy-Con's own height: the drawn console resizes while the page settles,
  // e.g. when the console strip appears, and a slow machine may measure on either side of that)
  const reach = () => p.evaluate(() => {
    const j = document.querySelector('.joycon.left').getBoundingClientRect();
    return (document.querySelector('.joycon.left .shoulders').getBoundingClientRect().right - j.right) / j.height * 400;
  });
  // the layout settled: the drawn console keeps its size for half a second
  await p.waitForFunction(() => {
    const h = document.querySelector('.joycon.left')?.getBoundingClientRect().height;
    const w = window.__jcSize ??= { h, t: performance.now() };
    if (w.h !== h) { window.__jcSize = { h, t: performance.now() }; return false; }
    return performance.now() - w.t > 500;
  }, null, { timeout: 10000, polling: 100 });
  const half = await reach();
  assert.ok(half > 20, `L reaches in over the screen (${half}px)`);
  await p.click('#btn-settings');
  await p.click('[data-tab="appearance"]');
  await p.click('#shoulder-choices [data-shoulders="full"]');
  assert.equal(await p.evaluate(() => document.documentElement.dataset.shoulders), 'full');
  const full = await reach();
  assert.ok(full > half * 1.6, `full span reaches further (${full} vs ${half})`);
  // no top button covers the screen itself
  const overlap = await p.evaluate(() => {
    const screen = document.querySelector('#screen').getBoundingClientRect();
    return [...document.querySelectorAll('.joycon .pill')].some((b) => { const r = b.getBoundingClientRect(); return r.bottom > screen.top + 1 && r.right > screen.left && r.left < screen.right; });
  });
  assert.equal(overlap, false);
  await p.click('#shoulder-choices [data-shoulders="half"]');
  await p.click('#settings-close');
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('right panel follows the shown console: its card, the controller chain, its network', async () => {
  const { p, errors, ctx } = await page();
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  // the console card: its name, and the chain from this computer (no input device in tests)
  await p.waitForSelector('#panel-console:not([hidden])');
  const list = await (await fetch(`${BASE}/api/consoles`)).json();
  const c = list.consoles[0];
  assert.equal(await p.textContent('#pc-name'), c.name);
  await p.waitForSelector('#chain li >> nth=1');
  assert.match(await p.textContent('#chain'), /Computer/);
  assert.match(await p.textContent('#chain-why'), /no input device/i);
  // the network card asks for the address, then shows it once set
  await p.waitForSelector('#panel-network:not([hidden]) #pn-addr:not([hidden])');
  await p.evaluate(async (id) => (await import('/static/client.js')).apiFetch('/api/consoles', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'update', id, network_ip: '192.168.86.251' }) }), c.id);
  await p.waitForFunction(() => /192\.168\.86\.251/.test(document.querySelector('#pn-rows').textContent), null, { timeout: 15000 });
  assert.equal(await p.isHidden('#pn-addr'), true);
  // Edit opens this console's settings, at its name
  await p.click('#pc-edit');
  await p.waitForFunction((id) => document.activeElement?.closest('[data-console]')?.dataset.console === id, c.id);
  await p.click('#settings-close');
  // picture shortcuts mirror the top bar's sound button
  await p.click('#btn-sound');
  await p.waitForFunction(() => document.querySelector('#p-sound').getAttribute('aria-pressed') === 'true');
  await p.click('#p-sound');
  await p.waitForFunction(() => document.querySelector('#btn-sound').getAttribute('aria-pressed') === 'false');
  // put the address back as it was
  await p.evaluate(async (id) => (await import('/static/client.js')).apiFetch('/api/consoles', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'update', id, network_ip: '' }) }), c.id);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('keep the console awake: off by default, a switch under the shared controller, saved', async () => {
  const { p, errors, ctx } = await page();
  const awake = async () => (await (await fetch(`${BASE}/api/consoles`)).json()).keep_awake;
  assert.equal(await awake(), false);
  await p.click('#btn-settings');
  await p.click('[data-tab="consoles"]');
  const toggle = p.locator('.console-shared label', { hasText: 'Keep the console awake' }).locator('input');
  await toggle.waitFor();
  assert.equal(await toggle.isChecked(), false);
  await toggle.click();
  await waitFor(async () => (await awake()) === true);
  if (process.env.NS2BENCH_SHOT) await p.locator('.console-shared').screenshot({ path: process.env.NS2BENCH_SHOT });
  await toggle.click();
  await waitFor(async () => (await awake()) === false);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a choice made just before a reload survives a save that lands late', async () => {
  const { p, ctx } = await page();
  // the save is held back: the reloaded page reads the file before it lands
  let hold = false;
  await ctx.route('**/api/prefs', async (route) => {
    if (hold && route.request().method() === 'POST') await new Promise((r) => setTimeout(r, 2500));
    await route.continue().catch(() => {});
  });
  await p.click('#btn-settings');
  await p.click('[data-tab="appearance"]');
  // the file already holds another size (the race only matters then)
  await p.click('[data-scale="1.1"]');
  await waitFor(async () => Object.values(await (await fetch(`${BASE}/api/prefs`)).json()).includes('1.1'));
  hold = true;
  await p.click('[data-scale="1.25"]');
  await p.waitForTimeout(700);           // its save is on its way (held back), not in the file yet
  await p.reload();
  await p.waitForFunction(() => window.__ns2benchPrefs === 'ready', null, { timeout: 15000 });
  assert.equal(await p.evaluate(() => document.documentElement.style.zoom), '1.25');
  // and the file gets it in the end
  await waitFor(async () => Object.values(await (await fetch(`${BASE}/api/prefs`)).json()).includes('1.25'));
  await ctx.unroute('**/api/prefs');
  await p.click('#btn-settings'); await p.click('[data-tab="appearance"]');
  await p.click('[data-scale="1"]');
  assert.equal(await p.evaluate(() => document.documentElement.style.zoom), '');
  await waitFor(async () => !Object.values(await (await fetch(`${BASE}/api/prefs`)).json()).includes('1.25'));
  await ctx.close();
});

// A Bridge that only listens: says it is ready (in the mode a Switch 2 needs, so none is asked for), answers pings, and keeps what it was sent.
async function fakeBridge() {
  const pads = [], socks = new Set();
  const server = createServer((s) => {
    socks.add(s);
    let rest = '';
    s.on('error', () => {});
    s.on('data', (d) => {
      const lines = (rest + d).split('\n');
      rest = lines.pop();
      for (const l of lines) {
        const m = JSON.parse(l);
        if ('hello' in m) s.write('{"ok":"ready","udc":"configured","mode":"pro","devices":["pad"],"log_seq":0}\n');
        if (m.ping) s.write(`{"pong":${m.ping},"udc":"configured"}\n`);
        if (m.pad) pads.push({ t: Date.now(), pad: m.pad });
      }
    });
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  return { pads, port: server.address().port, close: () => { for (const s of socks) s.destroy(); server.close(); } };
}

test('tests & clips: record what is played, save it, run it, stop one, see results, clips', async () => {
  const bridge = await fakeBridge();
  const { p, errors, ctx } = await page();
  await p.evaluate(() => {
    const d = document.querySelector('#whatsnew');
    new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true, attributeFilter: ['open'] });
    if (d.open) d.close();
  });
  const post = (path, body) => p.evaluate(async ([u, b]) => {
    const r = await (await import('/static/client.js')).apiFetch(u, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(b) });
    return { status: r.status, text: await r.text() };
  }, [path, body]);
  const input = (await (await fetch(`${BASE}/api/input`)).json());
  try {
    // no Bridge: said, and nothing starts
    await p.click('#btn-tests');
    await p.waitForSelector('#lib-tests li >> nth=2');
    await p.click('#test-record');
    await p.waitForSelector('.toast.error');
    await p.click('.toast.error .x');
    await p.click('#library-close');

    const set = await post('/api/input', { backend: 'hidd', host: '127.0.0.1', port: bridge.port });
    assert.equal(set.status, 200, set.text);
    await p.waitForFunction(() => document.querySelector('#pill-input').classList.contains('ok'), null, { timeout: 15000 });
    const A = 4, L = 16, held = (b) => bridge.pads.some((x) => x.pad[0] & b);

    // record: A tapped, then L held while A is tapped
    await p.click('#btn-tests');
    await p.click('#test-record');
    await p.waitForSelector('#run-bar.rec:not([hidden])');
    assert.equal(await p.evaluate(() => document.activeElement.id), 'screen', 'ready to play');
    await p.waitForTimeout(400);
    await p.keyboard.press('KeyL', { delay: 120 });
    await p.waitForTimeout(300);
    await p.keyboard.down('KeyQ');
    await p.waitForTimeout(150);
    await p.keyboard.press('KeyL', { delay: 120 });
    await p.waitForTimeout(150);
    await p.keyboard.up('KeyQ');
    await p.waitForFunction(() => /Presses: 3/.test(document.querySelector('#run-text').textContent), null, { timeout: 5000 });
    const during = await post('/api/test', { id: 'example-all-buttons' });
    assert.equal(during.status, 409, 'no test while recording');
    await p.click('#run-stop');
    await p.waitForSelector('[data-view="edit"]:not([hidden])');
    const steps = await p.locator('#test-steps li').allTextContents();
    assert.deepEqual(steps.map((s) => s.replace(/ ·.*|then wait.*|×/g, '')), ['Press A', 'Hold L', 'Press A', 'Let go L'], steps.join('|'));

    // Esc asks first; the name is needed
    await p.keyboard.press('Escape');
    await p.waitForSelector('#confirm[open]');
    await p.click('#confirm-cancel');
    await p.click('#test-save');
    await p.waitForSelector('.toast.error');
    await p.click('.toast.error .x');
    await p.fill('#test-name', 'My <b>run</b>');
    await p.click('#test-save');
    await p.waitForSelector('[data-view="tests"]:not([hidden])');
    const mine = p.locator('#lib-tests > li', { hasText: 'My <b>run</b>' });
    await mine.first().waitFor(); // (the list is shown first, then loaded)
    assert.equal(await mine.count(), 1);

    // run it: the console gets the same presses again, with their timing
    const from = bridge.pads.length;
    await mine.getByRole('button', { name: 'Run' }).click();
    await p.waitForSelector('.toast.ok:has-text("Test passed")');
    const played = bridge.pads.slice(from).filter((x, i, all) => i === 0 || x.pad[0] !== all[i - 1].pad[0]);
    const seen = played.map((x) => x.pad[0]).join().replace(/^0,/, '');
    assert.equal(seen, [A, 0, L, L | A, L, 0].join());
    // (as long as when it was recorded; a busy machine can only make it longer)
    const hold = (list) => { const i = list.findIndex((x) => x.pad[0] === A); return list.slice(i).find((x) => x.pad[0] !== A).t - list[i].t; };
    const [was, now] = [hold(bridge.pads.slice(0, from)), hold(played)];
    assert.ok(now > was - 40 && now < was + 400, `A held ${now} ms, recorded ${was} ms`);
    await p.click('.toast.ok:has-text("Test passed") button >> nth=0');                                  // "See the result"
    await p.waitForSelector('#lib-result .lib-mark.ok');
    await p.click('#library-close');

    // a check that fails: the result says which, with a picture and a clip
    await p.click('#btn-tests');
    await mine.getByRole('button', { name: 'Edit' }).click();
    await p.click('#test-json summary');
    await p.waitForFunction(() => document.querySelector('#test-text').value.length > 10);
    await p.fill('#test-text', '[{"expect_text": "no such words", "timeout_ms": 300}]');
    await p.click('#test-name');
    await p.waitForFunction(() => document.querySelector('#test-steps .lib-check input')?.value === 'no such words');
    await p.click('#test-save');
    await p.waitForSelector('[data-view="tests"]:not([hidden])');
    await mine.getByRole('button', { name: 'Run' }).click();
    await p.waitForSelector('.toast.error:has-text("Test failed")', { timeout: 60000 });
    await p.click('.toast.error:has-text("Test failed") button >> nth=0');
    await p.waitForSelector('#lib-result .failed');
    await p.waitForFunction(() => document.querySelector('.lib-shots img')?.naturalWidth > 0);
    const clip = await p.getAttribute('#lib-result video', 'src');
    const part = await fetch(clip, { headers: { Range: 'bytes=0-99' } });
    assert.equal(part.status, 206);
    assert.match(part.headers.get('content-range'), /^bytes 0-99\/\d+$/);
    assert.equal((await part.arrayBuffer()).byteLength, 100);
    // both runs are listed; the page deletes one
    await p.click('[data-lib="results"]');
    await p.waitForSelector('#lib-results li >> nth=1');
    const before = await p.locator('#lib-results li').count();
    await p.click('#lib-results .lib-row >> nth=0');
    await p.getByRole('button', { name: 'Delete' }).click();
    await p.click('#confirm-ok');
    await p.waitForFunction((n) => document.querySelectorAll('#lib-results li').length === n - 1, before);
    await p.click('#library-close');

    // Stop works in the middle of a hold, and lets go
    const long = await post('/api/tests', { test: { name: 'Long', steps: [{ hold: ['ZL'] }, { press: ['B'], hold_ms: 9000 }, { wait_ms: 20000 }] } });
    assert.equal(long.status, 200, long.text);
    await p.click('#btn-tests');
    await p.locator('#lib-tests > li', { hasText: 'Long' }).getByRole('button', { name: 'Run' }).click();
    await waitFor(() => held(2));
    for (const [path, body] of [['/api/test/stop', {}], ['/api/press', { buttons: ['X'] }], ['/api/control', { usb_mode: 'standard' }], ['/api/power', { action: 'wake' }]]) {
      const r = await fetch(BASE + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
      assert.equal(r.status, 409, `${path} waits for the person's test`);
    }
    const t0 = Date.now();
    await p.click('#run-stop');
    await p.waitForSelector('#run-bar', { state: 'hidden' });
    assert.ok(Date.now() - t0 < 3000, 'stopped at once');
    await waitFor(() => bridge.pads.at(-1).pad[0] === 0, 3000);

    // clips: listed, and deleted by the page only
    assert.equal((await post('/api/clip', { label: 'ui-test' })).status, 200);
    const [{ name }] = await (await fetch(`${BASE}/api/clips`)).json();
    for (const [path, body] of [['/api/clips/delete', { name }], ['/api/tests', { test: { name: 'x', steps: [{ wait_ms: 1 }] } }], ['/api/tests/delete', { id: 'long' }], ['/api/record', { action: 'start' }]]) {
      const r = await fetch(BASE + path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
      assert.equal(r.status, 403, `${path} is for the page`);
    }
    await p.click('#btn-tests');
    await p.click('[data-lib="clips"]');
    const row = p.locator('#lib-clips li', { hasText: name });
    await row.getByRole('button', { name: 'Delete' }).click();
    await p.click('#confirm-ok');
    await row.waitFor({ state: 'detached' });
    assert.deepEqual(errors, []);
  } finally {
    await post('/api/input', input.settings ?? { backend: 'none' });
    bridge.close();
    await ctx.close();
  }
});

test('the test editor loses nothing: typos, Esc, pauses, waits; large text fits the window', async () => {
  const { p, errors, ctx } = await page();
  await p.evaluate(() => { const d = document.querySelector('#whatsnew'); new MutationObserver(() => { if (d.open) d.close(); }).observe(d, { attributes: true }); if (d.open) d.close(); });
  // nothing is cut off at any text size
  for (const z of ['1.4', '1.25', '0.8', '1']) {
    await p.evaluate(async (v) => (await import('/static/appearance.js')).applyScale(v), z);
    await p.waitForFunction(() => { const r = document.querySelector('.panel').getBoundingClientRect(); return Math.abs(r.bottom - innerHeight) < 60 && document.querySelector('.logs-card').getBoundingClientRect().bottom <= innerHeight + 1; }, null, { timeout: 5000 });
  }
  await p.evaluate(async () => (await import('/static/client.js')).apiFetch('/api/tests', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ test: { name: 'Editor', steps: [{ press: ['A'], hold_ms: 100, wait_ms: 500 }, { expect_text: 'x', wait_ms: 5000 }, { press: ['B'] }] } }) }));
  const saved = async () => (await (await fetch(`${BASE}/api/tests/editor`)).json()).test;
  const edit = async () => { await p.click('#btn-tests'); await p.locator('#lib-tests > li', { hasText: 'Editor' }).getByRole('button', { name: 'Edit' }).click(); };
  await edit();
  // removing the check keeps the pause that came after it
  await p.click('#test-steps li >> nth=1 >> .lib-x');
  assert.equal(await p.inputValue('#test-steps li >> nth=0 >> .lib-wait input'), '5.5');
  await p.fill('#test-steps li >> nth=1 >> .lib-wait input', '0.4');
  // Esc again and again: the browser gives up asking, the editor does not
  for (let i = 0; i < 9; i++) { await p.keyboard.press('Escape'); await p.waitForTimeout(60); }
  // (closed by the browser, the editor comes straight back and takes the question with it: let that end first)
  await p.waitForTimeout(400);
  if (await p.isVisible('#confirm')) await p.click('#confirm-cancel');
  assert.equal(await p.isVisible('[data-view="edit"]'), true, 'the editor is still there');
  await p.click('#test-save');
  await p.waitForSelector('[data-view="tests"]:not([hidden])');
  assert.deepEqual((await saved()).steps, [{ hold_ms: 100, press: ['A'], wait_ms: 5500 }, { press: ['B'], wait_ms: 400 }]);
  // a typo in the JSON is said, and Save does not go past it
  await p.click('#library-close');
  await edit();
  await p.click('#test-json summary');
  await p.waitForFunction(() => document.querySelector('#test-text').value.length > 10);
  await p.fill('#test-text', '[{"press": ["X"]');
  await p.click('#test-save');
  await p.waitForSelector('.toast.error');
  assert.equal(await p.isVisible('[data-view="edit"]'), true);
  assert.equal((await saved()).steps.length, 2, 'not saved');
  await p.fill('#test-text', '[{"press": ["X"]}]');
  await p.click('#test-save');
  await p.waitForSelector('[data-view="tests"]:not([hidden])');
  assert.deepEqual((await saved()).steps, [{ press: ['X'] }]);
  // what was typed is shown to the page only
  await p.evaluate(async () => (await import('/static/client.js')).apiFetch('/api/tests', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ test: { name: 'Typed', steps: [{ key: 'Q' }, { type: 'secret' }, { key: 'ENTER' }] } }) }));
  const typed = async (inPage) => JSON.stringify(inPage ? await p.evaluate(async () => (await (await import('/static/client.js')).apiFetch('/api/tests/typed')).json()) : await (await fetch(`${BASE}/api/tests/typed`)).json());
  assert.match(await typed(true), /secret/);
  assert.doesNotMatch(await typed(false), /secret|"Q"/);
  assert.match(await typed(false), /ENTER/);
  // Block agents and the crash catcher stay as they were left
  await p.click('[data-lib="results"]');
  assert.equal(await p.isChecked('#crash-catcher'), true);
  await p.click('label:has(#crash-catcher)');
  await waitFor(async () => (await (await fetch(`${BASE}/api/status`)).json()).crash_catcher === false);
  await p.click('#library-close');
  await p.click('label:has(#manual-only)');
  await waitFor(() => existsSync(join(home, '.ns2bench', 'agents.json')));
  await p.click('label:has(#manual-only)');
  // the volume is remembered
  await p.fill('#volume', '40');
  assert.equal(await p.textContent('#volume-now'), '40%');
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('the buttons under "No picture" are readable in every theme', async () => {
  const { p, ctx } = await page();
  for (const theme of ['light', 'dark', 'peach', 'oled']) {
    const same = await p.evaluate((name) => {
      document.documentElement.dataset.theme = name;
      document.querySelector('#no-picture').hidden = false;
      const light = (c) => { const x = document.createElement('canvas').getContext('2d'); x.fillStyle = c; x.fillRect(0, 0, 1, 1); const d = x.getImageData(0, 0, 1, 1).data; return (d[0] + d[1] + d[2]) / 3; };
      return [...document.querySelectorAll('#no-picture button')].filter((b) => { const s = getComputedStyle(b); return Math.abs(light(s.color) - light(s.backgroundColor)) < 90; }).map((b) => b.id);
    }, theme);
    assert.deepEqual(same, [], theme);
  }
  await ctx.close();
});

test('Help opens the private security report on GitHub', async () => {
  const { p, errors, ctx } = await page();
  await p.evaluate(() => { window.opened = []; window.open = (u) => { window.opened.push(u); return null; }; });
  await p.evaluate(() => document.querySelector('#help-security').click());
  assert.deepEqual(await p.evaluate(() => window.opened), ['https://github.com/phantomptr/ns2bench/security/advisories/new']);
  assert.deepEqual(errors, []);
  await ctx.close();
});
