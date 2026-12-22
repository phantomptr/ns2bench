// End-to-end CLI test: the real engine (synthetic video, no input device) and the
// `ns2bench` command line against it. Runs in the same CI job as ui.test.mjs.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const exe = join(root, 'native/target/debug', process.platform === 'win32' ? 'ns2bench.exe' : 'ns2bench');
const PORT = 7450 + (process.pid % 200);
const URL = `http://127.0.0.1:${PORT}`;
const UI_KEY = 'testuikey1234';
let engine, home;

const cli = (...args) => {
  const r = spawnSync(exe, args, { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_URL: URL }, encoding: 'utf8', timeout: 30000 });
  return { code: r.status, out: r.stdout, err: r.stderr };
};

before(async () => {
  assert.ok(existsSync(exe), `build the engine first: ${exe}`);
  home = mkdtempSync(join(tmpdir(), 'ns2bench-cli-'));
  const cfg = join(home, 'config.json');
  writeFileSync(cfg, JSON.stringify({
    server: { host: '127.0.0.1', port: PORT }, input: { backend: 'none' }, audio: { backend: 'none' },
    video: { backend: 'ffmpeg', width: 640, height: 360, fps: 15, quality: 70,
      ffmpeg_input: ['-re', '-f', 'lavfi', '-i', 'testsrc2=size=640x360:rate=15'] },
  }));
  engine = spawn(exe, ['serve'], { env: { ...process.env, HOME: home, USERPROFILE: home, NS2BENCH_CONFIG: cfg, NS2BENCH_UI_KEY: UI_KEY }, stdio: 'ignore' });
  const end = Date.now() + 20000;
  for (;;) {
    try { if ((await fetch(`${URL}/api/status`)).ok) break; } catch { /* starting */ }
    if (Date.now() > end) throw new Error('engine did not start');
    await new Promise((r) => setTimeout(r, 200));
  }
  // wait for the first video frame
  for (let i = 0; i < 50; i++) {
    const s = await (await fetch(`${URL}/api/status`)).json();
    if (s.video.age_s !== null && s.video.age_s < 3) break;
    await new Promise((r) => setTimeout(r, 200));
  }
});

after(() => {
  engine?.kill();
  if (home) rmSync(home, { recursive: true, force: true });
});

test('status, version and help', () => {
  const s = cli('status');
  assert.equal(s.code, 0, s.err);
  assert.match(s.out, /NS2Bench \d+\.\d+\.\d+/);
  assert.match(s.out, /video\s+\d/);
  const j = JSON.parse(cli('--json', 'status').out);
  assert.equal(j.input.backend, 'none');
  assert.match(cli('--help').out, /wait-text/);
  assert.equal(cli('--version').code, 0);
});

test('screenshot writes an image', () => {
  const out = join(home, 'shot.jpg');
  const r = cli('screenshot', '-o', out, '--max-width', '320');
  assert.equal(r.code, 0, r.err);
  assert.ok(statSync(out).size > 1000);
});

test('logs, events, diagnostics, network, input and video read back', () => {
  assert.match(cli('logs', '-n', '5').out, /bench/);
  assert.equal(cli('--json', 'events').code, 0);
  assert.match(cli('diagnostics').out, /NS2Bench/);
  assert.match(cli('network').out, /blocking/);
  assert.match(cli('input').out, /"backend"/);
  assert.match(cli('video').out, /"settings"/);
});

test('driving with no input device fails clearly', () => {
  const r = cli('press', 'A');
  assert.notEqual(r.code, 0);
  assert.match(r.err, /NS2Bench:/);
});

test('agents can block themselves but only the UI can unblock', () => {
  assert.equal(cli('manual-only', 'on').code, 0);
  const blocked = cli('press', 'A');
  assert.match(blocked.err, /manual-only/);
  const unblock = cli('manual-only', 'off');
  assert.notEqual(unblock.code, 0);
  assert.match(unblock.err, /only the person at the NS2Bench page/);
});

test('bad arguments are rejected before contacting the engine', () => {
  assert.notEqual(cli('usb-mode', 'turbo').code, 0);
  assert.notEqual(cli('stick', 'middle', '0', '0').code, 0);
});

