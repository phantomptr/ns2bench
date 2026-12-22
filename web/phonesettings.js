// Settings → Phone: turn the phone view on, and show its link as a code to scan.
import { apiFetch } from './client.js';
import { t } from './i18n.js';
import { toast } from './ui.js';

const $ = (s) => document.querySelector(s);
async function api(body) {
  const r = await apiFetch('/api/phone', body ? { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) } : {});
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}
function draw(p) {
  $('#phone-on').checked = p.on;
  if (p.on) $('#phone-drive').checked = p.drive;
  $('#phone-link').hidden = !p.url;
  if (p.url) {
    // (made by this engine; as a picture, so that nothing in it is ever run)
    const img = Object.assign(new Image(), { alt: '', src: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(p.qr)}` });
    $('#phone-qr').replaceChildren(img);
    $('#phone-url').textContent = p.url;
  }
  $('#phone-error').hidden = !p.error;
  $('#phone-error').textContent = p.error ? t(p.error) : '';
}
// What the engine answers here, for the translations.
void [t('This computer is not on a home network (Wi-Fi or cable).')];
let busy = false;
async function set() {
  if (busy) return;
  busy = true;
  try { draw(await api({ on: $('#phone-on').checked, drive: $('#phone-drive').checked })); }
  catch (e) { toast(t(e.message || String(e)), 'error'); draw(await api().catch(() => ({ on: false }))); }
  finally { busy = false; }
}
$('#phone-on').addEventListener('change', set);
$('#phone-drive').addEventListener('change', () => { if ($('#phone-on').checked) set(); });
$('#phone-copy').addEventListener('click', async () => {
  try { await navigator.clipboard.writeText($('#phone-url').textContent); toast(t('Copied'), 'ok'); }
  catch { getSelection().selectAllChildren($('#phone-url')); }
});
document.addEventListener('ns2bench:pane', (e) => { if (e.detail === 'phone') api().then(draw).catch((x) => toast(t(x.message || String(x)), 'error')); });
