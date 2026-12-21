//! Network -> USB gamepad/keyboard/mouse. One authenticated TCP client at a time sends JSON lines;
//! each line carries the *whole* state, so a lost or duplicated message can never leave a button
//! stuck:
//!   {"hello": "<token>"}                     first line, required
//!   {"pad": [buttons, hat, lx, ly, rx, ry]}  17-bit mask, hat 0-8, axes 0-255
//!   {"kbd": [modifiers, k1, ..., k6]}        boot-keyboard usage codes
//!   {"mouse": [buttons, dx, dy, wheel]}      relative move (only if the mouse function exists)
//!   {"ping": n}                              -> {"pong": n, "udc", "writes", "mode", "host"}
//!   {"logs": after_seq}                      -> {"logs": [[seq, time, source, text]], "seq": n}
//!   {"usb_mode": "standard"|"hori"|"pro"}    rebuild the gadget (detached) and restart
//! Safety: if the client is silent for 1 s, disconnects or errors, every device goes neutral and
//! is closed.

use crate::logbuf::{self, log};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixDatagram;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WATCHDOG: Duration = Duration::from_secs(1);
const KEEPALIVE: Duration = Duration::from_millis(500);
/// A state the Pro Controller process didn't take (restarting, its queue full) is offered again
/// after this long, not only at the next keepalive: a short press would be over by then.
const PRO_RETRY: Duration = Duration::from_millis(10);
const MAX_LINE: usize = 4096;
/// Longest a USB mode switch (gadget.sh) may take before it is stopped.
/// Most mouse motion held back for the console (four full reports' worth).
const MOUSE_BACKLOG: i64 = 127 * 4;
const SWITCH_LIMIT: Duration = Duration::from_secs(25);
const MODE_FILE: &str = "/etc/ns2bench-usb-mode";
const ACTIVE_MODE_FILE: &str = "/run/ns2bench-usb-mode";
const GADGET: &str = "/sys/kernel/config/usb_gadget/rockchip";
const PRO_SOCK: &str = "/run/ns2bench-pro2.sock";
const GADGET_CFG: &str = "/sys/kernel/config/usb_gadget/rockchip/configs/b.1";
const PAD_NEUTRAL: [i64; 6] = [0, 8, 128, 128, 128, 128];
const KBD_NEUTRAL: [i64; 7] = [0; 7];

struct Args {
    bind: String,
    port: u16,
    token: String,
    pad: String,
    kbd: String,
    mouse: String,
    kmsg: String,
}

fn parse(argv: &[String]) -> Result<Args, String> {
    let mut a = Args {
        bind: "192.168.79.2".into(), port: 7631, token: String::new(), pad: "/dev/hidg0".into(),
        kbd: "/dev/hidg1".into(), mouse: "/dev/hidg2".into(), kmsg: "/dev/kmsg".into(),
    };
    let mut token_file = "/opt/ns2bench/token".to_string();
    let mut it = argv.iter();
    while let Some(k) = it.next() {
        let mut v = || it.next().cloned().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--bind" => a.bind = v()?,
            "--port" => a.port = v()?.parse().map_err(|_| "bad --port")?,
            "--token-file" => token_file = v()?,
            "--pad" => a.pad = v()?,
            "--kbd" => a.kbd = v()?,
            "--mouse" => a.mouse = v()?,
            "--kmsg" => a.kmsg = v()?,
            _ => return Err(format!("unknown option {k}")),
        }
    }
    a.token = std::fs::read_to_string(&token_file).map_err(|e| format!("{token_file}: {e}"))?.trim().to_string();
    if a.token.len() < 16 {
        return Err("token too short".into());
    }
    Ok(a)
}

// ------------------------------------------------------------------ low-level helpers

fn open_nb(path: &str, flags: i32) -> std::io::Result<RawFd> {
    let c = CString::new(path).unwrap();
    let fd = unsafe { libc::open(c.as_ptr(), flags | libc::O_NONBLOCK | libc::O_CLOEXEC) };
    if fd < 0 { Err(std::io::Error::last_os_error()) } else { Ok(fd) }
}

/// Ok(true) written, Ok(false) would block.
fn write_nb(fd: RawFd, data: &[u8]) -> std::io::Result<bool> {
    let n = unsafe { libc::write(fd, data.as_ptr() as *const _, data.len()) };
    if n >= 0 {
        return Ok(true);
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == ErrorKind::WouldBlock { Ok(false) } else { Err(e) }
}

fn read_nb(fd: RawFd, buf: &mut [u8]) -> std::io::Result<Option<usize>> {
    let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut _, buf.len()) };
    if n >= 0 {
        return Ok(Some(n as usize));
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == ErrorKind::WouldBlock { Ok(None) } else { Err(e) }
}

fn close(fd: RawFd) {
    unsafe { libc::close(fd) };
}

fn udc_state() -> String {
    std::fs::read_dir("/sys/class/udc").ok().and_then(|mut d| d.next()).and_then(|e| e.ok())
        .and_then(|e| std::fs::read_to_string(e.path().join("state")).ok())
        .map(|s| s.trim().to_string()).unwrap_or_else(|| "unknown".into())
}

/// The mode the USB side really runs: what gadget.sh reached (a failed Pro Controller start
/// falls back to standard while "pro" stays the saved choice), else what the gadget says it is.
fn usb_mode() -> String {
    let read = |p: &str| std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(m) = read(ACTIVE_MODE_FILE) { return m; }
    match read(&format!("{GADGET}/idProduct")).as_deref() {
        Some("0x2069") => "pro".into(),
        Some("0x2009") => "pro1".into(),
        Some(_) => read(MODE_FILE).filter(|m| m == "hori").unwrap_or_else(|| "standard".into()),
        None => read(MODE_FILE).unwrap_or_else(|| "standard".into()),
    }
}