test('new agent tools: health, wait-screen, cropped screenshots, events, levels', async () => {
  const h = cli('health');
  assert.notEqual(h.code, 0);                       // no input device in the test engine
  assert.match(h.out, /NOT READY/);
  assert.match(h.out, /Settings → Devices/);
  const hj = JSON.parse(cli('--json', 'health').out);
  assert.equal(hj.video, true);
  // the test pattern moves all the time: that motion is the noise floor, not a "change"
  const w = JSON.parse(cli('--json', 'wait-screen', '--timeout-ms', '1500').out);
  assert.equal(w.until, 'change');
  assert.ok(w.waited_ms >= 1000, JSON.stringify(w));
  const st = JSON.parse(cli('--json', 'wait-screen', '--stable', '--timeout-ms', '1500').out);
  assert.equal(st.until, 'stable');
  const out = join(home, 'crop.jpg');
  assert.equal(cli('screenshot', '-o', out, '--region', '0,0,0.5,0.5').code, 0);
  assert.ok(statSync(out).size > 500);
  assert.notEqual(cli('screenshot', '-o', out, '--region', '0,0,2,1').code, 0);
  assert.equal(cli('events', '-n', '5').code, 0);
  assert.equal(cli('reports').code, 0);
  // Block agents is on (turned on by an earlier test): agents can't change the screen log
  assert.match(cli('screen-log', 'off').err, /manual-only/);
  const lv = cli('--json', 'logs', '--level', 'warn', '-n', '200');
  assert.equal(lv.code, 0);
  for (const line of lv.out.trim().split('\n').filter(Boolean)) assert.ok(['warn', 'error'].includes(JSON.parse(line).level), line);
  assert.notEqual(cli('logs', '--level', 'loud').code, 0);
});

test('agents cannot switch USB mode or video while blocked', async () => {
  // manual-only is already on from the earlier test (only the page can turn it off)
  const r = await fetch(`${URL}/api/control`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ usb_mode: 'pro' }) });
  assert.equal(r.status, 409);
  const v = await fetch(`${URL}/api/video`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ fps: 10 }) });
  assert.equal(v.status, 409);
});

test('the page still works while agents are blocked, and agents cannot redirect the Bridge token', async () => {
  const json = { 'Content-Type': 'application/json' };
  const page = { ...json, Origin: URL, 'X-NS2Bench-Source': 'ui', 'X-NS2Bench-UI': UI_KEY };
  // the page's own requests are the person at the bench, not an agent
  const log = await fetch(`${URL}/api/control`, { method: 'POST', headers: page, body: JSON.stringify({ screen_log: false }) });
  assert.equal(log.status, 200);
  // an agent can't turn Block agents off, and nothing else in that request is applied
  const off = await fetch(`${URL}/api/control`, { method: 'POST', headers: json, body: JSON.stringify({ manual_only: false, screen_log: true }) });
  assert.equal(off.status, 403);
  // the page can
  const on = await fetch(`${URL}/api/control`, { method: 'POST', headers: page, body: JSON.stringify({ manual_only: false }) });
  assert.equal(on.status, 200);
  assert.equal((await on.json()).input.manual_only, false);
  // an agent may not point the Bridge (and so its token) at another host
  writeFileSync(join(home, '.ns2bench', 'hidd.token'), 'secret-token\n');
  const move = await fetch(`${URL}/api/input`, { method: 'POST', headers: json,
    body: JSON.stringify({ backend: 'hidd', host: '127.0.0.1', port: 9, token_file: '~/.ns2bench/hidd.token' }) });
  assert.equal(move.status, 403);
});

test('MCP over HTTP: agents add the engine by address', async () => {
  const rpc = async (body) => fetch(`${URL}/mcp`, { method: 'POST', headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' }, body: JSON.stringify(body) });
  const init = await rpc({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } } });
  assert.equal(init.status, 200);
  assert.equal((await init.json()).result.serverInfo.name, 'NS2Bench');
  assert.equal((await rpc({ jsonrpc: '2.0', method: 'notifications/initialized' })).status, 202);
  const tools = (await (await rpc({ jsonrpc: '2.0', id: 2, method: 'tools/list' })).json()).result.tools;
  assert.ok(tools.length >= 30 && tools.some((x) => x.name === 'screenshot'));
  const call = await (await rpc({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'health', arguments: {} } })).json();
  assert.equal(call.result.isError, false);
  assert.equal((await fetch(`${URL}/mcp`)).status, 405);
  const info = await (await fetch(`${URL}/api/integrations`)).json();
  assert.equal(info.mcp_url, `${URL}/mcp`);
});

