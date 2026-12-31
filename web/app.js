import { apiFetch as fetch, authURL } from './client.js';
import { retryPrefs } from './prefs.js';
import './settings.js';
import './supporters.js';
import { language, t } from './i18n.js';
import { fromLog } from './notify.js';
// NS2Bench browser client: video, Joy-Con, keyboard/mouse/gamepad driving, live activity.
import { BIT, DPAD, mountPad } from './pad.js';
import { startLive } from './live.js';
import { toast } from './ui.js';
import { inputBlock, mountConsoles, updateConsoles, viewed } from './consoles.js';
import { updatePanel } from './panel.js';
import { unsaved, updateTests } from './tests.js';
import { actionOfKey, actionOfPad, bound, BUTTONS, capOf, hints, isMacro, letGo, onKeysChanged, played, setShortest, STICKS, tiltOf } from './keys.js';
import { actionName, nowPlaying, picking, startMacro } from './controls.js';
import './phonesettings.js';

const $ = (s) => document.querySelector(s);
const MODBITS = { ControlLeft: 1, ShiftLeft: 2, AltLeft: 4, MetaLeft: 8,
  ControlRight: 16, ShiftRight: 32, AltRight: 64, MetaRight: 128 };
const DEADZONE = 0.12;
const MOUSE_BATCH_MS = 8;
const AIM_GAIN = 0.035, AIM_DECAY = 0.82;      // mouse → right stick in controller mode

const store = {
  get(k, d) { try { const v = localStorage.getItem(`ns2bench.${k}`); return v === null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem(`ns2bench.${k}`, JSON.stringify(v)); } catch { /* private mode */ } },
};

const pad = mountPad($('#joy-left'), $('#joy-right'), { hints: hints() });

// press trail: the last few inputs, yours in cyan, agents' in purple
const TRAIL_NAME = { UP: '↑', DOWN: '↓', LEFT: '←', RIGHT: '→', MINUS: '−', PLUS: '+', LSTICK: 'L3', RSTICK: 'R3' };
pad.onMacro(async (name) => {
  if (name !== 'C') return;
  addEvent({ source: 'ui', action: 'shortcut C → open GameChat', t: Date.now() / 1000 });
  try {
    const r = await fetch('/api/navigate', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ route: 'gamechat', source: 'ui' }) });
    if (!r.ok) addEvent({ source: 'error', action: await r.text(), t: Date.now() / 1000 });
  } catch (err) { addEvent({ source: 'error', action: String(err.message || err), t: Date.now() / 1000 }); }
});
pad.onPress((name, who) => {
  const trail = $('#trail');
  const chip = document.createElement('span');
  chip.className = `chip ${who}`;
  chip.innerHTML = '<b></b><small></small>';
  chip.firstChild.textContent = TRAIL_NAME[name] ?? name;
  chip.lastChild.textContent = who;
  trail.append(chip);
  while (trail.children.length > 12) trail.firstChild.remove();
  setTimeout(() => chip.classList.add('old'), 4000);
});
const held = new Set();                         // keyboard codes down
let kbMode = store.get('kbmode', 'pad');
let ws, lastSent = '', lastOk = '', lastPads = 0, serverPad = [0, 8, 128, 128, 128, 128], serverAgent = [0, 0];
const aim = [0, 0];
const mouse = { dx: 0, dy: 0, wheel: 0, buttons: 0, dirty: false, last: 0 };

// ------------------------------------------------------------ layout: fit the console to the window
const stage = $('#stage'), consoleEl = $('#console');
function fit() {
  const showPad = !consoleEl.classList.contains('nopad');
  const ratio = showPad ? 2.1769 : 16 / 9;  // .console width / --h in joycon.css (Joy-Con, bezelled screen, gaps)
  const full = document.fullscreenElement === consoleEl;
  const desktop = matchMedia('(min-width: 1000px) and (min-height: 600px)').matches;
  const outerHeight = (el) => {
    const css = getComputedStyle(el);
    return el.getBoundingClientRect().height + parseFloat(css.marginTop) + parseFloat(css.marginBottom);
  };
  // Reserve the measured toolbar/trail and a useful log area, rather than
  // sizing video to the viewport and appending the logs below its bottom.
  const logsReserve = Math.max(stage.clientHeight * 0.32, $('.logs-head').offsetHeight + 110);
  const bar = $('#console-bar');
  const extras = outerHeight($('#trail')) + outerHeight($('#capture-hint')) + (bar.hidden ? 0 : outerHeight(bar)) + logsReserve + 12;
  // Text size zooms the page: the screen's own pixels are the window's divided by that zoom.
  const zoom = parseFloat(document.documentElement.style.zoom) || 1;
  const availH = full ? window.innerHeight / zoom : desktop ? stage.clientHeight - extras
    : Math.min(window.innerHeight * 0.55, window.innerHeight - stage.getBoundingClientRect().top - 78);
  const availW = full ? window.innerWidth / zoom : stage.clientWidth;
  const h = Math.max(1, Math.min(availH, availW / ratio));
  consoleEl.style.setProperty('--h', `${Math.floor(h)}px`);
}
const fitObserver = new ResizeObserver(fit);
fitObserver.observe(stage);
fitObserver.observe($('.logs-head'));
fitObserver.observe($('#console-bar'));
window.addEventListener('resize', fit);

const showKeys = $('#show-keys');
showKeys.checked = store.get('showkeys', false);
const applyKeys = () => { consoleEl.classList.toggle('show-keys', showKeys.checked); store.set('showkeys', showKeys.checked); };
showKeys.addEventListener('change', applyKeys);
applyKeys();

const showPad = $('#show-pad');
showPad.checked = store.get('showpad', true);
const applyPad = () => { consoleEl.classList.toggle('nopad', !showPad.checked); store.set('showpad', showPad.checked); fit(); };
showPad.addEventListener('change', applyPad);
applyPad();

// ------------------------------------------------------------ websocket
let bridgeStatus = null, bridgeSeen = 0, canDrive = true;
const inputWarning = $('#input-warning');
let warnTimer = 0;
function inputUnavailable() {
  if (ws?.readyState !== WebSocket.OPEN) return 'NS2Bench connection lost. Reconnecting automatically.';
  if (!bridgeStatus || performance.now() - bridgeSeen > 3000) return 'Waiting for NS2Bench Bridge status.';
  if (!canDrive) return 'This page can watch but not drive. Use the NS2Bench app window, or open the link that ns2bench serve printed.';
  const elsewhere = inputBlock();
  if (elsewhere) return elsewhere;
  if (!bridgeStatus.connected) return bridgeStatus.backend === 'none'
    ? 'NS2Bench Bridge is not configured. Set up an input device to send controls.'
    : 'NS2Bench Bridge is offline or starting. Check device power and its connection. Reconnecting automatically.';
  if (bridgeStatus.usb !== 'configured') return 'NS2Bench Bridge is connected, but console USB is not ready. Wake the console and check its USB cable.';
  return '';
}
function warnInput(reason = inputUnavailable()) {
  const message = `${t(reason)} ${t('Input was not sent; try again when ready.')}`;
  if (inputWarning.textContent !== message) inputWarning.textContent = message;
  inputWarning.hidden = false;
  clearTimeout(warnTimer);
  warnTimer = setTimeout(() => { inputWarning.hidden = true; }, 8000);
}
const activeInput = (obj) => obj.t === 'state'
  ? obj.buttons || obj.dpad || obj.mods || obj.keynames?.length || obj.sticks?.some(v => v !== 128)
  : obj.t === 'mouse' && (obj.dx || obj.dy || obj.wheel || obj.buttons);
consoleEl.addEventListener('pointerdown', (e) => {
  if (e.target.closest('.joycon') && inputUnavailable()) {
    warnInput(); e.preventDefault(); e.stopImmediatePropagation();
  }
}, true);
// The engine went away (app closing, crash, sleep): say so at once instead of showing the last
// status as if it were current, and offer a way out.
let lostTimer = 0, lost = false;
function engineLost() {
  if (lost) return;
  lost = true;
  for (const p of [$('#pill-video'), $('#pill-input')]) { p.className = 'pill'; p.textContent = t('reconnecting…'); }
  clearTimeout(lostTimer);
  lostTimer = setTimeout(() => { $('#engine-lost').hidden = false; }, 2000);
}
function engineBack() {
  if (!lost) return;
  lost = false; clearTimeout(lostTimer); $('#engine-lost').hidden = true;
  // (a plain picture stream that broke off just stands still: not every browser says so)
  if (live.mode === 'mjpeg' && !document.hidden) $('#video').src = authURL(`/stream.mjpg?r=${Date.now()}`);
}
$('#engine-retry').addEventListener('click', () => $('#btn-refresh').click());
let wsFails = 0;
// While anything is held, repeat the state every second: the engine lets go of input if the page
// falls silent (a sleeping laptop, lost Wi-Fi), instead of holding a button for minutes.
const idleState = JSON.stringify({ t: 'state', buttons: 0, dpad: 0, sticks: [128, 128, 128, 128], mods: 0, keynames: [] });
setInterval(() => {
  if (ws?.readyState !== WebSocket.OPEN) return;
  // (only what was really sent: a press that was refused must not go out a second later)
  if (inputUnavailable()) return;
  if (lastOk && lastOk !== idleState) ws.send(lastOk);
  if (mouse.buttons) ws.send(JSON.stringify({ t: 'mouse', dx: 0, dy: 0, wheel: 0, buttons: mouse.buttons }));
}, 1000);
let wsRetry = 0;
function connect() {
  clearTimeout(wsRetry);
  // (a socket that was given up on can still close or speak minutes later: only the current one counts)
  const sock = ws = new WebSocket(authURL('/ws').replace(/^http/, 'ws'));
  ws.onmessage = (e) => {
    if (sock !== ws) return;
    const m = JSON.parse(e.data);
    if (m.t === 'pad') { serverPad = m.pad; serverAgent = m.agent ?? [0, 0]; }
    else if (m.t === 'status') { engineBack(); showStatus(m.status); updateTests(m.status, m.drive !== false); nowPlaying(m.status.test); setShortest(m.status.input.min_press_ms); serverPad = m.status.input.pad; canDrive = m.drive !== false; }
    else if (m.t === 'event') addEvent(m.event);
    else if (m.t === 'log') { addLog(m.entry); fromLog(m.entry); }
    else if (m.t === 'error') addEvent({ source: 'error', action: m.error, t: Date.now() / 1000 });
  };
  // slower each time (at most every 15 s) while the engine is away or refuses the page
  ws.onclose = () => { if (sock !== ws) return; bridgeStatus = null; releaseAll(); engineLost(); clearTimeout(wsRetry); wsRetry = setTimeout(connect, Math.min(15000, 1000 * ++wsFails)); };
  ws.onopen = () => { if (sock !== ws) { sock.close(); return; } wsFails = 0; lastSent = ''; lastOk = ''; if (logsLoaded) loadLogs(); retryPrefs(); };
}
const send = (obj) => {
  const reason = inputUnavailable();
  if (activeInput(obj) && reason) { warnInput(reason); return false; }
  if (ws?.readyState === WebSocket.OPEN) { ws.send(JSON.stringify(obj)); return true; }
  return false;
};

