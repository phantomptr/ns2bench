//! Video: a shared latest-frame hub and capture sources.
//!   macOS   the native AVFoundation helper (embedded Swift source, built on first use): shares the
//!           card with OBS, applies the chosen format, hardware JPEG and H.264 (VideoToolbox)
//!   Linux   ffmpeg v4l2 (MJPEG passthrough)        Windows  ffmpeg dshow
//! Every source feeds JPEG frames (screenshots, OCR, MJPEG view, recorder). H.264 for the
//! hardware-decoded live view is produced alongside where the platform supports it.

use crate::logs::LogHub;
use anyhow::{anyhow, bail, Result};
use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{broadcast, watch};

pub const HELPER_SWIFT: &str = include_str!("../../../../capture/ns2capture.swift");

#[derive(Clone)]
pub struct Frame {
    pub seq: u64,
    pub at: Instant,
    pub jpeg: Bytes,
}

/// What is asked of a capture right now (the macOS helper is told; other sources are thinned out
/// in the hub).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    /// The console is asleep: two pictures a second are enough to see it wake.
    pub idle: bool,
    /// Someone watches the H.264 live view: without a viewer it isn't encoded.
    pub h264: bool,
}

/// While idle, pictures closer together than this are dropped (the helper sends one every 500 ms).
const IDLE_GAP: Duration = Duration::from_millis(400);

/// A console asleep this long, with nobody watching: its card is closed (an open card costs the
/// computer 60 pictures a second, wanted or not) and opened for a short look now and then.
pub const REST_AFTER: Duration = Duration::from_secs(600);
/// How often a closed card is opened for that look: a console woken by hand is noticed within it.
/// (Opening a card is most of a look's cost: every 30 s saved only a third of an open card's.)
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// How long a look lasts once pictures come. A card just opened may show plain black until it has
/// made up its mind about the signal (a UGREEN MS2130 writes "No Signal" 4.5 s after its first
/// picture): a shorter look could miss a console that woke.
const LOOK: Duration = Duration::from_secs(6);
/// A card opened this recently still changes its dark picture by itself (see `LOOK`).
const SETTLING: Duration = Duration::from_secs(10);

pub struct FrameHub {
    pub want: watch::Sender<Want>,
    /// The card may be closed between looks (see `REST_AFTER`).
    rest: watch::Sender<bool>,
    /// When the card was last opened.
    opened: Mutex<Option<Instant>>,
    /// The last time something other than a watching page asked for a current picture.
    asked: Mutex<Option<Instant>>,
    /// Pages and programs watching the picture right now (either live view).
    viewers: std::sync::atomic::AtomicUsize,
    /// H.264 was left out (idle): the next one passed on must be a keyframe.
    h264_gap: std::sync::atomic::AtomicBool,
    h264_viewers: Mutex<usize>,
    pub latest: watch::Sender<Option<Frame>>,
    pub h264: broadcast::Sender<Bytes>,
    times: Mutex<VecDeque<Instant>>,
    pub error: Mutex<Option<String>>,
    pub source: Mutex<Option<String>>,
    seq: Mutex<u64>,
    /// (Windows) the last capture passed the card's own MJPEG on: a failure then may be that,
    /// and the raw output is worth a try (see `supervise`).
    mjpeg_passthrough: std::sync::atomic::AtomicBool,
}

impl FrameHub {
    pub fn new() -> Arc<FrameHub> {
        let (latest, _) = watch::channel(None);
        let (h264, _) = broadcast::channel(256);
        Arc::new(FrameHub {
            latest, h264, times: Mutex::new(VecDeque::new()),
            error: Mutex::new(None), source: Mutex::new(None), seq: Mutex::new(0),
            mjpeg_passthrough: false.into(),
            rest: watch::channel(false).0, opened: Mutex::new(None), asked: Mutex::new(None), viewers: 0.into(),
            want: watch::channel(Want { idle: false, h264: false }).0, h264_gap: false.into(), h264_viewers: Mutex::new(0),
        })
    }

    pub fn idle(&self) -> bool { self.want.borrow().idle }

    /// Standby on or off. True when that changed something.
    pub fn set_idle(&self, on: bool) -> bool {
        self.want.send_if_modified(|w| { let changed = w.idle != on; w.idle = on; changed })
    }

    /// The card is closed between looks, or may be.
    pub fn resting(&self) -> bool { *self.rest.borrow() }

    /// Asleep for a while (`long`): the card may be closed, unless someone is watching or just
    /// asked for a picture.
    pub fn set_rest(&self, long: bool) -> bool {
        let watched = self.viewers.load(std::sync::atomic::Ordering::Relaxed) > 0;
        let asked = self.asked.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        let on = long && !watched && !asked;
        self.rest.send_if_modified(|r| { let changed = *r != on; *r = on; changed })
    }

    /// Someone starts watching the picture (whichever way); until the returned guard is dropped.
    pub fn watch(self: &Arc<Self>) -> Viewer {
        self.viewers.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.rest.send_if_modified(std::mem::take);
        Viewer(self.clone())
    }

    /// Something needs to see the console now: opens a resting card and waits for its picture
    /// (at most `limit`; a card that is open costs nothing here).
    pub async fn fresh(&self, limit: Duration) {
        *self.asked.lock().unwrap() = Some(Instant::now());
        if !self.rest.send_if_modified(std::mem::take) { return; }
        let from = self.seq();
        let mut rx = self.latest.subscribe();
        let _ = crate::pause::timeout(limit, rx.wait_for(|f| f.as_ref().is_some_and(|f| f.seq > from))).await;
    }

    /// The card was opened a moment ago: a change in its dark picture is its own.
    pub fn settling(&self) -> bool { self.opened.lock().unwrap().is_some_and(|t| t.elapsed() < SETTLING) }

    fn seq(&self) -> u64 { *self.seq.lock().unwrap() }

    /// Ends when a look at a resting console is over: pictures came for `LOOK`, and it still rests.
    async fn looked(&self) {
        let (from, mut rest, mut rx) = (self.seq(), self.rest.subscribe(), self.latest.subscribe());
        loop {
            if rest.wait_for(|r| *r).await.is_err() { return std::future::pending().await; }
            let _ = rx.wait_for(|f| f.as_ref().is_some_and(|f| f.seq > from)).await;
            tokio::time::sleep(LOOK).await;
            if self.resting() { return; }
        }
    }

    /// Between looks: until the next one is due, or the console is wanted again.
    async fn rest_until_next_look(&self) {
        let mut rest = self.rest.subscribe();
        let _ = tokio::time::timeout(LOOK_EVERY, rest.wait_for(|r| !*r)).await;
    }

    /// Someone starts watching the H.264 live view; until the returned guard is dropped.
    pub fn watch_h264(self: &Arc<Self>) -> H264Viewer {
        self.count_viewer(1);
        H264Viewer(self.clone(), self.watch())
    }
    fn count_viewer(&self, by: isize) {
        // (one lock over count and flag: a viewer leaving while another arrives can't turn it off)
        let mut n = self.h264_viewers.lock().unwrap();
        *n = n.saturating_add_signed(by);
        let on = *n > 0;
        self.want.send_if_modified(|w| { let changed = w.h264 != on; w.h264 = on; changed });
    }

    /// One H.264 access unit from the source, for the viewers. None reach them while idle; after
    /// that they go on from a keyframe (a delta without the frames before it decodes to a smear).
    pub fn push_h264(&self, au: Bytes, keyframe: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        if self.idle() { self.h264_gap.store(true, Relaxed); return; }
        if self.h264_gap.load(Relaxed) {
            if !keyframe { return; }
            self.h264_gap.store(false, Relaxed);
        }
        let _ = self.h264.send(au);
    }

    pub fn push(&self, jpeg: Bytes) {
        let now = Instant::now();
        if self.idle() && self.latest.borrow().as_ref().is_some_and(|f| now.duration_since(f.at) < IDLE_GAP) { return; }
        {
            let mut t = self.times.lock().unwrap();
            t.push_back(now);
            while t.front().is_some_and(|x| now.duration_since(*x) > Duration::from_secs(2)) {
                t.pop_front();
            }
        }
        let seq = { let mut s = self.seq.lock().unwrap(); *s += 1; *s };
        *self.error.lock().unwrap() = None;
        // send_replace: plain send() drops the value when nobody is subscribed yet
        self.latest.send_replace(Some(Frame { seq, at: now, jpeg }));
    }

    pub fn latest(&self) -> Option<Frame> {
        self.latest.borrow().clone()
    }

    pub fn status(&self) -> Value {
        let fps = {
            // count only the last 2 s, so a stopped capture reads 0 and not its last rate
            let mut t = self.times.lock().unwrap();
            let now = Instant::now();
            while t.front().is_some_and(|x| now.duration_since(*x) > Duration::from_secs(2)) { t.pop_front(); }
            t.len() as f64 / 2.0
        };
        let f = self.latest();
        json!({
            "source": *self.source.lock().unwrap(), "fps": fps, "frames": f.as_ref().map_or(0, |f| f.seq),
            "age_s": f.as_ref().map(|f| (f.at.elapsed().as_secs_f64() * 100.0).round() / 100.0),
            "error": *self.error.lock().unwrap(),
            "h264_viewers": self.h264.receiver_count(),
            "idle": self.idle(), "resting": self.resting(),
        })
    }
}

pub struct Viewer(Arc<FrameHub>);
impl Drop for Viewer { fn drop(&mut self) { self.0.viewers.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); } }

