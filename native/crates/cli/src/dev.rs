//! `ns2bench dev`: the loop of making homebrew. Whenever the built file changes, send it to the
//! console with a command of yours, run a test on it, and say if the console shows an error.
//! NS2Bench itself opens no connection to the console's loader: only your command does.
use crate::{get, post, Res};
use ns2bench_core::client::Client;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};

#[derive(clap::Args)]
pub struct Args {
    /// the file your build makes, e.g. build/app.nro
    file: PathBuf,
    /// command that sends it; {} is the file, e.g. --send "nxlink {}"
    #[arg(long)]
    send: String,
    /// the command stays open after sending (like nxlink -s, which prints what the app says)
    #[arg(long)]
    stays: bool,
    /// open NetLoader in hbmenu before each send (hbmenu has to be on screen)
    #[arg(long)]
    netloader: bool,
    /// test to run after sending: a JSON file or the id of a saved test
    #[arg(long)]
    test: Option<String>,
    /// seconds to wait after sending, before the test (and to watch for an error screen without one)
    #[arg(long, default_value_t = 8)]
    settle: u64,
    /// send the file as it is now, once, and stop (exit code 1 when something failed)
    #[arg(long)]
    once: bool,
}

type Stamp = (u64, Option<SystemTime>);
fn stamp(p: &Path) -> Option<Stamp> { let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?; Some((m.len(), m.modified().ok())) }