/// When the running USB side was built (None: none is, or one is being built right now).
fn built_at() -> Option<std::time::SystemTime> {
    std::fs::metadata(ACTIVE_MODE_FILE).and_then(|m| m.modified()).ok()
}

/// The USB side (by when it was built) in which a Switch 1 started the Pro Controller: remembered
/// across the bench's connections, and worth nothing once the USB side is another one.
static PRO1_STARTED: Mutex<Option<std::time::SystemTime>> = Mutex::new(None);
fn set_pro1_started(on: bool) { *PRO1_STARTED.lock().unwrap_or_else(|e| e.into_inner()) = if on { built_at() } else { None }; }
fn pro1_started() -> bool {
    let at = *PRO1_STARTED.lock().unwrap_or_else(|e| e.into_inner());
    at.is_some() && at == built_at() && udc_state() == "configured"
}

/// Write a file so a power cut (the console sleeping cuts the board's power) leaves the old
/// content or the new one, never an empty file: temp file, flushed to storage, renamed into place.
fn save_atomic(path: &str, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = format!("{path}.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    if let Some(dir) = std::path::Path::new(path).parent() {
        if let Ok(d) = std::fs::File::open(dir) { let _ = d.sync_all(); }
    }
    Ok(())
}

fn usb_mode_saved() -> Option<String> {
    std::fs::read_to_string(MODE_FILE).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// "switch2" once a Switch 2 has started the Pro Controller (see pro2::HOST_FILE), else null.
fn host() -> Value {
    std::fs::read_to_string(crate::pro2::HOST_FILE).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        .map(Value::from).unwrap_or(Value::Null)
}

fn exists(p: &str) -> bool {
    !p.is_empty() && std::path::Path::new(p).exists()
}

// ------------------------------------------------------------------ devices

enum Kind {
    Pad,
    Kbd,
}

enum Dev {
    /// One hidg device: newest state wins, keepalive every 0.5 s, OUT reports drained.
    Hid { fd: RawFd, kind: Kind, state: Vec<i64>, pending: bool, last: Option<Instant>, writes: u64 },
    /// Relative mouse: buttons are state, motion is queued and sent in <=127 steps.
    Mouse { fd: RawFd, buttons: u8, dx: i64, dy: i64, wheel: i64, pending: bool, writes: u64 },
    /// Pro Controller mode: the pad state goes to `pro2` over a datagram socket.
    Pro { sock: UnixDatagram, state: Vec<i64>, pending: bool, last: Option<Instant>, writes: u64, retry: bool },
    /// Switch 1 Pro Controller (pro1 mode): answers the console on hidg0, reports every 8 ms.
    Pro1 { fd: RawFd, state: Vec<i64>, proto: crate::pro1::Pro1, last: Option<Instant>, writes: u64, seen: std::collections::BTreeSet<u8> },
}

fn pack(kind: &Kind, s: &[i64]) -> Vec<u8> {
    match kind {
        // HORI report: 14 buttons (no C/GL/GR), hat, 4 axes, vendor byte
        Kind::Pad => {
            let b = (s[0] & 0x3FFF) as u16;
            vec![b as u8, (b >> 8) as u8, s[1] as u8, s[2] as u8, s[3] as u8, s[4] as u8, s[5] as u8, 0]
        }
        Kind::Kbd => {
            let mut v = vec![s[0] as u8, 0];
            v.extend(s[1..7].iter().map(|x| *x as u8));
            v
        }
    }
}

impl Dev {
    fn hid(path: &str, kind: Kind) -> std::io::Result<Dev> {
        let state = match kind { Kind::Pad => PAD_NEUTRAL.to_vec(), Kind::Kbd => KBD_NEUTRAL.to_vec() };
        Ok(Dev::Hid { fd: open_nb(path, libc::O_RDWR)?, kind, state, pending: true, last: None, writes: 0 })
    }

    fn mouse(path: &str) -> std::io::Result<Dev> {
        Ok(Dev::Mouse { fd: open_nb(path, libc::O_RDWR)?, buttons: 0, dx: 0, dy: 0, wheel: 0, pending: false, writes: 0 })
    }

    fn pro1(path: &str) -> std::io::Result<Dev> {
        // a Nintendo-looking address (the console only shows it); the same every start
        let mac = [0x98, 0xB6, 0xE9, 0x4E, 0x53, 0x32];
        let mut proto = crate::pro1::Pro1::new(mac);
        // The console starts a controller once, not again because the bench reconnected: without
        // this its presses went nowhere until the console happened to ask something.
        proto.started = pro1_started();
        Ok(Dev::Pro1 { fd: open_nb(path, libc::O_RDWR)?, state: PAD_NEUTRAL.to_vec(), proto,
            last: None, writes: 0, seen: Default::default() })
    }

    fn pro() -> std::io::Result<Dev> {
        let sock = UnixDatagram::unbound()?;
        sock.set_nonblocking(true)?;
        // Is the Pro Controller program there to take it? (A socket of our own opens either way,
        // and presses would be lost with everything looking fine.) It may be starting right now.
        let mut neutral = 0u32.to_le_bytes().to_vec();
        neutral.extend([8u8, 128, 128, 128, 128]);
        for tries in 0.. {
            match sock.send_to(&neutral, PRO_SOCK) {
                Ok(_) => break,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,       // (there, and busy)
                Err(e) if tries >= 5 => return Err(std::io::Error::new(e.kind(), format!("the Pro Controller program isn't running ({e})"))),
                Err(_) => std::thread::sleep(Duration::from_millis(40)),
            }
        }
        Ok(Dev::Pro { sock, state: PAD_NEUTRAL.to_vec(), pending: true, last: None, writes: 0, retry: false })
    }

    fn fd(&self) -> RawFd {
        match self {
            Dev::Hid { fd, .. } | Dev::Mouse { fd, .. } | Dev::Pro1 { fd, .. } => *fd,
            Dev::Pro { sock, .. } => sock.as_raw_fd(),
        }
    }

    fn writes(&self) -> u64 {
        match self {
            Dev::Hid { writes, .. } | Dev::Mouse { writes, .. } | Dev::Pro { writes, .. } | Dev::Pro1 { writes, .. } => *writes,
        }
    }

    fn set(&mut self, v: Vec<i64>) {
        match self {
            Dev::Hid { state, pending, .. } | Dev::Pro { state, pending, .. } => {
                if *state != v {
                    *state = v;
                    *pending = true;
                }
            }
            Dev::Pro1 { state, .. } => *state = v,     // (sent with the next 8 ms report)
            Dev::Mouse { buttons, dx, dy, wheel, pending, .. } => {
                *buttons = v[0] as u8;
                // (capped: motion the console didn't read while away must not replay as one jump)
                *dx = (*dx + v[1]).clamp(-MOUSE_BACKLOG, MOUSE_BACKLOG);
                *dy = (*dy + v[2]).clamp(-MOUSE_BACKLOG, MOUSE_BACKLOG);
                *wheel = (*wheel + v[3]).clamp(-MOUSE_BACKLOG, MOUSE_BACKLOG);
                *pending = true;
            }
        }
    }

    fn due(&self, now: Instant) -> bool {
        match self {
            Dev::Pro { retry: true, last, .. } => last.is_none_or(|l| now - l >= PRO_RETRY),
            Dev::Hid { pending, last, .. } | Dev::Pro { pending, last, .. } => {
                *pending || last.is_none_or(|l| now - l >= KEEPALIVE)
            }
            Dev::Mouse { pending, .. } => *pending,
            Dev::Pro1 { proto, last, .. } => {
                !proto.replies.is_empty() || (proto.started && last.is_none_or(|l| now - l >= crate::pro1::REPORT))
            }
        }
    }

    /// Milliseconds until this device next has something to send by itself (None: only on change).
    fn next_due_ms(&self, now: Instant) -> Option<i32> {
        match self {
            // (already due: None. The device is then watched for "writable", which wakes the loop;
            // a zero wait here spun at full speed whenever the console wasn't reading)
            // (rounded up: under a millisecond left must wait that millisecond, not fall back to
            // the 50 ms idle wait)
            Dev::Pro1 { proto, last, .. } if proto.started => last
                .map(|l| crate::pro1::REPORT.saturating_sub(now - l)).filter(|d| !d.is_zero())
                .map(|d| (d.as_micros().div_ceil(1000) as i32).max(1)),
            Dev::Pro { retry: true, last: Some(l), .. } => Some((PRO_RETRY.saturating_sub(now - *l).as_millis() as i32).max(1)),
            _ => None,
        }
    }

    fn flush(&mut self, now: Instant) {
        match self {
            Dev::Hid { fd, kind, state, pending, last, writes } => {
                match write_nb(*fd, &pack(kind, state)) {
                    Ok(true) => { *pending = false; *last = Some(now); *writes += 1; }
                    Ok(false) => {}
                    // (a device that reports "writable" and then fails the write, mid re-plug:
                    // the state is kept and offered again on the keepalive, not in a tight loop)
                    Err(_) => { *pending = false; *last = Some(now); }
                }
            }
            Dev::Mouse { fd, buttons, dx, dy, wheel, pending, writes } => {
                let step = |v: i64| v.clamp(-127, 127);
                let (sx, sy, sw) = (step(*dx), step(*dy), step(*wheel));
                match write_nb(*fd, &[*buttons, sx as i8 as u8, sy as i8 as u8, sw as i8 as u8]) {
                    Ok(true) => {
                        *dx -= sx;
                        *dy -= sy;
                        *wheel -= sw;
                        *pending = *dx != 0 || *dy != 0 || *wheel != 0;
                        *writes += 1;
                    }
                    Ok(false) => {}
                    Err(_) => { *dx = 0; *dy = 0; *wheel = 0; *pending = false; }     // (movement is of the moment)
                }
            }
            Dev::Pro1 { fd, state, proto, last, writes, .. } => {
                // answers first, then the 8 ms button report
                let (report, is_reply) = match proto.replies.front() {
                    Some(r) => (r.clone(), true),
                    None => (proto.input(state), false),
                };
                match write_nb(*fd, &report) {
                    Ok(true) => {
                        if is_reply { proto.replies.pop_front(); } else { *last = Some(now); }
                        *writes += 1;
                    }
                    Ok(false) => {}
                    // The USB side went away under us (reset, moved to another console): what was
                    // queued was for the old host. The next host starts the controller again.
                    Err(_) => { proto.replies.clear(); proto.started = false; set_pro1_started(false); *last = Some(now); }
                }
            }
            Dev::Pro { sock, state, pending, last, writes, retry } => {
                let b = state[0] as u32;
                let mut m = b.to_le_bytes().to_vec();
                m.extend(state[1..6].iter().map(|x| *x as u8));
                let sent = sock.send_to(&m, PRO_SOCK).is_ok();
                if sent { *writes += 1; }
                // Not taken (pro2 restarting, its queue full): offered again in a moment while
                // it is still a change to deliver (`retry`), not in a tight loop and not only at
                // the next keepalive, where a short press would already be over.
                *retry = !sent && *pending;
                if sent { *pending = false; }
                *last = Some(now);
            }
        }
    }

    fn drain(&mut self) {
        match self {
            Dev::Hid { fd, .. } => {
                let mut b = [0u8; 64];
                let _ = read_nb(*fd, &mut b); // keyboard LED / vendor OUT reports
            }
            Dev::Pro1 { fd, state, proto, seen, .. } => {
                // everything the console sent: start-up commands and subcommands
                let mut b = [0u8; 64];
                while let Ok(Some(n)) = read_nb(*fd, &mut b) {
                    if n == 0 { break; }
                    let was = proto.started;
                    if let Some(what) = proto.command(&b[..n], state) {
                        let key = if b[0] == 0x01 && n > 10 { b[10] } else { 0xFF };
                        if seen.insert(key) { log(what); }
                    }
                    if proto.started != was { set_pro1_started(proto.started); }
                }
            }
            _ => {}
        }
    }

    fn close(self) {
        match self {
            Dev::Hid { fd, kind, .. } => {
                let neutral = match kind { Kind::Pad => PAD_NEUTRAL.to_vec(), Kind::Kbd => KBD_NEUTRAL.to_vec() };
                let deadline = Instant::now() + Duration::from_millis(200);
                while Instant::now() < deadline {
                    match write_nb(fd, &pack(&kind, &neutral)) {
                        Ok(false) => std::thread::sleep(Duration::from_millis(10)),
                        _ => break,
                    }
                }
                close(fd);
            }
            Dev::Mouse { fd, .. } => {
                // Like the pad and keyboard: keep trying briefly, or a report still in flight
                // leaves the console with a mouse button down.
                let deadline = Instant::now() + Duration::from_millis(200);
                while Instant::now() < deadline {
                    match write_nb(fd, &[0; 4]) {
                        Ok(false) => std::thread::sleep(Duration::from_millis(10)),
                        _ => break,
                    }
                }
                close(fd);
            }
            Dev::Pro1 { fd, mut proto, .. } => {
                // let go of everything: one neutral report, if the console is listening
                if proto.started {
                    let r = proto.input(&PAD_NEUTRAL);
                    let deadline = Instant::now() + Duration::from_millis(200);
                    while Instant::now() < deadline {
                        match write_nb(fd, &r) { Ok(false) => std::thread::sleep(Duration::from_millis(10)), _ => break }
                    }
                }
                close(fd);
            }
            Dev::Pro { sock, .. } => {
                let mut m = 0u32.to_le_bytes().to_vec();
                m.extend([8u8, 128, 128, 128, 128]);
                let _ = sock.send_to(&m, PRO_SOCK);
            }
        }
    }
}

// ------------------------------------------------------------------ validation

fn ints(v: &Value, n: usize) -> Option<Vec<i64>> {
    let a = v.as_array().filter(|a| a.len() == n)?;
    a.iter().map(|x| x.as_i64()).collect()
}

fn valid_pad(v: &Value) -> Option<Vec<i64>> {
    let s = ints(v, 6)?;
    ((0..=0x1FFFF).contains(&s[0]) && (0..=8).contains(&s[1]) && s[2..].iter().all(|a| (0..=255).contains(a))).then_some(s)
}

fn valid_kbd(v: &Value) -> Option<Vec<i64>> {
    let s = ints(v, 7)?;
    ((0..=255).contains(&s[0]) && s[1..].iter().all(|k| (0..=0xE7).contains(k))).then_some(s)
}

fn valid_mouse(v: &Value) -> Option<Vec<i64>> {
    let s = ints(v, 4)?;
    ((0..=0x1F).contains(&s[0]) && s[1..3].iter().all(|x| (-4096..=4096).contains(x)) && (-64..=64).contains(&s[3])).then_some(s)
}

// ------------------------------------------------------------------ session

struct Session<'a> {
    conn: TcpStream,
    peer: String,
    args: &'a Args,
    buf: Vec<u8>,
    authed: bool,
    devices: BTreeMap<&'static str, Dev>,
    mode: String,
    last_rx: Instant,
    accepted: Instant,
    /// Replies not yet taken by the client (written as the socket allows, never blocking the loop
    /// that keeps the controller alive).
    out: Vec<u8>,
    /// A USB mode switch under way (gadget.sh rebuilding the USB side): this session stays, its
    /// devices are closed until it's done, then reopened for the mode really reached.
    switching: Option<(std::process::Child, Instant)>,
    /// When the USB side these devices belong to was built (the active-mode file's time). A
    /// rebuild this session didn't start (gadget.sh run by hand, or by boot) leaves them dead.
    built: Option<std::time::SystemTime>,
    /// 0: no switch being stopped; 1: asked to stop; 2: forced.
    stopping: u8,
    /// The last "could not reopen" reason said (said once, not twice a second).
    reopen_error: String,
    checked: Instant,
    /// Rebuilds that were forced to stop but haven't exited (stuck in the kernel): reaped when
    /// they do. While one is left, no new switch starts (it would only wait behind it).
    stuck: Vec<std::process::Child>,
}

