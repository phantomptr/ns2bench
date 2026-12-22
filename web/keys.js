// Which key and which gamepad button does what, turbo and "stays down" buttons, and the turbo speed.
// The person's changes are kept with their other choices (prefs.js); everything else is the default.

/** Default keys, by what they do. Codes are KeyboardEvent.code: a place on the keyboard, not a letter. */
const KEYS = { A: 'KeyL', B: 'KeyK', X: 'KeyI', Y: 'KeyJ', L: 'KeyQ', R: 'KeyE', ZL: 'Digit1', ZR: 'Digit3',
  UP: 'ArrowUp', DOWN: 'ArrowDown', LEFT: 'ArrowLeft', RIGHT: 'ArrowRight',
  PLUS: 'Enter', MINUS: 'Backspace', HOME: 'Backquote', CAPTURE: 'KeyP', LSTICK: 'KeyV', RSTICK: 'KeyN',
  C: 'KeyC', GL: 'KeyZ', GR: 'KeyX',            // these reach the console in Pro Controller mode
  'left:up': 'KeyW', 'left:down': 'KeyS', 'left:left': 'KeyA', 'left:right': 'KeyD',
  'right:up': 'KeyT', 'right:down': 'KeyG', 'right:left': 'KeyF', 'right:right': 'KeyH' };
// Standard Gamepad API numbers -> Switch, by physical position (bottom face = B).
const PADS = { B: 0, A: 1, Y: 2, X: 3, L: 4, R: 5, ZL: 6, ZR: 7, MINUS: 8, PLUS: 9, LSTICK: 10, RSTICK: 11,
  UP: 12, DOWN: 13, LEFT: 14, RIGHT: 15, HOME: 16, CAPTURE: 17 };
export const BUTTONS = Object.keys(KEYS).filter((a) => !a.includes(':'));
export const STICKS = Object.keys(KEYS).filter((a) => a.includes(':'));
export const isMacro = (action) => action.startsWith('macro:');
const TILT = { up: [1, -1], down: [1, 1], left: [0, -1], right: [0, 1] };
/** 'left:up' -> [stick, axis, direction]; undefined for anything else. */
export function tiltOf(action) { const [s, d] = action.split(':'); return TILT[d] && !isMacro(action) ? [s === 'left' ? 0 : 1, ...TILT[d]] : undefined; }
// Presses a second. The console needs each press, and each pause, to last about 50 ms.
export const TURBO = { slow: 4, normal: 6, fast: 7.5 };

const read = (k, d) => { try { return JSON.parse(localStorage.getItem(`ns2bench.${k}`)) ?? d; } catch { return d; } };
const write = (k, v, empty) => { try { if (empty) localStorage.removeItem(`ns2bench.${k}`); else localStorage.setItem(`ns2bench.${k}`, JSON.stringify(v)); } catch { /* private mode */ } };
const object = (v) => (v && typeof v === 'object' && !Array.isArray(v) ? v : {});
// what differs from the defaults: {action: code | null (nothing)}
const mine = { key: object(read('keys', {})), pad: object(read('padbuttons', {})) };
const ways = object(read('buttonways', {}));             // {button: 'turbo' | 'toggle'}
let speed = read('turbospeed', 'normal');
const DEFAULTS = { key: KEYS, pad: PADS };
const listeners = [];
let byKey, byPad;