// ------------------------------------------------------------ compose the human state
const axis = (v) => Math.max(0, Math.min(255, Math.round(128 + Math.max(-1, Math.min(1, v)) * 127.5)));

let macrosDown = new Set();
function compose() {
  let buttons = 0, dpad = 0;
  const sticks = [[0, 0], [0, 0]];
  const down = new Set();                       // buttons that are held, by whatever means
  const macros = new Set();
  const act = (a) => {
    if (!a) return;
    if (isMacro(a)) macros.add(a);
    else { const tilt = tiltOf(a); if (tilt) sticks[tilt[0]][tilt[1]] += tilt[2]; else down.add(a); }
  };

  const screen = pad.state();
  screen.held.forEach((n) => down.add(n));
  sticks[0][0] += screen.sticks[0]; sticks[0][1] += screen.sticks[1];
  sticks[1][0] += screen.sticks[2]; sticks[1][1] += screen.sticks[3];

  const keynames = [];
  let mods = 0;
  for (const code of held) {
    if (kbMode === 'pad') {
      act(actionOfKey(code));
    } else if (MODBITS[code]) mods |= MODBITS[code];
    else keynames.push(code);
  }
  if (kbMode === 'pad') { sticks[1][0] += aim[0]; sticks[1][1] += aim[1]; }

  let pads = 0;
  for (const gp of navigator.getGamepads?.() ?? []) {
    if (!gp) continue;
    pads++;
    if (!picking()) gp.buttons.forEach((b, i) => { if (b.pressed) act(actionOfPad(i)); });
    gp.axes.slice(0, 4).forEach((v, i) => { if (Math.abs(v) > DEADZONE) sticks[i >> 1][i & 1] += v; });
  }
  if (pads !== lastPads) {
    lastPads = pads;
    $('#pill-pad').textContent = pads ? (pads > 1 ? t('%1 gamepads').replace('%1', () => pads) : t('1 gamepad')) : t('no gamepad');
    $('#pill-pad').className = pads ? 'pill ok' : 'pill';
  }
  // a macro starts when its key goes down, and again only after it was let go
  for (const m of macros) if (!macrosDown.has(m)) { if (inputUnavailable()) warnInput(); else startMacro(m.slice(6)); }
  macrosDown = macros;
  for (const n of played(down, performance.now())) { if (n in BIT) buttons |= 1 << BIT[n]; else if (n in DPAD) dpad |= DPAD[n]; }
  return { t: 'state', buttons, dpad, sticks: sticks.flat().map(axis), mods, keynames: keynames.slice(0, 6) };
}

let refused = false;
/** Send what is held now, if it is not what was sent last: every frame, and at once for each key. */
function passOn() {
  // (a state that was refused is offered again once input is allowed: a button still held on a
  // gamepad can't be "pressed again" the way a key can)
  if (refused && !inputUnavailable()) { refused = false; lastSent = ''; }
  const state = compose();
  const key = JSON.stringify(state);
  if (key !== lastSent) {
    const ok = send(state);
    if (!ok && activeInput(state)) { held.clear(); pad.release(); letGo(); aim[0] = aim[1] = 0; }
    lastSent = key;
    lastOk = ok ? key : '';
    refused = !ok;
  }
  return state;
}
function tick(now) {
  const state = passOn();
  if (mouse.dirty && now - mouse.last >= MOUSE_BATCH_MS) {
    if (!send({ t: 'mouse', dx: Math.round(mouse.dx), dy: Math.round(mouse.dy), wheel: mouse.wheel, buttons: mouse.buttons })) {
      mouse.dx = mouse.dy = mouse.wheel = mouse.buttons = 0;
    }
    mouse.dx -= Math.round(mouse.dx); mouse.dy -= Math.round(mouse.dy); mouse.wheel = 0;
    mouse.dirty = false; mouse.last = now;
  }
  aim[0] *= AIM_DECAY; aim[1] *= AIM_DECAY;
  // show what the console receives (agent included) plus what this person holds right now
  const local = [state.buttons, 8, ...state.sticks];
  const merged = [serverPad[0] | state.buttons, serverPad[1], ...serverPad.slice(2)];
  if (state.sticks.some((v) => v !== 128)) merged.splice(2, 4, ...local.slice(2));
  // only when something changed: this runs every frame, the drawing rarely changes
  const shownKey = `${merged}|${serverAgent}`;
  if (shownKey !== lastShown) { lastShown = shownKey; pad.highlight(merged, serverAgent); }
  requestAnimationFrame(tick);
}

function releaseAll() {
  held.clear(); pad.release(); letGo(); aim[0] = aim[1] = 0;
  Object.assign(mouse, { dx: 0, dy: 0, wheel: 0, buttons: 0, dirty: false });
  send({ t: 'state', buttons: 0, dpad: 0, sticks: [128, 128, 128, 128], mods: 0, keynames: [] });
  send({ t: 'mouse', dx: 0, dy: 0, wheel: 0, buttons: 0 });
  lastSent = ''; lastOk = '';                      // (nothing held any more: nothing to keep alive)
}

// ------------------------------------------------------------ keyboard and mouse on the screen
const screenEl = $('#screen');
// The "No picture" card lies on the picture: its buttons are the page's, not the console's.
const onCard = (e) => !!e.target.closest?.('#no-picture');
screenEl.addEventListener('keydown', (e) => {
  if (onCard(e)) return;
  // Esc: the mouse comes back first (as a browser's lock does); in controller mode the keys too
  if (e.code === 'Escape' && grabbed) { e.preventDefault(); releaseMouse(); if (kbMode === 'pad') screenEl.blur(); return; }
  if (e.code === 'Escape' && kbMode === 'pad') { screenEl.blur(); return; }
  // Keyboard & mouse mode sends every key, Esc and Tab included: this chord is the way out.
  if (e.code === 'KeyU' && e.ctrlKey && e.altKey) { e.preventDefault(); held.clear(); releaseMouse(); screenEl.blur(); return; }
  e.preventDefault();
  if (inputUnavailable()) { warnInput(); return; }
  held.add(e.code);
  passOn();                                      // (a short press can be over before the next frame)
});
screenEl.addEventListener('keyup', (e) => {
  if (onCard(e)) return;
  e.preventDefault(); held.delete(e.code);
  // macOS sends no keyup for a key let go while Command is down: release them with Command.
  if (e.code === 'MetaLeft' || e.code === 'MetaRight') for (const c of [...held]) if (!/^(Shift|Control|Alt|Meta)/.test(c)) held.delete(c);
  passOn();
});
screenEl.addEventListener('blur', () => { held.clear(); letGo(); releaseMouse(); });
document.addEventListener('keydown', (e) => { if (e.code === 'Escape' && grabbed) { e.preventDefault(); releaseMouse(); } }, true);
window.addEventListener('blur', releaseAll);
document.addEventListener('ns2bench:letgo', releaseAll);
document.addEventListener('visibilitychange', () => { if (document.hidden) releaseAll(); });