test('power: only the page sets the command; wake and the power button run it', async () => {
  const json = { 'Content-Type': 'application/json' };
  const page = { ...json, Origin: URL, 'X-NS2Bench-Source': 'ui', 'X-NS2Bench-UI': UI_KEY };
  const st = await (await fetch(`${URL}/api/power`)).json();
  assert.equal(st.can_press_button, false);
  // an agent can't set what runs on this computer
  const agent = await fetch(`${URL}/api/power/settings`, { method: 'POST', headers: json, body: JSON.stringify({ button_command: 'echo hi' }) });
  assert.equal(agent.status, 403);
  const marker = join(home, 'pressed');
  const cmd = process.platform === 'win32' ? `echo pressed> "${marker}"` : `echo pressed > '${marker}'`;
  const set = await fetch(`${URL}/api/power/settings`, { method: 'POST', headers: page, body: JSON.stringify({ button_command: cmd, wake_with_button: false }) });
  assert.equal(set.status, 200);
  assert.equal(cli('power', 'button').code, 0);
  assert.ok(existsSync(marker), 'the power-button command ran');
  // the picture is live, so wake says so without pressing the power button
  const w = JSON.parse(cli('--json', 'power', 'wake').out);
  assert.equal(w.ok, true);
  assert.equal(w.was_awake, true);
  // sleep needs HDMI-CEC
  assert.notEqual(cli('power', 'sleep').code, 0);
  await fetch(`${URL}/api/power/settings`, { method: 'POST', headers: page, body: JSON.stringify({}) });
});

test('power: each console has its own power button, and it works without the controller', async () => {
  const page = { 'Content-Type': 'application/json', Origin: URL, 'X-NS2Bench-Source': 'ui', 'X-NS2Bench-UI': UI_KEY };
  const post = (path, body, console) => fetch(`${URL}${path}`, { method: 'POST', headers: { ...page, ...(console ? { 'X-NS2Bench-Console': console } : {}) }, body: JSON.stringify(body) });
  const file = (n) => join(home, `pressed-${n}`);
  const cmd = (n) => (process.platform === 'win32' ? `echo x> "${file(n)}"` : `echo x > '${file(n)}'`);
  // set up with one console; the second one, added later, must not get its button
  assert.equal((await post('/api/power/settings', { button_command: cmd('first') })).status, 200);
  const first = (await (await fetch(`${URL}/api/consoles`)).json()).consoles[0].id;
  const { id: second } = await (await post('/api/consoles', { action: 'add', name: 'Second' })).json();
  try {
    assert.equal((await post('/api/power', { action: 'button' }, second)).status, 503);
    assert.ok(!existsSync(file('first')), 'the other console’s button was not pressed');
    assert.equal((await post('/api/power/settings', { button_command: cmd('second') }, second)).status, 200);
    assert.equal((await post('/api/power', { action: 'button' }, second)).status, 200);
    assert.ok(existsSync(file('second')) && !existsSync(file('first')));
    const saved = readFileSync(join(home, '.ns2bench', 'power.json'), 'utf8');
    assert.ok(saved.includes('pressed-first') && saved.includes('pressed-second'));
    assert.equal((await post('/api/power', { action: 'button' }, first)).status, 200);
    assert.ok(existsSync(file('first')));
  } finally {
    await post('/api/consoles', { action: 'remove', id: second });
    await post('/api/power/settings', { button_command: '' });
  }
});