/// What a closed session leaves to the next one: a mode switch still running (its client went
/// away mid-switch: it finishes, and the next client gets the devices it built) and rebuilds
/// still to be reaped.
#[derive(Default)]
struct Leftover {
    switching: Option<(std::process::Child, Instant)>,
    stuck: Vec<std::process::Child>,
}

impl Leftover {
    /// Reap what has finished (no session to tell).
    fn reap(&mut self) {
        self.stuck.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        if self.switching.as_mut().is_some_and(|(c, _)| !matches!(c.try_wait(), Ok(None))) { self.switching = None; }
    }
}

/// The build lock gadget.sh holds while it rebuilds the USB side (a build under way that this
/// daemon didn't start: boot's, or one by hand).
const GADGET_LOCK: &str = "/run/ns2bench-gadget.lock";
/// When a rebuild was last started to repair a USB side whose devices would not open.
static REPAIRED: Mutex<Option<Instant>> = Mutex::new(None);

/// A client that leaves this much unread has stopped reading: it is dropped.
const MAX_UNREAD: usize = 1 << 20;

impl<'a> Session<'a> {
    fn send(&mut self, v: Value) {
        self.out.extend_from_slice(v.to_string().as_bytes());
        self.out.push(b'\n');
        let _ = self.flush_out();
    }