pub struct H264Viewer(Arc<FrameHub>, #[allow(dead_code)] Viewer);
impl Drop for H264Viewer { fn drop(&mut self) { self.0.count_viewer(-1); } }

/// A task that ends with whoever started it.
struct Abort(Option<tokio::task::JoinHandle<()>>);
impl Drop for Abort { fn drop(&mut self) { if let Some(h) = &self.0 { h.abort(); } } }

// ------------------------------------------------------------------ ffmpeg

/// A program started without a console window: the Windows app has none of its own, and each
/// ffmpeg or helper would otherwise pop one up (every capture retry, every clip, every OCR read).
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    // never the parent's stdin (a GUI app on Windows has none); callers that feed one set it again
    c.stdin(std::process::Stdio::null());
    // (an AppImage's bundled libraries are for this app, not for system programs it starts)
    crate::sysenv::clean(c.as_std_mut());
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

/// Where ffmpeg is: $NS2BENCH_FFMPEG, next to the app, common install places
/// (apps started from Finder or the Start menu don't get a shell's PATH), then PATH.
pub fn ffmpeg() -> PathBuf {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(p) = std::env::var_os("NS2BENCH_FFMPEG").map(PathBuf::from).filter(|p| p.is_file()) {
        return p;
    }
    let mut places: Vec<PathBuf> = vec![];
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        places.push(dir.join(exe));
    }
    if cfg!(target_os = "macos") {
        places.extend(["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"].map(PathBuf::from));
    } else if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            places.push(PathBuf::from(local).join("Microsoft/WinGet/Links/ffmpeg.exe"));
        }
        places.push(PathBuf::from("C:/ProgramData/chocolatey/bin/ffmpeg.exe"));
        if let Some(home) = std::env::var_os("USERPROFILE") {
            places.push(PathBuf::from(home).join("scoop/shims/ffmpeg.exe"));
        }
    } else {
        places.extend(["/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/snap/bin/ffmpeg"].map(PathBuf::from));
    }
    places.into_iter().find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(exe))
}

/// One line telling the user how to get ffmpeg on this system.
pub fn ffmpeg_hint() -> &'static str {
    if cfg!(windows) {
        "install it with `winget install Gyan.FFmpeg` (then restart NS2Bench), or put ffmpeg.exe next to NS2Bench"
    } else if cfg!(target_os = "macos") {
        "install it with `brew install ffmpeg`"
    } else {
        "install it with your package manager, e.g. `sudo apt install ffmpeg`"
    }
}

// ------------------------------------------------------------------ macOS helper

pub fn helper_path() -> PathBuf {
    crate::config::state_dir().join("bin").join(if cfg!(windows) { "ns2capture.exe" } else { "ns2capture" })
}

/// The prebuilt helper shipped inside the desktop app (NS2Bench.app/Contents/MacOS),
/// so installed copies need no Xcode tools.
pub fn bundled_helper() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join("ns2capture");
    p.is_file().then_some(p)
}

/// Use the bundled helper, else build it from the embedded Swift source if it is
/// missing or out of date (source checkouts).
pub async fn build_helper() -> Result<PathBuf> {
    if let Some(p) = bundled_helper() {
        return Ok(p);
    }
    // Video, sound and text reading all ask at startup: build once, not three times at once.
    static BUILD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = BUILD.lock().await;
    let dir = crate::config::state_dir().join("bin");
    std::fs::create_dir_all(&dir)?;
    let src = dir.join("ns2capture.swift");
    let bin = helper_path();
    let current = std::fs::read_to_string(&src).ok();
    if current.as_deref() != Some(HELPER_SWIFT) || !bin.exists() {
        std::fs::write(&src, HELPER_SWIFT)?;
        let out = Command::new("swiftc").args(["-O", src.to_str().unwrap(), "-o", bin.to_str().unwrap()]).output().await
            .map_err(|e| anyhow!("swiftc not found (install Xcode command line tools): {e}"))?;
        if !out.status.success() {
            bail!("building the capture helper failed: {}", String::from_utf8_lossy(&out.stderr).chars().rev().take(400).collect::<String>().chars().rev().collect::<String>());
        }
    }
    Ok(bin)
}

pub fn has_helper() -> bool {
    cfg!(target_os = "macos")
}

// ------------------------------------------------------------------ sources

async fn capture_read<R: AsyncRead + Unpin>(source: &mut R, buf: &mut [u8], limit: Duration) -> Result<usize> {
    crate::pause::timeout(limit, source.read(buf)).await
        .ok_or_else(|| anyhow!("no video data for {}s", limit.as_secs()))?
        .map_err(Into::into)
}

async fn capture_exact<R: AsyncRead + Unpin>(source: &mut R, mut buf: &mut [u8]) -> Result<()> {
    while !buf.is_empty() {
        let n = capture_read(source, buf, Duration::from_secs(10)).await?;
        if n == 0 { bail!("capture process stopped; see capture logs for details"); }
        buf = &mut buf[n..];
    }
    Ok(())
}

pub fn backend_name(cfg: &Value) -> &'static str {
    match cfg["backend"].as_str().unwrap_or("auto") {
        "none" => "none",
        "avf" => "avf",
        "ffmpeg" => "ffmpeg",
        _ if has_helper() && cfg["ffmpeg_input"].is_null() => "avf",
        _ => "ffmpeg",
    }
}

/// Most a splitter keeps while it waits for the end of a frame (a broken stream, not a frame).
const SPLIT_LIMIT: usize = 32 << 20;

/// Cuts a byte stream into JPEG frames (FFD8 .. FFD9). Each byte is scanned once however the
/// pipe chunks the stream, and a frame leaves the buffer without being copied again.
#[derive(Default)]
pub(crate) struct JpegSplitter {
    buf: bytes::BytesMut,
    /// Where the current frame starts (buf[0]), once its FFD8 has been seen.
    in_frame: bool,
    /// Bytes already searched for the marker being looked for.
    scanned: usize,
}

fn find2(b: &[u8], from: usize, m: [u8; 2]) -> Option<usize> {
    // jump between second-byte hits (memchr-style), then check the byte before
    let mut i = from;
    loop {
        let j = i + 1 + b.get(i + 1..)?.iter().position(|&x| x == m[1])?;
        if b[j - 1] == m[0] { return Some(j - 1); }
        i = j;
    }
}

impl JpegSplitter {
    pub(crate) fn push(&mut self, data: &[u8], mut out: impl FnMut(Bytes)) {
        self.buf.extend_from_slice(data);
        loop {
            if !self.in_frame {
                match find2(&self.buf, self.scanned, [0xFF, 0xD8]) {
                    Some(p) => { let _ = self.buf.split_to(p); self.in_frame = true; self.scanned = 2; }
                    None => {
                        // keep a trailing 0xFF: it may be half of the next marker
                        let keep = usize::from(self.buf.last() == Some(&0xFF));
                        let _ = self.buf.split_to(self.buf.len() - keep);
                        self.scanned = 0;
                        return;
                    }
                }
            }
            match find2(&self.buf, self.scanned.max(2), [0xFF, 0xD9]) {
                Some(p) => {
                    out(self.buf.split_to(p + 2).freeze());
                    self.in_frame = false;
                    self.scanned = 0;
                }
                None => {
                    self.scanned = self.buf.len().saturating_sub(1).max(2);
                    if self.buf.len() > SPLIT_LIMIT { *self = Self::default(); }
                    return;
                }
            }
        }
    }
}

pub fn ffmpeg_input_args(cfg: &Value) -> Vec<String> {
    if let Some(a) = cfg["ffmpeg_input"].as_array() {
        return a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
    }
    let size = format!("{}x{}", cfg["width"].as_u64().unwrap_or(1920), cfg["height"].as_u64().unwrap_or(1080));
    let fps = cfg["fps_exact"].as_str().map(str::to_string).unwrap_or_else(|| cfg["fps"].as_u64().unwrap_or(30).to_string());
    let dev = cfg["device"].as_str().map(str::to_string);
    if cfg!(target_os = "macos") {
        vec!["-f".into(), "avfoundation".into(), "-framerate".into(), fps, "-video_size".into(), size, "-i".into(), format!("{}:none", dev.unwrap_or("0".into()))]
    } else if cfg!(windows) {
        let mut a: Vec<String> = vec!["-f".into(), "dshow".into(), "-rtbufsize".into(), "256M".into()];
        // (this console's card refused the size it was asked for: let it use its own default)
        if cfg["_device_default"] != true {
            if cfg["_mjpeg"] == true { a.extend(["-vcodec".into(), "mjpeg".into()]); }
            a.extend(["-video_size".into(), size, "-framerate".into(), fps]);
        }
        a.extend(["-i".into(), format!("video={}", dev.unwrap_or_default())]);
        a
    } else {
        let mut a: Vec<String> = vec!["-f".into(), "v4l2".into()];
        // (a card with no MJPEG output, raw only: its frames are encoded here instead)
        if cfg["_raw"] != true { a.extend(["-input_format".into(), "mjpeg".into()]); }
        a.extend(["-video_size".into(), size, "-framerate".into(), fps, "-i".into(), dev.unwrap_or("/dev/video0".into())]);
        a
    }
}