// Capturing the mouse for play: the browser's pointer lock, or in the desktop app (whose macOS web
// view accepts a lock and does nothing) the app's own cursor grab, as ps5upload's play does.
// Every way out (Esc, leaving the window, hiding the page) gives the cursor back.
const appInvoke = window.__TAURI__?.core?.invoke;
let grabbed = false;
const captured = () => document.pointerLockElement === screenEl || grabbed;
function setCaptured(on) {
  screenEl.classList.toggle('locked', on);
  screenEl.dataset.lockHint = kbMode === 'usb' ? t('Mouse and keyboard go to the console · Esc releases the mouse') : t('Mouse aims · Esc releases');
  if (!on) { mouse.buttons = 0; mouse.dirty = true; aim[0] = aim[1] = 0; }
}
function grabCursor(on) {
  if (!appInvoke || grabbed === on) return;
  grabbed = on; setCaptured(on);
  appInvoke('cursor_grab', { on }).catch(() => { if (on) { grabbed = false; setCaptured(false); appInvoke('cursor_grab', { on: false }).catch(() => {}); } });
}
function captureMouse() {
  screenEl.requestPointerLock?.({ unadjustedMovement: true })?.catch?.(() => screenEl.requestPointerLock());
  // no lock 150 ms later in the app: grab instead
  if (appInvoke) setTimeout(() => { if (!document.pointerLockElement && document.activeElement === screenEl) grabCursor(true); }, 150);
}
function releaseMouse() {
  if (document.pointerLockElement) document.exitPointerLock();
  grabCursor(false);
}
window.addEventListener('blur', releaseMouse);
window.addEventListener('pagehide', releaseMouse);
document.addEventListener('visibilitychange', () => { if (document.hidden) releaseMouse(); });

let wheelAcc = 0;
const HID_BUTTON = { 0: 1, 2: 2, 1: 4, 3: 8, 4: 16 };   // MouseEvent.button -> HID bit
screenEl.addEventListener('mousedown', (e) => {
  if (onCard(e)) return;
  if (!captured()) {
    screenEl.focus();
    if (kbMode === 'usb' || e.shiftKey) captureMouse();
    return;
  }
  if (kbMode === 'usb') { mouse.buttons |= HID_BUTTON[e.button] ?? 0; mouse.dirty = true; }
  e.preventDefault();
});
window.addEventListener('mouseup', (e) => {
  if (kbMode === 'usb' && captured()) {
    mouse.buttons &= ~(HID_BUTTON[e.button] ?? 0); mouse.dirty = true;
  }
});
document.addEventListener('mousemove', (e) => {
  if (!captured()) return;
  if (kbMode === 'usb') { mouse.dx += e.movementX; mouse.dy += e.movementY; mouse.dirty = true; }
  else { aim[0] = Math.max(-1, Math.min(1, aim[0] + e.movementX * AIM_GAIN));
    aim[1] = Math.max(-1, Math.min(1, aim[1] + e.movementY * AIM_GAIN)); }
});
screenEl.addEventListener('wheel', (e) => {
  if (!captured() || kbMode !== 'usb') return;
  e.preventDefault();
  // One tick per notch (about 100 px), not per event: a trackpad swipe sends dozens of small
  // events, and its inertia many more.
  wheelAcc += e.deltaY * (e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? 100 : 1);
  const ticks = Math.trunc(wheelAcc / 100);
  if (!ticks) return;
  wheelAcc -= ticks * 100;
  mouse.wheel -= ticks; mouse.dirty = true;
}, { passive: false });
screenEl.addEventListener('contextmenu', (e) => e.preventDefault());
document.addEventListener('pointerlockchange', () => setCaptured(captured()));

const hint = () => {
  $('#capture-hint').textContent = kbMode === 'pad'
    ? 'Click the screen to drive with the keyboard · Shift+click to aim with the mouse · Esc to release'
    : 'Click the screen to send keyboard & mouse to the console · Esc releases the mouse · Ctrl+Alt+U releases the keyboard';
};
document.querySelectorAll('input[name=kbmode]').forEach((r) => {
  r.checked = r.value === kbMode;
  r.addEventListener('change', () => {
    releaseAll(); kbMode = r.value; store.set('kbmode', kbMode); hint();
    releaseMouse();
  });
});
hint();

// ------------------------------------------------------------ status, activity, tools
let crashOffered = false, pageVersion = '';
// the type of the console the controller is on: a Switch 1 can't take the Switch 2 Pro Controller
let controllerModel = null;
function showStatus(s) {
  updateConsoles(s);
  controllerModel = (s.consoles || []).find((c) => c.controller_here)?.model ?? null;
  // the picture of the console this page shows (status pushes are about the controller's)
  const shown = viewed();
  if (shown?.video_status) s = { ...s, video: shown.video_status };
  $('#safe-mode').hidden = !s.safe_mode;
  if (s.last_run_unclean && !crashOffered) {
    crashOffered = true;
    toast(t('NS2Bench closed unexpectedly last time. A bug report helps fix it.'), 'warn',
      { label: t('Save bug report'), run: () => { document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'help' })); setTimeout(() => $('#help-bundle').click(), 300); } });
  }
  // The engine was updated under this page: its new pages, not the old ones it still runs.
  if (s.version) { // (not over a test that isn't saved yet: as soon as that is done)
    if (pageVersion && pageVersion !== s.version && !unsaved()) { releaseAll(); location.reload(); return; } pageVersion ||= s.version; }
  if (s.version && $('#brand-version').textContent !== `v${s.version}`) $('#brand-version').textContent = `v${s.version}`;
  const v = $('#pill-video'), i = $('#pill-input');
  const live = s.video.age_s !== null && s.video.age_s < 3;
  // Whole numbers only: changing widths made the toolbar jump between one and two rows.
  v.textContent = live ? `${t('video')} ${Math.round(s.video.fps)} fps` : `${t('video')} · ${s.video.error ?? t('waiting')}`;
  v.title = live ? `${t('The capture card is sending the console picture.')} ${t('Click for video settings.')}`
    : `${s.video.error ?? t('No picture yet.')} — ${t('Check the HDMI cable goes into the card’s input and the console is awake. Click for video settings.')}`;
  v.className = live ? 'pill ok' : 'pill bad';
  // asleep: the card still sends (its "No Signal" screen), but there is no console picture
  const asleep = shown?.power?.state === 'asleep';
  if (asleep) {
    v.textContent = `${t('video')} · ${t('console asleep')}`;
    v.title = t('The console is asleep: the capture card shows its “No Signal” screen. Wake the console to see it again.');
    v.className = 'pill';
  }
  const inp = s.input;
  const wasReady = bridgeStatus?.connected && bridgeStatus?.usb === 'configured';
  bridgeStatus = inp; bridgeSeen = performance.now();
  // The video form isn't this console's yet (the page loaded before the first status, or its
  // load failed while the engine was away): load it again, at most every 3 s.
  // (3 s, 6 s, … at most every 30 s: an engine that keeps refusing isn't asked without end)
  if (!videoFor && viewed() && performance.now() - videoRetry > Math.min(30000, 3000 * (videoTries + 1)) && $('#v-note').textContent !== t('Loading devices…')) {
    videoRetry = performance.now(); videoTries++;
    loadVideo().catch((e) => { $('#v-note').textContent = String(e); });
  }
  if (wasReady && (!inp.connected || inp.usb !== 'configured')) releaseAll();
  // (the reason on screen is the reason now, not the one from when it appeared)
  const cannot = inputUnavailable();
  if (!cannot) inputWarning.hidden = true;
  else if (!inputWarning.hidden) {
    const text = `${t(cannot)} ${t('Input was not sent; try again when ready.')}`;
    if (inputWarning.textContent !== text) inputWarning.textContent = text;
  }
  const extra = inp.usb_mode === 'pro' ? ` · ${t('Pro Controller')}` : inp.usb_mode === 'pro1' ? ` · ${t('Switch 1 Pro Controller')}` : inp.devices?.includes('mouse') ? ` · ${t('keyboard + mouse')}` : '';
  const usb = inp.usb === 'configured' ? t('console ready') : t('console not ready');
  i.textContent = inp.connected ? `Bridge ${inp.rtt_ms == null ? '?' : Math.max(1, Math.round(inp.rtt_ms))} ms · ${usb}${extra}`
    : `Bridge · ${inp.backend === 'none' ? t('not set up') : t('offline, reconnecting')}`;
  i.title = inp.connected && inp.usb === 'configured' ? `${t('The input device is connected and the console sees it.')} ${t('Click for input settings.')}`
    : inp.backend === 'none' ? `${t('No input device is set up, so nothing can press buttons yet.')} ${t('Click to choose one.')}`
      : inp.connected ? `${t('Connected, but the console hasn’t accepted the USB device yet (it may be asleep).')} ${t('Click for input settings.')}`
        : `${inp.detail ?? t('Not connected.')} — ${t('Check the device is powered (the console must be awake) and its address. Click for input settings.')}`;
  i.className = inp.connected && inp.usb === 'configured' ? 'pill ok' : 'pill bad';
  // the board's console is asleep: it powers the board, so the Bridge is off with it (no fault)
  const sleeper = (s.consoles || []).find((c) => c.controller_here && c.power?.state === 'asleep');
  if (sleeper && !inp.connected && inp.backend !== 'none') {
    i.textContent = `Bridge · ${t('asleep with the console')}`;
    i.title = t('The console the Bridge is plugged into is asleep. It powers the Bridge, so the Bridge is off too, and comes back when the console wakes.');
    i.className = 'pill';
  }
  $('#manual-only').checked = inp.manual_only;
  if (s.ocr) $('#log-screen').checked = s.ocr.screen_log;
  // No picture: say why inside the screen, with the way to fix it.
  $('#no-picture').hidden = live || !s.video.error && performance.now() < 6000;
  if (!live) $('#no-picture-why').textContent = s.video.error ? `${t('Capture says:')} ${s.video.error}` : t('Waiting for the first picture…');
  $('#step-video-why').textContent = live ? '' : (s.video.error ?? '');
  $('#step-input-why').textContent = inp.connected && inp.usb === 'configured' || inp.backend === 'none' ? '' : (inp.detail ?? (inp.connected ? t('console not ready') : ''));
  welcome(live, inp);
  const mode = inp.usb_mode ?? 'standard';
  consoleEl.classList.toggle('pro', mode === 'pro');     // (C, GL and GR shown: only the Switch 2 Pro has them)
  const sel = $('#usb-mode');
  if (sel && !sel.dataset.busy) sel.value = mode;
  syncDriving();
  updatePanel(s);
}

