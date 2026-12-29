import { apiFetch, authURL, hasUiKey, setToken } from './client.js';
import { t } from './i18n.js';
import { inboxAdd, notify } from './notify.js';
import { ask, toast } from './ui.js';
import { prefsReady, savePrefsNow } from './prefs.js';
import { cardChanged } from './consoles.js';
const $ = (s) => document.querySelector(s);
const dialog = $('#settings');
let networkRevision = 0, inputRevision = 0;
$('#network-settings').addEventListener('change', () => { networkRevision++; });
$('#input-settings').addEventListener('input', () => { inputRevision++; });
$('#input-settings').addEventListener('change', () => { inputRevision++; });
// Results of an action show as a toast next to where people are looking, not in a line at the top.
const message = (s, tone = 'info') => { if (s) toast(t(s), tone); };
async function api(path, body) {
  const r = await apiFetch(path, body === undefined ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}
function run(fn) { return async (event) => { event?.preventDefault(); try { await fn(event); } catch (e) { message(e.message || String(e), 'error'); } }; }
// (the tab left open is shown afresh: its list may have changed, or it was still waiting)
$('#btn-settings').onclick = run(async () => {
  document.activeElement?.blur(); dialog.showModal();
  const open = dialog.querySelector('[data-tab][aria-pressed="true"]')?.dataset.tab;
  if (open) showTab(open).catch(() => {});
  await refresh();
});
$('#settings-close').onclick = () => dialog.close();
dialog.addEventListener('keydown', (e) => e.stopPropagation());
async function showTab(tab) {
  dialog.querySelectorAll('[data-tab]').forEach((t) => t.setAttribute('aria-pressed', String(t.dataset.tab === tab)));
  dialog.querySelectorAll('[data-pane]').forEach((p) => { p.hidden = p.dataset.pane !== tab; });
  document.dispatchEvent(new CustomEvent('ns2bench:pane', { detail: tab }));
  if (tab === 'network') await network();
  if (tab === 'consoles') await consolesPaneRetrying();
  // Opening Updates looks again (at most every 10 minutes), instead of showing an old answer.
  if (tab === 'updates' && invoke && Date.now() - (nextCheck - 6 * 3600000) > 600000) updateAction('check', true).then(automaticUpdates).catch(() => {});
  if (tab === 'devices') serialPorts();
}
for (const b of dialog.querySelectorAll('[data-tab]')) b.onclick = run(() => showTab(b.dataset.tab));
// Other parts of the page (status pills, the getting-started card) open a tab directly.
document.addEventListener('ns2bench:settings', run(async (e) => {
  if (!dialog.open) { document.activeElement?.blur(); dialog.showModal(); }
  await showTab(e.detail || 'devices'); await refresh();
}));
async function about() {
  const s = await api('/api/status');
  $('#about-version').textContent = s.version ? `v${s.version}` : '';
}
async function refresh() {
  const results = await Promise.allSettled([input(), network(), integrations(), about(), power()]);
  const errors = results.filter((r) => r.status === 'rejected').map((r) => r.reason.message);
  message(errors.join(' · '), 'error');
}
function inputFields() {
  const kind = $('#input-kind').value;
  $('#input-network').hidden = kind !== 'hidd';
  $('#input-serial').hidden = !['serial', 'ch9329'].includes(kind);
  $('#input-help').textContent = ({ hidd: 'Any compatible Linux USB gadget device running NS2Bench Bridge. Use its management IP or hostname.',
    serial: 'Pico: UART0 GP0/GP1 + GND to a 3.3 V USB-UART adapter; 921600 baud. Console uses the Pico USB port.',
    ch9329: 'Keyboard and mouse only; controller buttons and sticks are unavailable. Match the module’s configured baud (usually 9600).', none: 'Capture and other tools remain available without input.' })[kind];
}
$('#input-kind').onchange = () => { $('#input-baud').value = $('#input-kind').value === 'serial' ? '921600' : '9600'; inputFields(); };
async function input() {
  const revision = inputRevision;
  const { settings: s } = await api('/api/input');
  if (revision !== inputRevision) return;
  $('#input-kind').value = s.backend; $('#input-host').value = s.host || ''; $('#input-port').value = s.port || 7631;
  $('#input-path').value = s.serial_port || ''; $('#input-baud').value = String(s.baud || 921600); $('#input-token-file').value = s.token_file || '';
  inputFields();
}
$('#input-settings').onsubmit = run(async () => {
  const kind = $('#input-kind').value;
  const s = { backend: kind };
  if (kind === 'hidd') {
    // A pasted "192.168.79.2:7631" or "http://host:7631/" goes into the two fields.
    const m = $('#input-host').value.trim().replace(/^[a-z]+:\/\//i, '').replace(/\/.*$/, '').match(/^([^:\s]+):(\d{1,5})$/);
    if (m) { $('#input-host').value = m[1]; $('#input-port').value = m[2]; }
    Object.assign(s, { host: $('#input-host').value.trim(), port: Number($('#input-port').value), token_file: $('#input-token-file').value.trim() || null });
  }
  if (['serial', 'ch9329'].includes(kind)) Object.assign(s, { serial_port: $('#input-path').value.trim(), baud: Number($('#input-baud').value) });
  await api('/api/input', s);
  try { localStorage.setItem('ns2bench.viewOnly', JSON.stringify(kind === 'none')); } catch { /* private mode */ }
  await checkInput(kind);
});
function networkFields() {
  const topology = $('#network-topology').value, direct = topology === 'direct', shared = topology === 'shared';
  for (const key of ['dhcp', 'dns', 'connectivity']) {
    const el = $(`#network-${key}`);
    // shared: DNS and the test page only; handing out addresses would fight the home router
    const on = direct || (shared && key !== 'dhcp');
    el.disabled = !on; if (!on) el.checked = false;
    // say why it can't be turned on, right where it is greyed out
    el.closest('label').title = !on && key === 'dhcp' && shared ? t('Off on a shared home network: it would hand out addresses on your home network and fight your router. The consoles use fixed addresses instead.') : '';
  }
  $('#shared-setup').hidden = !shared;
  if (shared) { $('#network-help').textContent = t('Consoles stay on your home network with manual settings (gateway: their own address, DNS: this computer). NS2Bench answers only their connection test and refuses every other name, including all of Nintendo. Set it up below.'); return; }
  $('#network-help').textContent = direct
    ? 'Requires the local ns2bench-netd service on macOS or Linux and a dedicated console interface. Interface/address changes require configuring that interface and restarting netd.'
    : $('#network-topology').value === 'router'
      ? 'Use a router/VLAN/SSID with internet access blocked for the console, including IPv6. The computer may share that LAN. Router DHCP supplies addresses; NS2Bench cannot enforce an external router’s firewall.'
      : 'No local network services. USB input and HDMI capture still work. NS2Bench cannot verify an unmanaged console network is offline.';
}
$('#network-topology').onchange = networkFields;
// (several can be under way at once — the 5 s refresh, a tab opening, after Stop: only the
// newest answer is drawn, an older one landing later must not bring back what changed)
let networkSeq = 0, formOwed = -1;
async function network(loadForm = true) {
  // (a form still to be filled in stays owed: the 5 s refresh overtaking a slow first answer
  // must not leave the form empty, as if everything were off)
  if (loadForm) formOwed = networkRevision;
  const seq = ++networkSeq;
  const n = await api('/api/network');
  if (seq !== networkSeq) return;
  loadForm = formOwed === networkRevision;
  if (!n.error) formOwed = -1;
  if (loadForm && !n.error && n.controls) {
    $('#network-topology').value = n.controls.topology || 'direct';
    for (const key of ['dhcp', 'dns', 'connectivity']) $(`#network-${key}`).checked = n.controls[key] === true;
    networkFields();
  }
  const actual = n.daemon || {};
  const where = n.helper ? `${t('Network helper')} ${n.helper}` : t('Local service');
  const onOff = (v) => (v ? t('on') : t('off'));
  $('#network-status').textContent = n.error ? `${n.error}. ${t('Check that the helper is running and that network.helper.token_file matches its control token.')}` : n.online
    ? `${where}: ${actual.interface} · ${actual.address} · ${actual.interface_ready && actual.forwarding_off ? t('interface ready, forwarding off') : t('waiting for the interface (isolation check not ready)')}. DHCP ${onOff(actual.dhcp)}, DNS ${onOff(actual.dns)}, ${t('connectivity page')} ${onOff(actual.connectivity)}.`
    : n.helper ? `${where}: ${t('the helper answered, but its service is not running yet.')}` : t('The offline console network is optional and not running on this computer. Capture and USB input work without it. To give the console a LAN without internet, set up ns2bench-netd (see the setup guide).');
  // Plain status colours, and controls only when a service can apply them.
  const running = !n.error && n.online;
  $('#network-status').className = `status ${n.error ? 'bad' : running ? 'ok' : 'info'}`;
  // Controls stay editable: saved settings apply as soon as the service starts.
  $('#network-leases').textContent = Object.entries(n.leases || {}).map(([mac, lease]) => `${mac}  ${lease.ip}  ${lease.hostname || ''}`).join('\n') || t('No DHCP leases recorded');
  renderShared(n, loadForm);
  if (loadForm) loadInterfaces(n.shared?.interface).catch((e) => message(e.message));
}

// ---------------------------------------------------------------- shared home network
// docs/design/shared-network.md. Every value from the engine goes in as text, never as HTML.
let sharedEdited = false, ifacePicked = false, adapters = [];
$('#shared-consoles').addEventListener('input', () => { sharedEdited = true; autoAdapter(); sharedReady(); });
for (const c of document.querySelectorAll('.shared-check')) c.addEventListener('change', sharedReady);
$('#shared-iface').addEventListener('change', () => { ifacePicked = true; sharedReady(); });
const sharedList = () => $('#shared-consoles').value.split(/[\s,;]+/).map((s) => s.trim()).filter(Boolean);
// IPv4 text -> number (null if not an address); is `ip` on adapter `a`'s network?
const ipNum = (s) => { const p = s.split('.'); return p.length === 4 && p.every((x) => /^\d{1,3}$/.test(x) && +x < 256) ? ((+p[0] << 24) | (+p[1] << 16) | (+p[2] << 8) | +p[3]) >>> 0 : null; };
const onAdapter = (ip, a) => { const n = ipNum(ip), m = a.prefix ? (0xffffffff << (32 - a.prefix)) >>> 0 : 0; return n !== null && ((n & m) >>> 0) === ((ipNum(a.address) & m) >>> 0); };
const adapterLabel = (a) => `${a.name}${a.label ? ` · ${a.label}` : ''} · ${a.address}/${a.prefix}`;
// Until the person picks one, the adapter follows the consoles: the one on their network.
function autoAdapter() {
  if (ifacePicked) return;
  const first = sharedList()[0], match = first && adapters.find((a) => onAdapter(first, a));
  if (match) $('#shared-iface').value = match.name;
}
function sharedReady() {
  const checked = [...document.querySelectorAll('.shared-check')].every((c) => c.checked);
  const a = adapters.find((x) => x.name === $('#shared-iface').value);
  const off = a ? sharedList().filter((ip) => !onAdapter(ip, a)) : [];
  const right = off[0] && adapters.find((x) => onAdapter(off[0], x));
  const box = $('#shared-mismatch');
  box.hidden = !off.length;
  if (off.length) {
    box.textContent = `${off.join(', ')}: ${t('not on the network of the adapter you picked')} (${a.name}, ${a.address}/${a.prefix}). `
      + (right ? `${t('Pick this adapter instead:')} ${adapterLabel(right)}` : t('None of this computer’s adapters is on that network. Connect it to the consoles’ network first.'));
  }
  $('#shared-save').disabled = !checked || !$('#shared-iface').value || !sharedList().length || off.length > 0;
}
async function loadInterfaces(saved) {
  const r = await api('/api/network/interfaces');
  adapters = r.interfaces || [];
  const sel = $('#shared-iface');
  // the person's own pick, else the saved adapter, else the one on the consoles' network
  const keep = (ifacePicked && sel.value) || saved || '';
  sel.replaceChildren();
  if (!r.supported) { sel.append(new Option(t('The network helper runs on macOS and Linux'), '')); sel.disabled = true; return sharedReady(); }
  if (!r.interfaces.length) sel.append(new Option(t('No network adapter with a private address'), ''));
  for (const i of r.interfaces) {
    sel.append(new Option(adapterLabel(i), i.name));
  }
  sel.value = r.interfaces.some((i) => i.name === keep) ? keep : (r.interfaces[0]?.name || '');
  if (!keep) autoAdapter();
  sharedReady();
}
const ago = (t0) => {
  if (!t0) return t('never');
  const s = Math.max(0, Date.now() / 1000 - t0);
  return s < 90 ? `${Math.round(s)} s` : s < 5400 ? `${Math.round(s / 60)} min` : `${Math.round(s / 3600)} h`;
};
function renderShared(n, loadForm) {
  const s = n.shared || {};
  if (loadForm && !sharedEdited && s.consoles?.length) $('#shared-consoles').value = s.consoles.join(', ');
  const shared = n.controls?.topology === 'shared' && s.consoles?.length;
  $('#shared-settings-box').hidden = !shared;
  // (only in the app window or with the page's key: the engine refuses it to anyone else)
  $('#shared-stop').hidden = !(s.consoles?.length) || !hasUiKey;
  if (!shared) return;
  $('#shared-settings').replaceChildren(...s.settings.map((row) => {
    const tr = document.createElement('tr');
    for (const k of ['console', 'ip', 'mask', 'gateway', 'dns']) { const td = document.createElement('td'); td.textContent = row[k]; tr.append(td); }
    return tr;
  }));
  const rows = s.watch?.consoles;
  const items = rows ? rows.map((c) => {
    const li = document.createElement('li');
    const seen = t('last asked NS2Bench %1 · connection test %2 · %3 names refused').replace('%1', () => ago(c.last_dns)).replace('%2', () => ago(c.last_ctest)).replace('%3', c.refused || 0);
    const text = {
      protected: [`${c.console}: ${t('protected')} · ${seen}`, 'ok'],
      warning: [`${c.console}: ${t('on your network but not using NS2Bench. It may be back on automatic settings and online: check its gateway and DNS.')}`, 'bad'],
      waiting: [`${c.console}: ${t('on your network, waiting for its first lookup')}`, ''],
      away: [`${c.console}: ${t('not on the network right now')} · ${seen}`, ''],
      'helper-down': [`${c.console}: ${t('on your network, but the network helper isn’t running, so NS2Bench can’t protect or check it. Start the helper (Settings → Install).')}`, 'bad'],
      unknown: [`${c.console}: ${t('can’t tell whether it’s on the network (this computer couldn’t check)')} · ${seen}`, ''],
    }[c.state] || [c.console, ''];
    li.textContent = text[0]; if (text[1]) li.className = text[1];
    return li;
  }) : [Object.assign(document.createElement('li'), { textContent: t('The leak watch starts when the network helper runs in shared mode (it looks every 30 seconds).') })];
  $('#shared-watch').replaceChildren(...items);
}
$('#shared-save').onclick = run(async () => {
  const r = await api('/api/network/shared', { interface: $('#shared-iface').value, consoles: sharedList() });
  sharedEdited = false;
  const box = $('#shared-result');
  box.hidden = false; box.className = 'status ok';
  box.textContent = invoke
    ? `${t('Saved. Restart the network helper so it answers on')} ${r.interface} (${r.address}). ${t('Then enter the settings below on each console and run its connection test.')}`
    : `${t('Saved. Restart the network helper so it answers on')} ${r.interface} (${r.address}): launchctl kickstart -k gui/$(id -u)/com.phantomptr.ns2bench.netd (macOS) · sudo systemctl restart ns2bench-netd (Linux). ${t('Then enter the settings below on each console and run its connection test.')}`;
  $('#shared-restart').hidden = !invoke;
  await network(false);
  $('#network-topology').value = 'shared'; networkFields();
});
// Leaving the shared home network: the helper then answers no console and hands out nothing
// (a direct console network is set up again with its own adapter, from the setup guide).
$('#shared-stop').onclick = run(async () => {
  if (!(await ask({ title: t('Stop using the shared home network?'), body: t('The consoles then get no answers from this computer, so their connection test fails, until you set up a console network again. Nothing is handed out on your home network. Your settings are backed up first.'), confirm: t('Stop using it'), destructive: true }))) return;
  const r = await api('/api/network/shared', { stop: true });
  const box = $('#shared-result'); box.hidden = false; box.className = 'status ok';
  box.textContent = `${t('The shared home network is no longer used. Backup of your settings:')} ${r.backup}. ${t('Restart the network helper to apply it.')}${invoke ? '' : ' launchctl kickstart -k gui/$(id -u)/com.phantomptr.ns2bench.netd (macOS) · sudo systemctl restart ns2bench-netd (Linux)'}`;
  $('#shared-restart').hidden = !invoke; $('#shared-stop').hidden = true;
  await network(false);
  $('#network-topology').value = 'none'; networkFields();
});
$('#shared-restart').onclick = run(async () => {
  const r = await component('netd', 'restart');
  const box = $('#shared-result'); box.hidden = false; box.className = 'status ok'; box.textContent = r.message;
  setTimeout(() => network(false).catch((e) => message(e.message)), 1500);
});
$('#network-settings').onsubmit = run(async () => {
  const s = { topology: $('#network-topology').value };
  for (const key of ['dhcp', 'dns', 'connectivity']) s[key] = $(`#network-${key}`).checked;
  await api('/api/network', s); message('Network controls saved. The network service applies them within one second. Internet blocking stays enforced.');
  setTimeout(() => network(false).catch((e) => message(e.message)), 1500);
});
async function integrations() {
  const i = await api('/api/integrations');
  $('#api-info').textContent = `${t('Engine:')} ${i.api_url} · ${i.token_required ? t('Bearer token required') : t('No API token configured; keep the listener on loopback.')}`;
  $('#api-example').textContent = `curl ${i.token_required ? '-H "Authorization: Bearer <token>" ' : ''}${JSON.stringify(i.api_url + '/api/status')}\n\ncurl ${i.token_required ? '-H "Authorization: Bearer <token>" ' : ''}-X POST -H 'Content-Type: application/json' -d '{"buttons":["A"],"hold_ms":80}' ${JSON.stringify(i.api_url + '/api/press')}`;
  $('#mcp-config').textContent = JSON.stringify(i.mcp, null, 2);
  $('#mcp-count').textContent = `${i.tools.length} ${t('tools an agent can use. The same list is in the API and the command line.')}`;
  const url = i.mcp_url || `${i.api_url}/mcp`;
  $('#mcp-url').textContent = url;
  $('#mcp-token-note').hidden = !i.token_required;
  const commands = {
    'claude-code': `claude mcp add --scope user --transport http ns2bench ${url}`,
    codex: `codex mcp add ns2bench --url ${url}`,
    opencode: `opencode mcp add ns2bench --url ${url}`,
  };
  // Wrapped between words only (never inside "--scope" or the address); copying gives the same text.
  const words = (el, text) => el.replaceChildren(...text.split(' ').flatMap((w, i) => [...(i ? [' '] : []), Object.assign(document.createElement('span'), { className: 'w', textContent: w })]));
  for (const card of dialog.querySelectorAll('.agent')) words(card.querySelector('.agent-cmd'), commands[card.dataset.agent]);
  agents();
  $('#mcp-tools').replaceChildren(...i.tools.map((t) => { const p = document.createElement('p'); const b = document.createElement('b'); b.textContent = t.name; p.append(b, document.createTextNode(` — ${t.description || ''}`)); return p; }));
}
$('#api-token-apply').onclick = () => setToken($('#api-token').value);
// ---------------------------------------------------------------- agents (MCP)
// The desktop app asks each agent's own CLI whether it has NS2Bench and can add or remove it;
// in a browser the cards show the commands to run.
function showAgent(st) {
  const card = dialog.querySelector(`.agent[data-agent="${st.agent}"]`);
  if (!card) return;
  const badge = card.querySelector('.agent-badge'), add = card.querySelector('.agent-add'), rm = card.querySelector('.agent-remove'), note = card.querySelector('.agent-note');
  const here = st.configured && st.saved_url === st.expected_url;
  const state = !st.found ? 'missing' : st.read_failed ? 'unknown' : here ? 'added' : st.configured ? 'moved' : 'none';
  badge.dataset.state = state;
  badge.textContent = { missing: t('Not installed'), unknown: t('Couldn’t check'), added: t('Added'), moved: t('Other address'), none: t('Not added') }[state];
  add.hidden = !st.found || here;
  add.textContent = st.configured ? t('Update') : t('Add');
  rm.hidden = !(st.configured && st.can_remove);
  note.textContent = !st.found ? t('This agent isn’t installed on this computer, or NS2Bench couldn’t find it. You can still run the command below where it is installed.')
    : state === 'moved' ? t('This agent has an NS2Bench entry with a different address. Update points it at this engine.')
      : st.configured && !st.can_remove ? t('To remove it, delete the ns2bench entry under "mcp" in OpenCode’s config file.') : '';
}
let agentsBusy = false;
async function agents() {
  const cards = [...dialog.querySelectorAll('.agent')];
  if (!invoke) {
    for (const c of cards) {
      c.querySelector('.agent-badge').hidden = true;
      c.querySelector('.agent-note').textContent = t('Run the command below in a terminal. The NS2Bench desktop app can add it for you with one click.');
    }
    $('#agents-check').hidden = true;
    return;
  }
  if (agentsBusy) return;
  agentsBusy = true; $('#agents-check').disabled = true;
  for (const c of cards) { const b = c.querySelector('.agent-badge'); b.dataset.state = 'unknown'; b.textContent = t('Checking…'); }
  try { (await invoke('agent_action', { action: 'status' })).forEach(showAgent); }
  catch (e) { message(String(e)); }
  finally { agentsBusy = false; $('#agents-check').disabled = false; }
}
$('#agents-check').onclick = run(agents);
const AGENT_ERRORS = { cli_not_found: 'This agent isn’t installed on this computer.', timed_out: 'The agent took too long to answer. Try again.',
  token_required: 'This engine asks for an API token, which one-click setup can’t add. Add the address in your agent with an Authorization: Bearer header (see the API tab).' };
for (const card of dialog.querySelectorAll('.agent')) {
  for (const [sel, action] of [['.agent-add', 'add'], ['.agent-remove', 'remove']]) {
    card.querySelector(sel).onclick = run(async (e) => {
      const b = e.currentTarget;
      if (action === 'remove' && !(await ask({ title: t('Remove NS2Bench from this agent?'), body: t('The agent can no longer see or drive the console. You can add it again any time.'), confirm: t('Remove'), destructive: true }))) return;
      b.disabled = true;
      try { showAgent(await invoke('agent_action', { action, agent: card.dataset.agent })); message(action === 'add' ? t('Added. Start a new session in your agent to load it.') : t('Removed.')); }
      catch (err) { message(t(AGENT_ERRORS[String(err)] || String(err))); }
      finally { b.disabled = false; }
    });
  }
}
for (const b of dialog.querySelectorAll('.copyblock .copy')) {
  b.onclick = run(async () => {
    await navigator.clipboard.writeText(b.parentElement.querySelector('code').textContent);
    b.classList.add('done'); setTimeout(() => b.classList.remove('done'), 1200);
  });
}
for (const b of dialog.querySelectorAll('[data-sub]')) {
  b.onclick = () => {
    dialog.querySelectorAll('[data-sub]').forEach((x) => x.setAttribute('aria-pressed', String(x === b)));
    dialog.querySelectorAll('[data-subpane]').forEach((p) => { p.hidden = p.dataset.subpane !== b.dataset.sub; });
  };
}
for (const [button, content] of [['#api-copy', '#api-example'], ['#mcp-copy', '#mcp-config']]) $(button).onclick = run(async () => { await navigator.clipboard.writeText($(content).textContent); message('Copied.'); });
// Storage can be blocked (private mode, strict settings): never let that stop the UI.
const ls = {
  get(k) { try { return localStorage.getItem(k); } catch { return null; } },
  set(k, v) { try { localStorage.setItem(k, v); } catch { /* blocked */ } },
};
const pref = (key) => ls.get(`ns2bench.update.${key}`) === 'true';
let update = null, busy = false, lastActivity = Date.now(), failedAutoInstall = false, nextCheck = 0, nextDownload = 0;
for (const event of ['keydown', 'pointerdown', 'pointermove']) addEventListener(event, () => { lastActivity = Date.now(); }, { passive: true });
// The app's own commands, only in the app window whose engine the app itself started (attached
// to an engine started elsewhere, the commands exist but are refused: nothing to offer there).
const invoke = typeof window.__NS2BENCH_UI__ === 'string' ? window.__TAURI__?.core?.invoke : undefined;
// Defaults: find, download in the background, install when NS2Bench closes.
// (A choice saved before these existed keeps its value; "download" was off by default then.)
const quitInstall = () => invoke?.('update_action', { action: $('#update-auto-quit').checked && !skipped() ? 'quit_install_on' : 'quit_install_off' }).catch(() => {});
for (const [id, key, fallback] of [['#update-auto-check', 'check', true], ['#update-auto-download', 'download2', true], ['#update-auto-quit', 'quit', true], ['#update-auto-install', 'install', false]]) {
  const el = $(id); el.checked = ls.get(`ns2bench.update.${key}`) === null ? fallback : pref(key);
  el.onchange = () => { ls.set(`ns2bench.update.${key}`, String(el.checked)); failedAutoInstall = false; if (id === '#update-auto-quit') { quitInstall(); renderUpdate(); } };
}
// Where updates and the files under Settings → Install come from (the app keeps the order: sources.rs).
const updateFrom = () => invoke?.('update_action', { action: `source_${$('#update-source').value}` }).catch(() => {});
$('#update-source').onchange = () => { ls.set('ns2bench.update.source', $('#update-source').value); updateFrom()?.then(() => updateAction('check', true)).then(automaticUpdates).catch(() => {}); };
prefsReady.then(() => {
  const from = ls.get('ns2bench.update.source'); $('#update-source').value = ['github', 'sourceforge'].includes(from) ? from : 'auto'; updateFrom();
  for (const [id, key, fallback] of [['#update-auto-check', 'check', true], ['#update-auto-download', 'download2', true], ['#update-auto-quit', 'quit', true], ['#update-auto-install', 'install', false]]) $(id).checked = ls.get(`ns2bench.update.${key}`) === null ? fallback : pref(key);
  quitInstall();
});
const skipped = () => !!update?.available && ls.get('ns2bench.update.skipped') === update.latest_version;
const failedNow = () => (update?.failed && (!update.available || update.failed.version === update.latest_version) ? update.failed : null);
// The update to tell about: found, and not one the person skipped.
const offered = () => !!update?.available && !skipped();
const quits = () => $('#update-auto-quit').checked && !update?.password;
let step = '';
function renderUpdate() {
  const v = (s) => t(s).replace('%1', update?.latest_version || update?.failed?.version || '');
  const failed = failedNow(), ready = !!update?.downloaded, found = !!update?.available;
  const show = (id, on, label) => { $(id).hidden = !on || !invoke; $(id).disabled = busy && id !== '#update-cancel'; if (label) $(id).textContent = t(label); };
  // One line that says where it stands, one that says what happens next, and the button for it.
  $('#update-title').textContent = !invoke || !update ? '' : step === 'download' ? v('Downloading NS2Bench %1…') : step === 'install' ? t('Installing…') : step === 'check' ? t('Checking…')
    : failed ? t('NS2Bench %1 didn’t install').replace('%1', failed.version) : skipped() ? v('You skipped NS2Bench %1') : ready ? v('NS2Bench %1 is ready') : found ? v('NS2Bench %1 is available') : problem ? t('Couldn’t check for updates') : t(update.message);
  const next = !found || busy || update.manual || skipped() ? '' : update.password ? t('Your computer asks for your password, then NS2Bench opens again.') : ready && !failed && quits() ? t('It installs when you quit NS2Bench, or right away with Restart now.') : '';
  $('#update-status').textContent = !invoke ? t('Updates are available in the NS2Bench desktop app.') : !update ? t('Checking desktop updater…')
    : [`${t('Installed')} ${update.current_version}${found ? ` · ${t('Latest')} ${update.latest_version}` : ''}`, failed ? failed.reason : '', found && update.manual ? t(update.message) : next, !busy && problem ? (/^No answer from GitHub/.test(problem) ? t('Neither GitHub nor SourceForge answered. Check the internet connection.') : t(problem)) : '', found && update.source === 'SourceForge' ? t('from SourceForge') : ''].filter(Boolean).join(' · ');
  renderNotes($('#update-notes'), update?.notes || '');
  show('#update-install', ready && !skipped() && step !== 'download', failed ? 'Try again' : quits() ? 'Restart now' : 'Install and restart');
  show('#update-download', found && !ready && !update.manual && !skipped() && step !== 'download', failed ? 'Try again' : 'Download update');
  show('#update-cancel', step === 'download');
  show('#update-page', !!failed || (found && update.manual) || (!busy && !!problem));
  // (GitHub doesn't answer here: its page wouldn't either)
  $('#update-page').href = /^No answer from GitHub/.test(problem) || update?.source === 'SourceForge' || $('#update-source').value === 'sourceforge' ? 'https://sourceforge.net/projects/phantomptr/files/NS2Bench/' : 'https://github.com/phantomptr/ns2bench/releases/latest';
  show('#update-check', step !== 'download');
  show('#update-skip', found && !busy, skipped() ? 'Offer it again' : 'Skip this version');
  for (const id of ['#update-auto-check', '#update-auto-download', '#update-auto-quit', '#update-auto-install', '#update-source']) $(id).disabled = !invoke;
  // (a .deb asks for the password, so it only installs from the button)
  if (update?.password) $('#update-auto-quit').disabled = $('#update-auto-install').disabled = true;
  const title = !offered() ? t('Updates') : ready ? v('NS2Bench %1 is ready') : t('Update available');
  $('#btn-update').classList.toggle('badge', offered()); $('#btn-update').title = title;
  $('#btn-settings').classList.toggle('badge', offered());
}
// quiet: a background check or download (at start, every 6 h). Its error stays in the Updates
// pane instead of a toast that sticks (an offline start), and it is tried again in 15 minutes.
const SOON = 15 * 60000, EVERY = 6 * 3600000;
let problem = '';
async function updateAction(action, quiet = false) {
  if (busy || !invoke) return;
  if (action === 'check') { nextCheck = Date.now() + EVERY; nextDownload = 0; }
  busy = true; problem = ''; step = action === 'status' ? '' : action; renderUpdate();
  // While downloading, show how far it got (the download itself holds the updater, so it is asked separately).
  const MB = (n) => (n / 1048576).toFixed(1);
  let poll = 0, cancelled = false;
  if (action === 'download') {
    $('#update-progress').hidden = false; $('#update-bar').removeAttribute('value'); $('#update-bytes').textContent = '';
    $('#update-cancel').onclick = () => { cancelled = true; $('#update-cancel').disabled = true; invoke('update_action', { action: 'cancel' }).catch(() => {}); };
    poll = setInterval(async () => {
      const p = await invoke('update_action', { action: 'progress' }).catch(() => null);
      if (!p?.received) return;
      if (p.total) { $('#update-bar').max = p.total; $('#update-bar').value = p.received; }
      $('#update-bytes').textContent = p.total ? `${MB(p.received)} / ${MB(p.total)} MB · ${Math.floor((p.received / p.total) * 100)}%` : `${MB(p.received)} MB`;
    }, 400);
  }
  let ok = true;
  try { update = await invoke('update_action', { action }); if (action === 'check') ls.set('ns2bench.update.lastCheck', String(Date.now())); }
  catch (e) {
    ok = false; problem = String(e);
    if (action === 'check') nextCheck = Date.now() + SOON;
    if (action === 'download') nextDownload = Date.now() + SOON;
    if (!quiet) message(problem, 'error');
    // (where it stands now: a failed install keeps its download and says why)
    update = await invoke('update_action', { action: 'status' }).catch(() => update);
    if (failedNow()?.reason === problem) problem = '';
  }
  finally {
    clearInterval(poll);
    $('#update-progress').hidden = true;
    // Cancelled: not started again by itself until the next check.
    if (cancelled && !update?.downloaded) nextDownload = Infinity;
    busy = false; step = ''; renderUpdate();
    if (ok && action === 'download' && update?.downloaded && !failedNow()) {
      toast(quits() ? `NS2Bench ${update.latest_version} ${t('is ready. It installs when you quit NS2Bench.')}` : `NS2Bench ${update.latest_version} ${t('is ready to install.')}`,
        'ok', { label: t('Restart now'), run: () => $('#update-install').click() });
    }
  }
}
// (the pane says what went wrong with a check: no toast on top)
$('#update-check').onclick = run(() => updateAction('check', true).then(automaticUpdates));
$('#update-download').onclick = run(async () => { const again = !!failedNow(); await updateAction('download'); if (again && update?.downloaded) await updateAction('install'); });
$('#update-skip').onclick = () => { ls.set('ns2bench.update.skipped', skipped() ? '' : update.latest_version); quitInstall(); renderUpdate(); };
// Asked first only when a restart would cut something short; otherwise the click is the answer.
$('#update-install').onclick = run(async () => {
  const s = await api('/api/status').catch(() => ({}));
  if ((s.recording || s.test || s.active_operations || s.input?.agent_busy) && !(await ask({ title: t('Install the update now?'), body: t('NS2Bench closes, installs the new version and opens again. Held buttons are released and agents lose the connection until it is back.'), confirm: t('Install and restart') }))) return;
  await updateAction('install');
});
// Closed to the tray, NS2Bench keeps running, so the update keeps waiting for a quit: said once per version.
document.addEventListener('ns2bench:to-tray', () => setTimeout(() => {
  if (!offered() || !update.downloaded || !quits() || failedNow() || ls.get('ns2bench.update.trayHint') === update.latest_version) return;
  ls.set('ns2bench.update.trayHint', update.latest_version);
  notify('Update available', t('NS2Bench %1 installs when you quit it from the tray icon.').replace('%1', update.latest_version));
}, 500));
async function automaticUpdates() {
  if (!invoke || busy) return;
  await prefsReady;
  // Once at start, then every 6 hours (a result is not kept across restarts, so start always asks).
  if ($('#update-auto-check').checked && Date.now() >= nextCheck) await updateAction('check', true);
  quitInstall();
  const v = update?.latest_version;
  // (a copy that can't update itself shows where to get the new one)
  const load = offered() && !update.manual && !update.downloaded && Date.now() >= nextDownload && $('#update-auto-download').checked;
  if (load) await updateAction('download', true);
  // Told once per version and at most once a day, after the download so "ready" is true.
  if (offered() && !failedNow() && ls.get('ns2bench.update.notified') !== v && Date.now() - Number(ls.get('ns2bench.update.notifiedAt') || 0) > 86400000) {
    ls.set('ns2bench.update.notified', v); ls.set('ns2bench.update.notifiedAt', String(Date.now()));
    const text = `NS2Bench ${v} ${update.downloaded && quits() ? t('is ready. It installs when you quit NS2Bench.') : t('is ready to install from Settings → Updates.')}`;
    inboxAdd('Update available', text); notify('Update available', text);
  }
  if (offered() && update.downloaded && !update.password && !failedNow() && $('#update-auto-install').checked && !failedAutoInstall && Date.now() - lastActivity > 60000 && !document.querySelector('dialog[open]')) {
    const s = await api('/api/status');
    const gpActive = [...(navigator.getGamepads?.() || [])].some((p) => p && (p.buttons.some((b) => b.pressed) || p.axes.some((a) => Math.abs(a) > 0.12)));
    if (!gpActive && !s.recording && !s.test && (s.input.idle_s ?? 0) > 60 && !s.active_operations && !s.input.agent_busy && s.input.pad?.[0] === 0 && s.input.pad?.[1] === 8 && s.input.pad.slice(2).every((v) => v === 128) && s.input.kbd?.every((v) => v === 0)) { failedAutoInstall = true; await updateAction('install'); }
  }
}
renderUpdate();
// What the last install came to, told once. (The Windows setup may still be at work: asked again.)
async function lastInstall() {
  await updateAction('status', true);
  const f = update?.failed;
  if (!f?.new) return;
  const text = `${t('NS2Bench %1 didn’t install').replace('%1', f.version)}. ${t('You still have %1. Try again in Settings → Updates.').replace('%1', update.current_version)}`;
  inboxAdd('Update didn’t install', text);
  toast(text, 'error', { label: t('Updates'), run: () => $('#btn-update').click() });
}
if (invoke) {
  prefsReady.then(lastInstall).then(automaticUpdates).catch((e) => message(String(e)));
  setTimeout(() => lastInstall().catch(() => {}), 100000);
  const look = () => { if (document.visibilityState === 'visible') automaticUpdates().catch((e) => message(e.message)); };
  document.addEventListener('visibilitychange', look); addEventListener('focus', look);
}
setInterval(() => automaticUpdates().catch((e) => message(e.message)), 60000);
// (one message when the engine goes away, not one every 5 s)
let networkFailing = false;
setInterval(() => { if (dialog.open && !$('[data-pane="network"]').hidden) network(false).then(() => { networkFailing = false; }).catch((e) => { if (!networkFailing) message(e.message); networkFailing = true; }); }, 5000);

// Command line tool: put the ns2bench CLI that ships in the app on the PATH.
let cli = null;
function renderCli(note) {
  const st = $('#cli-status'), inst = $('#cli-install'), rm = $('#cli-uninstall');
  inst.disabled = !invoke || !cli?.available || !!cli?.system_package; rm.hidden = !cli?.ours || !!cli?.system_package; rm.disabled = !invoke;
  inst.textContent = cli?.ours ? t('Reinstall') : t('Install command line tool');
  if (note) { st.textContent = note; return; }
  if (!invoke) { st.textContent = t('The command line tool installs from the NS2Bench desktop app.'); return; }
  if (!cli) return;
  const dir = (cli.target || '').replace(/[\\/]ns2bench(\.exe)?$/, '');
  if (!cli.available) st.textContent = t('This copy of NS2Bench has no command line tool. Download it from the GitHub release.');
  else if (cli.system_package) st.textContent = `${t('Installed by the package:')} ${cli.path || '/usr/bin/ns2bench'}`;
  else if (cli.ours) st.textContent = `${t('Installed:')} ${cli.path} · ${cli.dir_on_path ? t('Open a new terminal and run ns2bench --help.') : `${t('Add this folder to your PATH, or sign out and back in:')} ${dir}`}`;
  else if (cli.installed) st.textContent = `${t('Another ns2bench is on your PATH:')} ${cli.path}`;
  else st.textContent = t('Not installed.');
}
async function cliAction(action) {
  if (!invoke) return;
  renderCli(t(action === 'install' ? 'Installing…' : action === 'uninstall' ? 'Removing…' : 'Checking…'));
  try { cli = await invoke('cli_action', { action }); renderCli(); }
  catch (e) { const m = String(e); renderCli(m === 'Cancelled' ? undefined : m); }
}
$('#cli-install').onclick = run(() => cliAction('install'));
$('#cli-uninstall').onclick = run(async () => (await ask({ title: t('Remove the ns2bench command?'), body: t('Scripts and terminals that use ns2bench stop finding it. The app keeps working.'), confirm: t('Remove'), destructive: true })) && cliAction('uninstall'));
renderCli();
if (invoke) cliAction('status');

// Install: Pico firmware, Bridge board over SSH, network helper (desktop app only).
const component = (name, action, extra = {}) => invoke('component_action', { component: name, action, ...extra });
const say = (id, text) => { $(id).textContent = text; };
let installBusy = false;
async function installStep(buttons, id, busyText, fn) {
  if (!invoke || installBusy) return;
  installBusy = true; for (const b of buttons) $(b).disabled = true; say(id, busyText);
  try { await fn(); } catch (e) { say(id, String(e)); } finally { installBusy = false; renderInstall(); }
}
let netd = null;
function renderInstall() {
  const off = !invoke || installBusy;
  $('#pico-flash').disabled = off; $('#board-probe').disabled = off || !$('#board-host').value.trim(); $('#board-install').disabled = $('#board-probe').disabled;
  $('#plugin-install').disabled = off || !$('#plugin-host').value.trim();
  $('#netd-install').disabled = off || netd?.supported === false; $('#netd-uninstall').hidden = !netd?.installed; $('#netd-uninstall').disabled = off;
  if (!invoke) for (const id of ['#pico-status', '#board-status', '#plugin-status', '#netd-status']) say(id, t('Available in the NS2Bench desktop app.'));
}
function renderNetd() {
  if (!netd) return;
  if (!netd.supported) { say('#netd-status', t('The network helper runs on macOS and Linux. On Windows, run it on a Linux board or PC (see the setup guide).')); return; }
  $('#netd-install').textContent = netd.installed ? t('Update helper') : t('Install helper');
  if (!netd.installed) { say('#netd-status', t('Not installed.')); return; }
  const v = netd.installed_version && netd.installed_version !== 'older' ? netd.installed_version : t('an older version');
  say('#netd-status', `${netd.running ? t('Running') : t('Installed, not running')} · ${v}${netd.config ? ` · ${netd.config}` : ''}${netd.app_config && netd.config && netd.config !== netd.app_config ? ` · ${t('The app uses a different settings file:')} ${netd.app_config}` : ''}`);
}
$('#board-host').value = ls.get('ns2bench.board.host') || '';
$('#board-host').oninput = () => { ls.set('ns2bench.board.host', $('#board-host').value.trim()); renderInstall(); };
$('#pico-flash').onclick = run(async () => (await ask({ title: t('Flash the Pico?'), body: t('The Pico in BOOTSEL mode gets the NS2Bench Bridge firmware. Anything else on it is replaced.'), confirm: t('Flash Pico') })) && installStep(['#pico-flash'], '#pico-status', t('Looking for a Pico in BOOTSEL mode… Hold BOOTSEL while you plug it in.'), async () => {
  say('#pico-status', (await component('pico', 'flash')).message);
}));
$('#board-probe').onclick = run(() => installStep(['#board-probe', '#board-install'], '#board-status', t('Connecting…'), async () => {
  const b = await component('board', 'probe', { host: $('#board-host').value.trim() });
  say('#board-status', `${b.arch} · ${b.installed ? `${t('Installed:')} ${b.installed}` : t('NS2Bench Bridge is not installed.')}${b.supported ? '' : ` · ${t('This board is not supported.')}`}`);
}));
$('#board-install').onclick = run(async () => (await ask({ title: t('Install on the board?'), body: t('NS2Bench uploads the Bridge to the board and restarts it. The console sees the controller disconnect for a few seconds, and held buttons are released. The current files are kept as a backup on the board.'), confirm: t('Install') })) && installStep(['#board-probe', '#board-install'], '#board-status', t('Installing… The Bridge restarts, so held buttons are released.'), async () => {
  const r = await component('board', 'install', { host: $('#board-host').value.trim() });
  say('#board-status', r.message); $('#board-log').textContent = r.log || ''; $('#board-log').hidden = !r.log;
}));
$('#plugin-host').value = ls.get('ns2bench.plugin.host') || '';
$('#plugin-host').oninput = () => { ls.set('ns2bench.plugin.host', $('#plugin-host').value.trim()); renderInstall(); };
$('#plugin-install').onclick = run(() => installStep(['#plugin-install'], '#plugin-status', t('Installing…'), async () => {
  const host = $('#plugin-host').value.trim();
  const r = await component('plugin', 'install', { host });
  // from now on it is that console's controller: the one with this address, or the only Switch 2
  const twos = (await api('/api/consoles')).consoles.filter((c) => c.model === 'switch2');
  const c = twos.find((x) => x.network_ip === host) || (twos.length === 1 && twos[0]);
  if (!c) { say('#plugin-status', `${r.message} ${t('Choose it as the controller of this console under Settings → Consoles.')}`); return; }
  await consoleApi({ action: 'update', id: c.id, network_ip: host, controller: 'plugin' });
  await consoleApi({ action: 'follow', id: c.id }).catch(() => {});
  say('#plugin-status', `${r.message} ${t('NS2Bench now presses buttons through it.')}`);
}));
$('#netd-install').onclick = run(() => installStep(['#netd-install', '#netd-uninstall'], '#netd-status', t('Installing…'), async () => {
  const r = await component('netd', 'install'); netd = r.status; renderNetd(); $('#netd-status').textContent += ` · ${r.message}`;
}));
$('#netd-uninstall').onclick = run(async () => (await ask({ title: t('Remove the network helper?'), body: t('The console’s offline network stops: no more local addresses or connectivity test. Capture and USB input keep working.'), confirm: t('Remove'), destructive: true })) && installStep(['#netd-install', '#netd-uninstall'], '#netd-status', t('Removing…'), async () => {
  const r = await component('netd', 'uninstall'); netd = r.status; renderNetd();
}));
renderInstall();
if (invoke) {
  component('netd', 'status').then((v) => { netd = v; renderNetd(); renderInstall(); }).catch((e) => say('#netd-status', String(e)));
  component('pico', 'status').then((v) => { if (v.drive) say('#pico-status', `${t('Pico ready:')} ${v.drive}`); }).catch(() => {});
}

// Help: bug report bundle, diagnostics, and a prefilled GitHub issue.
const helpNote = (t) => { $('#help-note').textContent = t; };
// Check everything: the engine's doctor, shown as a checklist with what to fix.
const CHECK_ICON = { ok: '✓', warn: '!', fail: '✕', skip: '–' };
$('#help-doctor').onclick = run(async () => {
  const btn = $('#help-doctor'), list = $('#help-checks');
  btn.disabled = true; btn.textContent = t('Checking…'); list.replaceChildren();
  try {
    const r = await api('/api/doctor', { probe: false });
    list.replaceChildren(...(r.checks || []).map((c) => {
      const li = document.createElement('li');
      li.className = `check ${c.status}`;
      li.innerHTML = '<span class="ci" aria-hidden="true"></span><span class="cb"><b></b><span></span></span>';
      li.querySelector('.ci').textContent = CHECK_ICON[c.status] || '·';
      li.querySelector('b').textContent = c.name;
      li.querySelector('.cb > span').textContent = c.detail || '';
      if (c.hint && c.status !== 'ok') { const h = document.createElement('small'); h.textContent = c.hint; li.querySelector('.cb').append(h); }
      return li;
    }));
  } catch (e) { list.replaceChildren(Object.assign(document.createElement('li'), { textContent: String(e) })); }
  finally { btn.disabled = false; btn.textContent = t('Run the check'); }
});
$('#help-bundle').onclick = () => { location.href = authURL('/api/bundle'); helpNote('Bug report saved to your Downloads folder.'); };
// The desktop app can open the folder with the logs and crash reports.
$('#help-logs').hidden = !invoke;
$('#help-logs').onclick = run(async () => { await invoke('open_logs'); });
$('#help-diag').onclick = run(async () => {
  const r = await apiFetch('/api/diagnostics');
  await navigator.clipboard.writeText(await r.text());
  helpNote('Diagnostics copied. Paste them into the issue.');
});
$('#help-issue').onclick = run(async () => {
  const s = await api('/api/status').catch(() => ({}));
  const ua = navigator.userAgent;
  const os = /Mac/.test(ua) ? 'macOS' : /Windows/.test(ua) ? 'Windows' : /Linux/.test(ua) ? 'Linux' : 'unknown OS';
  const q = new URLSearchParams({ template: 'bug_report.yml', versions: `${s.version || '?'}, ${os}` });
  window.open(`https://github.com/phantomptr/ns2bench/issues/new?${q}`, '_blank', 'noopener');
});

$('#help-security').onclick = () => { window.open('https://github.com/phantomptr/ns2bench/security/advisories/new', '_blank', 'noopener'); };

// ---------------------------------------------------------------- Devices: check the connection, suggest serial ports
// After Apply, watch the status for a few seconds and say right here whether it worked.
let checkRun = 0;
async function checkInput(kind) {
  const run = ++checkRun;                                   // a newer Apply replaces this check
  const line = $('#input-check');
  line.hidden = false; line.className = 'status info';
  if (kind === 'none') { line.textContent = t('View only: the picture, sound and tools work; nothing presses buttons.'); line.className = 'status ok'; return; }
  line.textContent = t('Saved. Connecting…');
  let s = null;
  for (let i = 0; i < 16; i++) {
    await new Promise((r) => setTimeout(r, 500));
    s = (await api('/api/status').catch(() => null))?.input;
    if (run !== checkRun) return;
    if (s?.connected && s.usb === 'configured') break;
  }
  if (s?.connected && s.usb === 'configured') { line.className = 'status ok'; line.textContent = `${t('Connected. The console sees the controller.')} (${Math.max(1, Math.round(s.rtt_ms ?? 1))} ms)`; }
  else if (s?.connected) { line.className = 'status warn'; line.textContent = t('Connected to the Bridge, but the console hasn’t accepted it yet. Wake the console and check the USB cable to the console.'); }
  else { line.className = 'status bad'; line.textContent = `${s?.detail || t('Not connected yet.')} ${t('Check the device is powered (the console must be awake), its address or port, and the token file. It keeps trying in the background.')}`; }
}
async function serialPorts() {
  const r = await api('/api/serial_ports').catch(() => null);
  $('#serial-ports').replaceChildren(...(r?.ports || []).map((p) => Object.assign(document.createElement('option'), { value: p })));
}

// ---------------------------------------------------------------- Devices: calibrate presses
$('#calibrate').onclick = run(async () => {
  if (!(await ask({ title: t('Calibrate presses?'), body: t('Go to the HOME menu first. NS2Bench presses Right and Left about 25 times over half a minute and watches the screen. Don’t drive while it runs.'), confirm: t('Calibrate') }))) return;
  const b = $('#calibrate'), note = $('#calibrate-note');
  b.disabled = true; note.textContent = t('Calibrating… about 30 s.');
  try {
    const r = await api('/api/calibrate', {});
    note.textContent = `${t('Done. Shortest press that always works:')} ${r.min_press_ms} ms · ${t('the console reacts in about')} ${Math.round(r.latency_ms_median ?? 0)} ms.`;
    toast(t('Calibration saved.'), 'ok');
  } catch (e) { note.textContent = String(e.message || e); }
  finally { b.disabled = false; }
});

// ---------------------------------------------------------------- Help: what to do about each check
const CHECK_ACTION = {
  video: ['Video settings', () => { dialog.close(); $('#pill-video').click(); }],
  'console picture': ['Video settings', () => { dialog.close(); $('#pill-video').click(); }],
  'NS2Bench Bridge': ['Input settings', () => showTab('devices')],
  'console USB': ['Input settings', () => showTab('devices')],
  'console input': ['Input settings', () => showTab('devices')],
  'agent input': ['Allow agents', () => { dialog.close(); $('#manual-only').scrollIntoView({ block: 'center' }); }],
  calibration: ['Calibrate', () => showTab('devices').then(() => $('#calibrate').scrollIntoView({ block: 'center' }))],
  'console network': ['Network settings', () => showTab('network')],
  'console network isolation': ['Network settings', () => showTab('network')],
  'power and wake': ['Power and wake', () => showTab('devices').then(() => $('#power-settings').scrollIntoView({ block: 'center' }))],
  audio: ['Turn sound on', () => { dialog.close(); if ($('#btn-sound').getAttribute('aria-pressed') !== 'true') $('#btn-sound').click(); }],
};
new MutationObserver(() => {
  for (const li of $('#help-checks').children) {
    if (li.dataset.acted || !/\b(warn|fail)\b/.test(li.className)) continue;
    li.dataset.acted = '1';
    const a = CHECK_ACTION[li.querySelector('b')?.textContent];
    if (!a) continue;
    const btn = Object.assign(document.createElement('button'), { type: 'button', className: 'check-act', textContent: t(a[0]) });
    btn.onclick = run(a[1]);
    li.append(btn);
  }
}).observe($('#help-checks'), { childList: true });

// ---------------------------------------------------------------- Help and Appearance: start over
$('#help-welcome').onclick = () => { dialog.close(); document.dispatchEvent(new CustomEvent('ns2bench:welcome')); };
$('#help-shortcuts').onclick = () => { dialog.close(); $('#shortcuts').showModal(); };
$('#prefs-reset').onclick = run(async () => {
  if (!(await ask({ title: t('Reset appearance and layout?'), body: t('Theme, text size, language, accessibility, layout and log filters go back to their defaults. Devices, network and API settings are kept.'), confirm: t('Reset'), destructive: true }))) return;
  const keep = /^ns2bench\.(update|board|inbox|notify|token|viewOnly|welcomeHidden|drove|lastSeenVersion|keys|padbuttons|buttonways|turbospeed|clipbuttons)/;
  try { for (const k of Object.keys(localStorage)) if (k.startsWith('ns2bench.') && !keep.test(k)) localStorage.removeItem(k); } catch { /* storage blocked */ }
  await savePrefsNow();
  location.reload();
});

// ---------------------------------------------------------------- What's new (after an update) and release notes
// A little Markdown: headings, bullets (nested), bold, code and links. Text is set, never parsed as HTML.
export function renderNotes(el, md) {
  el.replaceChildren();
  let list = null, sub = null;
  const inline = (parent, text) => {
    for (const part of text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))/)) {
      if (!part) continue;
      let node;
      if (part.startsWith('**')) { node = document.createElement('b'); inline(node, part.slice(2, -2)); }
      else if (part.startsWith('`')) node = Object.assign(document.createElement('code'), { textContent: part.slice(1, -1) });
      else if (part.startsWith('[')) {
        const [, label, href] = part.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
        node = /^https:\/\//.test(href) ? Object.assign(document.createElement('a'), { textContent: label, href, target: '_blank', rel: 'noopener' }) : document.createTextNode(label);
      } else node = document.createTextNode(part);
      parent.append(node);
    }
  };
  for (const line of md.split('\n')) {
    const h = line.match(/^#{1,3}\s+(.*)/), b = line.match(/^(\s*)[-*]\s+(.*)/);
    if (h) { list = sub = null; const e = document.createElement('h4'); inline(e, h[1]); el.append(e); }
    else if (b) {
      const li = document.createElement('li'); inline(li, b[2]);
      if (b[1].length >= 2 && list) { if (!sub) { sub = document.createElement('ul'); list.lastElementChild?.append(sub); } sub.append(li); }
      else { if (!list) { list = document.createElement('ul'); el.append(list); } sub = null; list.append(li); }
    } else if (line.trim()) { list = sub = null; const p = document.createElement('p'); inline(p, line.trim()); el.append(p); }
  }
}
// The changelog sections newer than `since` and up to `upto` (the running version).
const newer = (a, b) => { const x = a.split('.').map(Number), y = b.split('.').map(Number); for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0); return false; };
async function whatsNew(since, upto) {
  const r = await apiFetch('/api/changelog'); if (!r.ok) return '';
  const md = await r.text();
  const out = [];
  for (const sec of md.split(/^## /m).slice(1)) {
    const v = sec.split('\n', 1)[0].trim();
    if (!/^\d+\.\d+\.\d+$/.test(v) || newer(v, upto) || (since && !newer(v, since))) continue;
    out.push(`### ${v}\n${sec.slice(sec.indexOf('\n') + 1).trim()}`);
    if (!since) break;
  }
  return out.slice(0, 5).join('\n\n');
}
async function showWhatsNew(since, upto) {
  const md = await whatsNew(since, upto);
  if (!md) return;
  renderNotes($('#whatsnew-body'), md);
  $('#whatsnew-title').textContent = `${t('What’s new in NS2Bench')} ${upto}`;
  $('#whatsnew').showModal();
}
$('#whatsnew-open').onclick = run(async () => { const s = await api('/api/status'); await showWhatsNew('', s.version); });
// After an update (never on a first install): once, and a line in the bell.
prefsReady.then(() => api('/api/status')).then(async (s) => {
  if (!s.version) return;
  const seen = ls.get('ns2bench.lastSeenVersion');
  ls.set('ns2bench.lastSeenVersion', s.version);
  if (!seen || seen === s.version || !newer(s.version, seen)) return;
  inboxAdd('Update installed', `${t('NS2Bench was updated to')} ${s.version}. ${t('Open Settings → Updates → What’s new to see what changed.')}`);
  await showWhatsNew(seen, s.version);
}).catch(() => {});

// ---------------------------------------------------------------- Devices: power and wake
let powerHidden = false;
async function power() {
  const p = await api('/api/power');
  const s = p.settings;
  $('#power-for').hidden = !(p.consoles > 1);
  $('#power-for').textContent = t('Each console has its own: these are for %1. Pick another one under the picture to set it up.').replace('%1', () => p.console);
  $('#power-cec').checked = !!s.cec; $('#power-cec-port').value = s.cec_port || ''; $('#power-cec-address').value = s.cec_address || 4;
  $('#power-command').value = s.button_command || ''; $('#power-wake-button').checked = !!s.wake_with_button;
  powerHidden = s.button_command === null && !!s.button_command_set;
  $('#power-command').placeholder = s.button_command === null && s.button_command_set ? t('(set; only visible in the NS2Bench app window)') : 'curl -X POST http://homeassistant.local:8123/api/webhook/switch-power';
  $('#power-cec-tool').textContent = p.cec_tool ? `${t('CEC tool found:')} ${p.cec_tool}` : t('No CEC tool on this computer yet: install libcec (macOS: brew install libcec; Windows: the Pulse-Eight installer; Linux: the cec-utils package).');
  powerButtons(p);
}
function powerButtons(p) {
  $('#power-sleep').disabled = !p.can_sleep;
  $('#power-button').disabled = !p.can_press_button;
  $('#power-cec-fields').hidden = !$('#power-cec').checked;
}
$('#power-cec').onchange = () => { $('#power-cec-fields').hidden = !$('#power-cec').checked; };
$('#power-settings').onsubmit = run(async () => {
  await api('/api/power/settings', { cec: $('#power-cec').checked, cec_port: $('#power-cec-port').value.trim(),
    cec_address: Number($('#power-cec-address').value) || 4, // (a command this page was never shown stays as it is: an empty field then means "unchanged")
    button_command: !$('#power-command').value.trim() && powerHidden ? null : $('#power-command').value.trim(), wake_with_button: $('#power-wake-button').checked });
  toast(t('Power settings saved.'), 'ok');
  await power();
});
function powerResult(r) {
  const el = $('#power-result');
  el.hidden = false; el.className = `status ${r.ok ? 'ok' : 'bad'}`;
  const lines = [r.message || r.detail || (r.ok ? t('Done.') : t('Failed.'))];
  for (const s of r.steps || []) lines.push(`${s.ok ? '✓' : '✕'} ${s.step}${s.detail ? `: ${s.detail}` : ''}`);
  el.textContent = lines.join('\n');
}
export async function wakeConsole() {
  toast(t('Waking the console…'));
  const r = await api('/api/power', { action: 'wake' });
  toast(t(r.message), r.ok ? 'ok' : 'warn');
  return r;
}
$('#power-wake').onclick = run(async () => { $('#power-wake').disabled = true; try { powerResult(await api('/api/power', { action: 'wake' })); } finally { $('#power-wake').disabled = false; } });
$('#power-sleep').onclick = run(async () => {
  if (!(await ask({ title: t('Put the console to sleep?'), body: t('NS2Bench sends standby over HDMI-CEC. Whatever is running is suspended, and a Bridge powered from the console turns off until it wakes.'), confirm: t('Sleep') }))) return;
  powerResult(await api('/api/power', { action: 'sleep' }));
});
$('#power-button').onclick = run(async () => {
  if (!(await ask({ title: t('Press the power button?'), body: t('NS2Bench runs your power-button command. If the console is on, a short press puts it to sleep; if it is off or crashed, it starts.'), confirm: t('Press') }))) return;
  powerResult(await api('/api/power', { action: 'button' }));
});
document.addEventListener('ns2bench:wake', run(wakeConsole));

// ---------------------------------------------------------------- Appearance: the window and the tray (app only)
{
  const mac = /Mac/.test(navigator.platform || navigator.userAgent);
  const close = $('#tray-close'), min = $('#tray-min');
  const get = (k, d) => { const v = ls.get(`ns2bench.tray.${k}`); return v === null ? d : v === 'true'; };
  async function tray() {
    if (!invoke) return;
    try {
      const r = await invoke('tray_configure', { minimize: !mac && min.checked, close: close.checked,
        labels: { show: t('Show NS2Bench'), quit: t('Quit NS2Bench'), tooltip: 'NS2Bench' } });
      if (r.minimize === false) $('#tray-min-row').hidden = true;      // (Wayland: an app isn't told)
      $('#tray-note').textContent = r.available ? '' : t('This desktop shows no tray icons (GNOME: turn on the AppIndicator extension), so closing the window quits NS2Bench.');
    } catch (e) { $('#tray-note').textContent = String(e); }
  }
  if (invoke) {
    $('#window-group').hidden = false;
    $('#tray-min-row').hidden = mac;
    const linux = /Linux/.test(navigator.platform || navigator.userAgent) && !/Android/.test(navigator.userAgent);
    prefsReady.then(() => { close.checked = get('close', !linux); min.checked = get('minimize', false); return tray(); });
    close.onchange = () => { ls.set('ns2bench.tray.close', String(close.checked)); tray(); };
    min.onchange = () => { ls.set('ns2bench.tray.minimize', String(min.checked)); tray(); };
  }
}

// ---------------------------------------------------------------- consoles (several on one bench)
// docs/design/multi-console.md. Engine text goes in as text, never as HTML.
const consoleApi = (body) => api('/api/consoles', body);
// capture cards, and which console uses each (a card serves one console)
async function captureCards() {
  const r = await apiFetch('/api/video', { headers: { 'X-NS2Bench-Console': '' } }).then((x) => x.json()).catch(() => ({}));
  // (older engines left out the kind on macOS: anything not a sound device is a camera there)
  return (r.devices || []).filter((d) => d.kind === 'video' || (!d.kind && d.formats));
}
function cardSelect(cards, used, mine, mineName) {
  const sel = document.createElement('select');
  sel.append(new Option(t('Not set: use a free card when one is connected'), ''));
  // its saved card stays its card while unplugged (or saving would forget it)
  if (mine && !cards.some((d) => d.id === mine)) sel.append(new Option(`${mineName || mine} (${t('not connected')})`, mine));
  for (const d of cards) {
    const by = used.get(d.id);
    // two cards of one model: told apart by their number (Linux; other systems number the names)
    const name = d.node && cards.some((x) => x !== d && x.name === d.name) ? `${d.name} · ${d.node}` : d.name || d.id;
    const o = new Option(by && d.id !== mine ? t('%1 (used by %2)').replace('%1', () => name).replace('%2', () => by) : name, d.id);
    o.disabled = !!by && d.id !== mine;
    sel.append(o);
  }
  sel.value = mine || '';
  return sel;
}
function field(label, input) {
  const l = Object.assign(document.createElement('label'), { className: 'field' });
  l.append(document.createTextNode(label), input);
  return l;
}
// The engine may not answer for a moment (restarting after an update, busy listing cards): say so
// and try again every 2 s while the pane is open, instead of leaving it half drawn and empty.
let consolesRetry = 0;
async function consolesPaneRetrying() {
  clearTimeout(consolesRetry);
  try {
    await consolesPane();
  } catch (e) {
    $('#consoles-list').replaceChildren(Object.assign(document.createElement('p'), { className: 'hint',
      textContent: `${t('Waiting for NS2Bench to answer (it may be restarting)…')} (${String(e.message || e)})` }));
    if (dialog.open && !$('[data-pane="consoles"]').hidden) consolesRetry = setTimeout(consolesPaneRetrying, 2000);
  }
}

// Draw the pane again and put keyboard focus back on the same control of the same console (its
// other arrow when that one is now at the end of the list).
async function redraw(id, fieldName) {
  await consolesPane();
  const box = document.querySelector(`#consoles-list [data-console="${CSS.escape(id)}"]`);
  const want = box?.querySelector(`[data-field="${fieldName}"]`);
  const other = { up: 'down', down: 'up' }[fieldName];
  (want && !want.disabled ? want : box?.querySelector(`[data-field="${other}"]`))?.focus();
}

let consolesSeq = 0, typing = null;
$('#consoles-list').addEventListener('input', (e) => { if (e.target.matches('input:not([type])')) typing = e.target; });
$('#consoles-list').addEventListener('change', () => { typing = null; });
async function consolesPane() {
  const seq = ++consolesSeq;
  const r = await api('/api/consoles');
  const cards = await captureCards();
  if (seq !== consolesSeq) return;              // a newer draw is under way
  // a name or address being typed right now: drawn when that is finished (a redraw would save half of it)
  if (typing && typing === document.activeElement) {
    await new Promise((done) => typing.addEventListener('blur', done, { once: true }));
    if (seq === consolesSeq) return consolesPane();
    return;
  }
  const at = document.activeElement?.closest?.('#consoles-list [data-field]');
  const focused = at && [at.closest('[data-console]')?.dataset.console, at.dataset.field];
  const used = new Map(r.consoles.filter((c) => c.video?.device).map((c) => [c.video.device, c.name]));
  const models = r.models || [];
  // what the shared controller does for each type: that's why the type matters
  const typeText = (m) => m.name;
  const modelSelect = (value) => {
    const s = document.createElement('select');
    for (const m of models) s.append(new Option(typeText(m), m.id));
    s.value = value; return s;
  };
  const modelName = (id) => models.find((m) => m.id === id)?.name || id;
  // (what is being filled in under "Add a console" survives a redraw of the list above it)
  const addModel = $('#console-add-model').value || 'switch1', addCard = $('#console-add-card').value;
  $('#console-add-model').replaceChildren(...modelSelect('switch1').children);
  $('#console-add-model').value = models.some((m) => m.id === addModel) ? addModel : 'switch1';
  $('#console-add-card').replaceChildren(...cardSelect(cards, used, '').children);
  $('#console-add-card').value = addCard && cards.some((d) => d.id === addCard) && !used.has(addCard) ? addCard : '';
  swatches($('#console-add-color'));
  // the shared controller: one board, moved between the consoles that use it
  const follow = Object.assign(document.createElement('input'), { type: 'checkbox', checked: r.controller_follows_view !== false });
  follow.setAttribute('switch', '');
  follow.onchange = run(async () => {
    try { await consoleApi({ action: 'settings', controller_follows_view: follow.checked }); }
    catch (e) { follow.checked = !follow.checked; throw e; }      // refused: the switch shows what is saved
  });
  const followRow = Object.assign(document.createElement('label'), { className: 'row' });
  followRow.append(follow, document.createTextNode(` ${t('When I switch consoles, the shared controller switches too (move its cable to that console)')}`));
  // keep the console the controller is in from going to sleep
  const awake = Object.assign(document.createElement('input'), { type: 'checkbox', checked: r.keep_awake === true });
  awake.setAttribute('switch', '');
  awake.onchange = run(async () => {
    try { await consoleApi({ action: 'settings', keep_awake: awake.checked }); }
    catch (e) { awake.checked = !awake.checked; throw e; }
  });
  const awakeRow = Object.assign(document.createElement('label'), { className: 'row' });
  awakeRow.append(awake, document.createTextNode(` ${t('Keep the console awake')}`));
  const awakeHint = Object.assign(document.createElement('p'), { className: 'hint', textContent: t('After 4 minutes without input, the console the controller is plugged into gets a tiny left-stick nudge, too small to move anything. A console already asleep is left asleep. Simplest of all: set the console’s own System Settings → Sleep Mode → Auto-Sleep to Never.') });
  const shared = Object.assign(document.createElement('div'), { className: 'group console-shared' });
  shared.append(Object.assign(document.createElement('h3'), { textContent: t('Shared controller') }),
    Object.assign(document.createElement('p'), { className: 'hint', textContent: t('One controller board (NS2Bench Bridge) plugged into one console at a time. Each console’s type decides how it acts there.') }),
    followRow, awakeRow, awakeHint);
  $('#consoles-list').replaceChildren(shared, ...r.consoles.map((c) => {
    const box = Object.assign(document.createElement('div'), { className: 'group console-card' });
    box.dataset.console = c.id;
    box.style.setProperty('--tab-color', /^#[0-9a-f]{6}$/i.test(c.color) ? c.color : '#888888');
    const title = Object.assign(document.createElement('h3'), { textContent: c.name });
    if (c.controller_here) title.append(Object.assign(document.createElement('span'), { className: 'controller-badge', textContent: ` 🎮 ${t('controller here')}` }));
    const name = Object.assign(document.createElement('input'), { value: c.name, maxLength: 40 });
    const model = modelSelect(c.model);
    const color = Object.assign(document.createElement('input'), { type: 'color', value: /^#[0-9a-f]{6}$/i.test(c.color) ? c.color : '#888888' });
    const ip = Object.assign(document.createElement('input'), { value: c.network_ip || '', placeholder: '192.168.86.251', spellcheck: false });
    const card = cardSelect(cards, used, c.video?.device || '', c.video?.device_name);
    name.dataset.field = 'name'; model.dataset.field = 'model'; ip.dataset.field = 'ip'; card.dataset.field = 'card';
    // the controller on this console: its type's own Pro Controller, or controller + keyboard
    const ctl = document.createElement('select');
    const proName = c.model === 'switch1' ? t('Pro Controller (Switch 1): HOME, Capture and every Switch 1 button') : t('Pro Controller (Switch 2): every button, C, GL and GR included');
    ctl.append(new Option(proName, 'pro'), new Option(t('Controller + keyboard: a wired controller, a keyboard and a mouse (for typing)'), 'keyboard'));
    if (c.model === 'switch2') ctl.append(new Option(t('Console plugin (Switch 2 with kaiHEN, over the network)'), 'plugin'));
    ctl.value = ['keyboard', 'plugin'].includes(c.controller) ? c.controller : 'pro';
    ctl.dataset.field = 'controller';
    const uses = Object.assign(document.createElement('input'), { type: 'checkbox', checked: c.uses_controller !== false });
    uses.setAttribute('switch', '');
    const usesRow = Object.assign(document.createElement('label'), { className: 'row' });
    usesRow.append(uses, document.createTextNode(` ${t('Uses the shared controller')}`));
    const status = Object.assign(document.createElement('p'), { className: 'hint console-saved', ariaLive: 'polite' });
    // Every change is saved by itself, one field at a time; a refused one shows why and is put back.
    const save = (what, body, after) => async () => {
      status.textContent = t('Saving…');
      try {
        await consoleApi({ action: 'update', id: c.id, ...body });
        status.textContent = t('%1: saved').replace('%1', () => what);
        after?.();
        updateTitle();
      } catch (e) { await refused(e); }
    };
    // refused: show what is really saved, then say why (a note in the list would be redrawn away)
    const refused = async (e) => { await consolesPane().catch(() => {}); message(`${c.name}: ${String(e.message || e)}`); };
    const updateTitle = () => { title.firstChild.textContent = name.value.trim() || c.name; };
    name.onchange = () => name.value.trim() && save(t('Name'), { name: name.value.trim() })();
    model.onchange = () => save(t('Type'), { model: model.value }, () => consolesPane())();   // (the Controller choices depend on the type)
    ip.onchange = () => save(t('Network address'), { network_ip: ip.value.trim() })();
    color.onchange = () => { box.style.setProperty('--tab-color', color.value); save(t('Colour'), { color: color.value })(); };
    uses.onchange = () => save(t('Shared controller'), { uses_controller: uses.checked })();
    ctl.onchange = () => save(t('Controller'), { controller: ctl.value })();
    card.onchange = async () => {
      status.textContent = t('Saving…');
      try {
        await apiFetch('/api/video', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-NS2Bench-Console': c.id }, body: JSON.stringify({ device: card.value || null }) })
          .then(async (x) => { if (!x.ok) throw new Error(await x.text()); });
        cardChanged(c.id);
        // every console's picker shows who has which card now; focus stays on this one
        await redraw(c.id, 'card');
        message(t('%1: saved').replace('%1', () => `${c.name} · ${t('Capture card')}`), 'ok');
      } catch (e) { await refused(e); }
    };
    // its network traffic says what it is: point out a type that doesn't match
    const typeNote = Object.assign(document.createElement('p'), { className: 'hint warn-text' });
    const warnType = () => {
      typeNote.replaceChildren();
      if (!c.network_model || c.network_model === model.value) return;
      typeNote.append(document.createTextNode(`${t('Its network traffic looks like a %1.').replace('%1', () => modelName(c.network_model))} `));
      const fix = Object.assign(document.createElement('button'), { type: 'button', textContent: t('Make it a %1').replace('%1', () => modelName(c.network_model)) });
      fix.onclick = () => { model.value = c.network_model; model.onchange(); };
      typeNote.append(fix);
    };
    warnType();
    const row = Object.assign(document.createElement('div'), { className: 'field-row wrap' });
    if (!c.controller_here) {
      const here = Object.assign(document.createElement('button'), { type: 'button', textContent: t('The controller is plugged in here') });
      here.onclick = run(async () => { await consoleApi({ action: 'controller', id: c.id }); await consolesPane(); });
      row.append(here);
    }
    if (r.consoles.length > 1) {
      const rm = Object.assign(document.createElement('button'), { type: 'button', className: 'danger', textContent: t('Remove') });
      rm.onclick = run(async () => {
        if (!(await ask({ title: t('Remove %1?').replace('%1', () => c.name), body: t('Its capture stops and its settings are removed. Clips and test reports stay.'), confirm: t('Remove'), destructive: true }))) return;
        await consoleApi({ action: 'remove', id: c.id }); await consolesPane();
      });
      row.append(rm);
      // order: the strip under the picture and this list follow it
      const ids = r.consoles.map((x) => x.id), i = ids.indexOf(c.id);
      const move = (to) => run(async () => {
        const next = ids.slice(); next.splice(i, 1); next.splice(to, 0, c.id);
        await consoleApi({ action: 'order', ids: next });
        await redraw(c.id, to < i ? 'up' : 'down');
      });
      const up = Object.assign(document.createElement('button'), { type: 'button', textContent: '↑', title: t('Move up'), disabled: i === 0 });
      const down = Object.assign(document.createElement('button'), { type: 'button', textContent: '↓', title: t('Move down'), disabled: i === ids.length - 1 });
      up.setAttribute('aria-label', t('Move up')); down.setAttribute('aria-label', t('Move down'));
      up.dataset.field = 'up'; down.dataset.field = 'down';
      up.onclick = move(i - 1); down.onclick = move(i + 1);
      row.append(up, down);
    }
    // (not a <label>: clicking a label's text or the gaps between the dots would click the first dot)
    const colorField = Object.assign(document.createElement('div'), { className: 'field' });
    colorField.append(Object.assign(document.createElement('span'), { textContent: t('Colour') }), color);
    swatches(color);
    box.append(title, field(t('Name'), name), field(t('Console type'), model), typeNote, field(t('Controller'), ctl), field(t('Capture card'), card),
      field(t('Network address (optional)'), ip), colorField, usesRow, status, row);
    return box;
  }));
  if (focused?.[0]) document.querySelector(`#consoles-list [data-console="${CSS.escape(focused[0])}"] [data-field="${focused[1]}"]`)?.focus();
  document.dispatchEvent(new Event('ns2bench:consoles-shown'));   // (editConsole focuses the fresh list)
}
// Colour dots to click (a colour input alone shows as an empty bar in some web views), and the
// colour input itself, small, for any other colour. `input` keeps the value.
const COLORS = ['#e60012', '#0ab9e6', '#ffdc00', '#1edc00', '#ff3278', '#8c5cff', '#ff8a00', '#8a8f98'];
function swatches(input) {
  if (input.parentElement?.classList.contains('swatches')) { input.parentElement.replaceWith(input); }
  const row = Object.assign(document.createElement('div'), { className: 'swatches' });
  row.setAttribute('role', 'group');
  const mark = () => { for (const b of row.querySelectorAll('button')) b.setAttribute('aria-pressed', String(b.dataset.color === input.value.toLowerCase())); };
  for (const c of COLORS) {
    const b = Object.assign(document.createElement('button'), { type: 'button', className: 'swatch', title: c });
    b.dataset.color = c; b.style.background = c;
    b.setAttribute('aria-label', c);
    b.onclick = () => { input.value = c; mark(); input.dispatchEvent(new Event('change')); };
    row.append(b);
  }
  input.classList.add('custom-color');
  input.title = t('Another colour');
  input.oninput = mark;
  input.replaceWith(row);
  row.append(input);              // the dots, then the input for any other colour, on one row
  mark();
}

let adding = false;
$('#console-add').onclick = run(async () => {
  if (adding) return;                 // a second click while the first is on its way
  const name = $('#console-add-name').value.trim();
  if (!name) throw new Error(t('Give the console a name.'));
  adding = true;
  try { await addConsole(name); } finally { adding = false; }
});
async function addConsole(name) {
  const body = { action: 'add', name, model: $('#console-add-model').value, color: $('#console-add-color').value,
    network_ip: $('#console-add-ip').value.trim() || null, video: $('#console-add-card').value ? { device: $('#console-add-card').value } : {} };
  await consoleApi(body);
  $('#console-add-name').value = ''; $('#console-add-ip').value = '';
  message(`${name}: ${body.video.device ? t('added. Its picture starts in a moment.') : t('added. Pick its capture card here once it is connected.')}`);
  await consolesPane();
}
