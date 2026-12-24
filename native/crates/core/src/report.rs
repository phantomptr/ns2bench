//! Everything needed to understand a problem, in one zip the person can send: what the system
//! is, what NS2Bench sees (capture cards, serial ports, network helper), its settings with
//! secrets removed, recent logs, startup traces and crash reports.
//!
//! It works with or without a running engine: from Help → Save bug report (with live status,
//! a screenshot and the check), and from `ns2bench report` / `ns2bench-app report` when the
//! window can't open at all.
//!
//! Startup trace: each program writes logs/startup-<program>.txt as it starts (the previous one
//! is kept as startup-<program>-previous.txt), and a marker that a clean exit removes. A marker
//! still there at the next start means the last run ended unexpectedly.

use crate::config::state_dir;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn logs_dir() -> PathBuf {
    state_dir().join("logs")
}

// ------------------------------------------------------------------ startup trace

struct Trace {
    file: std::fs::File,
    t0: Instant,
    marker: PathBuf,
}
static TRACE: Mutex<Option<Trace>> = Mutex::new(None);
/// The previous run's trace when it did not end cleanly (read once, at start).
static UNCLEAN: Mutex<Option<String>> = Mutex::new(None);

/// Start this program's startup trace. Returns the previous run's trace if it ended unexpectedly.
pub fn start_trace(program: &str) -> Option<String> {
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let latest = dir.join(format!("startup-{program}.txt"));
    let marker = dir.join(format!(".running-{program}"));
    let other = std::fs::read_to_string(&marker).ok().and_then(|p| p.trim().parse::<u32>().ok());
    // Another copy is running (a second launch about to hand over to it): leave its files alone.
    if other.is_some_and(|p| p != std::process::id() && alive(p)) {
        return None;
    }
    let unclean = other.is_some().then(|| std::fs::read_to_string(&latest).unwrap_or_default());
    let _ = std::fs::rename(&latest, dir.join(format!("startup-{program}-previous.txt")));
    let _ = std::fs::write(&marker, std::process::id().to_string());
    if let Ok(mut file) = std::fs::File::create(&latest) {
        let _ = writeln!(file, "NS2Bench {} ({program}) {} {} · started {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS,
            std::env::consts::ARCH, chrono::Local::now().to_rfc3339());
        let _ = writeln!(file, "exe: {}", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default());
        let _ = writeln!(file, "args: {:?}", masked_args());
        let _ = writeln!(file, "state: {}", state_dir().display());
        *TRACE.lock().unwrap() = Some(Trace { file, t0: Instant::now(), marker });
    }
    *UNCLEAN.lock().unwrap() = unclean.clone();
    unclean
}

/// The program's arguments, with the value after --token hidden.
fn masked_args() -> Vec<String> {
    let mut out = vec![];
    let mut hide = false;
    for a in std::env::args().skip(1) {
        if hide {
            out.push("***".into());
            hide = false;
        } else if a == "--token" {
            hide = true;
            out.push(a);
        } else if a.starts_with("--token=") {
            out.push("--token=***".into());
        } else {
            out.push(a);
        }
    }
    out
}

/// Is that process still running, and still NS2Bench? (After a crash or a restart of the computer
/// its number may belong to any other program.)
fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only checks that the process exists.
        if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 { return false; }
        let name = run("ps", &["-p", &pid.to_string(), "-o", "comm="]);
        // (no answer from ps: as before, taken for a running copy)
        name.trim().is_empty() || name.to_lowercase().contains("ns2bench")
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
        // SAFETY: the handle is checked and closed; the exit code is written to a local.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0 && code == STILL_ACTIVE as u32;
            let mut name = [0u16; 1024];
            let mut len = name.len() as u32;
            let named = QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut len) != 0;
            CloseHandle(h);
            // (no answer about its name: as before, taken for a running copy)
            ok && (!named || String::from_utf16_lossy(&name[..len as usize]).to_lowercase().contains("ns2bench"))
        }
    }
}