function index() {
  const flip = (kind) => new Map([...new Set([...Object.keys(DEFAULTS[kind]), ...Object.keys(mine[kind])])]
    .map((a) => [bound(kind, a), a]).filter(([c]) => c !== null));
  byKey = flip('key'); byPad = flip('pad');
}
/** The key code or gamepad button of an action, or null. kind: 'key' | 'pad' */
export function bound(kind, action) { return (action in mine[kind] ? mine[kind][action] : DEFAULTS[kind][action]) ?? null; }
export const actionOfKey = (code) => byKey.get(code);
export const actionOfPad = (n) => byPad.get(n);
export const wayOf = (button) => ways[button] || '';
export const turboSpeed = () => (speed in TURBO ? speed : 'normal');
export function onKeysChanged(fn) { listeners.push(fn); }
const NAME = { key: 'keys', pad: 'padbuttons' };
/** Only what was changed is written: another window may have changed the rest meanwhile. */
function saved(...what) {
  for (const kind of ['key', 'pad']) {
    if (!what.includes(kind)) continue;
    for (const [a, c] of Object.entries(mine[kind])) if (c === (DEFAULTS[kind][a] ?? null)) delete mine[kind][a];
    write(NAME[kind], mine[kind], !Object.keys(mine[kind]).length);
  }
  if (what.includes('ways')) write('buttonways', ways, !Object.keys(ways).length);
  if (what.includes('speed')) write('turbospeed', speed, speed === 'normal');
  index();
  for (const fn of listeners) fn();
}
/** Give an action a key or gamepad button (null: none). Whatever had it before loses it: returned. */
export function bind(kind, action, code) {
  const before = code === null ? undefined : (kind === 'key' ? byKey : byPad).get(code);
  if (before && before !== action) mine[kind][before] = null;
  mine[kind][action] = code;
  saved(kind);
  return before === action ? undefined : before;
}
export function setWay(button, way) { if (way) ways[button] = way; else delete ways[button]; saved('ways'); }
export function setTurboSpeed(v) { speed = v; saved('speed'); }
export const changed = () => !!(Object.keys(mine.key).length + Object.keys(mine.pad).length + Object.keys(ways).length) || speed !== 'normal';
export function resetKeys() {
  // (a macro's key is no changed default: it stays, unless a button needs it back)
  for (const kind of ['key', 'pad']) {
    const taken = Object.values(DEFAULTS[kind]);
    mine[kind] = Object.fromEntries(Object.entries(mine[kind]).filter(([a, c]) => isMacro(a) && c !== null && !taken.includes(c)));
  }
  for (const b of Object.keys(ways)) delete ways[b];
  speed = 'normal';
  saved('key', 'pad', 'ways', 'speed');
}
/** Forget the keys of macros that are gone. */
export function keepMacros(ids) {
  let gone = false;
  for (const kind of ['key', 'pad']) for (const a of Object.keys(mine[kind])) if (isMacro(a) && !ids.has(a.slice(6))) { delete mine[kind][a]; gone = true; }
  if (gone) saved('key', 'pad');
}
index();

// ------------------------------------------------------------ names
const KEYCAP = { ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Backspace: 'Bksp', Backquote: '` ~', Minus: '-', Equal: '=',
  BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/', ShiftLeft: 'Shift', ShiftRight: `Shift →`,
  ControlLeft: 'Ctrl', ControlRight: `Ctrl →`, AltLeft: 'Alt', AltRight: `Alt →`, MetaLeft: '⌘', MetaRight: '⌘ →', CapsLock: 'Caps' };
export const capOf = (code) => KEYCAP[code] ?? code.replace(/^Key|^Digit/, '').replace(/^Numpad/, `Num `);
const PADCAP = ['A / ✕', 'B / ○', 'X / □', 'Y / △', 'L1', 'R1', 'L2', 'R2', 'Select', 'Start', 'L3', 'R3', '✚ ↑', '✚ ↓', '✚ ←', '✚ →', 'Guide'];
export const padCapOf = (n) => PADCAP[n] ?? `#${n}`;
/** What to print on the drawn controller: {A: ['L'], …, left: ['W', 'A', 'S', 'D']} */
export function hints() {
  const out = {};
  for (const b of BUTTONS) { const c = bound('key', b); if (c) out[b] = [capOf(c)]; }
  for (const s of ['left', 'right']) out[s] = ['up', 'left', 'down', 'right'].map((d) => { const c = bound('key', `${s}:${d}`); return c ? capOf(c) : '·'; });
  return out;
}

// ------------------------------------------------------------ turbo and "stays down"
const since = new Map(), latched = new Set();
let was = new Set(), shortest = 75;
/** The shortest press the console takes, as calibrated (ms). */
export function setShortest(ms) { if (ms > 0) shortest = ms; }
/** The buttons that are down for the console now, from those that are held. Called every frame. */
export function played(held, now) {
  const out = new Set();
  for (const b of held) {
    const way = ways[b];
    if (!was.has(b)) { since.set(b, now); if (way === 'toggle') { if (latched.has(b)) latched.delete(b); else latched.add(b); } }
    if (way === 'turbo') {
      // (the engine keeps a press down for the shortest one: the pause has to come after that)
      const half = 500 / TURBO[turboSpeed()], down = Math.max(half, shortest), up = Math.max(half, 55);
      if ((now - since.get(b)) % (down + up) < down) out.add(b);
    } else if (way !== 'toggle') out.add(b);
  }
  was = new Set(held);
  for (const b of latched) { if (ways[b] === 'toggle') out.add(b); else latched.delete(b); }
  return out;
}
/** What stays down is let go. (A button still held on a gamepad was not pressed anew: `was` stays.) */
export function letGo() { latched.clear(); }
