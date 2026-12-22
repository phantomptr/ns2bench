//! Power and wake: bring the console back from a dimmed screen, Sleep Mode, or a crash.
//!
//! Three ways, tried in this order by "wake":
//!   1. HDMI-CEC: a USB-CEC adapter in the HDMI line sends the "power on" a TV would send
//!      (the console's "Match TV Power State" setting must be on). Uses libcec's `cec-client`,
//!      or the Linux kernel's `cec-ctl`. Nothing mechanical, nothing changed on the console.
//!   2. A power-button command the person sets: for a button presser (SwitchBot), a Home
//!      Assistant webhook, a relay. The only way back from a crash or power-off.
//!   3. A press through the Bridge: wakes a dimmed screen (the console is still on).
//!
//! The settings live in ~/.ns2bench/power.json. Only the person at the NS2Bench page can change
//! them (the command is run on this computer); agents can only ask for wake / sleep / button.

use crate::config::{state_dir, write_json};
use crate::server::{bad, ApiError, R, S};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const RUN_LIMIT: Duration = Duration::from_secs(20);

fn path() -> std::path::PathBuf {
    state_dir().join("power.json")
}

/// What is saved: {"consoles": {"<console id>": settings}}. Each console has its own way to wake
/// (another console's power button must never be pressed for this one). Before 0.0.39 the file
/// held one set of settings at its top level, for whichever console: see `of`.
fn read() -> Value {
    // (never in tests: they must not see or change a developer's own settings)
    if cfg!(test) { return json!({}); }
    std::fs::read(path()).ok().and_then(|d| serde_json::from_slice(&d).ok()).filter(Value::is_object).unwrap_or(json!({}))
}