// ------------------------------------------------------------ Controller panel: two plain choices
// "The console sees" (USB device the input board presents) and "Your keyboard sends"
// (what your keys turn into). Options the connected device can't do are disabled.
function syncDriving() {
  const inp = bridgeStatus || {};
  const mode = $('#usb-mode').value || 'standard';
  const devices = inp.devices || [];
  const inside = inp.backend === 'plugin';                   // the console plugin: always a Pro Controller
  const proPossible = inp.backend === 'hidd' || inside;      // besides it, only Linux boards can be one
  const isPro = mode === 'pro' || mode === 'pro1';
  const hasPad = !inp.connected || devices.includes('pad') || isPro;
  const hasKbd = !inp.connected || devices.includes('kbd');
  for (const b of $('#seg-usb').children) {
    // "Pro Controller" is the console type's own: Switch 1 Pro on a Switch 1, Switch 2 Pro otherwise
    if (b.dataset.v === 'pro' || b.dataset.v === 'pro1') b.dataset.v = controllerModel === 'switch1' ? 'pro1' : 'pro';
    // (the board in the other type's Pro mode still shows as "Pro Controller"; the hint says to switch)
    b.setAttribute('aria-checked', String(b.dataset.v === mode || (b.dataset.v.startsWith('pro') && isPro)));
    const needsBoard = b.dataset.v === 'pro' || b.dataset.v === 'pro1';
    b.disabled = !!$('#usb-mode').dataset.busy || (needsBoard && !proPossible && mode !== b.dataset.v) || (inside && !needsBoard);
    // (the full label as a tooltip: a long translation is cut short in the narrow button)
    b.title = needsBoard && !proPossible ? t('Needs a Linux board as the input device') : b.textContent.trim();
  }
  $('#usb-help').textContent = mode === 'pro'
    ? t('A Switch 2 Pro Controller: every button, including C (GameChat) and the GL/GR back buttons. No keyboard or mouse.')
    : mode === 'pro1'
      ? t('A Switch 1 Pro Controller: HOME, Capture and every Switch 1 button (no C, GL or GR). A Switch 2 takes it too. No keyboard or mouse.')
      : t('A wired controller, a keyboard and a mouse. Every button except C and the Pro Controller’s GL/GR back buttons.');
  // A device without a controller (CH9329) can only take keyboard and mouse.
  if (inp.connected && !hasPad && hasKbd && kbMode === 'pad') document.querySelector('input[name=kbmode][value=usb]').click();
  // A Pro Controller has no keyboard, whichever way the board got there (picking another
  // console switches it too): keys go back to pressing controller buttons.
  if (inp.connected && isPro && kbMode === 'usb') document.querySelector('input[name=kbmode][value=pad]').click();
  for (const b of $('#seg-kb').children) {
    b.setAttribute('aria-checked', String(b.dataset.v === kbMode));
    b.disabled = b.dataset.v === 'usb' ? (isPro || !hasKbd) : !hasPad;
    b.title = b.textContent.trim();
  }
  $('#kb-help').textContent = kbMode === 'pad'
    ? t('Keys press controller buttons (see the keyboard map). Shift+click aims with the mouse.')
    : t('The console gets your real keyboard and mouse, for text boxes and apps that use them.');
}
$('#seg-usb').addEventListener('click', (e) => {
  const b = e.target.closest('button[data-v]');
  const sel = $('#usb-mode');
  if (!b || b.disabled || sel.value === b.dataset.v) return;
  sel.dataset.kbBefore = kbMode;
  sel.dataset.modeBefore = sel.value;
  sel.value = b.dataset.v;
  sel.dispatchEvent(new Event('change'));
  // Pro mode has no keyboard: fall back to sending controller buttons.
  if (b.dataset.v.startsWith('pro') && kbMode === 'usb') document.querySelector('input[name=kbmode][value=pad]').click();
  syncDriving();
});
$('#seg-kb').addEventListener('click', (e) => {
  const b = e.target.closest('button[data-v]');
  if (!b || b.disabled) return;
  document.querySelector(`input[name=kbmode][value=${b.dataset.v}]`).click();
  syncDriving();
});
document.addEventListener('ns2bench:language', syncDriving);
syncDriving();

function addEvent(ev) {
  if (ev.action === 'mouse') return;               // too chatty for the log
  if (ev.source === 'error' && ev.toast !== false) toast(String(ev.action), 'warn');
  const li = document.createElement('li');
  const agent = ev.source !== 'ui';
  const time = new Date(ev.t * 1000).toLocaleTimeString();
  const what = [ev.action, ev.buttons?.join('+'), ev.key, ev.text && JSON.stringify(ev.text),
    ev.stick && `${ev.stick} ${ev.x},${ev.y}`].filter(Boolean).join(' ');
  li.innerHTML = '<span class="src"></span><span class="what"></span>';
  li.querySelector('.src').textContent = agent ? ev.source : 'you';
  li.querySelector('.src').classList.toggle('agent', agent);
  li.querySelector('.what').textContent = `${time} ${what}`;
  $('#log').prepend(li);
  while ($('#log').children.length > 100) $('#log').lastChild.remove();
  if (agent && !['error', 'test'].includes(ev.source)) $('#driver').textContent = `${t('Last agent input:')} ${ev.source} (${what})`;
}

$('#usb-mode').addEventListener('change', async (e) => {
  const sel = e.target;
  sel.dataset.busy = '1'; sel.disabled = true;
  $('#usb-note').textContent = t('Switching… the console sees the controller reconnect (about 10 s).');
  const idle = () => { delete sel.dataset.busy; sel.disabled = false; syncDriving(); };
  let refused = '';
  try {
    const r = await fetch('/api/control', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ usb_mode: sel.value }) });
    if (!r.ok) refused = await r.text();
  } catch (err) { refused = String(err.message || err); }
  // Not switched: say why and give the control back at once.
  if (refused) {
    // put back what the click changed, and don't leave the reason up for good
    if (sel.dataset.modeBefore) sel.value = sel.dataset.modeBefore;
    if (sel.dataset.kbBefore === 'usb' && kbMode !== 'usb') document.querySelector('input[name=kbmode][value=usb]').click();
    $('#usb-note').textContent = refused; idle();
    setTimeout(() => { if ($('#usb-note').textContent === refused) $('#usb-note').textContent = ''; }, 10000);
    return;
  }
  syncDriving();
  setTimeout(() => { $('#usb-note').textContent = ''; idle(); }, 12000);
});
$('#manual-only').addEventListener('change', async (e) => {
  let refused = '';
  try {
    const r = await fetch('/api/control', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ manual_only: e.target.checked }) });
    if (!r.ok) refused = await r.text();
  } catch (err) { refused = String(err.message || err); }
  if (refused) addEvent({ source: 'error', action: refused, t: Date.now() / 1000 });
});

$('#btn-shot').addEventListener('click', async () => {
  let r;
  try { r = await fetch('/api/screenshot?format=png', { headers: shown() }); }
  catch (err) { return addEvent({ source: 'error', action: String(err.message || err), t: Date.now() / 1000 }); }
  if (!r.ok) return addEvent({ source: 'error', action: await r.text(), t: Date.now() / 1000 });
  const a = Object.assign(document.createElement('a'), {
    href: URL.createObjectURL(await r.blob()),
    download: `ns2bench-${new Date().toISOString().replace(/[:.]/g, '-')}.png` });
  a.click();
  toast(t('Screenshot saved to your Downloads folder.'), 'ok');
  // WebKit fails blob downloads revoked at once.
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
});

