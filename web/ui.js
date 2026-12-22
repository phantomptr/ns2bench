// Small shared interface pieces: toasts for the result of an action, and a
// confirm dialog before anything that interrupts the console or removes something.
import { t } from './i18n.js';

const $ = (s) => document.querySelector(s);

// ---------------------------------------------------------------- toasts
// Bottom right, at most three, newest last. Errors stay until closed; the rest fade.
const TONES = { info: 5000, ok: 4000, warn: 8000, error: 0 };
// The container leaves the top layer when its last toast goes.
const boxEl = document.querySelector('#toasts');
if (boxEl) new MutationObserver(() => { if (!boxEl.children.length) try { boxEl.hidePopover(); } catch { /* fine */ } }).observe(boxEl, { childList: true });
// A modal dialog (Settings, a confirm) makes everything outside it inert, toasts included: shown
// on top, but their × and buttons ignored clicks. So the toasts live inside the topmost modal
// dialog while one is open, and go back to the page when it closes.
function placeToasts(box) {
  const modal = [...document.querySelectorAll('dialog[open]')].filter((d) => d.matches(':modal')).pop();
  const home = modal || document.body;
  if (box.parentElement === home) return;
  home.append(box);                           // moving it closes the popover: show it again
  if (box.children.length) try { box.showPopover(); } catch { /* no popover support */ }
}
if (boxEl) {
  document.addEventListener('close', (e) => {
    if (e.target instanceof HTMLDialogElement && e.target.contains(boxEl)) setTimeout(() => placeToasts(boxEl), 0);
  }, true);
}
export function toast(text, tone = 'info', action = null) {
  const box = $('#toasts');
  if (!box || !text) return;
  const el = document.createElement('div');
  el.className = `toast ${tone}`;
  el.setAttribute('role', tone === 'error' ? 'alert' : 'status');
  const msg = Object.assign(document.createElement('span'), { textContent: text });
  el.append(msg);
  if (action) {
    const b = Object.assign(document.createElement('button'), { type: 'button', textContent: action.label });
    b.onclick = () => { action.run(); el.remove(); };
    el.append(b);
  }
  const close = Object.assign(document.createElement('button'), { type: 'button', className: 'x', textContent: '×' });
  close.setAttribute('aria-label', t('Close'));
  close.onclick = () => el.remove();
  el.append(close);
  box.append(el);
  while (box.children.length > 3) box.firstElementChild.remove();
  placeToasts(box);
  // Above whatever dialog is open (dialogs sit in the top layer, and make the rest inert).
  try { if (box.matches(':popover-open')) box.hidePopover(); box.showPopover(); } catch { /* no popover support */ }
  const ms = TONES[tone] ?? 5000;
  if (ms) setTimeout(() => el.remove(), ms);
}

// ---------------------------------------------------------------- confirm
// ask({title, body, confirm, destructive}) -> Promise<boolean>. A destructive one starts on Cancel.
export function ask({ title, body = '', confirm = t('Continue'), destructive = false }) {
  const d = $('#confirm');
  if (!d) return Promise.resolve(true);
  $('#confirm-title').textContent = title;
  $('#confirm-body').textContent = body;
  const ok = $('#confirm-ok'), cancel = $('#confirm-cancel');
  ok.textContent = confirm;
  ok.className = destructive ? 'danger' : 'primary';
  return new Promise((resolve) => {
    const done = (v) => { resolve(v); d.close(); };
    // (browsers let a dialog refuse Esc only so often, then close it anyway: that is a no)
    d.onclose = () => resolve(false);
    ok.onclick = () => done(true);
    cancel.onclick = () => done(false);
    d.oncancel = (e) => { e.preventDefault(); done(false); };
    if (!d.open) d.showModal();
    // toasts already on screen move into this dialog, or they'd sit behind it, unclickable
    if (boxEl) placeToasts(boxEl);
    (destructive ? cancel : ok).focus();
  });
}
