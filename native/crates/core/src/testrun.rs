//! Run a test file against the live console and write a report.
//! Steps: everything `sequence` takes, plus navigate, ensure, expect_screen, expect_text,
//! wait_text, expect_gone, screenshot, probe, note (see the README).
//! Reports go to ~/.ns2bench/reports/<time>-<name>/: report.json, report.md, screenshots, logs.txt,
//! and on failure a screenshot, the screen text and a clip of the moments before.

use crate::bench::Bench;
use crate::ocr::{self, Line};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What a test step can do besides the steps of a sequence.
pub const ACTIONS: &[&str] = &["navigate", "ensure", "expect_screen", "expect_text", "wait_text", "expect_gone", "screenshot", "probe", "select", "wait_screen", "expect_picture"];

pub fn reports_dir() -> PathBuf {
    crate::config::state_dir().join("reports")
}

pub fn slug(text: &str) -> String {
    let re = regex::Regex::new("[^a-z0-9]+").unwrap();
    let s: String = re.replace_all(&text.to_lowercase(), "-").trim_matches('-').chars().take(40).collect();
    if s.is_empty() { "test".into() } else { s }
}

async fn wait_for(b: &Bench, timeout_ms: u64, check: impl Fn(&[Line]) -> (bool, String)) -> Result<(bool, String)> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.min(300_000));
    loop {
        match b.read_screen(None, false).await {
            Ok(lines) => {
                let (ok, detail) = check(&lines);
                if ok || Instant::now() > deadline { return Ok((ok, detail)); }
            }
            // (no picture for a moment, as when the console changes its resolution: look again)
            Err(e) => if Instant::now() > deadline { return Err(e); },
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

async fn run_step(b: &Bench, step: &Value, dir: &Path, shots: &mut Vec<String>, source: &str) -> Result<(bool, String)> {
    let t = crate::args::whole(step, "timeout_ms")?;
    let s = |k: &str| step[k].as_str().map(str::to_string);
    if let Some(r) = s("navigate") {
        let r = b.navigate(&r, source).await?;
        let screens: Vec<String> = crate::server::strs(&r["screens"]);
        return Ok((r["arrived"].as_bool() == Some(true), format!("screens: {}", if screens.is_empty() { "unknown".into() } else { screens.join(", ") })));
    }
    if let Some(sc) = s("ensure") {
        b.ensure(&sc, source).await?;
        return Ok((true, "ok".into()));
    }
    if let Some(want) = s("expect_screen") {
        return wait_for(b, t.unwrap_or(4000), |ls| {
            let c = b.classify(ls);
            (c.contains(&want), format!("screens: {}", if c.is_empty() { "unknown".into() } else { c.join(", ") }))
        }).await;
    }
    if let Some(text) = s("expect_text").or_else(|| s("wait_text")) {
        let re = step["regex"].as_bool().unwrap_or(false);
        let default = if step.get("expect_text").is_some() { 4000 } else { 15000 };
        let (ok, _) = wait_for(b, t.unwrap_or(default), |ls| {
            let hit = ocr::matches(ls, &text, re).is_some();
            (hit, String::new())
        }).await?;
        return Ok((ok, format!("{text:?}: {}", if ok { "found" } else { "not found" })));
    }
    if let Some(text) = s("expect_gone") {
        let (ok, _) = wait_for(b, t.unwrap_or(4000), |ls| (ocr::matches(ls, &text, step["regex"] == true).is_none(), String::new())).await?;
        return Ok((ok, if ok { format!("{text:?} gone") } else { format!("{text:?}: still visible") }));
    }
    if let Some(text) = s("select") {
        let r = crate::select::go_to(b, &text, step["regex"] == true, step["direction"].as_str(), crate::args::whole(step, "max")?.unwrap_or(40), step["then"].as_str(), source).await?;
        let ok = r["found"] == true;
        return Ok((ok, if ok { format!("{:?} in {} moves", r["text"].as_str().unwrap_or(""), r["moves"]) } else { r["message"].as_str().unwrap_or("not found").to_string() }));
    }
    if let Some(text) = s("expect_picture") {
        let jpeg = crate::picture::jpeg_of(&text)?;
        let want = crate::picture::small(&jpeg)?;
        let region = ocr::parse_region(&step["region"])?;
        let most = crate::args::num(step, "tolerance")?.unwrap_or(crate::picture::TOLERANCE);
        let c = b.target()?;
        c.frames.fresh(crate::server::LOOK_LIMIT).await;
        let deadline = Instant::now() + Duration::from_millis(t.unwrap_or(4000).min(300_000));
        let (mut best, mut seq, mut seen) = (f64::MAX, 0, false);
        loop {
            // (a picture that is there already counts too)
            if let Ok(f) = crate::calib::next_frame(&c.frames, seq, Duration::from_millis(500)).await {
                seq = f.seq;
                let now = tokio::task::spawn_blocking(move || crate::picture::small(&f.jpeg)).await??;
                best = best.min(crate::picture::difference(&want, &now, region));
                seen = true;
            }
            if best <= most || Instant::now() > deadline { break; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !seen { return Ok((false, "no video".into())); }
        let ok = best <= most;
        if !ok {
            let name = format!("{:02}-expected.jpg", shots.len() + 1);
            if keep(b, &dir.join(&name), &jpeg) { shots.push(name); }
        }
        return Ok((ok, format!("the picture {} (difference {best}, allowed {most})", if ok { "matches" } else { "is different" })));
    }
    if let Some(until) = s("wait_screen") {
        let r = crate::calib::wait_screen(&b.target()?.frames, &until, Duration::from_millis(t.unwrap_or(5000)), 500, None).await?;
        // (a screen that never rests, like a video, is no failure; one that should change and doesn't is)
        let ok = r["ok"] == true || until == "stable";
        return Ok((ok, format!("{} after {} ms", if r["ok"] == true { &until } else { "timed out" }, r["waited_ms"])));
    }
    if step.get("screenshot").is_some() {
        b.target()?.frames.fresh(crate::server::LOOK_LIMIT).await;
        let Some(f) = b.target()?.frames.latest() else { return Ok((false, "no video".into())) };
        let label = step["screenshot"].as_str().map(str::to_string).unwrap_or_else(|| step["screenshot"].to_string());
        let name = format!("{:02}-{}.jpg", shots.len() + 1, slug(&label));
        if !keep(b, &dir.join(&name), &f.jpeg) { return Ok((false, "the screenshot could not be saved (is the disk full?)".into())); }
        shots.push(name.clone());
        return Ok((true, name));
    }
    if step.get("probe").is_some() {
        let buttons = crate::args::some_names(step, "probe")?;
        let r = crate::calib::probe(b, &buttons, crate::args::whole(step, "hold_ms")?.unwrap_or(100), 1500, source).await?;
        let ok = r["changed"].as_bool() == Some(true);
        return Ok((ok, if ok { format!("latency {} ms", r["latency_ms"]) } else { "no visible change".into() }));
    }
    if step.get("wait_ms").is_some() || crate::server::ACTIONS.iter().any(|k| step.get(*k).is_some()) {
        crate::server::run_sequence(b, &json!([step]), source).await?;
        return Ok((true, "ok".into()));
    }
    if let Some(n) = step.get("note") {
        return Ok((true, n.as_str().map(str::to_string).unwrap_or_else(|| n.to_string())));
    }
    bail!("unknown step: {step}")
}

/// (a recording of five minutes with both sticks moving all the time comes to about 6000)
const MAX_STEPS: usize = 10_000;

pub fn steps_of(test: &Value) -> Result<Vec<Value>> {
    let steps = test["steps"].as_array().filter(|s| !s.is_empty()).cloned()
        .ok_or_else(|| anyhow::anyhow!("a test needs a non-empty \"steps\" list"))?;
    anyhow::ensure!(steps.len() <= MAX_STEPS, "a test has at most {MAX_STEPS} steps");
    Ok(steps)
}

/// How long an input step takes by itself, its wait included; None: that is up to the console
/// (a check, reading the screen), and the time after it starts from when it is done.
fn planned_ms(step: &Value, min_press: u64) -> Option<u64> {
    let num = |k: &str| crate::args::whole(step, k).ok().flatten();
    if ACTIONS.iter().any(|k| step.get(*k).is_some()) || step.get("type").is_some() { return None; }
    let held = if step.get("press").is_some() { num("hold_ms").unwrap_or(100).max(min_press) }
        else if step.get("key").is_some() || step.get("click").is_some() { num("hold_ms").unwrap_or(60).max(min_press) }
        else if step.get("stick").is_some() { num("hold_ms").unwrap_or(0) } else { 0 };
    Some(held + num("wait_ms").unwrap_or(0))
}

/// A full folder or disk must not lose the result: said in the log, and the rest goes on.
fn keep(b: &Bench, path: &Path, data: &[u8]) -> bool {
    std::fs::write(path, data).inspect_err(|e| b.logs.error("bench", format!("couldn't write {}: {e}", path.display()))).is_ok()
}

const MOST_REPORTS: usize = 500;
const MOST_REPORT_BYTES: u64 = 5_000_000_000;

pub fn prune() -> usize { prune_reports(&reports_dir(), MOST_REPORTS, MOST_REPORT_BYTES) }

/// Months of runs add up: the oldest results go once there are more than 500, or 5 GB of them.
/// Only folders a run made (they have a report.json); other files there are the person's.
pub fn prune_reports(root: &Path, most: usize, most_bytes: u64) -> usize {
    let mut runs: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| !p.is_symlink() && p.join("report.json").is_file()).collect();
    runs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    let size = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>();
    let (mut total, mut gone) = (0u64, 0);
    for (i, p) in runs.iter().enumerate() {
        total += size(p);
        if i > 0 && (i >= most || total > most_bytes) && std::fs::remove_dir_all(p).is_ok() { gone += 1; }
    }
    gone
}

/// What the page shows of the run (and that there is one); dropped, it is over.
pub struct Running<'a> { b: &'a Bench, _one: tokio::sync::MutexGuard<'a, ()> }
impl Drop for Running<'_> {
    fn drop(&mut self) { self.b.phone.lock().unwrap().started_run = false; *self.b.test_now.lock().unwrap() = None; self.b.hub.person_test.store(false, std::sync::atomic::Ordering::SeqCst); }
}

/// Take the controller for a test or a macro: one at a time.
pub fn begin<'a>(b: &'a Bench, name: &str, id: &Value, steps: usize, source: &str, is_macro: bool) -> Result<Running<'a>> {
    let _one = b.testing.try_lock().map_err(|_| crate::inputs::Conflict("Another test is running: wait for it to finish, or stop it.".into()))?;
    // (one that has ended by itself, in a page that was closed, is in nobody's way)
    if b.hub.record_status().is_some_and(|r| r["ended"].is_null()) { bail!(crate::inputs::Conflict("A test is being recorded: finish the recording first.".into())); }
    b.test_stop.store(false, std::sync::atomic::Ordering::SeqCst);
    *b.test_now.lock().unwrap() = Some(json!({"name": name, "id": id, "step": 0, "steps": steps, "macro": is_macro, "by": source}));
    let run = Running { b, _one };
    if source == "test" {
        b.hub.person_test.store(true, std::sync::atomic::Ordering::SeqCst);
        // (what an agent still held would be played into the test)
        b.hub.clear_agent();
    }
    Ok(run)
}