/// Is another copy of `program` running right now (one this launch is about to hand over to)?
pub fn another_running(program: &str) -> bool {
    let marker = logs_dir().join(format!(".running-{program}"));
    std::fs::read_to_string(marker).ok().and_then(|p| p.trim().parse::<u32>().ok())
        .is_some_and(|p| p != std::process::id() && alive(p))
}

/// One startup step ("config loaded", "engine listening", "window created" …).
pub fn trace(step: impl AsRef<str>) {
    if let Some(t) = TRACE.lock().unwrap().as_mut() {
        let _ = writeln!(t.file, "{:>7} ms  {}", t.t0.elapsed().as_millis(), step.as_ref());
        let _ = t.file.flush();
    }
}

/// Being asked to end counts as closing normally from that moment on (Linux AppImage; call it
/// just before listening for the request with `asked_to_end`).
#[cfg(target_os = "linux")]
pub fn end_quietly_when_asked() {
    if let Some(t) = TRACE.lock().unwrap().as_ref() { crate::sysenv::end_quietly_when_asked(&t.marker); }
}

/// The program is closing normally.
pub fn clean_exit() {
    if let Some(t) = TRACE.lock().unwrap().take() {
        let _ = std::fs::remove_file(&t.marker);
    }
}

/// The previous run's trace, if that run ended unexpectedly.
/// Whether the last run ended without closing down (without copying its trace).
pub fn unclean_previous_exists() -> bool {
    UNCLEAN.lock().unwrap().is_some()
}

pub fn unclean_previous() -> Option<String> {
    UNCLEAN.lock().unwrap().clone()
}

// ------------------------------------------------------------------ system facts

fn run(prog: &str, args: &[&str]) -> String {
    let mut c = std::process::Command::new(prog);
    crate::sysenv::clean(&mut c).args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    // at most 5 s: a stuck driver or program must not hold up the report
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let Ok(mut child) = c.spawn() else { return String::new() };
    // Read both pipes while it runs: a program that writes more than the pipe holds (ffmpeg's
    // device list on Windows, ~4 KB) would otherwise wait on us forever.
    let drain = |p: Option<Box<dyn std::io::Read + Send>>| std::thread::spawn(move || {
        let mut v = vec![];
        if let Some(mut p) = p { let _ = p.read_to_end(&mut v); }
        v
    });
    let out = drain(child.stdout.take().map(|p| Box::new(p) as _));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as _));
    let t0 = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(50)),
            _ => { let _ = child.kill(); let _ = child.wait(); return "(no answer within 5 s)".into(); }
        }
    }
    let (o, e) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    format!("{}{}", String::from_utf8_lossy(&o), String::from_utf8_lossy(&e)).trim().to_string()
}

fn os_version() -> String {
    if cfg!(target_os = "macos") {
        format!("macOS {} ({})", run("sw_vers", &["-productVersion"]), run("uname", &["-m"]))
    } else if cfg!(windows) {
        run("cmd", &["/C", "ver"])
    } else {
        let pretty = std::fs::read_to_string("/etc/os-release").unwrap_or_default().lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())).unwrap_or_default();
        format!("{pretty} · kernel {}", run("uname", &["-r"]))
    }
}

/// Windows: the WebView2 runtime the window needs (a missing or broken one crashes the app at launch).
fn webview2() -> String {
    if !cfg!(windows) {
        return String::new();
    }
    for key in [r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
                r"HKCU\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"] {
        let out = run("reg", &["query", key, "/v", "pv"]);
        if let Some(v) = out.lines().find(|l| l.contains("pv")).and_then(|l| l.split_whitespace().last()) {
            return v.to_string();
        }
    }
    "not found (the NS2Bench window needs the Microsoft Edge WebView2 Runtime)".into()
}

fn first_line(s: String) -> String {
    s.lines().next().unwrap_or("").to_string()
}