// ------------------------------------------------------------ console sound
const volume = $('#volume');
volume.value = store.get('volume', 100);
// (squared: half way on the slider sounds about half as loud)
const loudness = () => (volume.value / 100) ** 2;
const showVolume = () => { $('#volume-now').textContent = `${volume.value}%`; if (audioGain) audioGain.gain.setTargetAtTime(loudness(), audioGain.context.currentTime, 0.02); };
volume.addEventListener('input', () => { store.set('volume', Number(volume.value)); showVolume(); });
let audioCtx = null, audioWs = null, audioNode = null, audioGain = null, audioFails = 0, audioGen = 0, audioRetry = 0;
// The context is made once per "Sound on" (inside the click: WebKit keeps a context made later
// suspended); a dropped socket only reopens the socket.
async function soundOn() {
  const gen = ++audioGen;
  const ctx = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' });
  audioCtx = ctx;
  await ctx.resume().catch(() => {});
  await ctx.audioWorklet.addModule('/static/audio-worklet.js');
  if (gen !== audioGen) { ctx.close(); return; }          // turned off (or on again) meanwhile
  audioNode = new AudioWorkletNode(ctx, 'pcm-player', { outputChannelCount: [2] });
  audioGain = ctx.createGain();
  audioGain.gain.value = loudness();
  audioNode.connect(audioGain).connect(ctx.destination);
  openAudio(gen);
}
function openAudio(gen) {
  if (gen !== audioGen || !audioCtx) return;
  const sock = new WebSocket(authURL('/audio').replace(/^http/, 'ws'));
  audioWs = sock;
  sock.binaryType = 'arraybuffer';
  sock.onmessage = (e) => { audioFails = 0; if (typeof e.data !== 'string') audioNode?.port.postMessage(e.data, [e.data]); };
  // Reconnect with backoff; after repeated failures give up and say so.
  sock.onclose = () => {
    if (gen !== audioGen || !audioCtx) return;
    if (++audioFails > 5) { soundOff(); setSoundButton(false); addEvent({ source: 'error', action: t('No sound from the capture card. Turn sound on again to retry.'), t: Date.now() / 1000 }); return; }
    clearTimeout(audioRetry);
    audioRetry = setTimeout(() => openAudio(gen), 1000 * audioFails);
  };
}
function soundOff() {
  audioGen++;
  clearTimeout(audioRetry);
  const ctx = audioCtx;
  audioCtx = null;
  // Detach first: a socket closed on purpose must not schedule a reconnect.
  if (audioWs) { audioWs.onclose = null; audioWs.close(); }
  audioWs = null;
  audioNode = null;
  ctx?.close();
}
function setSoundButton(on) {
  const btn = $('#btn-sound');
  btn.setAttribute('aria-pressed', String(on));
  btn.querySelector('span').textContent = on ? t('Sound on') : t('Sound off');
  btn.classList.toggle('done', on);
}
showVolume();
$('#btn-sound').addEventListener('click', async (e) => {
  const on = e.currentTarget.getAttribute('aria-pressed') !== 'true';
  setSoundButton(on);
  audioFails = 0;
  if (!on) return soundOff();
  const gen = audioGen + 1;
  try { await soundOn(); } catch (err) {
    if (gen !== audioGen) return;                        // an older attempt: the newer one stands
    soundOff(); setSoundButton(false);
    addEvent({ source: 'error', action: String(err.message || err), t: Date.now() / 1000 });
  }
});
let clipTimer = 0;
$('#btn-clip').addEventListener('click', async (e) => {
  const btn = e.currentTarget, label = btn.querySelector('span');
  if (btn.dataset.busy) return;                 // one clip per click, not one per impatient click
  btn.dataset.busy = '1';
  clearTimeout(clipTimer);
  label.textContent = 'Saving…';
  const done = () => { delete btn.dataset.busy; clipTimer = setTimeout(() => { label.textContent = 'Save clip'; }, 2500); };
  let r;
  try {
    r = await fetch('/api/clip', { method: 'POST', headers: shown({ 'Content-Type': 'application/json' }),
      body: JSON.stringify({ label: 'manual', buttons: store.get('clipbuttons', false) }) });
  } catch (err) {
    label.textContent = 'Save clip';
    addEvent({ source: 'error', action: String(err.message || err), t: Date.now() / 1000 });
    delete btn.dataset.busy;
    return;
  }
  try {
    let d = null;
    if (r.ok) { try { d = await r.json(); } catch { /* not the engine's answer */ } }
    if (d?.url) {
      label.textContent = `${t('Saved')} ${d.seconds} s`;
      const name = d.url.split('/').pop();
      toast(`${t('Clip saved:')} ${d.seconds} s. ${t('It is in your Downloads folder.')}`, 'ok',
        name.endsWith('.mp4') ? { label: t('Watch'), run: () => document.dispatchEvent(new CustomEvent('ns2bench:clip', { detail: name })) } : null);
      // Download through the engine (the desktop app saves it to Downloads).
      Object.assign(document.createElement('a'), { href: authURL(d.url), download: d.url.split('/').pop() }).click();
    } else {
      label.textContent = 'Save clip';
      addEvent({ source: 'error', action: r.ok ? t('The engine gave an answer NS2Bench could not read.') : await r.text(), t: Date.now() / 1000 });
    }
  } catch (err) {
    label.textContent = 'Save clip';
    addEvent({ source: 'error', action: String(err.message || err), t: Date.now() / 1000 });
  } finally {
    done();                                       // (whatever happened: the button works again)
  }
});
// Keys keep driving in and out of fullscreen: focus goes back to the picture.
$('#btn-full').addEventListener('click', async () => {
  await consoleEl.requestFullscreen?.().catch(() => {});
  $('#screen').focus({ preventScroll: true });
});
document.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement) $('#screen').focus({ preventScroll: true }); });
document.addEventListener('fullscreenchange', fit);
let mjpegFails = 0;
$('#video').addEventListener('load', () => { mjpegFails = 0; });
$('#video').addEventListener('error', () => setTimeout(() => {
  if (live.mode === 'mjpeg') $('#video').src = authURL(`/stream.mjpg?r=${Date.now()}`); }, Math.min(15000, 1000 * ++mjpegFails)));
$('#video').src = authURL('/stream.mjpg');
// A hidden tab stops downloading the picture (the H.264 path stops by itself, see live.js).
document.addEventListener('visibilitychange', () => {
  if (live.mode !== 'mjpeg') return;
  if (document.hidden) $('#video').removeAttribute('src'); else $('#video').src = authURL(`/stream.mjpg?r=${Date.now()}`);
});
const live = startLive($('#video'), (m) => { $('#screen').dataset.live = m; });
// Another console picked in the console bar: let go of what this page held, then reconnect the
// picture, sound and status for that console.
// Headers naming the console on screen (also when the page follows the controller's console).
const shown = (h = {}) => (viewed()?.id ? { ...h, 'X-NS2Bench-Console': viewed().id } : h);
// another console on screen: its picture and sound, and its own video settings in the panel
mountConsoles(() => { releaseAll(); reconnectMedia(); loadVideo().catch((e) => { $('#v-note').textContent = String(e); }); });

