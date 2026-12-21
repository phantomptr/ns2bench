import { authURL } from './client.js';
// Live view: hardware H.264 over the /video WebSocket, decoded with WebCodecs onto a canvas.
// Falls back to the MJPEG <img> when the server, browser or codec can't do it.

export function startLive(img, onMode = () => {}) {
  const canvas = document.createElement('canvas');
  canvas.className = 'live';
  canvas.hidden = true;
  img.after(canvas);
  const ctx = canvas.getContext('2d', { alpha: false, desynchronized: true });
  let ws = null, dec = null, mode = 'mjpeg', failures = 0, ts = 0, latest = null, needKey = false, retry = 0, painting = false, away = false, awayTimer = 0;

  const mjpeg = (why) => {
    if (mode !== 'mjpeg') console.info('[live] MJPEG fallback:', why);
    mode = 'mjpeg';
    canvas.hidden = true; img.hidden = false;
    // (a hidden page downloads nothing: app.js asks for it when the page is shown again)
    if (!img.src.includes('stream.mjpg') && !document.hidden) img.src = authURL(`/stream.mjpg?r=${Date.now()}`);
    onMode(mode);
  };

  // One paint per new picture (a sleeping console sends none: nothing runs then).
  const paint = () => {
    if (latest) {
      if (canvas.width !== latest.displayWidth || canvas.height !== latest.displayHeight) {
        canvas.width = latest.displayWidth; canvas.height = latest.displayHeight;
      }
      ctx.drawImage(latest, 0, 0);
      latest.close(); latest = null;
    }
    painting = false;
  };
  const release = () => {
    if (dec && dec.state !== 'closed') dec.close();
    dec = null;
    latest?.close(); latest = null;
  };

  async function configure(init) {
    if (!('VideoDecoder' in window)) throw new Error('no WebCodecs');
    const config = { codec: init.codec, optimizeForLatency: true, hardwareAcceleration: 'prefer-hardware' };
    const ok = await VideoDecoder.isConfigSupported(config).catch(() => ({ supported: false }));
    if (!ok.supported) throw new Error(`codec ${init.codec} unsupported`);
    dec?.state !== 'closed' && dec?.close();
    dec = new VideoDecoder({
      output: (f) => {                                   // only the newest frame is painted
        failures = 0;                                     // (it really decodes: not only opened)
        latest?.close(); latest = f;
        if (!painting) { painting = true; requestAnimationFrame(paint); }
      },
      error: (e) => { console.warn('[live] decoder', e); ws?.close(); },
    });
    dec.configure(config);
  }

  function connect() {
    if (away) return;                                     // connected again when the page is shown
    if (!('VideoDecoder' in window)) return mjpeg('browser has no WebCodecs');
    let configured = false;
    // Frames that arrive while the decoder is being set up (the engine sends a keyframe right
    // after "init"): kept and decoded once it's ready, instead of waiting a second for the next.
    let early = [];
    const sock = new WebSocket(authURL('/video').replace(/^http/, 'ws'));
    ws = sock;
    sock.binaryType = 'arraybuffer';
    sock.onmessage = async (ev) => {
      if (typeof ev.data === 'string') {
        const m = JSON.parse(ev.data);
        if (m.t !== 'init') return;
        configured = false; early = [];
        try { await configure(m); configured = true; needKey = true; }
        catch (e) {
          if (sock !== ws) return;                          // closed meanwhile: a retry is on its way
          sock.onclose = null; sock.close(); ws = null; release(); return mjpeg(String(e));
        }
        // the socket closed while the decoder was set up: leave it to the retry
        if (sock !== ws) { release(); return; }
        mode = 'h264'; img.hidden = true; canvas.hidden = false;
        img.removeAttribute('src');                         // stop the MJPEG download
        onMode(mode);
        const waiting = early; early = [];
        for (const d of waiting) feed(d);
        return;
      }
      if (!configured) { if (early.length < 240) early.push(ev.data); return; }
      feed(ev.data);
    };
    const feed = (buf) => {
      if (dec?.state !== 'configured') return;
      // Hidden tab: don't decode frames nobody sees; start again from a keyframe when shown.
      if (document.hidden) { needKey = true; return; }
      const data = new Uint8Array(buf);
      const key = isKey(data);
      // Decoder behind: drop frames, then wait for a keyframe (a delta without the frames
      // it builds on decodes to a smeared picture).
      // (only a real backlog, about a third of a second: a brief hiccup catches up by itself,
      // and dropping then froze the picture until the next keyframe)
      if (dec.decodeQueueSize > 20) { needKey = true; return; }
      if (needKey && !key) return;
      needKey = false;
      try { dec.decode(new EncodedVideoChunk({ type: key ? 'key' : 'delta', timestamp: (ts += 16667), data })); }
      catch { needKey = true; }
    };
    sock.onclose = () => {
      if (ws === sock) ws = null;
      release();
      mjpeg('socket closed');
      // Keep trying (slower each time, at most every 15 s): the engine may be restarting.
      clearTimeout(retry);
      retry = setTimeout(connect, Math.min(15000, 1000 * ++failures));
    };
  }

  // Hidden for 10 s: hang up, so the engine stops encoding and sending what nobody sees. Shown
  // again, the MJPEG picture fills in until the first keyframe (what the canvas held is old).
  const visibility = () => {
    clearTimeout(awayTimer);
    if (document.hidden) {
      awayTimer = setTimeout(() => {
        away = true;
        clearTimeout(retry);
        if (ws) { ws.onclose = null; ws.close(); ws = null; }
        release();
      }, 10000);
    } else if (away) {
      away = false; failures = 0;
      mjpeg('page shown again');
      connect();
    }
  };
  document.addEventListener('visibilitychange', visibility);
  visibility();

  connect();
  return {
    get mode() { return mode; },
    reconnect() { failures = 0; clearTimeout(retry); ws ? ws.close() : connect(); },
  };
}

function isKey(au) {
  for (let i = 0; i + 3 < au.length; i++) {
    if (au[i] === 0 && au[i + 1] === 0 && au[i + 2] === 1) {
      const t = au[i + 3] & 0x1f;
      if (t === 5 || t === 7) return true;
      if (t === 1) return false;
    }
  }
  return false;
}