fn write(v: &Value) -> std::io::Result<()> {
    if cfg!(test) { return Ok(()); }
    write_json(&path(), v)?;
    *SAVED.lock().unwrap() = None;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path(), std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// The settings with defaults filled in.
fn fill(v: &Value) -> Value {
    json!({
        "cec": v["cec"].as_bool().unwrap_or(false),
        "cec_port": v["cec_port"].as_str().unwrap_or(""),
        // the console as a CEC playback device; 4 is the first playback address
        "cec_address": v["cec_address"].as_u64().filter(|a| (1..=14).contains(a)).unwrap_or(4),
        "button_command": v["button_command"].as_str().unwrap_or(""),
        "wake_with_button": v["wake_with_button"].as_bool().unwrap_or(false),
    })
}

/// One console's settings out of the file. Settings from before they were per console count only
/// while there is one console: with several, nobody said whose power button the command presses.
fn of(file: &Value, id: &str, consoles: usize) -> Value {
    match &file["consoles"][id] {
        own if own.is_object() => fill(own),
        _ if consoles < 2 => fill(file),
        _ => fill(&Value::Null),
    }
}

/// Settings from before they were per console, not yet given to one.
pub fn unassigned() -> Option<Value> {
    let v = fill(&read());
    (v["cec"] == true || v["button_command"] != "").then_some(v)
}

/// The settings of the console a request is about.
pub fn settings(b: &crate::Bench) -> Value {
    b.target().map(|c| of(&read(), &c.id, b.list().len())).unwrap_or_else(|_| fill(&Value::Null))
}

/// What is saved, kept so the status (every second, to every open page) doesn't read the file.
static SAVED: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

/// How this console can be woken without the controller: (HDMI-CEC, power button).
pub fn ways(id: &str, consoles: usize) -> (bool, bool) {
    let s = of(SAVED.lock().unwrap().get_or_insert_with(read), id, consoles);
    (s["cec"] == true, !s["button_command"].as_str().unwrap_or("").is_empty())
}

/// The file with settings from before they were per console given to `id`.
fn adopted(mut file: Value, id: &str) -> Option<Value> {
    let old = ["cec", "cec_port", "cec_address", "button_command", "wake_with_button"];
    let o = file.as_object_mut()?;
    let mine: serde_json::Map<String, Value> = old.iter().filter_map(|k| o.remove(*k).map(|v| (k.to_string(), v))).collect();
    if mine.is_empty() { return None; }
    if file["consoles"][id].is_null() { file["consoles"][id] = Value::Object(mine); }
    Some(file)
}

/// A second console is being added: the settings so far are the first one's.
pub fn adopt(id: &str) {
    if let Some(v) = adopted(read(), id) { let _ = write(&v); }
}

/// A console was removed: a later one of the same name must not get its power button.
pub fn forget(id: &str) {
    let mut v = read();
    if v["consoles"].as_object_mut().is_some_and(|m| m.remove(id).is_some()) { let _ = write(&v); }
}

fn validate(v: &Value) -> anyhow::Result<Value> {
    let o = v.as_object().ok_or_else(|| anyhow::anyhow!("power settings must be an object"))?;
    let allowed = ["cec", "cec_port", "cec_address", "button_command", "wake_with_button"];
    if let Some(k) = o.keys().find(|k| !allowed.contains(&k.as_str())) {
        anyhow::bail!("unknown power setting: {k}");
    }
    let port = v["cec_port"].as_str().unwrap_or("").trim().to_string();
    anyhow::ensure!(port.len() <= 200 && !port.starts_with('-') && !port.chars().any(char::is_control), "CEC adapter port is not a device name");
    let addr = v["cec_address"].as_u64().unwrap_or(4);
    anyhow::ensure!((1..=14).contains(&addr), "CEC address must be 1-14");
    let cmd = v["button_command"].as_str().unwrap_or("").trim().to_string();
    anyhow::ensure!(cmd.len() <= 2000 && !cmd.contains('\0'), "the power-button command is too long");
    Ok(json!({
        "cec": v["cec"].as_bool().unwrap_or(false), "cec_port": port, "cec_address": addr,
        "button_command": cmd, "wake_with_button": v["wake_with_button"].as_bool().unwrap_or(false),
    }))
}

/// Where programs are looked for: the app's own PATH (short when started from Finder) plus the
/// places Homebrew, package managers and the Pulse-Eight installer put them.
fn search_path() -> std::ffi::OsString {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if cfg!(windows) {
        for d in [r"C:\Program Files (x86)\Pulse-Eight\USB-CEC Adapter", r"C:\Program Files\Pulse-Eight\USB-CEC Adapter"] {
            dirs.push(d.into());
        }
    } else {
        for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            dirs.push(d.into());
        }
        if let Some(h) = std::env::var_os("HOME") {
            dirs.push(std::path::PathBuf::from(h).join(".local/bin"));
        }
    }
    if let Some(own) = crate::sysenv::appdir() { dirs.retain(|d| !d.starts_with(&own)); }
    std::env::join_paths(dirs).unwrap_or_default()
}

fn find(name: &str) -> Option<std::path::PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::split_paths(&search_path()).map(|d| d.join(&exe)).find(|p| p.is_file())
}

