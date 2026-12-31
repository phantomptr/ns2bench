// Settings → About thanks the supporters: every name as text, a star each, in the page's language.
//   node --test tests/web/thanks.test.mjs
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug', process.platform === 'win32' ? 'ns2bench.exe' : 'ns2bench');
const list = JSON.parse(readFileSync(join(root, 'web/supporters.json'), 'utf8'));
const PORT = 7950 + (process.pid % 40), BASE = `http://127.0.0.1:${PORT}`;
let engine, home, browser;

before(async () => {
  assert.ok(existsSync(exe), `build the engine first: ${exe}`);
  home = mkdtempSync(join(tmpdir(), 'ns2bench-thx-'));
  const cfg = join(home, 'config.json');
  writeFileSync(cfg, JSON.stringify({ server: { host: '127.0.0.1', port: PORT }, input: { backend: 'none' }, audio: { backend: 'none' }, video: { backend: 'none' } }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_CONFIG: cfg }, stdio: 'ignore' });
  for (let i = 0; ; i++) { if (await fetch(`${BASE}/api/status`).then((r) => r.ok, () => false)) break; assert.ok(i < 100, 'no engine'); await new Promise((r) => setTimeout(r, 200)); }
  browser = await chromium.launch();
});
after(async () => { await browser?.close(); engine?.kill(); if (home) rmSync(home, { recursive: true, force: true }); });

async function about({ locale = 'en-US', reducedMotion = 'no-preference', width = 1280 } = {}) {
  const p = await (await browser.newContext({ viewport: { width, height: 900 }, locale, reducedMotion })).newPage(), errors = [];
  p.setDefaultTimeout(10000); p.on('pageerror', (e) => errors.push(String(e)));
  await p.goto(BASE, { waitUntil: 'domcontentloaded' });
  await p.click('#btn-settings'); await p.click('[data-tab="about"]');
  await p.waitForSelector('#about-heart .star');
  return { p, errors };
}

test('every supporter has a star and a name, and a name lights its star', async () => {
  const { p, errors } = await about({ reducedMotion: 'reduce' });
  assert.deepEqual(await p.locator('#about-names li').allTextContents(), list.names);
  assert.equal(await p.locator('#about-heart .star').count(), list.names.length + list.anonymous);
  assert.match(await p.textContent('#about-anon'), new RegExp(`and ${list.anonymous} more`));
  assert.equal(await p.textContent('.star-heart-name'), `${list.names.length} supporters`);
  await p.locator('#about-names li').nth(3).hover();
  assert.equal(await p.textContent('.star-heart-name'), list.names[3]);
  // closed and opened again: one heart, not two
  await p.click('#settings-close'); await p.click('#btn-settings'); await p.waitForSelector('#about-heart .star');
  assert.equal(await p.locator('#about-heart svg').count(), 1);
  assert.deepEqual(errors, []);
  await p.context().close();
});

test('names stay as they are in another language, and nothing is wider than a phone', async () => {
  const { p, errors } = await about({ locale: 'de-DE', width: 390 });
  assert.deepEqual(await p.locator('#about-names li').allTextContents(), list.names);
  assert.match(await p.textContent('#about-anon'), /anonym bleiben/);
  const box = await p.evaluate(() => { const e = document.querySelector('#about-thanks'); return [e.scrollWidth, e.clientWidth, e.getBoundingClientRect().right]; });
  assert.ok(box[0] <= box[1] && box[2] <= 390, `too wide: ${box}`);
  assert.deepEqual(errors, []);
  await p.context().close();
});