pub fn progress(b: &Bench, step: usize, round: u64) {
    if let Some(n) = b.test_now.lock().unwrap().as_mut() { n["step"] = step.into(); n["round"] = round.into(); }
}

/// One step and the wait after it. `due`: when the next step is due; waits count from there, so that
/// thousands of short steps don't each add their little delay. (someone stopped it, ok, detail)
/// `n`: its number, to keep a picture of what a check saw (0: keep none).
pub async fn timed_step(b: &Bench, step: &Value, n: usize, dir: &Path, shots: &mut Vec<String>, source: &str, due: &mut Instant) -> (bool, bool, String) {
    // (dropped mid-press, a step lets go of what it holds: see OnDrop in crate::inputs)
    let plan = planned_ms(step, b.hub.min_press());
    let mut bare = step.clone();
    let wait = crate::args::whole(step, "wait_ms").ok().flatten().unwrap_or(0).min(crate::server::MAX_WAIT_MS);
    // (the wait is made below; a step that only waits needs nothing else)
    if let Some(o) = bare.as_object_mut() { o.remove("wait_ms"); }
    let only_wait = step.get("wait_ms").is_some() && plan.is_some() && !crate::server::ACTIONS.iter().any(|k| step.get(*k).is_some());
    let (ok, detail) = if only_wait { (true, "ok".to_string()) } else {
        tokio::select! {
            biased;
            _ = stopped(b) => return (true, false, "stopped".to_string()),
            r = run_step(b, &bare, dir, shots, source) => r.unwrap_or_else(|e| (false, format!("error: {e}"))),
        }
    };
    // (what each check saw, at that moment and not after the wait: to compare runs, see crate::compare)
    if ok && n > 0 && ["expect_text", "wait_text", "expect_screen", "expect_picture", "navigate"].iter().any(|k| step.get(*k).is_some())
        && shots.iter().filter(|s| s.contains("-check-")).count() < 40 {
        if let Some(f) = b.target().ok().and_then(|c| c.frames.latest()) {
            let name = format!("{:02}-check-{n}.jpg", shots.len() + 1);
            if keep(b, &dir.join(&name), &f.jpeg) { shots.push(name); }
        }
    }
    let mut stop = false;
    if ok || step["optional"] == true {
        let now = Instant::now();
        *due = match plan {
            // (far behind, as after a computer that slept: from now on, not a burst to catch up)
            Some(ms) if now < *due + Duration::from_millis(ms + 500) => *due + Duration::from_millis(ms),
            _ => now + Duration::from_millis(wait),
        };
        if *due > now { tokio::select! { biased; _ = stopped(b) => { stop = true; } _ = tokio::time::sleep_until((*due).into()) => {} } }
    }
    (stop, ok, detail)
}