async fn run_avf(cfg: &Value, hub: &FrameHub, logs: &LogHub) -> Result<()> {
    let helper = build_helper().await?;
    let mut args = vec![
        "stream2".to_string(), cfg["device"].as_str().unwrap_or("").to_string(),
        cfg["fps"].as_u64().unwrap_or(30).to_string(), cfg["quality"].as_u64().unwrap_or(80).to_string(),
    ];
    if let (Some(w), Some(h)) = (cfg["width"].as_u64(), cfg["height"].as_u64()) {
        args.push(w.to_string());
        args.push(h.to_string());
    }
    let mut child = Command::new(&helper).args(&args).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped()).kill_on_drop(true).spawn()?;
    let mut out = child.stdout.take().unwrap();
    // what to send, now and at every change, one line each
    let (mut ctl, mut want) = (child.stdin.take().unwrap(), hub.want.subscribe());
    let _control = Abort(Some(tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        loop {
            let w = *want.borrow_and_update();
            let line = format!("{} {}\n", if w.idle { "idle" } else { "full" }, if w.h264 { "h264" } else { "jpeg" });
            if ctl.write_all(line.as_bytes()).await.is_err() || want.changed().await.is_err() { return; }
        }
    })));
    let err = child.stderr.take().unwrap();
    // (a look at a sleeping console, every minute: nothing of it is news)
    let (l2, level) = (logs.clone(), if hub.idle() { "debug" } else { "info" });
    // its messages as they come (line by line, nothing kept): a chatty helper costs no memory
    tokio::spawn(async move {
        use tokio::io::AsyncBufReadExt;
        let mut lines = tokio::io::BufReader::new(err).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if !line.trim().is_empty() { l2.add_full("bench", line.chars().take(2000).collect::<String>(), None, level); }
        }
    });
    // stream2: [u8 kind][u32 len][data]; 1 = JPEG, 2 = H.264 Annex B access unit
    loop {
        let mut hdr = [0u8; 5];
        capture_exact(&mut out, &mut hdr).await?;
        let n = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
        if n > 64 * 1024 * 1024 { bail!("invalid capture packet length: {n}"); }
        let mut buf = vec![0u8; n];
        capture_exact(&mut out, &mut buf).await?;
        match hdr[0] {
            1 => hub.push(Bytes::from(buf)),
            2 => crate::h264::push(hub, Bytes::from(buf)),
            _ => {}
        }
    }
}

/// Cuts an Annex B stream (with AUD NALs from h264_metadata=aud=insert) into access units, each
/// byte scanned once. Without AUDs (an encoder that ignores the filter) the buffer is capped.
#[derive(Default)]
pub(crate) struct AuSplitter {
    buf: bytes::BytesMut,
    /// buf starts at an AUD
    aligned: bool,
    scanned: usize,
}

impl AuSplitter {
    fn next_aud(&self, from: usize) -> Option<usize> {
        let b = &self.buf;
        let mut i = from;
        while i + 4 < b.len() {
            if b[i + 3] > 1 { i += 4; continue; }
            if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 0 && b[i + 3] == 1 && b[i + 4] & 0x1F == 9 { return Some(i); }
            i += 1;
        }
        None
    }

    pub(crate) fn push(&mut self, data: &[u8], mut out: impl FnMut(Bytes)) {
        self.buf.extend_from_slice(data);
        loop {
            if !self.aligned {
                match self.next_aud(self.scanned) {
                    Some(p) => { let _ = self.buf.split_to(p); self.aligned = true; self.scanned = 5; }
                    None => {
                        let keep = self.buf.len().min(4);
                        let _ = self.buf.split_to(self.buf.len() - keep);
                        self.scanned = 0;
                        return;
                    }
                }
            }
            match self.next_aud(self.scanned.max(5)) {
                Some(p) => { out(self.buf.split_to(p).freeze()); self.scanned = 5; }
                None => {
                    self.scanned = self.buf.len().saturating_sub(4).max(5);
                    if self.buf.len() > SPLIT_LIMIT { *self = Self::default(); }
                    return;
                }
            }
        }
    }
}