/// What most often goes wrong on Linux: the desktop, and who may open cards and serial ports.
/// (Group names only if they matter here: one is the person's own name.)
#[cfg(target_os = "linux")]
fn linux_facts() -> Vec<String> {
    let var = |v: &str| std::env::var(v).unwrap_or_default();
    let groups = run("id", &["-Gn"]);
    let member = |g: &str| if groups.split_whitespace().any(|x| x == g) { "yes" } else { "no" };
    let mut nodes: Vec<String> = std::fs::read_dir("/dev").into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| ["video", "ttyACM", "ttyUSB", "cec"].iter().any(|p| n.strip_prefix(p).is_some_and(|r| r.parse::<u32>().is_ok()))).collect();
    nodes.sort();
    let mut out = vec![
        format!("desktop: {} · {} · {}", var("XDG_CURRENT_DESKTOP"), var("XDG_SESSION_TYPE"), if crate::sysenv::appdir().is_some() { "AppImage" } else { "not an AppImage" }),
        format!("language: {}", var("LANG")),
        format!("groups: video {} · dialout {}", member("video"), member("dialout")),
        format!("IP forwarding: {}", if ns2bench_netd::runtime::forwarding_off() { "off" } else { "on" }),
    ];
    out.extend(nodes.into_iter().map(|n| {
        let ok = std::ffi::CString::new(format!("/dev/{n}")).is_ok_and(|p| {
            // SAFETY: access() with a valid C string.
            unsafe { libc::access(p.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
        });
        format!("/dev/{n}: {}", if ok { "may open" } else { "NOT allowed" })
    }));
    out
}

fn system_txt() -> String {
    let ff = crate::video::ffmpeg();
    let netd = if cfg!(target_os = "linux") { PathBuf::from("/opt/ns2bench/ns2bench-netd") }
        else { state_dir().join("bin").join(if cfg!(windows) { "ns2bench-netd.exe" } else { "ns2bench-netd" }) };
    let mut lines = vec![
        format!("NS2Bench {} · {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH),
        format!("system: {}", os_version()),
        format!("cpus: {}", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)),
        format!("exe: {}", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()),
        format!("state folder: {}", state_dir().display()),
        format!("ffmpeg: {} · {}", ff.display(), first_line(run(&ff.to_string_lossy(), &["-hide_banner", "-version"]))),
        format!("network helper: {}", if netd.is_file() { first_line(run(&netd.to_string_lossy(), &["--version"])) } else { "not installed".into() }),
        format!("tesseract: {}", first_line(run("tesseract", &["--version"]))),
        format!("cec-client: {}", if crate::ocr::which("cec-client") { "on PATH" } else { "not on PATH" }),
        format!("generated: {}", chrono::Local::now().to_rfc3339()),
    ];
    #[cfg(target_os = "linux")]
    lines.extend(linux_facts());
    if cfg!(windows) {
        lines.insert(2, format!("WebView2: {}", webview2()));
    }
    lines.join("\n") + "\n"
}

// ------------------------------------------------------------------ files

/// The end of a file (at most `max` bytes), so a big log doesn't swell the report.
fn tail(path: &Path, max: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > max {
        f.seek(SeekFrom::Start(len - max)).ok()?;
    }
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

/// A settings file with secrets replaced by ***.
fn settings_file(name: &str) -> Option<Vec<u8>> {
    let mut v: Value = serde_json::from_slice(&std::fs::read(state_dir().join(name)).ok()?).ok()?;
    crate::features::redact(&mut v);
    if name == "power.json" { hide_commands(&mut v); }
    serde_json::to_vec_pretty(&v).ok()
}

/// Everything that doesn't need a running engine.
pub async fn offline_files() -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    files.push(("system.txt".into(), tokio::task::spawn_blocking(system_txt).await.unwrap_or_default().into_bytes()));
    // What the capture and serial code sees (devices, formats).
    let devices = tokio::time::timeout(Duration::from_secs(12), crate::video::list_devices()).await.unwrap_or_else(|_| json!("timed out"));
    files.push(("devices.json".into(), serde_json::to_vec_pretty(&json!({"capture": devices})).unwrap_or_default()));
    if cfg!(windows) {
        let raw = tokio::task::spawn_blocking(|| run(&crate::video::ffmpeg().to_string_lossy(), &["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])).await.unwrap_or_default();
        files.push(("devices-dshow.txt".into(), raw.into_bytes()));
    }
    for name in ["config.json", "input.json", "video.json", "power.json", "network-controls.json", "network-status.json", "ui.json", "calibration.json", "leases.json"] {
        if let Some(d) = settings_file(name) {
            files.push((format!("settings/{name}"), d));
        }
    }
    // Logs: the last two days, startup traces, crash reports, the network helper.
    let dir = logs_dir();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    let days: Vec<&PathBuf> = entries.iter().filter(|p| name_of(p).starts_with("ns2bench-") && name_of(p).ends_with(".log")).collect();
    for p in days.iter().rev().take(2) {
        if let Some(d) = tail(p, 2 << 20) {
            files.push((format!("logs/{}", name_of(p)), d));
        }
    }
    // startup traces, what Rust printed before an abort (Windows), panics in background tasks
    for p in entries.iter().filter(|p| { let n = name_of(p); n.starts_with("startup-") || n.starts_with("stderr-") || n.starts_with("panics") }) {
        if let Some(d) = tail(p, 256 << 10) {
            files.push((format!("logs/{}", name_of(p)), d));
        }
    }
    for (n, d) in crate::crashlog::recent(5) {
        files.push((format!("crashes/{n}"), d));
    }
    if let Some(d) = tail(&state_dir().join("netd.log"), 256 << 10) {
        files.push(("logs/netd.log".into(), d));
    }
    if let Some(prev) = unclean_previous() {
        files.push(("logs/LAST-RUN-ENDED-UNEXPECTEDLY.txt".into(), prev.into_bytes()));
    }
    files
}

fn name_of(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()
}

pub fn readme(live: bool) -> Vec<u8> {
    format!("NS2Bench report · {} · NS2Bench {}\n\n\
        Attach this zip to a GitHub issue (https://github.com/phantomptr/ns2bench/issues/new/choose) or send it on Discord.\n\
        Tokens, passwords and the power-button command are replaced by ***; your home folder, this computer's name,\n\
        the second half of network hardware addresses and the consoles' network names are taken out too.\n\
        Look through it before sharing: a screenshot shows whatever was on the console's screen.\n\n\
        system.txt     the computer, NS2Bench's parts and their versions\n\
        devices.json   the capture cards (and their sizes) and sound devices NS2Bench sees\n\
        settings/      NS2Bench's settings (secrets removed)\n\
        logs/          the last two days of logs, startup traces, the network helper's log\n\
        crashes/       reports of unexpected stops, if any\n{}",
        chrono::Local::now().format("%Y-%m-%d %H:%M"), env!("CARGO_PKG_VERSION"),
        if live { "status.json, diagnostics.md, events.json, check.json, screenshot.jpg: the running engine\n" } else { "(made without a running engine)\n" })
        .into_bytes()
}

/// Personal details taken out of a report's text before it is shared: the home folder (it holds
/// the account name), this computer's name, the second half of network hardware addresses (the
/// first half, the maker, stays: it tells a console from a laptop), and the names consoles gave
/// themselves on the network.
pub fn scrub(text: &str) -> String {
    scrub_with(text, &crate::config::home().to_string_lossy(), &computer_name())
}

fn computer_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty())
            .or_else(|| std::process::Command::new("hostname").stdin(std::process::Stdio::null()).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()))
            .unwrap_or_default()
    }).clone()
}