/// cec-ctl (it comes with v4l-utils, on most computers) only works through the kernel's own CEC
/// devices, which few computers have.
fn has_cec_device() -> bool {
    std::fs::read_dir("/dev").into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().strip_prefix("cec").is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// Which CEC tool this computer has, and where.
fn cec_tool() -> Option<(&'static str, std::path::PathBuf)> {
    find("cec-client").map(|p| ("cec-client", p))
        .or_else(|| if cfg!(target_os = "linux") && has_cec_device() { find("cec-ctl").map(|p| ("cec-ctl", p)) } else { None })
}

/// Run a program with a time limit; returns (ok, last lines of output). The program gets the
/// wider PATH; on a time-out its whole process group is stopped (a hung `curl` under `sh` too),
/// and output is collected only briefly after it exits (a helper it started in the background
/// may keep the pipes open).
async fn run(mut c: Command, stdin: Option<&str>) -> (bool, String) {
    crate::sysenv::clean(c.as_std_mut());
    c.env("PATH", search_path())
        .stdin(if stdin.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    c.process_group(0);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => return (false, e.to_string()),
    };
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes()).await;
        drop(pipe);
    }
    let collect = |pipe: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>| {
        tokio::spawn(async move {
            let mut out = Vec::new();
            if let Some(mut p) = pipe {
                use tokio::io::AsyncReadExt;
                let _ = p.read_to_end(&mut out).await;
            }
            out
        })
    };
    let out = collect(child.stdout.take().map(|p| Box::new(p) as _));
    let err = collect(child.stderr.take().map(|p| Box::new(p) as _));
    let status = match tokio::time::timeout(RUN_LIMIT, child.wait()).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return (false, e.to_string()),
        Err(_) => {
            #[cfg(unix)]
            if let Some(pid) = child.id() {
                // SAFETY: signals the group this child leads (process_group(0) above).
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
            }
            // Windows: cmd.exe and whatever it started (a curl), as a tree.
            #[cfg(windows)]
            if let Some(pid) = child.id() {
                let mut k = std::process::Command::new("taskkill");
                std::os::windows::process::CommandExt::creation_flags(&mut k, 0x0800_0000);
                let _ = k.args(["/T", "/F", "/PID", &pid.to_string()]).status();
            }
            let _ = child.kill().await;
            out.abort();
            err.abort();
            return (false, format!("no answer within {} s", RUN_LIMIT.as_secs()));
        }
    };
    let grab = |h: tokio::task::JoinHandle<Vec<u8>>| async move {
        let abort = h.abort_handle();
        let r = tokio::time::timeout(Duration::from_secs(1), h).await.ok().and_then(Result::ok).unwrap_or_default();
        abort.abort(); // a helper the command left running keeps the pipe: stop reading
        r
    };
    let text = format!("{}{}", String::from_utf8_lossy(&grab(out).await), String::from_utf8_lossy(&grab(err).await));
    let tail: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    (status.success(), tail[tail.len().saturating_sub(3)..].join(" · "))
}

/// Send "power on" (or "standby") to the console over HDMI-CEC.
async fn cec(s: &Value, on: bool) -> (bool, String) {
    let addr = s["cec_address"].as_u64().unwrap_or(4);
    let port = s["cec_port"].as_str().unwrap_or("");
    match cec_tool() {
        Some(("cec-client", path)) => {
            let mut c = Command::new(path);
            c.args(["-s", "-d", "1"]);
            if !port.is_empty() {
                c.arg(port);
            }
            // cec-client reads the logical address as hexadecimal (11 is "b")
            run(c, Some(&format!("{} {addr:x}\n", if on { "on" } else { "standby" }))).await
        }
        Some((_, path)) => {
            let mut c = Command::new(path);
            if !port.is_empty() {
                c.args(["-d", port]);
            }
            c.args(["--playback", "--to", &addr.to_string()]);
            if on {
                c.args(["--user-control-pressed", "ui-cmd=power-on-function", "--user-control-released"]);
            } else {
                c.arg("--standby");
            }
            run(c, None).await
        }
        None => (false, "no CEC tool: install cec-client (Ubuntu, Debian: sudo apt install cec-utils; macOS: brew install libcec)".into()),
    }
}

/// The person's power-button command, run by their shell.
async fn button(s: &Value) -> (bool, String) {
    let cmd = s["button_command"].as_str().unwrap_or("");
    if cmd.is_empty() {
        return (false, "no power-button command set (Settings → Devices → Power and wake)".into());
    }
    #[cfg(windows)]
    let c = {
        // cmd.exe reads its command line as typed: passed as a normal argument, Rust would
        // escape the quotes in it (\"…\"), which cmd doesn't understand.
        let mut c = Command::new("cmd");
        // (/S and one pair of quotes around all of it: cmd then takes the text inside as typed,
        // however many quotes the command has itself; without, it strips the first and the last)
        c.arg("/S").arg("/C").raw_arg(format!("\"{cmd}\""));
        c
    };
    #[cfg(not(windows))]
    let c = {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", cmd]);
        c
    };
    run(c, None).await
}

/// What the capture card shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Seen {
    /// No frames: capture stopped, card unplugged, or another app owns it. Nothing is known
    /// about the console, so the power button is never pressed on this.
    NoCapture,
    /// Frames, but black or the card's "No Signal" screen: the console is asleep or off.
    NoSignal,
    Picture,
}