test('requests of the wrong kind are refused, and a test is checked before it starts', async () => {
  const post = async (path, body) => { const r = await fetch(`${URL}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); return { status: r.status, text: await r.text() }; };
  for (const [path, body, says] of [['/api/press', {}, /at least one button/], ['/api/release', { buttons: 5 }, /list of names/], ['/api/stick', { x: 'far' }, /must be a number/],
    ['/api/sequence', { steps: [{ wait_ms: 5000 }, { prss: ['A'] }] }, /step 2: unknown step/], ['/api/test', { test: { steps: [{ wait_ms: 5000 }, { expect_text: '([', regex: true }] } }, /step 2: invalid regex/]]) {
    const t0 = Date.now();
    const r = await post(path, body);
    assert.equal(r.status, 400, `${path}: ${r.text}`);
    assert.match(r.text, says);
    assert.ok(Date.now() - t0 < 3000, 'refused before the first step ran');
  }
  // only an optional step fails: the test passes; two at once: the second is refused
  const running = post('/api/test', { test: { name: 'optional', steps: [{ probe: ['A'], optional: true }, { wait_ms: 1500 }] } });
  await new Promise((r) => setTimeout(r, 500));
  assert.equal((await post('/api/test', { test: { steps: [{ note: 'x' }] } })).status, 409);
  const done = JSON.parse((await running).text);
  assert.equal(done.passed, true);
  assert.equal(done.steps[0].ok, false);
});

test('report: one zip with system, devices, settings without secrets, and logs', async () => {
  const out = join(home, 'reports');
  mkdirSync(out, { recursive: true });
  const r = cli('report', '-o', out);
  assert.equal(r.code, 0, r.err);
  const file = r.out.trim();
  assert.ok(existsSync(file), file);
  const zip = readFileSync(file);
  assert.equal(zip.subarray(0, 2).toString(), 'PK');
  const text = zip.toString('latin1');
  for (const name of ['README.txt', 'system.txt', 'devices.json', 'status.json', 'check.json']) assert.ok(text.includes(name), `has ${name}`);
  assert.ok(!text.includes('secret-token'), 'no token values');
  // The engine's own download is the same report
  const api = await fetch(`${URL}/api/bundle`);
  assert.equal(api.status, 200);
  assert.ok(Buffer.from(await api.arrayBuffer()).toString('latin1').includes('system.txt'));
});

test('test results as JUnit XML, for CI systems', () => {
  const [good, bad, xml] = ['good.json', 'bad.json', 'out.xml'].map((n) => join(home, n));
  writeFileSync(good, JSON.stringify({ name: 'Good & quick', steps: [{ wait_ms: 10 }] }));
  writeFileSync(bad, JSON.stringify({ name: 'Bad', steps: [{ press: ['A'] }] }));
  assert.equal(cli('test', good, bad, '--junit', xml).code, 1);
  const out = readFileSync(xml, 'utf8');
  assert.match(out, /<testsuite name="NS2Bench" tests="2" failures="1">/);
  assert.match(out, /name="Good &amp; quick" time="[\d.]+"\/>/);
  assert.match(out, /<failure message="step 1: /);
});

test('a number as the API token, long waits and lists that are no test are told, not ignored', async () => {
  const post = async (body) => { const r = await fetch(`${URL}/api/test`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); return [r.status, await r.text()]; };
  assert.deepEqual((await post({ test: { steps: [{ wait_ms: 999999 }] } })).map((x) => String(x).slice(0, 40)), ['400', 'step 1: wait_ms is at most 300000']);
  mkdirSync(join(home, '.ns2bench', 'tests'), { recursive: true });
  writeFileSync(join(home, '.ns2bench', 'tests', 'list.json'), '[{"press":["A"]}]');
  const [status, text] = await post({ id: 'list' });
  assert.equal(status, 400);
  assert.match(text, /is not a test/);
  // an agent's own steps don't count as a run of the person's test
  await post({ id: 'example-all-buttons', test: { name: 'mine', steps: [{ wait_ms: 1 }] } });
  const { reports } = await (await fetch(`${URL}/api/reports`)).json();
  assert.equal(reports.find((r) => r.test === 'mine').id, null);
});

// (the last test here: it ends the engine)
test('stopped from outside, the engine quits properly', { skip: process.platform === 'win32' && 'no signals on Windows' }, async () => {
  const done = new Promise((r) => engine.once('exit', (code, signal) => r({ code, signal })));
  engine.kill('SIGTERM');
  assert.deepEqual(await done, { code: 0, signal: null });
  assert.equal(existsSync(join(home, '.ns2bench/logs/.running-serve')), false, 'the next start does not report a crash');
});
