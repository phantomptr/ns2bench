// Remember the person's choices (theme, text size, language, notifications, layout…) in the
// engine's folder (~/.ns2bench/ui.json), so they are the same in the desktop app and in a browser, and still there if the browser's storage is cleared.
// localStorage stays the fast copy every module reads; this keeps the two in step.
//
// Only the page that is the person at the bench (it has the app's key, or the link
// `ns2bench serve` printed) reads and writes the file. A watch-only tab keeps its own choices.
// Only changed keys are sent and the engine merges them, so two open windows don't undo each other.
import { apiFetch, hasUiKey } from './client.js';

const mine = (k) => typeof k === 'string' && k.startsWith('ns2bench.');
const local = () => {
  const out = {};
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (mine(k)) out[k] = localStorage.getItem(k);
    }
  } catch { /* storage blocked */ }
  return out;
};
const dirty = new Set();
// Changes sent but not yet confirmed saved, kept for this tab: a change made just before a reload
// is sent as the page goes away, and the reloaded page can read the file before that send lands.
// The reloaded page keeps these (and sends them again) rather than taking the file's older value.
const PENDING = 'ns2bench.prefs.pending';
const pending = () => { try { return JSON.parse(sessionStorage.getItem(PENDING) || '{}') || {}; } catch { return {}; } };
const setPending = (m) => { try { if (Object.keys(m).length) sessionStorage.setItem(PENDING, JSON.stringify(m)); else sessionStorage.removeItem(PENDING); } catch { /* blocked */ } };
const sent = {};                       // what the file holds, as far as this page knows
let timer = 0, ready = false, refused = false;
const save = () => {
  timer = 0;
  if (refused || !dirty.size) return Promise.resolve();
  const change = {};
  for (const k of dirty) {
    let v = null;
    try { v = localStorage.getItem(k); } catch { /* blocked */ }
    if (sent[k] !== v) change[k] = v;  // null: remove
  }
  dirty.clear();
  if (!Object.keys(change).length) return Promise.resolve();
  Object.assign(sent, change);
  setPending({ ...pending(), ...change });
  return apiFetch('/api/prefs', { method: 'POST', keepalive: true, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(change) })
    .then((r) => {
      if (r.status === 403) refused = true;
      // saved (or refused for good): no longer waiting, unless changed again meanwhile
      const p = pending();
      for (const k in change) if (p[k] === change[k]) delete p[k];
      setPending(p);
    })
    .catch(() => { for (const k in change) { dirty.add(k); delete sent[k]; } });
};
// Nothing is saved before the file has been read: the defaults a fresh browser writes while
// starting must not replace the person's choices.
const later = (k) => { dirty.add(k); if (!ready) return; clearTimeout(timer); timer = setTimeout(save, 400); };

try {
  const { setItem, removeItem } = Storage.prototype;
  Storage.prototype.setItem = function (k, v) { setItem.call(this, k, v); if (this === localStorage && mine(k)) later(k); };
  Storage.prototype.removeItem = function (k) { removeItem.call(this, k); if (this === localStorage && mine(k)) later(k); };
} catch { /* storage blocked */ }
/** Save now (before a reload that must see the change). */
export const savePrefsNow = () => { clearTimeout(timer); return save(); };
addEventListener('pagehide', () => { if (timer) { clearTimeout(timer); save(); } });

let done;
/** Resolves once saved choices are applied: read stored state after this, not before. */
export const prefsReady = new Promise((r) => { done = () => { window.__ns2benchPrefs = 'ready'; r(); }; });

// At start: the saved file wins. If this browser had something else (a new browser, cleared
// storage, or changes made in another window), take the saved values and load once more.
let loading = false;
function load() {
  if (loading || ready) return;
  loading = true;
  apiFetch('/api/prefs').then((r) => (r.ok ? r.json() : null)).then((saved) => {
  if (!saved) return done();
  ready = true;
  for (const [k, v] of Object.entries(saved)) if (mine(k)) sent[k] = v;
  const here = local();
  // first run, or choices only this browser has: send them
  for (const k of Object.keys(here)) if (!(k in saved)) dirty.add(k);
  // changed here just before a reload, maybe not in the file yet: this tab's value wins
  const waiting = pending();
  for (const k of Object.keys(waiting)) if (mine(k) && waiting[k] === (here[k] ?? null) && saved[k] !== waiting[k]) { dirty.add(k); delete sent[k]; }
  if (dirty.size) later([...dirty][0]);
  const differs = Object.keys(saved).filter((k) => mine(k) && here[k] !== saved[k] && !(k in waiting && waiting[k] === (here[k] ?? null)));
  let again = false;
  try {
    if (!differs.length) { sessionStorage.removeItem('ns2bench.prefs.loaded'); return done(); }
    again = sessionStorage.getItem('ns2bench.prefs.loaded') === '1';
    sessionStorage.setItem('ns2bench.prefs.loaded', '1');
    for (const k of differs) Storage.prototype.setItem.call(localStorage, k, saved[k]);
  } catch { return done(); }
  if (!again) location.reload(); else done();
}).catch(() => done()).finally(() => { loading = false; });
}
if (!hasUiKey) done(); else load();
/** The first load failed (the engine was away): try again, so changes get saved from then on. */
export function retryPrefs() { if (hasUiKey) load(); }