// ------------------------------------------------------------ video settings
const vsel = { device: $('#v-device'), size: $('#v-size'), fps: $('#v-fps'), q: $('#v-quality') };
let vdevices = [];
const opt = (value, label, sel) => Object.assign(document.createElement('option'), { value, textContent: label, selected: sel });
function fillSizes(settings) {
  const dev = vdevices.find((d) => d.id === vsel.device.value) ?? vdevices[0];
  const formats = dev?.formats ?? [];
  const want = `${settings.width}x${settings.height}`;
  vsel.size.replaceChildren(...formats.map((f) => opt(`${f.width}x${f.height}`,
    `${f.width}×${f.height} (≤${Math.round(f.max_fps)} fps)`, `${f.width}x${f.height}` === want)));
  if (!formats.length) for (const [w, h] of [[settings.width, settings.height], [1920, 1080], [1280, 720]]) {
    const v = `${w}x${h}`;
    if (![...vsel.size.options].some((o) => o.value === v)) vsel.size.append(opt(v, `${w}×${h}`, v === want));
  }
  fillFps(settings.fps);
}
function fillFps(want) {
  const dev = vdevices.find((d) => d.id === vsel.device.value) ?? vdevices[0];
  const f = dev?.formats.find((x) => `${x.width}x${x.height}` === vsel.size.value);
  const max = Math.round(f?.max_fps ?? 60);
  const rates = [120, 60, 50, 30, 25, 20, 15, 10, 5].filter((r) => r <= max);
  vsel.fps.replaceChildren(...rates.map((r) => opt(r, `${r}`, r === Number(want))));
  if (![...vsel.fps.options].some((o) => o.selected)) vsel.fps.value = String(Math.min(max, 60));
}
let videoLoad = 0;
// The console whose settings the form shows now (null while another console's are loading: the
// form still holds the previous console's values then, and a change must not save them to this one).
let videoFor = null, videoRetry = -3000, videoTries = 0;   // (-3000: the first status loads the form at once)
const videoFields = () => [vsel.device, vsel.size, vsel.fps, vsel.q, $('#v-audio')];
async function loadVideo() {
  clearTimeout(saveTimer);                              // a change waiting to save was for the console before
  const mine = ++videoLoad;
  const forId = viewed()?.id ?? '';
  videoFor = null;
  for (const f of videoFields()) f.disabled = true;
  // Which console is on screen isn't known before the first status: the form waits for it (the
  // status handler loads it then), instead of showing settings it can't say whose they are.
  if (!forId) return;
  $('#v-note').textContent = t('Loading devices…');
  const r = await fetch('/api/video', { headers: shown() });
  if (mine !== videoLoad) return;                       // a newer load (another console) is on its way
  // (errors are plain text: show the engine's words, not a JSON parse error)
  if (!r.ok) { $('#v-note').textContent = (await r.text()) || `HTTP ${r.status}`; return; }
  const d = await r.json();
  if (mine !== videoLoad) return;
  // every capture card, also one that didn't say which sizes it offers (it still works)
  vdevices = d.devices.filter((x) => x.kind === 'video' || (x.kind !== 'audio' && (x.formats?.length || x.raw)));
  const s = d.settings;
  // Windows and Linux: the card's sound is a separate device (macOS pairs it by itself).
  const sounds = d.devices.filter((x) => x.kind === 'audio');
  $('#v-audio-field').hidden = !sounds.length && !s.audio_device;
  $('#v-audio').replaceChildren(opt('', t('Match the capture card (automatic)'), !s.audio_device),
    ...sounds.map((x) => opt(x.id, x.name, x.id === s.audio_device)));
  if (s.audio_device && !sounds.some((x) => x.id === s.audio_device)) $('#v-audio').append(opt(s.audio_device, s.audio_device, true));
  vsel.device.replaceChildren(...vdevices.map((x) => opt(x.id ?? '', `${x.name}${x.in_use ? ` (${t('in use')})` : ''} · ${x.node ?? x.id ?? ''}`, x.id === s.device)));
  // this console's card while it's unplugged (or Apply would hand it whichever card is listed first)
  if (s.device && !vdevices.some((x) => x.id === s.device)) vsel.device.prepend(opt(s.device, `${s.device_name || s.device} (${t('not connected')})`, true));
  // no card yet: say so instead of showing another console's
  if (!s.device) vsel.device.prepend(opt('', t('Not set: use a free card when one is connected'), true));
  vsel.q.value = s.quality; $('#v-qval').textContent = s.quality;
  fillSizes(s);
  $('#v-note').textContent = '';
  videoFor = forId; videoTries = 0;
  videoChanged.clear();
  for (const f of videoFields()) f.disabled = false;
}
// Every change is saved for the console on screen, by itself (no Apply): it's that console's.
let saveTimer = 0;
const videoChanged = new Set();
async function saveVideo(who) {
  if (!who || who.id !== viewed()?.id) return;        // another console is on screen now: not its settings
  if (videoFor !== who.id) return;                    // the form doesn't show this console's settings yet
  const [width, height] = vsel.size.value.split('x').map(Number);
  // only what was changed here: the rest may have been changed in another window since
  const all = { device: vsel.device.value || null, size: { width, height }, fps: Number(vsel.fps.value), quality: Number(vsel.q.value), audio_device: $('#v-audio').value || null };
  const body = {};
  for (const k of videoChanged) { if (k === 'size') Object.assign(body, all.size); else body[k] = all[k]; }
  videoChanged.clear();
  if (!Object.keys(body).length) return;
  $('#v-note').textContent = t('Saving…');
  const r = await fetch('/api/video', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-NS2Bench-Console': who.id }, body: JSON.stringify(body) });
  if (who.id !== viewed()?.id) return;
  if (r.ok) {
    $('#v-note').textContent = who ? t('Saved for %1').replace('%1', () => who.name) : t('Saved');
    setTimeout(() => { if (live.mode === 'mjpeg') $('#video').src = authURL(`/stream.mjpg?r=${Date.now()}`); live.reconnect(); }, 300);
  } else {
    const why = await r.text();
    $('#v-note').textContent = why;
    // show what is really saved, and keep the reason on screen after the reload
    loadVideo().then(() => { if (who.id === viewed()?.id) $('#v-note').textContent = why; }).catch(() => {});
  }
}
const saveSoon = (...what) => { for (const k of what) videoChanged.add(k); const who = viewed(); clearTimeout(saveTimer); saveTimer = setTimeout(() => saveVideo(who).catch((e) => { $('#v-note').textContent = String(e); }), 400); };
vsel.device.addEventListener('change', () => { fillSizes({ width: 1920, height: 1080, fps: 60 }); saveSoon('device', 'size', 'fps'); });
vsel.size.addEventListener('change', () => { fillFps(vsel.fps.value); saveSoon('size', 'fps'); });
vsel.fps.addEventListener('change', () => saveSoon('fps'));
vsel.q.addEventListener('input', () => { $('#v-qval').textContent = vsel.q.value; });
vsel.q.addEventListener('change', () => saveSoon('quality'));
$('#v-audio').addEventListener('change', () => saveSoon('audio_device'));
loadVideo().catch((e) => { $('#v-note').textContent = String(e); });

// ------------------------------------------------------------ logs panel
const LEVELS = ['debug', 'info', 'warn', 'error'];
const rank = (l) => Math.max(0, LEVELS.indexOf(l));
const ICON = {
  debug: '<circle cx="12" cy="12" r="2.5" fill="currentColor"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5h.01"/>',
  warn: '<path d="M12 3 2 20h20z"/><path d="M12 10v4M12 17h.01"/>',
  error: '<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6M15 9l-6 6"/>',
  hint: '<path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z"/>',
};
const icon = (name) => `<svg class="li" viewBox="0 0 24 24" aria-hidden="true">${ICON[name]}</svg>`;
const logState = { entries: [], counts: {}, levelCounts: { debug: 0, info: 0, warn: 0, error: 0 }, source: store.get('logsource', ''),
  level: LEVELS.includes(store.get('loglevel', 'info')) ? store.get('loglevel', 'info') : 'info', filter: '' };
const logview = $('#logview');
const fmtTime = (t) => new Date(t * 1000).toLocaleTimeString([], { hour12: false });
const sourceLabel = (source) => source === 'board' || source === 'hidd' ? 'bridge' : source;

// (drawn once and then only updated: lines arrive all the time, and a chip replaced between press
// and release never gets its click)
let chipsKey = '';
const sourceChips = new Map(), levelChips = new Map();
function chipButton(cls, onClick) {
  const b = document.createElement('button');
  b.type = 'button'; b.className = cls;
  b.addEventListener('click', onClick);
  return b;
}
function renderChips() {
  const names = ['', ...Object.keys(logState.counts).sort()];
  const key = JSON.stringify([names, document.documentElement.lang]);
  if (key !== chipsKey) {
    chipsKey = key;
    // (a new source appearing must not take the keyboard focus off the chip it is on)
    const had = [...sourceChips].find(([, b]) => b === document.activeElement)?.[0];
    sourceChips.clear(); levelChips.clear();
    for (const n of names) {
      const b = chipButton('chip', () => { logState.source = n; store.set('logsource', n); renderChips(); renderLogs(); });
      b.innerHTML = '<span></span><span class="n"></span>';
      b.firstChild.textContent = sourceLabel(n) || t('all');
      sourceChips.set(n, b);
    }
    for (const l of LEVELS) {
      const b = chipButton(`chip lvl-${l}`, () => { logState.level = l; store.set('loglevel', l); renderChips(); renderLogs(); });
      b.title = { debug: t('Show everything, including API calls and other detail'), info: t('Hide detail; show normal activity and problems'),
        warn: t('Only warnings and errors'), error: t('Only errors') }[l];
      b.innerHTML = `${icon(l)}<span></span><span class="n"></span>`;
      b.children[1].textContent = { debug: t('Everything'), info: t('Info'), warn: t('Problems'), error: t('Errors') }[l];
      levelChips.set(l, b);
    }
    $('#log-sources').replaceChildren(...sourceChips.values());
    $('#log-levels').replaceChildren(...levelChips.values());
    if (had !== undefined) sourceChips.get(had)?.focus();
  }
  const put = (b, on, n) => {
    b.setAttribute('aria-pressed', String(on));
    if (b.lastChild.textContent !== String(n)) b.lastChild.textContent = n;
  };
  for (const [n, b] of sourceChips) put(b, n === logState.source, n ? logState.counts[n] : logState.entries.length);
  for (const [l, b] of levelChips) put(b, l === logState.level, LEVELS.slice(rank(l)).reduce((x, k) => x + logState.levelCounts[k], 0));
}
const visible = (e) => (!logState.source || e.source === logState.source) && rank(e.level) >= rank(logState.level)
  && (!logState.filter || e.text.toLowerCase().includes(logState.filter) || (e.hint || '').toLowerCase().includes(logState.filter));
function row(e) {
  const li = document.createElement('li');
  const level = LEVELS.includes(e.level) ? e.level : 'info';
  li.className = `lv-${level}`;
  li.innerHTML = `<span class="ts"></span><span class="lv">${icon(level)}</span><span class="sv"></span><span class="tx"></span>`;
  li.children[1].title = level;
  li.children[0].textContent = fmtTime(e.t);
  li.children[2].textContent = sourceLabel(e.source); li.children[2].dataset.s = e.source;
  li.children[3].textContent = e.text;
  if (e.hint) {
    const h = document.createElement('span');
    h.className = 'why';
    h.innerHTML = icon('hint');
    h.append(e.hint);
    li.children[3].append(h);
  }
  return li;
}
function renderLogs() {
  logview.replaceChildren(...logState.entries.filter(visible).slice(-1000).map(row));
  logview.scrollTop = logview.scrollHeight;
}
let chipTimer = 0;
function addLog(e) {
  logState.entries.push(e);
  logState.levelCounts[e.level in logState.levelCounts ? e.level : 'info']++;
  const fresh = !(e.source in logState.counts);
  logState.counts[e.source] = (logState.counts[e.source] ?? 0) + 1;
  if (logState.entries.length > 5000) {
    // dropped lines leave the chip counts too
    for (const old of logState.entries.splice(0, 1000)) {
      logState.counts[old.source]--;
      logState.levelCounts[old.level in logState.levelCounts ? old.level : 'info']--;
    }
  }
  if (fresh) renderChips(); else if (!chipTimer) chipTimer = setTimeout(() => { chipTimer = 0; renderChips(); }, 500);
  if ($('#log-pause').checked || !visible(e)) return;
  const stick = logview.scrollHeight - logview.scrollTop - logview.clientHeight < 40;
  logview.append(row(e));
  while (logview.children.length > 1000) logview.firstChild.remove();
  if (stick) logview.scrollTop = logview.scrollHeight;
}
async function copyText(btn, text) {
  try { await navigator.clipboard.writeText(text); } catch {
    const ta = Object.assign(document.createElement('textarea'), { value: text });
    document.body.append(ta); ta.select(); document.execCommand('copy'); ta.remove();
  }
  const label = btn.querySelector('span');
  // (the label from before the first click: a second click must not save "Copied" as the label)
  if (label && btn.dataset.label === undefined) btn.dataset.label = label.textContent;
  btn.classList.add('done'); if (label) label.textContent = t('Copied');
  clearTimeout(btn._copied);
  btn._copied = setTimeout(() => { btn.classList.remove('done'); if (label) { label.textContent = btn.dataset.label; delete btn.dataset.label; } }, 1400);
}
const logText = () => logState.entries.filter(visible)
  .map((e) => `${new Date(e.t * 1000).toISOString()} ${e.level.toUpperCase()} [${e.source}] ${e.text}${e.hint ? `\n    → ${e.hint}` : ''}`).join('\n');
$('#log-copy').addEventListener('click', (e) => copyText(e.currentTarget, logText()));
// The picture and sound of the console on screen, again (another console picked, its card changed).
// The status connection is the same for every console and stays as it is.
function reconnectMedia() {
  if (live.mode === 'mjpeg' && !document.hidden) $('#video').src = authURL(`/stream.mjpg?r=${Date.now()}`);
  live.reconnect();
  // (the sound context stays: WebKit keeps a context made outside a click suspended)
  if (audioCtx && audioNode) {
    const gen = ++audioGen;
    clearTimeout(audioRetry);
    if (audioWs) { audioWs.onclose = null; audioWs.close(); }
    audioWs = null; audioFails = 0;
    audioNode.port.postMessage('flush');
    openAudio(gen);
  }
}
// Reconnect everything the page listens to (after sleep, a cable change or an engine restart).
$('#btn-refresh').addEventListener('click', (e) => {
  const b = e.currentTarget;
  b.classList.remove('spin'); void b.offsetWidth; b.classList.add('spin');
  reconnectMedia();
  // an open socket reopens by itself when closed (and reloads status and missed logs); a closed
  // one is waiting out its retry delay: try now
  if (ws?.readyState === WebSocket.OPEN || ws?.readyState === WebSocket.CONNECTING) ws.close();
  else connect();
});
$('#btn-update').addEventListener('click', () => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'updates' })));
$('#btn-help').addEventListener('click', () => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'help' })));
// click a log line to copy it
logview.addEventListener('click', (e) => {
  const li = e.target.closest('li');
  if (!li || window.getSelection()?.toString()) return;
  navigator.clipboard?.writeText([...li.children].map((c) => c.textContent).join(' '));
  li.classList.add('copied'); setTimeout(() => li.classList.remove('copied'), 700);
});
$('#log-filter').addEventListener('input', (e) => { logState.filter = e.target.value.toLowerCase(); renderLogs(); });
$('#log-screen').addEventListener('change', (e) =>
  fetch('/api/control', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ screen_log: e.target.checked }) }).catch((err) => addEvent({ source: 'error', action: String(err.message || err), t: Date.now() / 1000 })));
