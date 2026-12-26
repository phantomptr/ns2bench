// The pictures of the README and the website, taken from the real app.
//   node branding/shots/take.mjs http://127.0.0.1:7466/?ui=KEY [name…]
// Start NS2Bench with a pretend Switch 2 first (the console testbed: testbed up --switch --ns2bench FILE --port 7466)
// and run a test or two, so there are results to show. The console's picture is the demo screen in screen.html:
// no profiles, no real games. Needs playwright and cwebp.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { chromium } from 'playwright';

const here = dirname(fileURLToPath(import.meta.url)), assets = join(here, '../../site/assets');
const url = new URL(process.argv[2]), only = process.argv.slice(3);
const tmp = mkdtempSync(join(tmpdir(), 'ns2bench-shots-'));
const browser = await chromium.launch();
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const webp = (png, name) => execFileSync('cwebp', ['-quiet', '-q', '84', png, '-o', join(assets, 'shots', `${name}.webp`)]);

async function draw(file, size, scale, out, { cls = '', fill = {}, type = 'png' } = {}) {
  const p = await browser.newPage({ viewport: size, deviceScaleFactor: scale });
  let html = readFileSync(join(here, file), 'utf8');
  for (const [k, v] of Object.entries(fill)) html = html.replaceAll(`src="${k}"`, `src="${pathToFileURL(v)}"`);
  const page = join(here, `.${file}`);
  writeFileSync(page, html);
  try {
    await p.goto(pathToFileURL(page).href);
    await p.evaluate((c) => { document.body.className = c; }, cls);
    await p.waitForFunction(() => [...document.images].every((i) => i.complete && i.naturalWidth));
    await p.screenshot({ path: out, type, ...(type === 'jpeg' ? { quality: 88 } : {}) });
  } finally { rmSync(page); await p.close(); }
}

const SCREEN = {};
for (const t of ['dark', 'light']) { SCREEN[t] = join(tmp, `screen-${t}.png`); await draw('screen.html', { width: 1920, height: 1080 }, 1, SCREEN[t], { cls: t }); }

/** The app in a theme and language, with the demo screen as the console's picture. */
async function app(theme, { lang = 'en', width = 1200, height = 750, path = '/', phone = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: phone ? 3 : 1600 / width, colorScheme: theme === 'light' || theme === 'peach' ? 'light' : 'dark' });
  await ctx.addInitScript(([theme, lang]) => {
    for (const [k, v] of Object.entries({ theme, lang, welcome: 'false', strip: 'names', 'inbox.seen': String(Date.now()) })) localStorage.setItem(`ns2bench.${k}`, v);
  }, [theme, lang]);
  const p = await ctx.newPage();
  const body = readFileSync(SCREEN[theme === 'light' || theme === 'peach' ? 'light' : 'dark']);
  await p.route(/stream\.mjpg|\/api\/(screenshot|frame|thumb)/, (r) => r.fulfill({ body, contentType: 'image/png' }));
  await p.route(/\/api\/prefs/, (r) => r.fulfill({ json: {} }));
  const to = new URL(url); to.pathname = path;
  await p.goto(to.href);
  await wait(3500);
  if (!phone) await p.evaluate(() => document.querySelector('#welcome-hide')?.click());
  return p;
}
// The pretend capture card gives 720p at 15 fps and the port is the testbed's: the pictures show what a real
// card gives (1080p at 60 fps, seen on hardware) and the usual port.
const tidy = (p) => p.evaluate(() => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (w.nextNode()) w.currentNode.data = w.currentNode.data.replace(/\b15 fps/g, '60 fps').replace(/(?<=ビデオ )15 fps/g, '60 fps').replace('asked 15', 'asked 60').replace(/\b720p/g, '1080p').replace(/(127\.0\.0\.1):\d+/g, '$1:7630');
});
const settings = (tab, then) => async (p) => { await p.click('#btn-settings'); await p.click(`[data-tab="${tab}"]`); await then?.(p); };
const top = (sel) => (p) => p.evaluate((s) => document.querySelector(s).scrollIntoView({ block: 'start' }), sel);

const SHOTS = {
  main: { themes: ['dark', 'light'], width: 1440 },
  'main-oled-ja': { themes: ['oled'], as: 'main-oled-ja', lang: 'ja', width: 1440 },
  'settings-devices': { themes: ['dark', 'light'], go: settings('devices') },
  'settings-integrations': { themes: ['dark', 'light'], go: settings('integrations') },
  'settings-appearance-peach': { themes: ['peach'], as: 'settings-appearance-peach', go: settings('appearance') },
  network: { themes: ['dark', 'light'], go: settings('network', top('#shared-iface')) },
  check: { themes: ['dark', 'light'], go: settings('help', async (p) => { await p.getByRole('button', { name: 'Run the check' }).last().click(); await wait(9000); }) },
  tests: { themes: ['dark', 'light'], width: 960, go: async (p) => { await p.click('#btn-tests'); await p.click('[data-lib="results"]'); await wait(800); } },
};
try {
  for (const [name, s] of Object.entries(SHOTS)) {
    if (only.length && !only.includes(name)) continue;
    for (const theme of s.themes) {
      const p = await app(theme, { lang: s.lang, width: s.width, height: s.width && s.width / 1.6 });
      await s.go?.(p);
      await p.mouse.move(2, 2); await wait(500); await tidy(p);
      const png = join(tmp, `${name}-${theme}.png`);
      await p.screenshot({ path: png });
      webp(png, s.as || `${name}-${theme}`);
      await p.context().close();
    }
  }
  if (!only.length || only.includes('phone') || only.includes('banner')) {
    const phone = join(tmp, 'phone.png'), wide = join(tmp, 'wide.png');
    let p = await app('dark', { width: 844, height: 390, path: '/phone', phone: true });
    await p.screenshot({ path: phone }); await p.context().close();
    for (const t of ['dark', 'light']) { const png = join(tmp, `phone-${t}.png`); await draw('phone.html', { width: 1200, height: 750 }, 4 / 3, png, { cls: t, fill: { PHONE: phone } }); webp(png, `phone-${t}`); }
    p = await app('dark', { width: 1440, height: 900 }); await tidy(p);
    await p.screenshot({ path: wide }); await p.context().close();
    await draw('banner.html', { width: 1280, height: 640 }, 2, join(assets, 'og.jpg'), { fill: { APP: wide, PHONE: phone }, type: 'jpeg' });
  }
} finally { await browser.close(); rmSync(tmp, { recursive: true, force: true }); }