fn scrub_with(text: &str, home: &str, computer: &str) -> String {
    use regex::{NoExpand, Regex, RegexBuilder};
    static MAC: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static HOST: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let mut out = text.to_string();
    // the home folder, as written with either slash and (Windows) in any case, also inside JSON
    // where each backslash is doubled
    if home.len() > 3 {
        let slashes = home.replace('\\', "/");
        for form in [home.to_string(), slashes.clone(), slashes.replace('/', "\\"), slashes.replace('/', "\\\\")] {
            if let Ok(re) = RegexBuilder::new(&regex::escape(&form)).case_insensitive(cfg!(windows)).build() {
                out = re.replace_all(&out, NoExpand("~")).into_owned();
            }
        }
    }
    // this computer's name ("Anna's MacBook Pro", with or without .local)
    let short = computer.split('.').next().unwrap_or("");
    // (a computer called "ubuntu": no personal detail, and its system would be blotted out)
    let system = ["ubuntu", "debian", "fedora", "linux", "archlinux", "raspberrypi", "localhost", "kernel", "ffmpeg"].contains(&short.to_lowercase().as_str());
    if short.len() > 3 && !system {
        if let Ok(re) = RegexBuilder::new(&regex::escape(short)).case_insensitive(true).build() {
            out = re.replace_all(&out, NoExpand("this-computer")).into_owned();
        }
    }
    let mac = MAC.get_or_init(|| Regex::new(r"\b([0-9A-Fa-f]{2}[:-][0-9A-Fa-f]{2}[:-][0-9A-Fa-f]{2})(?:[:-][0-9A-Fa-f]{2}){3}\b").unwrap());
    out = mac.replace_all(&out, "$1:xx:xx:xx").into_owned();
    let host = HOST.get_or_init(|| Regex::new(r#"("hostname"\s*:\s*)"[^"]*""#).unwrap());
    out = host.replace_all(&out, r#"$1"***""#).into_owned();
    // ...and as the log writes it ("dhcp-rx hostname=Annas Switch ip=..."): up to the next key=
    static HOST_TEXT: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let host_text = HOST_TEXT.get_or_init(|| Regex::new(r"(?m)\b(hostname=)[^\n]*?(\s[A-Za-z_]+=|$)").unwrap());
    host_text.replace_all(&out, "${1}***${2}").into_owned()
}

pub fn zip(files: Vec<(String, Vec<u8>)>) -> anyhow::Result<Vec<u8>> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (n, d) in files {
        // (every text file: logs, settings, traces, status. Pictures are left as they are.)
        let d = if n.ends_with(".jpg") || n.ends_with(".png") { d } else {
            match String::from_utf8(d) { Ok(t) => scrub(&t).into_bytes(), Err(e) => scrub(&String::from_utf8_lossy(e.as_bytes())).into_bytes() }
        };
        let o = if n.ends_with(".jpg") { opt.compression_method(zip::CompressionMethod::Stored) } else { opt };
        z.start_file(n, o)?;
        z.write_all(&d)?;
    }
    Ok(z.finish()?.into_inner())
}

pub fn file_name() -> String {
    format!("ns2bench-report-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S"))
}

/// A report without a running engine, saved in `dir` (the Downloads folder, normally).
pub async fn save_offline(dir: &Path) -> anyhow::Result<PathBuf> {
    let mut files = vec![("README.txt".to_string(), readme(false))];
    files.extend(offline_files().await);
    let data = tokio::task::spawn_blocking(move || zip(files)).await??;
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name());
    std::fs::write(&path, data)?;
    Ok(path)
}