    /// Write what the socket takes now. False when the client is gone or stopped reading.
    fn flush_out(&mut self) -> bool {
        while !self.out.is_empty() {
            match self.conn.write(&self.out) {
                Ok(0) => return false,
                Ok(n) => { self.out.drain(..n); }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return false,
            }
        }
        self.out.len() <= MAX_UNREAD
    }

    /// The USB side was rebuilt by something else (or is being): let go of the devices that are
    /// gone, and open the new ones once it's there. Looked at twice a second.
    fn follow_rebuild(&mut self, now: Instant) {
        if !self.authed || self.switching.is_some() || now - self.checked < Duration::from_millis(500) { return; }
        self.checked = now;
        let built = built_at();
        if built == self.built {
            // (a rebuild that failed left no USB side, and nothing else would bring it back)
            if built.is_none() && self.devices.is_empty() { self.repair(); }
            return;
        }
        for (_, d) in std::mem::take(&mut self.devices) { d.close(); }
        if built.is_none() { self.built = None; return; }   // being rebuilt: wait for it
        match self.open_devices() {
            Ok(()) => {
                let devices: Vec<&str> = self.devices.keys().copied().collect();
                self.reopen_error.clear();
                log(format!("the USB side was rebuilt ({} mode): devices reopened", self.mode));
                let mode = self.mode.clone();
                self.send(json!({"switched": mode, "devices": devices, "udc": udc_state(), "host": host()}));
            }
            // (not remembered: tried again at the next look)
            Err(e) => {
                self.built = None;
                for (_, d) in std::mem::take(&mut self.devices) { d.close(); }
                let why = e.to_string();
                if why != self.reopen_error { log(format!("after a USB rebuild, opening devices: {why}")); self.reopen_error = why; }
                self.repair();
            }
        }
    }