/// One ffmpeg reads the device once (V4L2/DirectShow devices usually allow a single reader) and
/// writes MJPEG to stdout for the live view, screenshots and OCR, plus, when "h264_encoder" is set
/// (libx264, h264_vaapi, h264_nvenc, h264_qsv, h264_mf, h264_videotoolbox ...), H.264 with AUD
/// delimiters to a local socket for the hardware-decoded live view.
async fn run_ffmpeg(cfg: &Value, hub: &Arc<FrameHub>) -> Result<()> {
    // Windows: ask the card only for a size and frame rate it offers (internal cards such as an
    // Elgato 4K Pro often don't offer exactly what was asked for, and DirectShow then refuses).
    let mut cfg = cfg.clone();
    if cfg!(windows) && cfg["ffmpeg_input"].is_null() {
        if let Some(dev) = cfg["device"].as_str().filter(|d| !d.is_empty()) {
            let formats = dshow_formats(dev).await;
            let (w, h, f) = pick_format(&formats, cfg["width"].as_u64().unwrap_or(1920), cfg["height"].as_u64().unwrap_or(1080), cfg["fps"].as_u64().unwrap_or(60));
            cfg["width"] = w.into(); cfg["height"] = h.into(); cfg["fps_exact"] = f.into();
            // the card's own JPEG at this size: asked for by name and passed on as it comes
            // (decoding and encoding it again cost about a core per console at 1080p60)
            let mjpeg = formats.iter().any(|x| x["width"] == w && x["height"] == h && x["pixel"] == "mjpeg");
            cfg["_mjpeg"] = (mjpeg && cfg["_device_default"] != true && cfg["_raw"] != true).into();
            hub.mjpeg_passthrough.store(cfg["_mjpeg"] == true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let cfg = &cfg;
    let q = (31.0 - cfg["quality"].as_f64().unwrap_or(80.0) * 0.29).round().clamp(2.0, 31.0) as u32;
    let passthrough = cfg["ffmpeg_input"].is_null() && cfg["_raw"] != true
        && (cfg!(target_os = "linux") || (cfg!(windows) && cfg["_mjpeg"] == true));
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostdin".into()];
    args.extend(ffmpeg_input_args(cfg));
    args.push("-an".into());
    if passthrough { args.extend(["-c:v".into(), "copy".into()]); } else {
        // (several threads on one picture: by default ffmpeg gives each thread a picture of its own
        // and holds that many back, 50 ms at 60 fps on 20 cores)
        args.extend(["-q:v".into(), q.to_string(), "-thread_type".into(), "slice".into()]);
    }
    args.extend(["-f".into(), "mjpeg".into(), "pipe:1".into()]);
    let h264 = match cfg["h264_encoder"].as_str() {
        Some(enc) => {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
            let port = listener.local_addr()?.port();
            args.extend(["-map".into(), "0:v".into(), "-an".into(), "-c:v".into(), enc.to_string()]);
            if enc == "libx264" {
                args.extend(["-preset".into(), "ultrafast".into(), "-tune".into(), "zerolatency".into()]);
            }
            if enc.ends_with("_vaapi") {
                args.extend(["-vf".into(), "format=nv12,hwupload".into()]);
            } else {
                args.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            let fps = cfg["fps"].as_u64().unwrap_or(30);
            args.extend(["-g".into(), fps.to_string(), "-bf".into(), "0".into(), "-bsf:v".into(), "h264_metadata=aud=insert".into(),
                "-f".into(), "h264".into(), format!("tcp://127.0.0.1:{port}")]);
            let hub2 = hub.clone();
            Some(tokio::spawn(async move {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let mut split = AuSplitter::default();
                let mut chunk = vec![0u8; 1 << 16];
                while let Ok(n) = sock.read(&mut chunk).await {
                    if n == 0 { break; }
                    split.push(&chunk[..n], |au| crate::h264::push(&hub2, au));
                }
            }))
        }
        None => None,
    };
    let _h264 = Abort(h264);
    let mut child = quiet(ffmpeg()).args(&args).stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped()).kill_on_drop(true).spawn()
        .map_err(|_| anyhow!("video capture needs ffmpeg: {}", ffmpeg_hint()))?;
    let mut out = child.stdout.take().unwrap();
    // Keep reading ffmpeg's messages while it runs (a full pipe would stall it); keep the tail.
    let tail = Arc::new(Mutex::new(String::new()));
    let reader = child.stderr.take().map(|mut err| {
        let tail = tail.clone();
        tokio::spawn(async move {
            let mut b = [0u8; 4096];
            while let Ok(n) = err.read(&mut b).await {
                if n == 0 { break; }
                let mut t = tail.lock().unwrap();
                t.push_str(&String::from_utf8_lossy(&b[..n]));
                if t.len() > 4096 { let cut = t.len() - 2048; let cut = (cut..t.len()).find(|i| t.is_char_boundary(*i)).unwrap_or(0); t.drain(..cut); }
            }
        })
    });
    let _stderr = Abort(reader);
    let mut split = JpegSplitter::default();
    let mut chunk = vec![0u8; 1 << 16];
    loop {
        let n = capture_read(&mut out, &mut chunk, Duration::from_secs(10)).await?;
        if n == 0 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            // (collected here: a program nobody waits for stays in the process list as a dead entry)
            let _ = tokio::time::timeout(Duration::from_secs(2), child.kill()).await;
            let e = crate::logs::mask_urls(&tail.lock().unwrap()).into_owned();
            // Only a refused format switches to the card's default; "in use" (OBS) or an unplugged
            // card is not the format's fault.
            if cfg!(windows) && (e.contains("Could not set video options") || e.contains("Could not find output pin")) {
                bail!("{REFUSED}the capture card refused {}x{} at {} fps; trying its own default next: {}", cfg["width"], cfg["height"], cfg["fps_exact"].as_str().unwrap_or(""), e.trim());
            }
            bail!("ffmpeg exited: {}", e.trim());
        }
        split.push(&chunk[..n], |f| hub.push(f));
    }
}

/// Run the configured source forever, restarting with backoff. `cfg` is re-read on each start.
/// `save`: keeps a capture card picked automatically (the console's settings).
/// Capture cards other consoles use: an automatic pick never takes one of them.
pub type Taken = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

pub async fn supervise(cfg: Arc<Mutex<Value>>, hub: Arc<FrameHub>, logs: LogHub, save: Option<Arc<dyn Fn() + Send + Sync>>, taken: Option<Taken>) {
    let mut delay = Duration::from_secs(1);
    let mut h264_failures = 0u32;
    // the last problem said: a card that is gone for good is an error once, then a detail
    let mut said = String::new();
    // a resting console was just looked at: its card rests until the next look
    let mut looked = false;
    loop {
        let c = cfg.lock().unwrap().clone();
        let name = backend_name(&c);
        *hub.source.lock().unwrap() = Some(name.to_string());
        if name == "none" {
            *hub.error.lock().unwrap() = Some("video disabled".into());
            return;
        }
        // No card chosen yet (a first start, or settings from another computer): pick the most
        // likely capture card, and keep it (the sound pairs with it, the page shows it).
        // (macOS too: left to the helper, a console without a card showed whichever card came
        // first, another console's included)
        if (name == "avf" || (name == "ffmpeg" && !cfg!(target_os = "macos"))) && c["ffmpeg_input"].is_null() && c["device"].as_str().unwrap_or("").is_empty() {
            if name == "ffmpeg" && !ffmpeg().is_file() && !crate::ocr::which("ffmpeg") {
                *hub.error.lock().unwrap() = Some(format!("video capture needs ffmpeg: {}", ffmpeg_hint()));
                logs.error("bench", format!("video: ffmpeg is missing: {}", ffmpeg_hint()));
                tokio::time::sleep(Duration::from_secs(15)).await;
                continue;
            }
            // never a card another console already shows (one console picks at a time: two
            // starting together would not see each other's pick and take the same card)
            static PICKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
            let _one = PICKING.lock().await;
            let mut found = list_devices().await;
            if let (Some(taken), Some(list)) = (&taken, found.as_array_mut()) {
                let used = taken();
                list.retain(|d| !d["id"].as_str().is_some_and(|id| used.iter().any(|u| u == id)));
            }
            match pick_capture_card(&found) {
                Some(d) => {
                    logs.add("bench", format!("video: no capture card was chosen; using {d}"));
                    cfg.lock().unwrap()["device"] = d.clone().into();
                    if let Some(save) = &save { save(); }
                    continue;
                }
                None => {
                    *hub.error.lock().unwrap() = Some("no capture card found".into());
                    let text = "video: no capture card found. Connect one (and close OBS or other apps using it), then pick it under Picture & sound";
                    if said != text { logs.error("bench", text); said = text.into(); } else { logs.debug("bench", text); }
                    drop(_one);        // (others may look while this one waits)
                    tokio::time::sleep(Duration::from_secs(15)).await;
                    continue;
                }
            }
        }
        // Linux: remember the card's name, and find it again by it in another USB port.
        if cfg!(target_os = "linux") && name == "ffmpeg" && c["ffmpeg_input"].is_null() {
            let (dev, root) = (c["device"].as_str().unwrap_or(""), std::path::Path::new("/"));
            let changed = if std::path::Path::new(dev).exists() {
                v4l_name(root, dev).filter(|n| c["device_name"] != n.as_str()).map(|n| ("device_name", n))
            } else {
                let used = taken.as_ref().map(|t| t()).unwrap_or_default();
                moved_card(c["device_name"].as_str().unwrap_or(""), &list_devices().await, &used, |u| std::path::Path::new(u).exists())
                    .inspect(|to| logs.add("bench", format!("video: the capture card is in another USB port now: using {to}"))).map(|to| ("device", to))
            };
            if let Some((key, value)) = changed {
                // (unless it was set to another card while this looked)
                { let mut g = cfg.lock().unwrap(); if g["device"] != c["device"] { continue; } g[key] = value.into(); }
                if let Some(save) = &save { save(); }
                continue;
            }
        }
        let start = format!("video ({name}): {} {}x{}@{} q{}", c["device"].as_str().unwrap_or("default"), c["width"], c["height"], c["fps"], c["quality"]);
        // (a console asleep for long, nobody watching: its card stays closed until the next look)
        let resting = name == "avf" && hub.resting();
        if resting && std::mem::replace(&mut looked, false) { hub.rest_until_next_look().await; continue; }
        // (a card unplugged for a day is tried 5000 times: after the first failure said once in 10 minutes)
        let quiet = !said.is_empty() && logs.throttled(&format!("video-retry {start}"), 600.0);
        if resting {} else if said.is_empty() { logs.add("bench", start); } else if !quiet { logs.debug("bench", start); }
        let started = Instant::now();
        // A hardware H.264 encoder this computer lacks (nvenc without an NVIDIA card) stops the
        // one ffmpeg that also makes the picture: after quick failures, go on without it.
        let mut c = c;
        if h264_failures >= 3 && !c["h264_encoder"].is_null() {
            logs.warn("bench", format!("video: the H.264 encoder {} doesn't work here: continuing without it (the live view uses MJPEG)", c["h264_encoder"]));
            c["h264_encoder"] = Value::Null;
        }
        let before = hub.seq();
        *hub.opened.lock().unwrap() = Some(started);
        let r = if name == "avf" {
            tokio::select! {
                r = run_avf(&c, &hub, &logs) => r,
                () = hub.looked() => { looked = true; said.clear(); delay = Duration::from_secs(1); continue; }
            }
        } else { run_ffmpeg(&c, &hub).await };
        // (it ran for a while: whatever failed before that is history)
        let ran = started.elapsed() > Duration::from_secs(30);
        if ran { said.clear(); h264_failures = 0; }
        if let Err(e) = r {
            if refused(&e.to_string()) { cfg.lock().unwrap()["_device_default"] = true.into(); }
            // Linux asks the card for MJPEG and passes it on untouched. A card that only gives
            // raw frames fails that at once, every time: try the other way next (and back, if
            // that fails too: the card may simply be busy or unplugged).
            // (once per settings: a card that fails both ways is busy or unplugged, and goes back
            // to MJPEG for good. Not while a hardware H.264 encoder is the likelier reason, and
            // not for errors that name another cause.)
            let text = e.to_string().to_lowercase();
            let other_cause = ["busy", "no such file", "no such device", "permission denied"].iter().any(|w| text.contains(w));
            // (Windows: only a card whose MJPEG was passed on, or one already tried raw)
            let win = cfg!(windows) && (hub.mjpeg_passthrough.load(std::sync::atomic::Ordering::Relaxed) || c["_raw"] == true);
            if (cfg!(target_os = "linux") || win) && name == "ffmpeg" && c["ffmpeg_input"].is_null() && c["h264_encoder"].is_null()
                && started.elapsed() < Duration::from_secs(8) && !other_cause {
                let mut g = cfg.lock().unwrap();
                if g["_raw"] == true { g["_raw"] = false.into(); g["_raw_tried"] = true.into(); }
                else if g["_raw_tried"] != true {
                    g["_raw"] = true.into();
                    logs.add("bench", "video: no MJPEG picture from this card; trying its raw output next");
                }
            }
            *hub.error.lock().unwrap() = Some(e.to_string());
            let text = format!("video ({name}): {e}");
            // Pictures came until now: the card stopped sending, or this computer was stopped for a
            // while. Started again at once, and no fault to report (a sleeping console's card does
            // this by itself). If it doesn't come back, the next failure says so.
            if ran && hub.seq() > before {
                let again = format!("video: the capture card stopped sending ({e}); starting it again");
                if hub.idle() || logs.throttled("video-again", 600.0) { logs.debug("bench", again); } else { logs.add("bench", again); }
            }
            else if hub.idle() { logs.debug("bench", format!("{text}; retrying in {}s", delay.as_secs())); }
            else if said != text { logs.error("bench", format!("{text}; retrying in {}s", delay.as_secs())); said = text; }
            else if !quiet { logs.debug("bench", format!("{text}; retrying in {}s", delay.as_secs())); }
            if !c["h264_encoder"].is_null() && started.elapsed() < Duration::from_secs(10) { h264_failures += 1; }
        }
        // (a capture that ran for a while: whatever failed before is history, both ways may be tried again)
        if ran { if let Some(o) = cfg.lock().unwrap().as_object_mut() { o.remove("_raw_tried"); } }
        if ran { delay = Duration::from_secs(1); }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(15));
    }
}

// ------------------------------------------------------------------ Linux: names that stay

/// /dev/video4 -> /dev/v4l/by-path/pci-...-usb-0:5:1.0-video-index0: the USB port a card is in.
/// The number is handed out in the order cards were found and can be another card's after a
/// restart or a replug. (by-id is no help: two cards of one model share it.) As it is when there
/// is no such name (virtual cameras, other systems).
pub fn stable_device(root: &std::path::Path, dev: &str) -> String {
    if !cfg!(target_os = "linux") || !dev.starts_with("/dev/video") { return dev.to_string(); }
    let node = dev.trim_start_matches("/dev/");
    let mut names: Vec<String> = std::fs::read_dir(root.join("dev/v4l/by-path")).into_iter().flatten().flatten()
        .filter(|e| std::fs::read_link(e.path()).is_ok_and(|t| t.file_name().is_some_and(|f| f == node)))
        .filter_map(|e| e.file_name().into_string().ok())
        // (newer systems add the same port once more as "usbv2-" or "usbv3-", by its speed)
        .filter(|n| !n.contains("-usbv")).collect();
    names.sort();
    names.first().map_or_else(|| dev.to_string(), |n| format!("/dev/v4l/by-path/{n}"))
}

/// The node behind a device name: "video4".
fn video_node(root: &std::path::Path, dev: &str) -> Option<String> {
    let p = root.join(dev.trim_start_matches('/'));
    let real = std::fs::read_link(&p).unwrap_or(p);
    real.file_name().map(|f| f.to_string_lossy().into_owned()).filter(|f| f.starts_with("video"))
}

/// The card's name as the kernel has it, without saying it twice ("UGREEN 15389: UGREEN 15389").
fn v4l_name(root: &std::path::Path, dev: &str) -> Option<String> {
    let n = std::fs::read_to_string(root.join("sys/class/video4linux").join(video_node(root, dev)?).join("name")).ok()?;
    let n = n.trim();
    let once = n.split_once(": ").filter(|(a, b)| a == b).map_or(n, |(a, _)| a);
    (!once.is_empty()).then(|| once.to_string())
}

/// A card that is not where it was: the one free card with its name, now in another USB port.
/// None when that could be a guess (two such cards, or another console's is missing as well).
fn moved_card(name: &str, devices: &Value, used: &[String], connected: impl Fn(&str) -> bool) -> Option<String> {
    if name.is_empty() || used.iter().any(|u| !connected(u)) { return None; }
    let mut same = devices.as_array()?.iter().filter(|d| d["kind"] == "video" && d["name"] == name)
        .filter_map(|d| d["id"].as_str()).filter(|id| !used.iter().any(|u| u == id));
    let one = same.next()?;
    same.next().is_none().then(|| one.to_string())
}

// ------------------------------------------------------------------ Windows (DirectShow) and Linux devices

/// `ffmpeg -list_devices true -f dshow -i dummy`: (video names, audio names). Handles both the
/// current `"Name" (video)` lines and older ffmpeg's "DirectShow video devices" sections.
pub fn parse_dshow_devices(text: &str) -> (Vec<String>, Vec<String>) {
    let (v, a) = dshow_entries(text);
    (v.into_iter().map(|d| d.id).collect(), a.into_iter().map(|d| d.id).collect())
}

/// One DirectShow device as ffmpeg lists it: `id` is what `video=`/`audio=` takes, `name` what
/// people read. Usually both are its name; two identical cards share a name, so each then gets
/// its "Alternative name" (the device path, unique) as id and a number in its name.
#[derive(Clone, Debug, PartialEq)]
pub struct DshowDevice { pub id: String, pub name: String }

pub fn dshow_entries(text: &str) -> (Vec<DshowDevice>, Vec<DshowDevice>) {
    // (name, alternative name, kinds) in the order listed
    let mut raw: Vec<(String, Option<String>, Vec<String>)> = vec![];
    let mut section = "";
    for line in text.lines() {
        let l = line.split_once(']').map_or(line, |(_, r)| r).trim();
        if l.starts_with("DirectShow video devices") { section = "video"; continue; }
        if l.starts_with("DirectShow audio devices") { section = "audio"; continue; }
        if let Some(alt) = l.strip_prefix("Alternative name") {
            let alt = alt.trim().trim_matches('"').to_string();
            if let Some(last) = raw.last_mut() { if last.1.is_none() && !alt.is_empty() { last.1 = Some(alt); } }
            continue;
        }
        if !l.starts_with('"') { continue; }
        let Some(end) = l[1..].find('"') else { continue };
        let name = l[1..1 + end].to_string();
        // "(video)", "(audio)", "(video, audio)" (one device with both pins), "(none)"; older
        // ffmpeg: no parentheses, the section says which.
        let rest = l[1 + end + 1..].trim();
        let kinds: Vec<String> = match rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            Some(list) => list.split(',').map(|k| k.trim().to_string()).collect(),
            None => vec![section.to_string()],
        };
        raw.push((name, None, kinds));
    }
    let of = |kind: &str| -> Vec<DshowDevice> {
        let list: Vec<&(String, Option<String>, Vec<String>)> = raw.iter().filter(|d| d.2.iter().any(|k| k == kind)).collect();
        let mut out: Vec<DshowDevice> = vec![];
        for (i, d) in list.iter().enumerate() {
            let twins = list.iter().filter(|x| x.0 == d.0).count();
            let nth = list[..i].iter().filter(|x| x.0 == d.0).count() + 1;
            // ffmpeg can't open a name with a colon, nor tell twins apart by name: their path then
            let by_path = twins > 1 || d.0.contains(':');
            match (&d.1, by_path) {
                (Some(alt), true) => out.push(DshowDevice { id: alt.clone(), name: if twins > 1 { format!("{} ({nth})", d.0) } else { d.0.clone() } }),
                // (no path known: one entry per name, as before)
                _ if out.iter().any(|o| o.id == d.0) => {}
                _ => out.push(DshowDevice { id: d.0.clone(), name: d.0.clone() }),
            }
        }
        out
    };
    (of("video"), of("audio"))
}