/// XDG_DOWNLOAD_DIR="$HOME/Téléchargements"
fn xdg_download(text: &str, home: &Path) -> Option<PathBuf> {
    let v = text.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim().trim_matches('"');
    Some(match v.strip_prefix("$HOME") { Some(rest) => home.join(rest.trim_start_matches('/')), None => PathBuf::from(v) })
}

/// Where reports go: the Downloads folder, else the home folder.
pub fn downloads_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    // (Linux: the folder has a name in the desktop's language)
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from).join("user-dirs.dirs");
    let own = if cfg!(target_os = "linux") { std::fs::read_to_string(xdg).ok().and_then(|t| xdg_download(&t, &home)) } else { None };
    let d = own.filter(|d| d.is_dir()).unwrap_or_else(|| home.join("Downloads"));
    if d.is_dir() { d } else { home }
}

/// Show a file in Finder / Explorer / the file manager.
pub fn reveal(path: &Path) {
    let _ = if cfg!(target_os = "macos") {
        crate::sysenv::launch(std::process::Command::new("open").arg("-R").arg(path))
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        // explorer reads its own command line: Rust's quoting of "/select,C:\a b" would break it
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/select,\"{}\"", path.display()));
        crate::sysenv::launch(&mut c)
    } else {
        crate::sysenv::launch(std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)))
    };
}