$('#log-pause').addEventListener('change', (e) => { if (!e.target.checked) renderLogs(); });
$('#log-download').addEventListener('click', () => {
  const text = logText();
  const a = Object.assign(document.createElement('a'), {
    href: URL.createObjectURL(new Blob([text], { type: 'text/plain' })),
    download: `ns2bench-logs-${new Date().toISOString().replace(/[:.]/g, '-')}.txt` });
  a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 2000);
});
// History at start, and whatever was logged while the connection was down after a reconnect.
// Lines are kept in order and once each (the socket may deliver some of the same ones).
let logsLoaded = false;
let lastShown = '';
let logRun = null;            // which engine start the lines came from (numbers restart with it)

function loadLogs() {
  const last = logState.entries.reduce((m, e) => Math.max(m, e.seq ?? 0), 0);
  return fetch(`/api/logs?limit=2000&level=debug${last ? `&after=${last}` : ''}`).then((r) => r.json()).then((d) => {
    if (d.run != null && logRun != null && d.run !== logRun) {
      // the engine restarted: its numbers start again, so the old lines can't be merged by
      // number. Start over with the new run's history.
      logRun = d.run; logState.entries = [];
      return loadLogs();
    }
    if (d.run != null) logRun = d.run;
    const have = new Set(logState.entries.map((e) => e.seq));
    const fresh = d.entries.filter((e) => !have.has(e.seq));
    fresh.forEach((e) => fromLog(e, false));     // earlier notifications fill the bell's list
    logState.entries.push(...fresh);
    logState.entries.sort((a, b) => (a.seq ?? 0) - (b.seq ?? 0));
    logState.counts = {};
    for (const k in logState.levelCounts) logState.levelCounts[k] = 0;
    for (const e of logState.entries) {
      logState.counts[e.source] = (logState.counts[e.source] ?? 0) + 1;
      logState.levelCounts[e.level in logState.levelCounts ? e.level : 'info']++;
    }
    logsLoaded = true;
    renderChips();
    if (!$('#log-pause').checked) renderLogs();     // a paused view stays where the reader left it
  }).catch(() => {});
}
loadLogs();

fetch('/api/events').then((r) => r.json()).then((evs) => evs.forEach(addEvent)).catch(() => {});
connect();
requestAnimationFrame(tick);

// Status pills are shortcuts: Bridge opens its settings, video jumps to Picture & sound.
const activate = (el, fn) => {
  el.addEventListener('click', fn);
  el.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); fn(); } });
};
activate($('#pill-input'), () => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'devices' })));
activate($('#pill-video'), () => {
  const card = $('#video-card');
  card.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  card.classList.remove('flash'); void card.offsetWidth; card.classList.add('flash');
  $('#v-device').focus({ preventScroll: true });
});

// Getting-started card: ticks itself off and goes away once video and input work.
let drove = store.get('drove', false);
function welcome(videoOk, inp) {
  const inputOk = inp.backend === 'none' ? store.get('viewOnly', false) : inp.connected && inp.usb === 'configured';
  $('#step-video').classList.toggle('done', videoOk);
  $('#step-input').classList.toggle('done', !!inputOk);
  $('#step-drive').classList.toggle('done', drove);
  // Once everything has worked, stay hidden (a sleeping console must not bring it back).
  if (videoOk && inputOk && drove && !store.get('welcomeHidden', false)) store.set('welcomeHidden', true);
  $('#welcome').hidden = !welcomeAsked && store.get('welcomeHidden', false);
}
// Help → Show getting started brings the card back until it is closed again.
let welcomeAsked = false;
document.addEventListener('ns2bench:welcome', () => {
  welcomeAsked = true; $('#welcome').hidden = false;
  $('#welcome').scrollIntoView({ behavior: 'smooth', block: 'nearest' });
});
// Each step goes where it is done.
for (const b of document.querySelectorAll('#welcome .step')) {
  b.addEventListener('click', () => {
    const step = b.dataset.step;
    if (step === 'video') $('#pill-video').click();
    else if (step === 'input') document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'devices' }));
    else if (step === 'drive') $('#screen').focus();
    else document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'integrations' }));
  });
}
$('#welcome-hide').addEventListener('click', () => { welcomeAsked = false; store.set('welcomeHidden', true); $('#welcome').hidden = true; });
$('#welcome-devices').addEventListener('click', () => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'devices' })));
$('#no-picture-video').addEventListener('click', (e) => { e.stopPropagation(); $('#pill-video').click(); });
$('#no-picture-wake').addEventListener('click', (e) => { e.stopPropagation(); document.dispatchEvent(new CustomEvent('ns2bench:wake')); });
$('#no-picture-check').addEventListener('click', (e) => {
  e.stopPropagation();
  document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: 'help' }));
  setTimeout(() => $('#help-doctor').click(), 300);
});
$('#screen').addEventListener('focus', () => { if (!drove) { drove = true; store.set('drove', true); } });