/// A picture with (nearly) nothing in it: black, or a capture card's "No Signal" screen (black
/// with a line of small text). A console's own screens always have more than 2% bright pixels;
/// a fade to black does too within a few seconds, which is why callers look for a while.
pub fn dark(img: &image::GrayImage) -> bool {
    let n = (img.width() * img.height()).max(1) as f64;
    let (mut sum, mut bright) = (0u64, 0u64);
    for p in img.pixels() { sum += p.0[0] as u64; if p.0[0] > 40 { bright += 1; } }
    (sum as f64 / n) < 20.0 && (bright as f64 / n) < 0.02
}

async fn seen(b: &S) -> Seen {
    let Some(f) = b.target().ok().and_then(|c| c.frames.latest()).filter(|f| f.at.elapsed() < Duration::from_secs(3)) else { return Seen::NoCapture };
    if let Ok(img) = crate::calib::small(&f).await {
        if dark(&img) {
            return Seen::NoSignal;
        }
    }
    if b.ext.ocr().is_some() {
        if let Ok(lines) = b.read_screen(None, true).await {
            if crate::ocr::join(&lines, " ").to_lowercase().contains("no signal") {
                return Seen::NoSignal;
            }
        }
    }
    Seen::Picture
}

/// This console shows a real picture (not black, not the card's "No Signal" screen): it's on.
pub async fn showing_picture(b: &S, id: &str) -> bool {
    crate::console::SELECTED.scope(Some(id.to_string()), async { matches!(seen(b).await, Seen::Picture) }).await
}

/// The console has its USB up for the Bridge: it is on, whatever the picture says.
fn usb_up(b: &S) -> bool {
    let s = b.hub.status();
    s["connected"] == true && s["usb"] == "configured"
}