    /// The devices of the mode the board says it is in aren't there and nothing is being built (a
    /// rebuild cut short, the Pro Controller program gone): build that mode again. Not while a
    /// build runs: its devices are opened when it's done. At most once a minute: a board that
    /// can't build it would otherwise rebuild without end.
    fn repair(&mut self) {
        if self.switching.is_some() || !self.stuck.is_empty() || std::fs::symlink_metadata(GADGET_LOCK).is_ok() { return; }
        {
            let mut last = REPAIRED.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|t| t.elapsed() <= Duration::from_secs(60)) { return; }
            *last = Some(Instant::now());
        }
        let mode = usb_mode();
        log(format!("rebuilding the USB side in {mode} mode to bring its devices back"));
        // (not saved: a quick look at another mode, cut short, must not become the start-up mode)
        if let Err(e) = self.start_switch(&mode, true) { log(format!("could not start the rebuild: {e}")); }
    }

    fn open_devices(&mut self) -> std::io::Result<()> {
        self.built = built_at();
        self.mode = usb_mode();
        let a = self.args;
        if self.mode == "pro1" {
            self.devices.insert("pad", Dev::pro1(&a.pad)?);
            return Ok(());
        }
        if self.mode == "pro" {
            self.devices.insert("pad", Dev::pro()?);
            if std::fs::symlink_metadata(format!("{GADGET_CFG}/f2")).is_ok() && exists(&a.kbd) {
                self.devices.insert("kbd", Dev::hid(&a.kbd, Kind::Kbd)?);
            }
            if std::fs::symlink_metadata(format!("{GADGET_CFG}/f3")).is_ok() && exists(&a.mouse) {
                self.devices.insert("mouse", Dev::mouse(&a.mouse)?);
            }
            return Ok(());
        }
        self.devices.insert("pad", Dev::hid(&a.pad, Kind::Pad)?);
        self.devices.insert("kbd", Dev::hid(&a.kbd, Kind::Kbd)?);
        if exists(&a.mouse) {
            self.devices.insert("mouse", Dev::mouse(&a.mouse)?);
        }
        Ok(())
    }

    /// A mode switch finished: reopen the devices of the mode really running, and say so.
    fn poll_switch(&mut self) {
        self.stuck.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        // (a switch carried over from a closed session: told to this one once it has logged in)
        if !self.authed { return; }
        let Some((child, since)) = self.switching.as_mut() else { return };
        let mut done = child.try_wait();
        // A rebuild that hangs (the kernel can wait forever unbinding) must not leave this
        // session answering pings with no devices and every later switch refused.
        // Past its time: asked to stop, then forced, a step on each pass of the main loop (never
        // waited on here: pings must keep being answered, and a script stuck inside the kernel
        // doesn't die when told to).
        if matches!(done, Ok(None)) {
            let late = since.elapsed().saturating_sub(SWITCH_LIMIT);
            if late.is_zero() { return; }
            if self.stopping == 0 {
                log("the mode switch did not finish in time: stopping it");
                // SAFETY: a signal to our own child's pid (not reaped yet, so the pid is still its).
                unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM); }
                self.stopping = 1;
                return;
            }
            if self.stopping == 1 && late > Duration::from_secs(2) { let _ = child.kill(); self.stopping = 2; return; }
            if late < Duration::from_secs(3) { return; }
            done = Err(std::io::Error::other("stopped"));       // gone or not: go on without it
            // (kept to be reaped when it does exit: dropped, it would stay a zombie that still
            // looks like the build lock's living owner)
            if let Some((c, _)) = self.switching.take() { self.stuck.push(c); }
        }
        self.stopping = 0;
        match done {
            Ok(None) => {}
            done => {
                self.switching = None;
                let failed = !matches!(done, Ok(Some(st)) if st.success());
                match self.open_devices() {
                    Ok(()) => {
                        let devices: Vec<&str> = self.devices.keys().copied().collect();
                        log(format!("now in {} mode{}", self.mode, if failed { " (the switch reported a problem)" } else { "" }));
                        let mode = self.mode.clone();
                        self.send(json!({"switched": mode, "devices": devices, "udc": udc_state(), "host": host()}));
                    }
                    Err(e) => {
                        // (`follow_rebuild` goes on from here: opened when they're there, or built again)
                        for (_, d) in std::mem::take(&mut self.devices) { d.close(); }
                        self.built = None;
                        log(format!("after the mode switch, opening devices: {e}"));
                        self.send(json!({"error": format!("opening devices after the mode switch: {e}")}));
                    }
                }
            }
        }
    }

    /// `stopping`: the daemon is stopping (a switch still running is stopped too). Otherwise a
    /// switch under way goes on and is handed to the next session.
    fn close(mut self, stopping: bool) -> Leftover {
        if !stopping {
            for (_, d) in std::mem::take(&mut self.devices) { d.close(); }
            return Leftover { switching: self.switching.take(), stuck: std::mem::take(&mut self.stuck) };
        }
        // (a switch still running gets a moment to finish; the daemon must not hang on it)
        if let Some((mut c, _)) = self.switching.take() {
            let until = Instant::now() + Duration::from_secs(3);
            while matches!(c.try_wait(), Ok(None)) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
            if matches!(c.try_wait(), Ok(None)) {
                // SAFETY: a signal to our own child's pid.
                unsafe { libc::kill(c.id() as libc::pid_t, libc::SIGTERM); }
                std::thread::sleep(Duration::from_millis(300));
                if matches!(c.try_wait(), Ok(None)) { let _ = c.kill(); let _ = c.try_wait(); }
            }
        }
        for (_, d) in std::mem::take(&mut self.devices) {
            d.close();
        }
        Leftover::default()
    }

    /// Start gadget.sh rebuilding the USB side in `mode` (detached; `poll_switch` follows it).
    /// `no_save`: the board keeps starting in the mode it had.
    fn start_switch(&mut self, mode: &str, no_save: bool) -> std::io::Result<()> {
        let keep = if no_save { "NS2BENCH_NO_SAVE=1 " } else { "" };
        let here = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| "/opt/ns2bench".into());
        let here = here.display();
        // This daemon stays and so does the bench's connection: let go of everything and close
        // the devices the rebuild removes, rebuild, then reopen (see `poll_switch`). Only the
        // console sees the controller change (a different USB device can't appear otherwise).
        for (_, d) in std::mem::take(&mut self.devices) { d.close(); }
        // (`exec`: the script takes this shell's place, so a signal sent to the child reaches it)
        let script = format!("NS2BENCH_GADGET_LOGGED=1 {keep}exec {here}/gadget.sh {mode} >> /tmp/ns2bench-gadget.log 2>&1");
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.arg("-c").arg(script).stdin(std::process::Stdio::null());
        // This daemon runs with real-time priority; the rebuild (and the Pro Controller
        // process it starts) must not inherit it.
        // SAFETY: only an async-signal-safe system call between fork and exec; a zeroed
        // sched_param is priority 0, the only one SCHED_OTHER takes.
        #[cfg(target_os = "linux")]
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut cmd, || {
                let p: libc::sched_param = std::mem::zeroed();
                libc::sched_setscheduler(0, libc::SCHED_OTHER, &p);
                Ok(())
            });
        }
        match cmd.spawn() {
            Ok(child) => { self.switching = Some((child, Instant::now())); Ok(()) }
            Err(e) => { log(format!("could not start the mode switch: {e}")); Err(e) }
        }
    }

    /// false = end the session
    fn handle(&mut self, msg: &Value) -> bool {
        if !self.authed {
            let given = msg["hello"].as_str().unwrap_or("").as_bytes();
            let want = self.args.token.as_bytes();
            let same = given.len() == want.len() && given.iter().zip(want).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0;
            if !same {
                self.send(json!({"error": "auth"}));
                return false;
            }
            self.authed = true;
            // Logged in even when the devices can't be opened: a refused login would leave the
            // bench no way to ask for the rebuild that brings them back (only a reboot would).
            let mut problem = None;
            if self.switching.is_some() {
                // a switch started for the last client is still rebuilding: its devices follow
                self.mode = usb_mode();
            } else if let Err(e) = self.open_devices() {
                for (_, d) in std::mem::take(&mut self.devices) { d.close(); }
                self.built = None;
                log(format!("opening devices: {e}"));
                problem = Some(format!("opening devices: {e}"));
            }
            let devices: Vec<&str> = self.devices.keys().copied().collect();
            let mut hello = json!({"ok": "ready", "udc": udc_state(), "watchdog_s": WATCHDOG.as_secs_f64(),
                             "devices": devices, "log_seq": logbuf::seq(), "mode": self.mode, "host": host()});
            if let Some(p) = &problem { hello["devices_error"] = json!(p); }
            self.send(hello);
            if problem.is_some() { self.repair(); }
            log(format!("client {} ready", self.peer));
            return true;
        }
        if let Some(v) = msg.get("pad") {
            match valid_pad(v) {
                // (no pad while a mode switch rebuilds the USB side: nothing to press)
                Some(s) => if let Some(d) = self.devices.get_mut("pad") { d.set(s) },
                None => {
                    self.send(json!({"error": "bad pad"}));
                    return true;
                }
            }
        }
        if let (Some(v), true) = (msg.get("kbd"), self.devices.contains_key("kbd")) {
            match valid_kbd(v) {
                Some(s) => if let Some(d) = self.devices.get_mut("kbd") { d.set(s) },
                None => {
                    self.send(json!({"error": "bad kbd"}));
                    return true;
                }
            }
        }
        if let Some(v) = msg.get("mouse") {
            match (valid_mouse(v), self.devices.get_mut("mouse")) {
                (Some(s), Some(d)) => d.set(s),
                (s, _) => {
                    self.send(json!({"error": if s.is_none() { "bad mouse" } else { "no mouse on this board" }}));
                    return true;
                }
            }
        }
        // The mode to start in next time (the console the controller is on now needs it), without
        // touching the USB side now: the console sees nothing.
        if let Some(m) = msg.get("boot_mode").and_then(Value::as_str) {
            if ["standard", "hori", "pro", "pro1"].contains(&m) && usb_mode_saved().as_deref() != Some(m) {
                match save_atomic(MODE_FILE, &format!("{m}\n")) {
                    Ok(()) => log(format!("starts in {m} mode from now on")),
                    Err(e) => log(format!("{MODE_FILE}: {e}")),
                }
            }
            return true;
        }
        if let Some(v) = msg.get("usb_mode") {
            let mode = v.as_str().unwrap_or("");
            if !["standard", "hori", "pro", "pro1"].contains(&mode) {
                self.send(json!({"error": "bad usb_mode"}));
                return true;
            }
            // "save": false is a quick look (the bench finding which console this is): the board
            // keeps starting in the mode it had
            let keep = if msg.get("save").and_then(Value::as_bool) == Some(false) { "NS2BENCH_NO_SAVE=1 " } else { "" };
            log(format!("switching USB mode to {mode}{}", if keep.is_empty() { "" } else { " (not saved)" }));
            if self.switching.is_some() {
                self.send(json!({"error": "a USB mode switch is already under way"}));
                return true;
            }
            if !self.stuck.is_empty() {
                self.send(json!({"error": "the last USB mode switch is stuck in the board's kernel: restart the board (unplug it and plug it back in)"}));
                return true;
            }
            match self.start_switch(mode, !keep.is_empty()) {
                Ok(()) => self.send(json!({"ok": format!("switching to {mode}"), "stays": true})),
                Err(e) => {
                    let _ = self.open_devices();
                    self.send(json!({"error": format!("mode switch: {e}")}));
                }
            }
            return true;
        }
        if let Some(v) = msg.get("logs") {
            let after = v.as_u64().unwrap_or(0);
            self.send(json!({"logs": logbuf::after(after), "seq": logbuf::seq(), "now": logbuf::steady()}));
        }
        if let Some(n) = msg.get("ping") {
            let writes: serde_json::Map<String, Value> = self.devices.iter().map(|(k, d)| (k.to_string(), json!(d.writes()))).collect();
            self.send(json!({"pong": n, "udc": udc_state(), "writes": writes, "mode": usb_mode(), "host": host()}));
        }
        true
    }

    fn feed(&mut self, data: &[u8]) -> bool {
        self.buf.extend_from_slice(data);
        if self.buf.len() > MAX_LINE && !self.buf.contains(&b'\n') {
            return false;
        }
        while let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let Ok(msg) = serde_json::from_slice::<Value>(&line) else { return false };
            if !msg.is_object() || !self.handle(&msg) {
                return false;
            }
        }
        self.last_rx = Instant::now();
        true
    }
}