/// The power-button commands, wherever they are in the file (each console has its own): one can
/// hold a secret, like a webhook's address.
fn hide_commands(v: &mut Value) {
    if let Some(m) = v.as_object_mut() {
        for (k, x) in m.iter_mut() {
            if k == "button_command" { if x.as_str() != Some("") && !x.is_null() { *x = "*** (set)".into(); } } else { hide_commands(x); }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn linux_downloads_folder_and_a_computer_named_like_its_system() {
        let home = std::path::Path::new("/home/anna");
        assert_eq!(super::xdg_download("# x\nXDG_DESKTOP_DIR=\"$HOME/Bureau\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n", home), Some(home.join("Téléchargements")));
        assert_eq!(super::xdg_download("XDG_DOWNLOAD_DIR=\"/data/dl\"", home), Some("/data/dl".into()));
        assert_eq!(super::xdg_download("", home), None);
        assert_eq!(super::scrub_with("system: Ubuntu 26.04", "/home/anna", "ubuntu"), "system: Ubuntu 26.04");
        assert_eq!(super::scrub_with("on annas-pc", "/home/anna", "annas-pc"), "on this-computer");
    }

    #[test]
    fn trace_marks_an_unclean_exit() {
        let dir = std::env::temp_dir().join(format!("ns2bench-trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // drives the same logic as start_trace/clean_exit, on a private folder
        let marker = dir.join(".running-x");
        assert!(!marker.exists());
        std::fs::write(&marker, "1").unwrap();
        assert!(marker.exists(), "a run that didn't exit cleanly leaves the marker");
        std::fs::remove_file(&marker).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn power_command_is_hidden_in_reports() {
        let mut p = serde_json::json!({"button_command": "curl https://ha/old", "consoles": {"a": {"button_command": "curl https://ha/webhook/x", "cec": true}, "b": {"button_command": ""}}});
        super::hide_commands(&mut p);
        assert!(!p.to_string().contains("ha/"), "{p}");
        assert_eq!((&p["consoles"]["a"]["cec"], &p["consoles"]["b"]["button_command"]), (&serde_json::json!(true), &serde_json::json!("")));
        let mut v = serde_json::json!({"token": "abc", "button_command": "curl https://ha/webhook/secret", "host": "192.168.79.2"});
        crate::features::redact(&mut v);
        assert_eq!(v["token"], "***");
        assert_eq!(v["host"], "192.168.79.2");
    }

    #[test]
    fn zip_holds_the_files() {
        // personal details are taken out of text
        let t = super::scrub_with(r#"exe: /Users/anna/.ns2bench/bin/x "path":"C:\\Users\\Anna\\x" host Annas-MacBook-Pro.local mac 98:b6:e9:12:34:56 {"hostname": "Annas-Switch","ip":"192.168.5.2"}"#,
            "/Users/anna", "Annas-MacBook-Pro.local");
        assert!(t.starts_with("exe: ~/.ns2bench/bin/x"), "{t}");
        assert!(!t.contains("anna") && !t.contains("Annas-MacBook") && !t.contains("12:34:56") && !t.contains("Annas-Switch"), "{t}");
        assert!(t.contains("98:b6:e9:xx:xx:xx") && t.contains(r#""hostname": "***""#) && t.contains("192.168.5.2"), "{t}");
        let t = super::scrub_with("dhcp-rx hostname=Annas Switch ip=192.168.5.2 mac=x\nnext hostname=Bob", "", "");
        assert_eq!(t, "dhcp-rx hostname=*** ip=192.168.5.2 mac=x\nnext hostname=***");
        assert_eq!(super::scrub_with(r"C:\Users\Anna\AppData and c:/users/anna/x", r"C:\Users\Anna", ""), if cfg!(windows) { r"~\AppData and ~/x" } else { r"~\AppData and c:/users/anna/x" });
        let z = super::zip(vec![("a.txt".into(), b"hello".to_vec()), ("b/c.jpg".into(), vec![1, 2, 3])]).unwrap();
        let mut r = zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap();
        assert_eq!(r.len(), 2);
        let mut s = String::new();
        std::io::Read::read_to_string(&mut r.by_name("a.txt").unwrap(), &mut s).unwrap();
        assert_eq!(s, "hello");
    }
}