/// The file, once it is there and no longer being written, and another one than `last`.
async fn changed(p: &Path, last: Option<Stamp>) -> Stamp {
    let mut before = None;
    loop {
        let now = stamp(p).filter(|s| s.0 > 0);
        if let Some(s) = now { if now == before && now != last { return s; } }
        before = now;
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

/// The file's name as one word of the shell's.
fn quoted(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) { format!("\"{s}\"") } else { format!("'{}'", s.replace('\'', r"'\''")) }
}

async fn crashes(c: &Client) -> Res<Vec<String>> {
    Ok(get(c, "/api/reports").await?["reports"].as_array().into_iter().flatten().filter(|r| r["crash"] == true).filter_map(|r| r["path"].as_str().map(str::to_string)).collect())
}

/// The command that sends, with everything it started: the next round finds nothing in its way.
struct Sender(tokio::process::Child);
impl Drop for Sender {
    fn drop(&mut self) {
        let Some(pid) = self.0.id() else { return };        // (it has ended by itself)
        #[cfg(unix)]
        // SAFETY: a signal to the group made for this child alone.
        unsafe { libc::kill(-(pid as i32), libc::SIGTERM); }
        #[cfg(windows)]
        let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
}

/// One round; Ok(false): something failed, and it was said.
async fn round(c: &Client, a: &Args, file: &Path) -> Res<bool> {
    let before = crashes(c).await?;
    if a.netloader {
        let r = post(c, "/api/navigate", json!({"route": "netloader", "source": "cli"})).await?;
        if r["arrived"] != true { println!("FAIL NetLoader didn't open; nothing was sent"); return Ok(false); }
    }
    let line = a.send.replace("{}", &quoted(file));
    println!("sending: {line}");
    #[cfg(windows)]
    let mut cmd = { let mut x = tokio::process::Command::new("cmd"); x.raw_arg("/S /C").raw_arg(format!("\"{line}\"")); x };
    #[cfg(not(windows))]
    let mut cmd = { let mut x = tokio::process::Command::new("sh"); x.arg("-c").arg(&line); x };
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = Sender(cmd.stdin(std::process::Stdio::null()).kill_on_drop(true).spawn().map_err(|e| format!("{line}: {e}"))?);
    let failed = |s: std::process::ExitStatus| println!("FAIL the command that sends the file failed ({s})");
    // The file has to be there before anything is tested, however long that takes.
    let mut done = None;
    if !a.stays {
        let s = child.0.wait().await.map_err(|e| e.to_string())?;
        if !s.success() { failed(s); return Ok(false); }
        done = Some(s);
    }
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(a.settle) {
        if done.is_none() {
            done = child.0.try_wait().map_err(|e| e.to_string())?;
            if let Some(s) = done.filter(|s| !s.success()) { failed(s); return Ok(false); }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut ok = true;
    if let Some(t) = &a.test {
        let mut body = json!({"stop_on_fail": true});
        if t.ends_with(".json") { body["test"] = serde_json::from_str::<Value>(&std::fs::read_to_string(t).map_err(|e| format!("{t}: {e}"))?).map_err(|e| format!("{t}: {e}"))?; } else { body["id"] = t.as_str().into(); }
        let r = post(c, "/api/test", body).await?;
        ok = r["passed"] == true;
        println!("{} {} in {} s", if ok { "PASS" } else { "FAIL" }, r["name"].as_str().unwrap_or("test"), r["duration_s"]);
        if let Some(s) = r["steps"].as_array().into_iter().flatten().find(|s| s["ok"] != true && s["optional"] != true) { println!("  step {}. {}: {}", s["n"], s["step"], s["detail"].as_str().unwrap_or("")); }
        if !ok { println!("  {}", r["dir"].as_str().unwrap_or("")); }
    }
    if done.is_none() { if let Some(s) = child.0.try_wait().map_err(|e| e.to_string())?.filter(|s| !s.success()) { ok = false; failed(s); } }
    for new in crashes(c).await?.iter().filter(|p| !before.contains(p)) { ok = false; println!("CRASH the console shows an error: {new}"); }
    if ok && a.test.is_none() { println!("sent; no error screen"); }
    Ok(ok)
}

pub async fn run(c: &Client, a: Args) -> Res<ExitCode> {
    // (Ctrl+C ends the command that sends as well: it is in a group of its own)
    tokio::select! { r = watch(c, a) => r, _ = tokio::signal::ctrl_c() => Ok(ExitCode::from(130)) }
}

async fn watch(c: &Client, a: Args) -> Res<ExitCode> {
    if !a.send.contains("{}") { return Err("--send needs {} where the file goes, e.g. --send \"nxlink {}\"".into()); }
    let file = std::path::absolute(&a.file).map_err(|e| e.to_string())?;
    // (a missing engine is told now, not after the first build)
    get(c, "/api/health").await?;
    if a.once {
        if stamp(&file).is_none() { return Err(format!("{}: no such file", file.display())); }
        return Ok(ExitCode::from(u8::from(!round(c, &a, &file).await?)));
    }
    println!("watching {} (Ctrl+C stops)", file.display());
    let mut last = stamp(&file);
    loop {
        last = Some(changed(&file, last).await);
        println!("\n{} changed", file.file_name().unwrap_or_default().to_string_lossy());
        if let Err(e) = round(c, &a, &file).await { println!("FAIL {e}"); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn waits_until_the_file_is_written() {
        let p = std::env::temp_dir().join(format!("ns2bench-dev-{}.nro", std::process::id()));
        std::fs::write(&p, "one").unwrap();
        let first = stamp(&p);
        assert!(tokio::time::timeout(Duration::from_millis(1300), changed(&p, first)).await.is_err(), "nothing changed");
        std::fs::write(&p, "another").unwrap();
        let now = tokio::time::timeout(Duration::from_secs(20), changed(&p, first)).await;
        std::fs::remove_file(&p).unwrap();
        assert_eq!(now.unwrap().0, 7);
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn what_the_command_started_ends_with_it() {
        let mark = std::env::temp_dir().join(format!("ns2bench-dev-child-{}", std::process::id()));
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(format!("(sleep 2; touch '{}') & wait", mark.display())).process_group(0);
        let s = Sender(c.kill_on_drop(true).spawn().unwrap());
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(s);
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let left = mark.exists();
        let _ = std::fs::remove_file(&mark);
        assert!(!left);
    }
    #[cfg(unix)]
    #[test]
    fn names_with_quotes_stay_one_word() { assert_eq!(quoted(Path::new("/a b/it's.nro")), r"'/a b/it'\''s.nro'"); }
}