// ------------------------------------------------------------------ kernel log

struct KernelLog(Option<RawFd>);

impl KernelLog {
    fn open(path: &str) -> KernelLog {
        if path.is_empty() {
            return KernelLog(None);
        }
        match open_nb(path, libc::O_RDONLY) {
            Ok(fd) => {
                unsafe { libc::lseek(fd, 0, libc::SEEK_END) };
                KernelLog(Some(fd))
            }
            Err(_) => KernelLog(None),
        }
    }

    fn drain(&self) {
        let Some(fd) = self.0 else { return };
        let mut buf = [0u8; 8192];
        loop {
            match read_nb(fd, &mut buf) {
                Ok(Some(n)) if n > 0 => {
                    let rec = String::from_utf8_lossy(&buf[..n]);
                    let msg = rec.split_once(';').map_or("", |x| x.1);
                    logbuf::remember("kernel", msg.lines().next().unwrap_or("").trim().to_string());
                }
                Err(e) if e.raw_os_error() == Some(libc::EPIPE) => continue, // overrun: records lost
                _ => return,
            }
        }
    }
}

// ------------------------------------------------------------------ main loop

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

pub fn main(argv: &[String]) -> Result<(), String> {
    let args = parse(argv)?;
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        // `ns2bench-hidd.sh stop`, upgrades and mode switches send SIGTERM: release first.
        libc::signal(libc::SIGTERM, on_stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_stop as *const () as libc::sighandler_t);
    }
    // Early in boot the address may not be on the interface yet: wait for it (up to 15 s)
    // instead of giving up, which left the board without a Bridge until its next start.
    let t0 = Instant::now();
    let srv = loop {
        match TcpListener::bind((args.bind.as_str(), args.port)) {
            Ok(s) => break s,
            Err(e) if e.kind() == ErrorKind::AddrNotAvailable && t0.elapsed() < Duration::from_secs(15) && !STOP.load(std::sync::atomic::Ordering::SeqCst) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("bind {}:{}: {e}", args.bind, args.port)),
        }
    };
    srv.set_nonblocking(true).map_err(|e| e.to_string())?;
    log(format!("listening {}:{} (NS2Bench Bridge {})", args.bind, args.port, env!("CARGO_PKG_VERSION")));
    let kmsg = KernelLog::open(&args.kmsg);
    let mut session: Option<Session> = None;
    let mut left = Leftover::default();
    loop {
        if STOP.load(std::sync::atomic::Ordering::SeqCst) {
            if let Some(s) = session.take() {
                log(format!("stopping: releasing client {}", s.peer));
                s.close(true);
            } else if let Some((mut c, _)) = left.switching.take() {
                // (a switch left by the last client: same as a session's, a moment to finish)
                let until = Instant::now() + Duration::from_secs(3);
                while matches!(c.try_wait(), Ok(None)) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
                if matches!(c.try_wait(), Ok(None)) { let _ = c.kill(); let _ = c.try_wait(); }
            }
            log("stopped");
            return Ok(());
        }
        let now = Instant::now();
        let mut fds = vec![libc::pollfd { fd: srv.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        if let Some(fd) = kmsg.0 {
            fds.push(libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        }
        if let Some(s) = &session {
            let ev = libc::POLLIN | if s.out.is_empty() { 0 } else { libc::POLLOUT };
            fds.push(libc::pollfd { fd: s.conn.as_raw_fd(), events: ev, revents: 0 });
            for d in s.devices.values() {
                let ev = libc::POLLIN | if d.due(now) { libc::POLLOUT } else { 0 };
                fds.push(libc::pollfd { fd: d.fd(), events: ev, revents: 0 });
            }
        }
        // (a Switch 1 Pro Controller reports every 8 ms: wake for the next one, not after 50 ms)
        let wait = session.as_ref().and_then(|s| s.devices.values().filter_map(|d| d.next_due_ms(now)).min()).unwrap_or(50).min(50);
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, wait) };
        let ready = |fd: RawFd, ev: i16| fds.iter().any(|p| p.fd == fd && p.revents & (ev | libc::POLLERR | libc::POLLHUP) != 0);
        let now = Instant::now();
        if let Some(fd) = kmsg.0 {
            if ready(fd, libc::POLLIN) {
                kmsg.drain();
            }
        }
        if ready(srv.as_raw_fd(), libc::POLLIN) {
            if let Ok((mut conn, peer)) = srv.accept() {
                if session.is_some() {
                    let _ = conn.write_all(b"{\"error\": \"busy\"}\n");
                } else {
                    let _ = conn.set_nodelay(true);
                    let _ = conn.set_nonblocking(true);
                    session = Some(Session {
                        conn, peer: peer.ip().to_string(), args: &args, buf: vec![], authed: false,
                        devices: BTreeMap::new(), mode: String::new(), last_rx: now, accepted: now, out: vec![],
                        switching: left.switching.take(), built: None, checked: now, stopping: 0, reopen_error: String::new(),
                        stuck: std::mem::take(&mut left.stuck),
                    });
                }
            }
        }
        let Some(s) = session.as_mut() else { left.reap(); continue };
        s.poll_switch();
        s.follow_rebuild(now);
        let mut ok = true;
        if ready(s.conn.as_raw_fd(), libc::POLLIN) {
            let mut buf = [0u8; 4096];
            ok = match s.conn.read(&mut buf) {
                Ok(0) => false,
                Ok(n) => s.feed(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => true,
                Err(_) => false,
            };
        }
        if ok && !s.out.is_empty() && !s.flush_out() {
            log(format!("client {} stopped reading replies, releasing", s.peer));
            ok = false;
        }
        if ok {
            let fds_ready: Vec<(RawFd, bool, bool)> = s.devices.values()
                .map(|d| (d.fd(), ready(d.fd(), libc::POLLIN), ready(d.fd(), libc::POLLOUT))).collect();
            for (d, (_, r, w)) in s.devices.values_mut().zip(fds_ready) {
                if r {
                    d.drain();
                }
                if w && d.due(now) {
                    d.flush(now);
                }
            }
        }
        // Unauthenticated clients get a fixed deadline from accept, so sending blank
        // lines cannot hold the only session slot.
        let silent = if s.authed { now - s.last_rx > WATCHDOG } else { now - s.accepted > Duration::from_secs(2) };
        if ok && silent {
            log(format!("client {} watchdog: silent, releasing", s.peer));
            ok = false;
        }
        if !ok {
            log(format!("client {} closed", s.peer));
            left = session.take().unwrap().close(false);
            if left.switching.is_some() { log("the mode switch under way goes on"); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_and_packing() {
        assert!(valid_pad(&json!([0x1FFFF, 8, 0, 255, 128, 128])).is_some());
        assert!(valid_pad(&json!([0x20000, 8, 0, 0, 0, 0])).is_none());
        assert!(valid_pad(&json!([1, 9, 0, 0, 0, 0])).is_none());
        assert!(valid_pad(&json!([1, 8, 0.5, 0, 0, 0])).is_none());
        assert!(valid_kbd(&json!([2, 4, 0, 0, 0, 0, 0])).is_some());
        assert!(valid_kbd(&json!([2, 0xE8, 0, 0, 0, 0, 0])).is_none());
        assert!(valid_mouse(&json!([1, -4096, 4096, 64])).is_some());
        assert!(valid_mouse(&json!([1, 0, 0, 65])).is_none());
        // GL bit (15) dropped in the HORI report; little-endian buttons
        assert_eq!(pack(&Kind::Pad, &[0x8004, 2, 1, 2, 3, 4]), vec![0x04, 0x00, 2, 1, 2, 3, 4, 0]);
        assert_eq!(pack(&Kind::Kbd, &[2, 4, 5, 0, 0, 0, 0]), vec![2, 0, 4, 5, 0, 0, 0, 0]);
    }
}