/// `ffmpeg -f dshow -list_options true -i video=NAME`: one entry per size with its best frame rate.
pub fn parse_dshow_options(text: &str) -> Vec<Value> {
    // per size: (width, height, min fps, max fps, pixel format)
    let mut best: Vec<(u64, u64, f64, f64, String)> = vec![];
    for line in text.lines() {
        let l = line.split_once(']').map_or(line, |(_, r)| r).trim();
        let pixel = l.split_whitespace().next().unwrap_or("").replace("pixel_format=", "").replace("vcodec=", "");
        // "... min s=1280x720 fps=5 max s=1920x1080 fps=60"
        let mut found: Vec<(u64, u64, f64)> = vec![];
        let mut it = l.split_whitespace().peekable();
        while let Some(tok) = it.next() {
            let Some(size) = tok.strip_prefix("s=") else { continue };
            let Some(fps) = it.peek().and_then(|f| f.strip_prefix("fps=")).and_then(|f| f.parse::<f64>().ok()) else { continue };
            let Some((w, h)) = size.split_once('x').and_then(|(w, h)| Some((w.parse::<u64>().ok()?, h.parse::<u64>().ok()?))) else { continue };
            found.push((w, h, fps));
        }
        // the line's min and max: one size (most cards) with a range of rates, or two sizes
        let lo = found.iter().map(|f| f.2).fold(f64::INFINITY, f64::min);
        for &(w, h, fps) in &found {
            let min = if found.iter().all(|f| f.0 == w && f.1 == h) { lo } else { fps };
            match best.iter_mut().find(|b| b.0 == w && b.1 == h) {
                Some(b) => {
                    // (at the same rate the card's own MJPEG: passed on untouched, no work here)
                    if fps > b.3 || (fps == b.3 && pixel == "mjpeg" && b.4 != "mjpeg") { b.3 = fps; b.4 = pixel.clone(); }
                    if min < b.2 { b.2 = min; }
                }
                None => best.push((w, h, min, fps, pixel.clone())),
            }
        }
    }
    best.sort_by_key(|b| std::cmp::Reverse(b.0 * b.1));
    best.into_iter().map(|(w, h, lo, hi, p)| json!({"width": w, "height": h, "min_fps": lo, "max_fps": hi, "pixel": p})).collect()
}

/// The size and frame rate to ask a card for: what was asked if the card offers it, otherwise
/// 1920×1080 if offered, otherwise the largest size. The rate is the asked one when the card's
/// range allows it, else the card's own nearest rate exactly ("59.9402"): DirectShow refuses a
/// rate outside a format's range.
/// The device most likely to be the console's capture card: never a virtual camera; a name that
/// sounds like a capture card first; otherwise the first one.
pub fn pick_capture_card(devices: &Value) -> Option<String> {
    let virt = ["virtual", "obs ", "snap camera", "nvidia broadcast", "camo", "droidcam", "iriun", "xsplit", "manycam"];
    let capture = ["capture", "hdmi", "elgato", "cam link", "avermedia", "live gamer", "macrosilicon", "ugreen", "usb video", "magewell", "game"];
    let list: Vec<(String, String)> = devices.as_array().into_iter().flatten()
        .filter(|d| d["kind"] == "video")
        .filter_map(|d| Some((d["id"].as_str()?.to_string(), d["name"].as_str().unwrap_or("").to_lowercase())))
        .filter(|(_, n)| !virt.iter().any(|w| n.contains(w)))
        .collect();
    // (a card with an unusual name is still taken, but never this computer's own camera)
    let webcam = ["facetime", "webcam", "web cam", "integrated", "built-in", "iphone", "ipad", "continuity", "isight", "ir camera", "front camera", "rear camera"];
    list.iter().find(|(_, n)| capture.iter().any(|w| n.contains(w)))
        .or(list.iter().find(|(_, n)| !webcam.iter().any(|w| n.contains(w)) && !n.ends_with("camera")))
        .map(|(id, _)| id.clone())
}

pub fn pick_format(formats: &[Value], width: u64, height: u64, fps: u64) -> (u64, u64, String) {
    let has = |w: u64, h: u64| formats.iter().find(|f| f["width"] == w && f["height"] == h);
    let f = has(width, height).or_else(|| has(1920, 1080)).or_else(|| formats.first());
    match f {
        Some(f) => {
            let hi = f["max_fps"].as_f64().unwrap_or(fps as f64);
            let lo = f["min_fps"].as_f64().unwrap_or(hi);
            let want = fps as f64;
            let rate = if want > hi + 0.01 { hi } else if want < lo - 0.01 { lo } else { want };
            let rate = if (rate - rate.round()).abs() < 0.001 { format!("{}", rate.round() as u64) } else { format!("{rate}") };
            (f["width"].as_u64().unwrap_or(width), f["height"].as_u64().unwrap_or(height), rate)
        }
        None => (width, height, fps.to_string()),
    }
}