// ------------------------------------------------------------ shortcuts and the action search
// Outside the picture and text fields: ? this list, Ctrl/⌘K search, "," settings, F fullscreen,
// S screenshot, M sound. Inside the picture every key goes to the console.
function drawKeyMap() {
  const list = [...BUTTONS, ...STICKS].map((a) => [bound('key', a), actionName(a)]).filter(([c]) => c);
  $('#keymap').replaceChildren(...list.flatMap(([c, name]) => [Object.assign(document.createElement('dt'), { textContent: capOf(c) }), Object.assign(document.createElement('dd'), { textContent: name })]));
}
onKeysChanged(() => { pad.setHints(hints()); drawKeyMap(); });
document.addEventListener('ns2bench:language', drawKeyMap);
drawKeyMap();
$('#keymap-change').addEventListener('click', () => settingsTab('controls')());
function showKeyMap() {
  const keys = $('details.keys');
  keys.open = true;
  keys.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  keys.classList.remove('flash'); void keys.offsetWidth; keys.classList.add('flash');
}
$('#shortcuts-map').addEventListener('click', () => { $('#shortcuts').close(); showKeyMap(); });
for (const d of document.querySelectorAll('#shortcuts, #whatsnew')) d.querySelector('[data-close]')?.addEventListener('click', () => d.close());
const settingsTab = (tab) => () => document.dispatchEvent(new CustomEvent('ns2bench:settings', { detail: tab }));
const ACTIONS = [
  ['Screenshot', 'save picture image capture', () => $('#btn-shot').click()],
  ['Save clip', 'record video last 30 seconds', () => $('#btn-clip').click()],
  ['Tests & clips', 'test record recorder replay run results video', () => $('#btn-tests').click()],
  ['Results', 'test report passed failed', () => document.dispatchEvent(new CustomEvent('ns2bench:tests', { detail: 'results' }))],
  ['Clips', 'video watch play saved', () => document.dispatchEvent(new CustomEvent('ns2bench:tests', { detail: 'clips' }))],
  ['Fullscreen', 'full screen big', () => $('#btn-full').click()],
  ['Sound on or off', 'audio mute', () => $('#btn-sound').click()],
  ['Reconnect the picture, sound and status', 'refresh reload retry', () => $('#btn-refresh').click()],
  ['Switch between light and dark', 'theme dark light mode', () => $('#btn-theme').click()],
  ['Video settings', 'capture card device resolution fps', () => $('#pill-video').click()],
  ['Wake the console', 'power on sleep wake cec black screen', () => document.dispatchEvent(new CustomEvent('ns2bench:wake'))],
  ['Power and wake', 'power button switchbot cec sleep', () => { settingsTab('devices')(); setTimeout(() => $('#power-settings').scrollIntoView({ block: 'center' }), 300); }],
  ['Input device (Bridge)', 'devices bridge pico ch9329 serial input', settingsTab('devices')],
  ['Calibrate presses', 'calibrate press length timing', () => { settingsTab('devices')(); setTimeout(() => $('#calibrate').scrollIntoView({ block: 'center' }), 300); }],
  ['Console network', 'network dhcp dns offline', settingsTab('network')],
  ['Connect an agent', 'mcp claude codex opencode ai agent', settingsTab('integrations')],
  ['API', 'http api token curl', settingsTab('integrations')],
  ['Block agents (on or off)', 'manual only stop agent', () => $('#manual-only').click()],
  ['Install command line tool', 'cli terminal path pico board helper install', settingsTab('install')],
  ['Change keys and buttons', 'remap keyboard gamepad controls turbo bind', settingsTab('controls')],
  ['Macros', 'macro sequence hotkey repeat turbo', settingsTab('controls')],
  ['Use a phone', 'phone tablet view qr remote mobile', settingsTab('phone')],
  ['Places', 'remember screen go menu way', () => document.dispatchEvent(new CustomEvent('ns2bench:tests', { detail: 'places' }))],
  ['Measure smoothness', 'fps frame rate stutter performance', () => $('#p-smooth').click()],
  ['Appearance', 'theme text size language accessibility font', settingsTab('appearance')],
  ['Notifications', 'alerts bell', settingsTab('notifications')],
  ['Check for updates', 'update version upgrade', settingsTab('updates')],
  ['What’s new', 'changelog release notes', () => { settingsTab('updates')(); setTimeout(() => $('#whatsnew-open').click(), 300); }],
  ['Run the check', 'doctor diagnose broken problem', () => { settingsTab('help')(); setTimeout(() => $('#help-doctor').click(), 300); }],
  ['Help', 'faq problems report bug', settingsTab('help')],
  ['Save bug report', 'bundle zip issue', () => { settingsTab('help')(); setTimeout(() => $('#help-bundle').click(), 300); }],
  ['Show getting started', 'welcome onboarding setup', () => document.dispatchEvent(new CustomEvent('ns2bench:welcome'))],
  ['Show the keyboard map', 'keys keyboard map controls', showKeyMap],
  ['Keyboard shortcuts', 'shortcuts hotkeys', () => $('#shortcuts').showModal()],
  ['About', 'version license support thanks', settingsTab('about')],
];
let paletteHits = [], paletteAt = 0;
function renderPalette() {
  const q = $('#palette-q').value.trim().toLowerCase();
  // Names that match come before matches on a related word.
  const rank = ([label, words]) => (!q ? 0 : `${t(label)} ${label}`.toLowerCase().includes(q) ? 0 : words.includes(q) ? 1 : 2);
  paletteHits = ACTIONS.map((a, i) => [a, rank(a), i]).filter(([, r]) => r < 2).sort((x, y) => x[1] - y[1] || x[2] - y[2]).map(([a]) => a).slice(0, 12);
  paletteAt = Math.min(paletteAt, Math.max(0, paletteHits.length - 1));
  $('#palette-list').replaceChildren(...paletteHits.map(([label], i) => {
    const li = Object.assign(document.createElement('li'), { textContent: t(label) });
    li.setAttribute('role', 'option'); li.setAttribute('aria-selected', String(i === paletteAt));
    li.addEventListener('click', () => runPalette(i));
    return li;
  }));
}
function runPalette(i) { const a = paletteHits[i]; if (!a) return; $('#palette').close(); a[2](); }
function openPalette() { $('#palette-q').value = ''; paletteAt = 0; renderPalette(); $('#palette').showModal(); $('#palette-q').focus(); }
$('#palette-q').addEventListener('input', () => { paletteAt = 0; renderPalette(); });
$('#palette-q').addEventListener('keydown', (e) => {
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); paletteAt = (paletteAt + (e.key === 'ArrowDown' ? 1 : -1) + paletteHits.length) % Math.max(1, paletteHits.length); renderPalette(); }
  else if (e.key === 'Enter') { e.preventDefault(); runPalette(paletteAt); }
});
$('#palette').addEventListener('click', (e) => { if (e.target === e.currentTarget) e.currentTarget.close(); });
document.addEventListener('keydown', (e) => {
  if (e.repeat || document.querySelector('dialog[open]') || e.target.closest?.('#screen, input, select, textarea, dialog')) return;
  if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key.toLowerCase() === 'k') { e.preventDefault(); openPalette(); return; }
  if ((e.metaKey || e.ctrlKey) && e.key === ',') { e.preventDefault(); $('#btn-settings').click(); return; }
  if (e.metaKey || e.ctrlKey || e.altKey) return;
  const act = { '?': () => $('#shortcuts').showModal(), ',': () => $('#btn-settings').click(), f: () => $('#btn-full').click(),
    s: () => $('#btn-shot').click(), m: () => $('#btn-sound').click() }[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (act) { e.preventDefault(); act(); }
});

// ------------------------------------------------------------ smoothness
$('#p-smooth').addEventListener('click', async (e) => {
  const b = e.currentTarget, out = $('#smooth');
  if (b.disabled) return;
  b.disabled = true;
  out.hidden = false;
  out.textContent = t('Measuring for 10 seconds. Play on: something has to move.');
  try {
    const r = await fetch('/api/smoothness', { method: 'POST', headers: shown({ 'Content-Type': 'application/json' }), body: '{"seconds": 10}' });
    if (!r.ok) throw new Error(await r.text());
    const d = await r.json();
    if (!d.ok) { out.textContent = t(d.message); return; }
    const num = (n) => n.toLocaleString(language(), { maximumFractionDigits: 1 });
    const line = (name, value) => [Object.assign(document.createElement('dt'), { textContent: name }), Object.assign(document.createElement('dd'), { textContent: value })];
    const dl = Object.assign(document.createElement('dl'), { className: 'kv' });
    dl.append(...line(t('Pictures a second'), num(d.fps)), ...line(t('In the slowest moments'), num(d.low_fps)), ...line(t('Longest standstill'), `${num(d.longest_ms)} ms`),
      ...line(t('Stutters'), num(d.stutters)), ...line(t('Evenly spaced'), `${d.even_percent}%`));
    const notes = [];
    if (d.capture_fps < 55) notes.push(t('The capture runs below 60 FPS, so a faster game can’t be told. Pick 60 under Resolution, FPS, quality.'));
    if (d.note) notes.push(t(d.note));
    out.replaceChildren(dl, ...notes.map((x) => Object.assign(document.createElement('p'), { className: 'hint', textContent: x })));
  } catch (err) { out.hidden = true; toast(t(err.message || String(err)), 'error'); } finally { b.disabled = false; }
});
// What the engine answers there, for the translations.
void [t('The picture hardly moved. Measure while something moves: turn the camera or walk around.'), t('This computer was too busy to look at every picture, so the result is rough.')];

// ------------------------------------------------------------ fullscreen toolbar
// Everything you need without leaving fullscreen: status, Joy-Con and key labels,
// sound, screenshot, clip, exit. Buttons reuse the main toolbar's actions and give
// keyboard focus back to the console so driving continues.
const fsBar = $('#fs-bar');
let fsTimer = 0;
const fsShow = () => {
  // Mouse aiming (pointer lock) must not keep the toolbar over the game.
  if (document.fullscreenElement !== consoleEl || captured()) return;
  consoleEl.classList.add('fs-show');
  clearTimeout(fsTimer);
  fsTimer = setTimeout(() => consoleEl.classList.remove('fs-show'), 2500);
};
consoleEl.addEventListener('mousemove', fsShow);
document.addEventListener('fullscreenchange', () => { syncFs(); fsShow(); });
function syncFs() {
  for (const [id, src] of [['#fs-video', '#pill-video'], ['#fs-input', '#pill-input']]) {
    $(id).textContent = $(src).textContent;
    $(id).className = `fs-pill ${$(src).classList.contains('ok') ? 'ok' : 'bad'}`;
  }
  fsBar.querySelector('[data-fs=pad]').setAttribute('aria-pressed', String(showPad.checked));
  fsBar.querySelector('[data-fs=keys]').setAttribute('aria-pressed', String(showKeys.checked));
  fsBar.querySelector('[data-fs=sound]').setAttribute('aria-pressed', $('#btn-sound').getAttribute('aria-pressed') || 'false');
}
setInterval(() => { if (document.fullscreenElement === consoleEl) syncFs(); }, 1000);
fsBar.addEventListener('click', (e) => {
  const b = e.target.closest('[data-fs]');
  if (!b) return;
  const act = b.dataset.fs;
  if (act === 'pad') showPad.click();
  else if (act === 'keys') showKeys.click();
  else if (act === 'sound') $('#btn-sound').click();
  else if (act === 'shot') $('#btn-shot').click();
  else if (act === 'clip') $('#btn-clip').click();
  else if (act === 'exit') { document.exitFullscreen?.(); return; }
  setTimeout(syncFs, 50);
  $('#screen').focus({ preventScroll: true });
});