/// Until someone asks for the running test to stop.
async fn stopped(b: &Bench) {
    while !b.test_stop.load(std::sync::atomic::Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(50)).await; }
}

/// A folder of this name that is this run's alone (two runs of a test in one second: "-2").
pub fn new_dir(root: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    for n in 1..1000 {
        let dir = root.join(if n == 1 { name.to_string() } else { format!("{name}-{n}") });
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            r => return r.map(|_| dir).map_err(Into::into),
        }
    }
    bail!("no free report folder for {name}")
}

pub async fn run_test(b: &Bench, test: &Value, source: &str, stop_on_fail: bool) -> Result<Value> {
    let name = test["name"].as_str().unwrap_or("test").to_string();
    let steps = steps_of(test)?;
    // all of it before anything is pressed: a typo is told now, not halfway through
    crate::server::check_steps(&steps, ACTIONS)?;
    let _run = begin(b, &name, &test["id"], steps.len(), source, false)?;
    let dir = new_dir(&reports_dir(), &format!("{}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"), slug(&name)))?;
    let at = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    // (there from the start: a run cut off by a quit or a crash is still listed, as not finished)
    keep(b, &dir.join("report.json"), json!({"name": name, "passed": false, "stopped": true, "unfinished": true, "steps": [], "screenshots": [],
        "at": at, "id": test["id"], "total": steps.len(), "dir": dir.to_string_lossy()}).to_string().as_bytes());
    let log_from = b.logs.seq();
    b.logs.add("bench", format!("test started: {name} ({} steps)", steps.len()));
    let (mut shots, mut results, t0) = (vec![], vec![], Instant::now());
    let mut passed = true;
    let (mut clip_saved, mut stop) = (false, false);
    let (mut failures, mut unsent) = (0, 0);
    let mut due = Instant::now();
    for (i, step) in steps.iter().enumerate() {
        let n = i + 1;
        // Block agents was turned on: stop here instead of failing every remaining step.
        if !matches!(source, "ui" | "test") && b.hub.manual_only.load(std::sync::atomic::Ordering::Relaxed) {
            passed = false;
            results.push(json!({"n": n, "step": step, "ok": false, "detail": "stopped: Block agents was turned on", "ms": 0}));
            break;
        }
        let s0 = Instant::now();
        progress(b, n, 1);
        let plan = planned_ms(step, b.hub.min_press());
        let (stopped, ok, detail) = timed_step(b, step, n, &dir, &mut shots, source, &mut due).await;
        stop |= stopped;
        let optional = step["optional"] == true;
        // typed text stays out of the report (it can be a password), key by key as well
        let shown = match step["type"].as_str() {
            Some(t) => { let mut s = step.clone(); s["type"] = json!(format!("({} characters)", t.chars().count())); s }
            None => {
                let mut s = step.clone();
                for k in ["key", "key_down", "key_up"] { if let Some(n) = step[k].as_str() { s[k] = crate::inputs::shown_key(n).into(); } }
                if step["expect_picture"].is_string() { s["expect_picture"] = "(picture)".into(); }
                s
            }
        };
        results.push(json!({"n": n, "step": shown, "ok": ok, "detail": detail, "ms": s0.elapsed().as_millis() as u64}));
        if optional { results.last_mut().unwrap()["optional"] = true.into(); }
        if stop { passed = false; break; }
        if ok { unsent = 0; }
        // (an optional step may fail: the test goes on, and can still pass)
        if !ok && !optional {
            passed = false;
            failures += 1;
            // Nothing gets through any more (the Bridge is off, the controller moved): thousands of
            // remaining steps would each fail the same way.
            unsent = if plan.is_some() { unsent + 1 } else { 0 };
            if unsent >= 5 && !stop_on_fail {
                results.push(json!({"n": n + 1, "step": {"note": "stopped"}, "ok": false, "detail": "stopped: five presses in a row could not be sent", "ms": 0}));
                break;
            }
            // (a picture of each of the first failures, not gigabytes of them)
            if failures > 20 { if stop_on_fail { break; } continue; }
            if let Some(f) = b.target().ok().and_then(|c| c.frames.latest()) {
                let fname = format!("{:02}-failed-step-{n}.jpg", shots.len() + 1);
                if keep(b, &dir.join(&fname), &f.jpeg) { shots.push(fname); }
            }
            // One clip per run (the first failure): each one is a video encode.
            if !std::mem::replace(&mut clip_saved, true) { if let Ok(c) = b.target() { if let Ok((clip, _)) = c.dvr.save(Some(20.0), Some(dir.join(format!("failed-step-{n}.mp4"))), "failure", Some(&c.audio), Some(b.hub.pads())).await {
                shots.push(clip.file_name().unwrap().to_string_lossy().into());
            } } }
            if failures > 3 { if stop_on_fail { break; } continue; }
            if let Ok(lines) = b.read_screen(None, false).await {
                let _ = std::fs::write(dir.join(format!("failed-step-{n}-screen.txt")), ocr::join(&lines, "\n"));
            }
            if stop_on_fail {
                break;
            }
        }
    }
    // a test that stopped early (a failed step, Block agents) leaves nothing held
    b.hub.release_source(source);
    if passed {
        if let Some(f) = b.target().ok().and_then(|c| c.frames.latest()) {
            let name = format!("{:02}-end.jpg", shots.len() + 1);
            if keep(b, &dir.join(&name), &f.jpeg) { shots.push(name); }
        }
    }
    let logs = b.logs.query(None, log_from, 2000, None);
    let fmt_t = |t: f64| chrono::DateTime::from_timestamp(t as i64, 0).map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string()).unwrap_or_default();
    let duration = (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    let report = json!({"name": name, "passed": passed, "duration_s": duration, "steps": results, "screenshots": shots,
                        "dir": dir.to_string_lossy(), "at": at, "id": test["id"], "stopped": stop, "total": steps.len()});
    // (the list of results reads this one: a recorded test's report is long)
    let summary = json!({"name": name, "passed": passed, "duration_s": duration, "at": at, "id": test["id"], "stopped": stop});
    // (the result itself first; the rest is nice to have)
    keep(b, &dir.join("report.json"), serde_json::to_string_pretty(&report)?.as_bytes());
    keep(b, &dir.join("summary.json"), summary.to_string().as_bytes());
    keep(b, &dir.join("logs.txt"), logs.iter().map(|e| format!("{} [{}] {}", fmt_t(e.t), e.source, e.text)).collect::<Vec<_>>().join("\n").as_bytes());
    let mut md = vec![format!("# {name}: {}", if passed { "PASS" } else { "FAIL" }), String::new(),
        format!("{at} · {duration} s · {}/{} steps run", results.len(), steps.len()), String::new(),
        "| # | step | result | detail | ms |".into(), "|---|---|---|---|---|".into()];
    for r in &results {
        let st: String = r["step"].to_string().chars().take(70).collect();
        md.push(format!("| {} | `{st}` | {} | {} | {} |", r["n"], if r["ok"] == true { "ok" } else if r["optional"] == true { "no (optional)" } else { "**FAIL**" },
            r["detail"].as_str().unwrap_or(""), r["ms"]));
    }
    md.push(String::new());
    for s in &shots {
        md.push(if s.ends_with(".jpg") { format!("![{s}]({s})") } else { format!("[{s}]({s})") });
    }
    keep(b, &dir.join("report.md"), (md.join("\n") + "\n").as_bytes());
    let gone = tokio::task::spawn_blocking(prune).await.unwrap_or(0);
    if gone > 0 { b.logs.add("bench", format!("deleted the {gone} oldest test results (at most {MOST_REPORTS}, or 5 GB, are kept)")); }
    let msg = format!("test {}: {name} ({duration} s) → {}", if stop { "stopped" } else if passed { "passed" } else { "FAILED" }, dir.display());
    if stop { b.logs.add("bench", msg) } else if passed { b.logs.notify("bench", "info", "Test passed", msg) } else { b.logs.notify("bench", "error", "Test failed", msg) }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench() -> std::sync::Arc<Bench> {
        Bench::new(crate::Config::from_raw(None, json!({"input": {"backend": "none"}, "video": {"backend": "none"}})))
    }

    #[test]
    fn steps_are_checked_before_any_runs() {
        let check = |s: Value| crate::server::check_steps(s.as_array().unwrap(), ACTIONS).map_err(|e| e.to_string());
        assert!(check(json!([{"press": ["A"], "wait_ms": 300}, {"press": "A", "note": "why"}, {"note": "x"}, {"wait_ms": "20"}, {"expect_text": "^a", "regex": true, "optional": true},
            {"release": []}, {"stick": "left", "x": 0, "y": -1}, {"screenshot": "x"}, {"probe": "RIGHT"}, {"mouse": {"dx": 4}}, {"type": "hi"}, {"key": "ENTER"}, {"key_down": "SHIFT"}, {"key_up": "w"}, {"wait_ms": 60000}])).is_ok());
        for (bad, says) in [(json!([{"press": ["A"]}, {"prss": ["B"]}]), "step 2: unknown step"), (json!([{"expect_text": "x", "press": ["A"]}]), "more than one thing"),
            (json!([{"expect_text": "([", "regex": true}]), "invalid regex"), (json!([{"press": []}]), "at least one"), (json!([{"press": ["Q"]}]), "unknown button"),
            (json!([{"press": ["A"], "hold_ms": "long"}]), "must be a number"), (json!([{"press": ["A"], "hold_ms": 20000}]), "at most 10000"), (json!([{"wait_ms": 900000}]), "at most"), (json!([{"key_down": "NOPE"}]), "unknown key"), (json!([{"stick": "up"}]), "left"), (json!(["press A"]), "a step looks like"), (json!([{"navigate": 3}]), "must be text")] {
            let e = check(bad.clone()).expect_err(&bad.to_string());
            assert!(e.contains(says), "{bad}: {e}");
        }
        // (what only a test can do is no step of a sequence)
        assert!(crate::server::check_steps(&[json!({"expect_text": "x"})], &[]).is_err());
    }

    #[test]
    fn example_tests_are_valid() {
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples/tests")).unwrap().flatten() {
            let t: Value = serde_json::from_slice(&std::fs::read(f.path()).unwrap()).unwrap();
            crate::server::check_steps(t["steps"].as_array().unwrap(), ACTIONS).unwrap_or_else(|e| panic!("{}: {e}", f.path().display()));
        }
    }

    #[tokio::test]
    async fn one_test_at_a_time() {
        let b = bench();
        let _running = b.testing.lock().await;
        let e = run_test(&b, &json!({"steps": [{"note": "x"}]}), "mcp", true).await.unwrap_err();
        assert!(e.downcast_ref::<crate::inputs::Conflict>().is_some(), "{e}");
    }

    #[test]
    fn two_runs_in_one_second_get_their_own_folder() {
        let root = std::env::temp_dir().join(format!("ns2bench-reports-{}", std::process::id()));
        let (a, b) = (new_dir(&root, "x").unwrap(), new_dir(&root, "x").unwrap());
        std::fs::remove_dir_all(&root).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn old_results_go_and_other_files_stay() {
        let root = std::env::temp_dir().join(format!("ns2bench-prune-{}", std::process::id()));
        for n in 1..=5 { let d = root.join(format!("2026010{n}-000000-x")); std::fs::create_dir_all(&d).unwrap(); std::fs::write(d.join("report.json"), vec![b' '; 100]).unwrap(); }
        std::fs::create_dir_all(root.join("20250101-mine")).unwrap();
        std::fs::write(root.join("notes.md"), "x").unwrap();
        let names = || { let mut v: Vec<String> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(); v.sort(); v };
        assert_eq!(prune_reports(&root, 3, 1 << 30), 2);
        assert_eq!(names(), ["20250101-mine", "20260103-000000-x", "20260104-000000-x", "20260105-000000-x", "notes.md"]);
        assert_eq!(prune_reports(&root, 3, 250), 1, "by size");
        assert_eq!(prune_reports(&root, 3, 1), 1, "the newest always stays");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn slugs() {
        assert_eq!(super::slug("Settings opens!"), "settings-opens");
        assert_eq!(super::slug("!!!"), "test");
    }
}