async fn ffmpeg_text(args: &[&str], limit: Duration) -> String {
    let mut c = quiet(ffmpeg());
    c.args(args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    match tokio::time::timeout(limit, c.output()).await {
        Ok(Ok(o)) => format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
        _ => String::new(),
    }
}

/// DirectShow devices (video, audio) with their ids: quick, bounded.
pub async fn dshow_devices_entries() -> (Vec<DshowDevice>, Vec<DshowDevice>) {
    dshow_entries(&ffmpeg_text(&["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"], Duration::from_secs(5)).await)
}

/// DirectShow device names only (video, audio): quick, bounded.
pub async fn dshow_devices_names() -> (Vec<String>, Vec<String>) {
    parse_dshow_devices(&ffmpeg_text(&["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"], Duration::from_secs(5)).await)
}

/// DirectShow capture and sound devices, each video device with the sizes it offers.
pub async fn dshow_devices() -> (Vec<Value>, Vec<DshowDevice>) {
    let (video, audio) = dshow_entries(&ffmpeg_text(&["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"], Duration::from_secs(5)).await);
    // All cards at once: the Video panel waits at most 8 s for the whole list.
    let out = futures::future::join_all(video.into_iter().map(|d| async move {
        let formats = dshow_formats(&d.id).await;
        json!({"id": d.id, "name": d.name, "kind": "video", "formats": formats})
    })).await;
    (out, audio)
}

/// Windows: the sound device that belongs to this capture card. By name (a card's sound usually
/// carries its name); for twin cards, the one in the same place among the twins (the first card's
/// sound with the first card: DirectShow lists both in the order Windows found the devices).
pub fn dshow_pair(video_id: &str, video: &[DshowDevice], audio: &[DshowDevice]) -> Option<String> {
    let v = video.iter().find(|d| d.id == video_id)?;
    let base = |n: &str| n.rsplit_once(" (").filter(|(_, r)| r.trim_end_matches(')').parse::<u32>().is_ok()).map_or(n, |(b, _)| b).to_string();
    let vname = base(&v.name);
    let twins: Vec<&DshowDevice> = video.iter().filter(|d| base(&d.name) == vname).collect();
    let nth = twins.iter().position(|d| d.id == video_id).unwrap_or(0);
    let names: Vec<String> = audio.iter().map(|a| a.name.clone()).collect();
    let matched = pair_name_all(&vname, &names);
    let pick = if twins.len() > 1 && matched.len() == twins.len() { matched.get(nth) } else { matched.first() };
    pick.and_then(|n| audio.iter().find(|a| &a.name == n)).map(|a| a.id.clone())
}

/// Every sound device name that matches a capture card's name, in the order listed.
fn pair_name_all(video: &str, audio: &[String]) -> Vec<String> {
    let v = video.to_lowercase();
    if v.is_empty() { return vec![]; }
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(str::to_string).collect::<std::collections::HashSet<_>>();
    let vw = words(video);
    let direct: Vec<String> = audio.iter().filter(|a| { let a = a.to_lowercase(); a == v || a.contains(&v) || v.contains(&a) }).cloned().collect();
    if !direct.is_empty() { return direct; }
    audio.iter().filter(|a| vw.intersection(&words(a)).count() >= 2).cloned().collect()
}

pub async fn dshow_formats(name: &str) -> Vec<Value> {
    parse_dshow_options(&ffmpeg_text(&["-hide_banner", "-f", "dshow", "-list_options", "true", "-i", &format!("video={name}")], Duration::from_secs(3)).await)
}

/// `ffmpeg -f v4l2 -list_formats all`: sizes listed after the format names.
pub fn parse_v4l2_formats(text: &str) -> Vec<Value> {
    let mut sizes: Vec<(u64, u64)> = vec![];
    for line in text.lines().filter(|l| l.contains("Compressed") || l.contains("Raw")) {
        for tok in line.rsplit(':').next().unwrap_or("").split_whitespace() {
            if let Some((w, h)) = tok.split_once('x').and_then(|(w, h)| Some((w.parse::<u64>().ok()?, h.parse::<u64>().ok()?))) {
                if !sizes.contains(&(w, h)) { sizes.push((w, h)); }
            }
        }
    }
    sizes.sort_by_key(|s| std::cmp::Reverse(s.0 * s.1));
    // V4L2 doesn't say the frame rate here: offer up to 60.
    sizes.into_iter().map(|(w, h)| json!({"width": w, "height": h, "max_fps": 60.0})).collect()
}

/// When a card refuses the size and frame rate (ffmpeg: "Could not set video options"), the next
/// start lets it use its own default, as OBS does. Cleared when video settings change.
/// Marks the error for a card that refused the asked format (supervise then asks for its default).
const REFUSED: &str = "";
fn refused(e: &str) -> bool { e.contains("the capture card refused") }

/// Capture devices and their formats (macOS helper; best effort elsewhere).
pub async fn list_devices() -> Value {
    if has_helper() {
        if let Ok(h) = build_helper().await {
            if let Ok(out) = Command::new(h).arg("formats").output().await {
                if let Ok(mut devs) = serde_json::from_slice::<Value>(&out.stdout) {
                    for d in devs.as_array_mut().into_iter().flatten() {
                        // (the helper lists only cameras here: say so, as the other platforms do;
                        // without it Settings listed no cards and automatic picks found none)
                        if d.get("kind").is_none() { d["kind"] = "video".into(); }
                        // keep one entry per size: best fps, prefer 420v
                        let mut best: Vec<Value> = vec![];
                        for f in d["formats"].as_array().cloned().unwrap_or_default() {
                            match best.iter_mut().find(|b| b["width"] == f["width"] && b["height"] == f["height"]) {
                                Some(b) if f["max_fps"].as_f64() > b["max_fps"].as_f64()
                                    || (f["max_fps"] == b["max_fps"] && f["pixel"] == "420v") => *b = f,
                                Some(_) => {}
                                None => best.push(f),
                            }
                        }
                        best.sort_by(|a, b| {
                            let pa = a["width"].as_f64().unwrap_or(0.0) * a["height"].as_f64().unwrap_or(0.0);
                            let pb = b["width"].as_f64().unwrap_or(0.0) * b["height"].as_f64().unwrap_or(0.0);
                            pb.partial_cmp(&pa).unwrap()
                        });
                        d["formats"] = Value::Array(best);
                    }
                    return devs;
                }
            }
        }
        return json!([]);
    }
    if cfg!(windows) {
        let (mut video, audio) = dshow_devices().await;
        video.extend(audio.into_iter().map(|a| json!({"id": a.id, "name": a.name, "kind": "audio", "formats": []})));
        return Value::Array(video);
    }
    // Linux: every /dev/videoN that offers capture sizes, with the card's name.
    let mut out = vec![];
    let mut nodes: Vec<String> = std::fs::read_dir("/dev").into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with("video")).map(|n| format!("/dev/{n}")).collect();
    // by number: /dev/video2 before /dev/video10
    nodes.sort_by_key(|n| n.trim_start_matches("/dev/video").parse::<u32>().unwrap_or(u32::MAX));
    let found = futures::future::join_all(nodes.into_iter().map(|dev| async move {
        let base = dev.trim_start_matches("/dev/").to_string();
        let root = std::path::Path::new("/");
        let name = v4l_name(root, &dev).unwrap_or(base);
        let formats = parse_v4l2_formats(&ffmpeg_text(&["-hide_banner", "-f", "v4l2", "-list_formats", "all", "-i", &dev], Duration::from_secs(3)).await);
        (!formats.is_empty()).then(|| json!({"id": stable_device(root, &dev), "node": dev, "name": name, "kind": "video", "formats": formats}))
    })).await;
    out.extend(found.into_iter().flatten());
    // the sound side of capture cards (and other recording devices): picked under Picture & sound,
    // or paired with the card by itself (the same USB device)
    out.extend(alsa_captures(std::path::Path::new("/")).into_iter().map(|a| json!({"id": a.id, "name": a.name, "kind": "audio", "formats": []})));
    Value::Array(out)
}

/// A sound recording device on Linux: its ffmpeg ALSA name, its name for people, and the USB
/// device it belongs to (if any).
pub struct AlsaCapture { pub id: String, pub name: String, pub usb: Option<std::path::PathBuf> }