async fn wait_picture(b: &S, limit: Duration) -> bool {
    let t0 = Instant::now();
    loop {
        if seen(b).await == Seen::Picture {
            return true;
        }
        if t0.elapsed() >= limit {
            return false;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// One power action at a time: two wakes at once could press the button twice (on, then off).
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Wake the console: HDMI-CEC, then (only when the card shows no signal and the console's USB is
/// down) the power-button command if allowed, then a press for a dimmed screen.
pub async fn wake(b: &S, source: &str, full: bool) -> Value {
    let s = settings(b);
    // With several consoles, what goes through the controller (its USB, a press) is about the
    // console it is plugged into: for another one, only its own HDMI-CEC and power button count.
    let here = || b.check_input_target().is_ok();
    let mut steps = vec![];
    if let Ok(c) = b.target() { c.frames.fresh(crate::server::LOOK_LIMIT).await; }
    let before = seen(b).await;
    if before != Seen::Picture && s["cec"] == true {
        let (ok, out) = cec(&s, true).await;
        steps.push(json!({"step": "HDMI-CEC power on", "ok": ok, "detail": out}));
        if ok && before == Seen::NoSignal {
            wait_picture(b, Duration::from_secs(30)).await;
        }
    }
    let button_set = s["wake_with_button"] == true && !s["button_command"].as_str().unwrap_or("").is_empty();
    // Before pressing the power button, be sure: a dark loading screen also looks black for a
    // moment, and a press would put a running console to sleep. No signal for 6 s in a row.
    let mut now = seen(b).await;
    if now == Seen::NoSignal && button_set {
        for _ in 0..6 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            now = seen(b).await;
            if now != Seen::NoSignal { break; }
        }
    }
    if now == Seen::NoSignal && button_set {
        if here() && usb_up(b) {
            steps.push(json!({"step": "power button", "ok": false, "detail": "not pressed: the console's USB is up, so it is on (a press would put it to sleep)"}));
        } else {
            let (ok, out) = button(&s).await;
            steps.push(json!({"step": "power button", "ok": ok, "detail": if full { out } else if ok { String::new() } else { "the command failed (details in Settings → Devices → Power and wake)".into() }}));
            if ok {
                wait_picture(b, Duration::from_secs(30)).await;
            }
        }
    }
    // A dimmed screen wakes with any press; B does nothing on the HOME menu.
    if b.hub.status()["connected"] == true && here() {
        let r = b.hub.press(&["B".into()], 100, source, false).await;
        steps.push(json!({"step": "press B (wakes a dimmed screen)", "ok": r.is_ok(), "detail": r.err().map(|e| e.to_string()).unwrap_or_default()}));
    }
    let after = seen(b).await;
    let awake = after == Seen::Picture;
    let msg = match after {
        Seen::Picture => "the console is awake",
        Seen::NoCapture => "no picture from the capture card, so NS2Bench can't tell whether the console is on and didn't press its power button: check the capture card (and that no other app is using it)",
        Seen::NoSignal if steps.is_empty() => "the capture card shows no signal, and no way to wake the console is set up: turn on HDMI-CEC or set a power-button command in Settings → Devices → Power and wake",
        Seen::NoSignal => "the capture card still shows no signal: check the steps below, or press the console's power button",
    };
    b.logs.add("bench", format!("{source}: wake: {msg}"));
    json!({"ok": awake, "picture": awake, "was_awake": before == Seen::Picture, "message": msg, "steps": steps})
}

/// Put the console to sleep over HDMI-CEC.
pub async fn sleep(b: &S) -> anyhow::Result<String> {
    let s = settings(b);
    anyhow::ensure!(s["cec"] == true, "putting the console to sleep needs HDMI-CEC (Settings → Devices → Power and wake)");
    let _one = BUSY.lock().await;
    let (ok, out) = cec(&s, false).await;
    anyhow::ensure!(ok, "{out}");
    Ok(out)
}

pub async fn get_power(State(b): State<S>, h: HeaderMap) -> Json<Value> {
    let mut s = settings(&b);
    let set = !s["button_command"].as_str().unwrap_or("").is_empty();
    let (cec, button) = (s["cec"] == true, s["wake_with_button"] == true);
    // The command may hold a secret (a webhook address): only the page sees it.
    // (without telling its own GET from others, the page never got the command back, and its next
    // save wrote an empty one)
    let page = crate::server::is_page(&h);
    if !page {
        s["button_command"] = Value::Null;
    }
    s["button_command_set"] = set.into();
    // (settings that no console has yet: shown to fill the form, they count once saved for one)
    if page && !set && s["cec"] != true { if let Some(old) = unassigned() { s = old; } }
    Json(json!({"settings": s, "console": b.target().map(|c| c.name()).unwrap_or_default(), "consoles": b.list().len(), "cec_tool": cec_tool().map(|(n, _)| n),
        "can_wake": cec || (button && set), "can_sleep": cec, "can_press_button": set}))
}

pub async fn set_power(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    // The command runs on this computer: never something an agent may set.
    if !crate::server::from_browser(&h) {
        return Err(ApiError(StatusCode::FORBIDDEN, "only the person at the NS2Bench page can change power settings".into()));
    }
    // (no command sent: the saved one stays. Only a page that was shown it can clear it.)
    let mut v = v;
    if !v.is_object() { return Err(bad("power settings must be an object".to_string())); }
    if v.get("button_command").is_none_or(Value::is_null) { v["button_command"] = settings(&b)["button_command"].clone(); }
    let v = validate(&v).map_err(|e| bad(e.to_string()))?;
    let c = b.target()?;
    let mut file = read();
    // (whatever was saved for no console in particular is settled by this choice)
    file = adopted(file.clone(), &c.id).unwrap_or(file);
    file["consoles"][&c.id] = v.clone();
    write(&file).map_err(anyhow::Error::from)?;
    b.logs.add("bench", format!("{}: power settings saved: HDMI-CEC {}, power-button command {}", c.name(),
        if v["cec"] == true { "on" } else { "off" }, if v["button_command"].as_str().unwrap_or("").is_empty() { "not set" } else { "set" }));
    Ok(Json(json!({"ok": true, "settings": v})))
}

/// POST /api/power {"action": "wake" | "sleep" | "button"}
pub async fn post_power(State(b): State<S>, h: HeaderMap, phone: Option<axum::Extension<crate::phone::Phone>>, Json(v): Json<Value>) -> R<Json<Value>> {
    crate::settings::agents_blocked(&b, &h, &v)?;
    let source = crate::server::source_of(&h, &v);
    // The command's output can include what the command holds: only the page sees it.
    let full = crate::server::from_browser(&h) && phone.is_none();
    // (a phone wakes the console, no more: the power button could put a running one to sleep)
    if phone.is_some() && v["action"].as_str().unwrap_or("wake") != "wake" { return Err(ApiError(StatusCode::FORBIDDEN, "a phone can only wake the console".into())); }
    let Ok(_one) = BUSY.try_lock() else {
        return Err(ApiError(StatusCode::CONFLICT, "a power action is already running".into()));
    };
    b.target()?;                             // (a console that isn't there: say so)
    let s = settings(&b);
    match v["action"].as_str().unwrap_or("wake") {
        "wake" => Ok(Json(wake(&b, &source, full).await)),
        "sleep" => {
            if s["cec"] != true {
                return Err(bad("putting the console to sleep needs HDMI-CEC (Settings → Devices → Power and wake)"));
            }
            let (ok, out) = cec(&s, false).await;
            b.logs.add("bench", format!("{source}: sleep over HDMI-CEC: {}", if ok { "sent" } else { "failed" }));
            Ok(Json(json!({"ok": ok, "detail": out})))
        }
        "button" => {
            let (ok, out) = button(&s).await;
            b.logs.add("bench", format!("{source}: power button: {}", if ok { "pressed" } else { "the command failed" }));
            if !ok {
                return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, if full { out } else { "the power-button command failed".into() }));
            }
            Ok(Json(json!({"ok": true, "detail": if full { out } else { String::new() }})))
        }
        other => Err(bad(format!("action must be wake, sleep or button, not {other:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_console_has_its_own_power_button() {
        let old = json!({"cec": true, "button_command": "press-it", "wake_with_button": true});
        assert_eq!(of(&old, "a", 1)["button_command"], "press-it", "one console: the settings are its");
        assert_eq!(of(&old, "a", 2)["button_command"], "", "several: nobody said whose button it is");
        let v = adopted(old, "a").unwrap();
        assert_eq!(of(&v, "a", 2)["button_command"], "press-it");
        assert_eq!(of(&v, "b", 2), fill(&Value::Null), "never the other console's");
        assert_eq!(of(&v, "b", 1), fill(&Value::Null));
        assert!(adopted(v, "b").is_none(), "nothing left to hand out");
    }

    #[test]
    fn settings_are_checked() {
        assert!(validate(&json!({"cec": true, "cec_address": 4, "button_command": "curl -X POST http://ha.local/api/webhook/x"})).is_ok());
        assert!(validate(&json!({"cec_address": 15})).is_err());
        assert!(validate(&json!({"cec_port": "--evil"})).is_err());
        assert!(validate(&json!({"shell": "x"})).is_err());
        assert_eq!(validate(&json!({"button_command": "  x  "})).unwrap()["button_command"], "x");
    }
}

#[cfg(test)]
mod dark_tests {
    #[test]
    fn a_no_signal_screen_is_dark_and_a_console_screen_is_not() {
        // a capture card's "No Signal": black, one short line of yellow text in the middle
        let mut no_signal = image::GrayImage::from_pixel(160, 90, image::Luma([4]));
        for x in 70..90 { for y in 44..47 { no_signal.put_pixel(x, y, image::Luma([180])); } }
        assert!(super::dark(&no_signal));
        // the home screen: grey tiles and icons (measured: mean 53, 46% bright)
        let mut home = image::GrayImage::from_pixel(160, 90, image::Luma([30]));
        for x in 10..150 { for y in 25..60 { home.put_pixel(x, y, image::Luma([70])); } }
        assert!(!super::dark(&home));
        // a dark game scene with a small lit area (a menu, a torch) is still a picture
        let mut scene = image::GrayImage::from_pixel(160, 90, image::Luma([8]));
        for x in 0..40 { for y in 0..20 { scene.put_pixel(x, y, image::Luma([120])); } }
        assert!(!super::dark(&scene));
    }
}