/// Every ALSA card that can record (`root`: "/", or a test's fake tree).
pub fn alsa_captures(root: &std::path::Path) -> Vec<AlsaCapture> {
    let cards = std::fs::read_to_string(root.join("proc/asound/cards")).unwrap_or_default();
    let mut out = vec![];
    for e in std::fs::read_dir(root.join("proc/asound")).into_iter().flatten().flatten() {
        let dir = e.file_name().to_string_lossy().into_owned();
        let Some(n) = dir.strip_prefix("card").and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Ok(card_id) = std::fs::read_to_string(e.path().join("id")).map(|s| s.trim().to_string()) else { continue };
        // " 1 [Capture        ]: USB-Audio - UGREEN 25854" -> "UGREEN 25854"
        let name = cards.lines().find(|l| l.trim_start().starts_with(&format!("{n} ["))).and_then(|l| l.split_once(" - "))
            .map(|(_, n)| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| card_id.clone());
        let usb = usb_device(&root.join(format!("sys/class/sound/card{n}/device")));
        let mut devs: Vec<u32> = std::fs::read_dir(e.path()).into_iter().flatten().flatten()
            .filter_map(|p| { let f = p.file_name().to_string_lossy().into_owned(); f.strip_prefix("pcm")?.strip_suffix('c')?.parse().ok() })
            .collect();
        devs.sort();
        for d in devs {
            let id = format!("hw:CARD={card_id},DEV={d}");
            let name = if d == 0 { name.clone() } else { format!("{name} ({d})") };
            out.push(AlsaCapture { id, name, usb: usb.clone() });
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The USB device a sysfs device link belongs to (".../1-2/1-2:1.0" -> ".../1-2"): a capture card's
/// picture and sound are two interfaces of one USB device.
fn usb_device(link: &std::path::Path) -> Option<std::path::PathBuf> {
    let real = std::fs::canonicalize(link).ok()?;
    let iface = real.file_name()?.to_string_lossy().into_owned();
    if iface.contains(':') { real.parent().map(std::path::Path::to_path_buf) } else { Some(real) }
}

/// The sound device that is part of the same USB device as this capture card (Linux).
pub fn alsa_pair(root: &std::path::Path, video_dev: &str) -> Option<String> {
    let base = video_node(root, video_dev)?;
    let usb = usb_device(&root.join(format!("sys/class/video4linux/{base}/device")))?;
    alsa_captures(root).into_iter().find(|a| a.usb.as_deref() == Some(usb.as_path())).map(|a| a.id)
}

#[cfg(test)]
mod alsa_tests {
    #[cfg(unix)]
    #[test]
    fn linux_sound_devices_are_listed_and_paired_with_their_card() {
        let root = std::env::temp_dir().join(format!("ns2bench-alsa-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |p: &str| std::fs::create_dir_all(root.join(p)).unwrap();
        let put = |p: &str, t: &str| std::fs::write(root.join(p), t).unwrap();
        // two USB capture cards (picture: interface :1.0, sound: :1.2) and the laptop's own sound
        for (bus, card, video) in [("1-2", 1, 0), ("1-3", 2, 2)] {
            mk(&format!("devices/usb1/{bus}/{bus}:1.0")); mk(&format!("devices/usb1/{bus}/{bus}:1.2"));
            mk(&format!("proc/asound/card{card}/pcm0c")); put(&format!("proc/asound/card{card}/id"), &format!("Capture{card}\n"));
            mk("sys/class/sound"); mk("sys/class/video4linux");
            mk(&format!("sys/class/sound/card{card}")); mk(&format!("sys/class/video4linux/video{video}"));
            std::os::unix::fs::symlink(root.join(format!("devices/usb1/{bus}/{bus}:1.2")), root.join(format!("sys/class/sound/card{card}/device"))).unwrap();
            std::os::unix::fs::symlink(root.join(format!("devices/usb1/{bus}/{bus}:1.0")), root.join(format!("sys/class/video4linux/video{video}/device"))).unwrap();
        }
        mk("proc/asound/card0/pcm0c"); mk("proc/asound/card0/pcm0p"); put("proc/asound/card0/id", "PCH\n");
        put("proc/asound/cards", " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0x1\n 1 [Capture1       ]: USB-Audio - UGREEN 25854\n 2 [Capture2       ]: USB-Audio - UGREEN 25854\n");
        let all = super::alsa_captures(&root);
        assert_eq!(all.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect::<Vec<_>>(),
            [("hw:CARD=Capture1,DEV=0", "UGREEN 25854"), ("hw:CARD=Capture2,DEV=0", "UGREEN 25854"), ("hw:CARD=PCH,DEV=0", "HDA Intel PCH")]);
        // two identical cards: each picture with its own sound
        assert_eq!(super::alsa_pair(&root, "/dev/video0").as_deref(), Some("hw:CARD=Capture1,DEV=0"));
        assert_eq!(super::alsa_pair(&root, "/dev/video2").as_deref(), Some("hw:CARD=Capture2,DEV=0"));
        assert_eq!(super::alsa_pair(&root, "/dev/video9"), None);
        // by their USB ports, which stay when the numbers change
        if cfg!(target_os = "linux") {
            mk("dev/v4l/by-path");
            for (link, node) in [("pci-0-usb-0:2:1.0-video-index0", 0), ("pci-0-usbv3-0:2:1.0-video-index0", 0), ("pci-0-usb-0:3:1.0-video-index0", 2)] {
                std::os::unix::fs::symlink(format!("../../video{node}"), root.join("dev/v4l/by-path").join(link)).unwrap();
            }
            put("sys/class/video4linux/video2/name", "UGREEN 15389: UGREEN 15389\n");
            let port = super::stable_device(&root, "/dev/video2");
            assert_eq!(port, "/dev/v4l/by-path/pci-0-usb-0:3:1.0-video-index0");
            assert_eq!(super::stable_device(&root, "/dev/video0"), "/dev/v4l/by-path/pci-0-usb-0:2:1.0-video-index0");
            assert_eq!(super::stable_device(&root, "/dev/video60"), "/dev/video60", "a virtual camera has no port");
            assert_eq!(super::alsa_pair(&root, &port).as_deref(), Some("hw:CARD=Capture2,DEV=0"));
            assert_eq!(super::v4l_name(&root, &port).as_deref(), Some("UGREEN 15389"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_card_in_another_port_is_found_again_only_when_it_is_no_guess() {
        let d = |id: &str, name: &str| serde_json::json!({"id": id, "name": name, "kind": "video"});
        let used = vec!["port-2".to_string()];
        let one = serde_json::json!([d("cam", "Webcam"), d("port-2", "UGREEN"), d("port-3", "UGREEN")]);
        assert_eq!(super::moved_card("UGREEN", &one, &used, |_| true).as_deref(), Some("port-3"));
        assert_eq!(super::moved_card("UGREEN", &one, &used, |_| false), None, "the other console's card is missing too");
        assert_eq!(super::moved_card("UGREEN", &one, &[], |_| true), None, "two cards it could be");
        assert_eq!(super::moved_card("Elgato", &one, &used, |_| true), None);
        assert_eq!(super::moved_card("", &one, &used, |_| true), None);
    }

    #[test]
    fn standby_thins_pictures_and_h264_goes_on_from_a_keyframe() {
        use super::{Bytes, FrameHub};
        let hub = FrameHub::new();
        let mut aus = hub.h264.subscribe();
        hub.push(Bytes::from_static(b"1"));
        hub.push(Bytes::from_static(b"2"));
        assert_eq!(hub.latest().unwrap().seq, 2);
        assert!(hub.set_idle(true) && !hub.set_idle(true));
        for _ in 0..10 { hub.push(Bytes::from_static(b"x")); }
        assert_eq!(hub.latest().unwrap().seq, 2, "too soon after the last one");
        std::thread::sleep(super::IDLE_GAP);
        hub.push(Bytes::from_static(b"3"));
        assert_eq!(hub.latest().unwrap().seq, 3, "two a second still come");
        hub.push_h264(Bytes::from_static(b"idle key"), true);
        hub.set_idle(false);
        hub.push_h264(Bytes::from_static(b"delta"), false);
        hub.push_h264(Bytes::from_static(b"key"), true);
        hub.push_h264(Bytes::from_static(b"delta 2"), false);
        assert_eq!((&aus.try_recv().unwrap()[..], &aus.try_recv().unwrap()[..]), (&b"key"[..], &b"delta 2"[..]));
        // encoded only while someone watches
        let (a, b) = (hub.watch_h264(), hub.watch_h264());
        drop(a);
        assert!(hub.want.borrow().h264);
        drop(b);
        assert!(!hub.want.borrow().h264);
    }

    /// A long asleep console's card rests only while nobody looks, and opens for whoever does.
    #[tokio::test]
    async fn a_card_rests_only_while_nobody_looks() {
        use std::time::Duration;
        let hub = super::FrameHub::new();
        assert!(hub.set_rest(true) && hub.resting());
        // someone opens the page: open at once, and it stays open while they watch
        let page = hub.watch();
        assert!(!hub.resting());
        hub.set_rest(true);
        assert!(!hub.resting(), "watched");
        drop(page);
        hub.set_rest(true);
        assert!(hub.resting());
        // an agent asks for a picture: it gets the next one, not the old one
        hub.push(bytes::Bytes::from_static(b"old"));
        let h2 = hub.clone();
        let card = tokio::spawn(async move {
            h2.rest_until_next_look().await;          // (ends right away: wanted again)
            tokio::time::sleep(Duration::from_millis(50)).await;
            h2.push(bytes::Bytes::from_static(b"new"));
        });
        tokio::task::yield_now().await;
        hub.fresh(Duration::from_secs(5)).await;
        assert_eq!(&hub.latest().unwrap().jpeg[..], b"new");
        card.await.unwrap();
        hub.set_rest(true);
        assert!(!hub.resting(), "it may ask again in a moment");
    }

    #[tokio::test]
    async fn a_look_ends_only_after_pictures_came_and_only_while_resting() {
        use std::time::Duration;
        let hub = super::FrameHub::new();
        hub.set_rest(true);
        let look = tokio::spawn({ let h = hub.clone(); async move { h.looked().await } });
        tokio::time::sleep(Duration::from_millis(100)).await;
        hub.push(bytes::Bytes::from_static(b"x"));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!look.is_finished(), "a moment to see what it shows");
        // it woke: this isn't a look any more, the capture goes on
        hub.set_rest(false);
        tokio::time::sleep(super::LOOK + Duration::from_millis(200)).await;
        assert!(!look.is_finished());
        hub.set_rest(true);
        tokio::time::timeout(super::LOOK + Duration::from_secs(1), look).await.expect("asleep again: over").unwrap();
    }

    #[tokio::test]
    async fn stalled_capture_returns_an_error_for_supervisor_recovery() {
        let (mut reader, _writer) = tokio::io::duplex(64);
        let mut bytes = [0; 5];
        let result = tokio::time::timeout(std::time::Duration::from_millis(200),
            super::capture_read(&mut reader, &mut bytes, std::time::Duration::from_millis(20))).await;
        assert!(result.is_ok(), "a silent capture must not hang forever");
        assert!(result.unwrap().unwrap_err().to_string().contains("no video data"));
    }

    #[tokio::test]
    async fn capture_read_preserves_frames_and_disconnects() {
        use tokio::io::AsyncWriteExt;
        let (mut reader, mut writer) = tokio::io::duplex(64);
        writer.write_all(b"frame").await.unwrap();
        drop(writer);
        let mut bytes = [0; 5];
        assert_eq!(super::capture_read(&mut reader, &mut bytes, std::time::Duration::from_secs(1)).await.unwrap(), 5);
        assert_eq!(&bytes, b"frame");
        assert_eq!(super::capture_read(&mut reader, &mut bytes, std::time::Duration::from_secs(1)).await.unwrap(), 0);
    }
    #[test]
    fn dshow_lists_and_options() {
        let new = "[dshow @ 0001] \"Game Capture 4K Pro\" (video)\n[dshow @ 0001]   Alternative name \"@device_pnp_\\\\?\\pci#ven_1cd7\"\n[dshow @ 0001] \"Game Capture 4K Pro\" (audio)\n[dshow @ 0001] \"Microphone (Realtek)\" (audio)\n[dshow @ 0001] \"OBS Virtual Camera\" (none)\n";
        let (v, a) = super::parse_dshow_devices(new);
        assert_eq!(v, ["Game Capture 4K Pro"]);
        assert_eq!(a, ["Game Capture 4K Pro", "Microphone (Realtek)"]);
        let old = "[dshow @ 0x1] DirectShow video devices (some may be both video and audio devices)\n[dshow @ 0x1]  \"USB Video\"\n[dshow @ 0x1]     Alternative name \"@device_pnp_x\"\n[dshow @ 0x1] DirectShow audio devices\n[dshow @ 0x1]  \"Digital Audio Interface (USB Digital Audio)\"\n";
        let (v, a) = super::parse_dshow_devices(old);
        assert_eq!(v, ["USB Video"]);
        assert_eq!(a, ["Digital Audio Interface (USB Digital Audio)"]);
        let opts = "[dshow @ 0x2] DirectShow video device options (from video devices)\n[dshow @ 0x2]  Pin \"Capture\" (alternative pin name \"0\")\n[dshow @ 0x2]   pixel_format=nv12  min s=1920x1080 fps=30 max s=1920x1080 fps=59.9402\n[dshow @ 0x2]   pixel_format=yuyv422  min s=1280x720 fps=60 max s=1280x720 fps=60\n[dshow @ 0x2]   unknown compression type 0x30313050  min s=3840x2160 fps=59.94 max s=3840x2160 fps=59.94\n";
        let f = super::parse_dshow_options(opts);
        assert_eq!(f[0]["width"], 3840);
        assert_eq!(f.iter().find(|x| x["width"] == 1920).unwrap()["max_fps"], 59.9402);
        // asked 1080p60: the card offers 1080p up to 59.94 -> 1920x1080 at 59
        assert_eq!(super::pick_format(&f, 1920, 1080, 60), (1920, 1080, "59.9402".to_string()));
        // asked a size it doesn't offer -> 1080p
        assert_eq!(super::pick_format(&f, 2560, 1440, 60), (1920, 1080, "59.9402".to_string()));
        assert_eq!(super::pick_format(&f, 1920, 1080, 30), (1920, 1080, "30".to_string()));
        // nothing known -> as asked
        assert_eq!(super::pick_format(&[], 1920, 1080, 60), (1920, 1080, "60".to_string()));
        // a device with both pins, and picking the capture card over a webcam and a virtual camera
        // two identical cards: each by its own device path, numbered for people; each with its sound
        let twins = "[dshow @ 1] \"UGREEN 25854\" (video)\n[dshow @ 1]   Alternative name \"@device_pnp_\\\\?\\usb#vid_345f&mi_00#7&aa\"\n\
            [dshow @ 1] \"UGREEN 25854\" (video)\n[dshow @ 1]   Alternative name \"@device_pnp_\\\\?\\usb#vid_345f&mi_00#7&bb\"\n\
            [dshow @ 1] \"Digital Audio Interface (UGREEN 25854)\" (audio)\n[dshow @ 1]   Alternative name \"@device_cm_{33D9}\\wave_{A1}\"\n\
            [dshow @ 1] \"Digital Audio Interface (2- UGREEN 25854)\" (audio)\n[dshow @ 1]   Alternative name \"@device_cm_{33D9}\\wave_{B2}\"\n\
            [dshow @ 1] \"Microphone (Realtek)\" (audio)\n";
        let (v, a) = super::dshow_entries(twins);
        assert_eq!(v.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["UGREEN 25854 (1)", "UGREEN 25854 (2)"]);
        assert!(v[0].id.ends_with("7&aa") && v[1].id.ends_with("7&bb"), "{v:?}");
        // a single card keeps its name as id (saved settings stay valid)
        assert_eq!(a[2].id, "Microphone (Realtek)");
        assert_eq!(super::dshow_pair(&v[0].id, &v, &a).as_deref(), Some("Digital Audio Interface (UGREEN 25854)"));
        assert_eq!(super::dshow_pair(&v[1].id, &v, &a).as_deref(), Some("Digital Audio Interface (2- UGREEN 25854)"));
        let (one, _) = super::dshow_entries("[dshow @ 1] \"Cam Link 4K\" (video)\n[dshow @ 1]   Alternative name \"@device_pnp_x\"\n");
        assert_eq!(one, [super::DshowDevice { id: "Cam Link 4K".into(), name: "Cam Link 4K".into() }]);
        // the card's own MJPEG is preferred at the same rate
        let mj = super::parse_dshow_options("[dshow @ 2]   pixel_format=yuyv422  min s=1920x1080 fps=60 max s=1920x1080 fps=60\n[dshow @ 2]   vcodec=mjpeg  min s=1920x1080 fps=60 max s=1920x1080 fps=60\n");
        assert_eq!(mj[0]["pixel"], "mjpeg");
        let (v, a) = super::parse_dshow_devices("[dshow @ 1] \"Game Capture 4K Pro\" (video, audio)\n");
        assert_eq!((v.len(), a.len()), (1, 1));
        let devs = serde_json::json!([{"id": "OBS Virtual Camera", "name": "OBS Virtual Camera", "kind": "video"},
            {"id": "Integrated Webcam", "name": "Integrated Webcam", "kind": "video"},
            {"id": "Game Capture 4K Pro", "name": "Game Capture 4K Pro", "kind": "video"}]);
        assert_eq!(super::pick_capture_card(&devs).as_deref(), Some("Game Capture 4K Pro"));
    }

    #[test]
    fn v4l2_sizes() {
        let t = "[video4linux2,v4l2 @ 0x5] Compressed:       mjpeg :          Motion-JPEG : 1920x1080 1280x720 640x480\n[video4linux2,v4l2 @ 0x5] Raw       :     yuyv422 :           YUYV 4:2:2 : 1920x1080 640x480\n";
        let f = super::parse_v4l2_formats(t);
        assert_eq!(f.len(), 3);
        assert_eq!(f[0]["width"], 1920);
    }

    #[test]
    fn split() {
        let stream = b"junk\xff\xd8one\xff\xd9\xff\xd8two\xff\xd9\xff\xd8th";
        // whole, and one byte at a time (markers cut in half across reads)
        for step in [stream.len(), 1, 3] {
            let mut s = super::JpegSplitter::default();
            let mut f = vec![];
            for c in stream.chunks(step) { s.push(c, |x| f.push(x)); }
            assert_eq!(f.len(), 2, "step {step}");
            assert_eq!(&f[0][..], b"\xff\xd8one\xff\xd9");
            assert_eq!(&f[1][..], b"\xff\xd8two\xff\xd9");
            assert_eq!(&s.buf[..], b"\xff\xd8th");
        }
    }
}

#[cfg(test)]
mod aud_tests {
    #[test]
    fn splits_access_units_on_aud() {
        let aud = [0u8, 0, 0, 1, 0x09, 0xF0];
        let mut buf = vec![];
        buf.extend(aud);
        buf.extend([0, 0, 0, 1, 0x67, 1, 2]); // SPS
        buf.extend(aud);
        buf.extend([0, 0, 0, 1, 0x41, 3]); // slice
        buf.extend(aud); // start of a third, unfinished AU
        buf.extend([0, 0, 0, 1, 0x41]);
        let mut lead = vec![7u8, 0, 0]; // junk before the first AUD
        lead.extend(&buf);
        for step in [lead.len(), 1, 2, 5] {
            let mut s = super::AuSplitter::default();
            let mut aus = vec![];
            for c in lead.chunks(step) { s.push(c, |x| aus.push(x)); }
            assert_eq!(aus.len(), 2, "step {step}");
            assert_eq!(&aus[0][6..11], &[0, 0, 0, 1, 0x67]);
            assert_eq!(&aus[1][..5], &[0, 0, 0, 1, 0x09]);
            assert_eq!(&s.buf[..5], &[0, 0, 0, 1, 0x09]); // the unfinished AU stays buffered
        }
        // no AUDs at all: the buffer stays bounded
        let mut s = super::AuSplitter::default();
        for _ in 0..1000 { s.push(&[0x41u8; 65536], |_| {}); }
        assert!(s.buf.len() < 8);
    }
}
