//! Crash catcher: notices an error screen (or a game that no longer reacts) on the console, and
//! keeps what led to it: the clip, the screenshot, the text and the last inputs. It is saved like a
//! test result, so it shows up under Tests & clips → Results.

use crate::bench::Bench;
use crate::console::Console;
use crate::ocr::{self, Line};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Known error screens (lower case). The code (2168-0002) is the same in every language.
const PHRASES: &[&str] = &["the software was closed because an error occurred", "software was closed because an error", "a fatal error occurred",
    "a fatal error has occurred", "guru meditation error", "an error has occurred. please"];

/// What an error screen says is wrong, or None for any other screen.
pub fn error_on(lines: &[Line]) -> Option<String> {
    static CODE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let code = CODE.get_or_init(|| regex::Regex::new(r"(?:^|[^0-9-])(2[0-9]{3}-[0-9]{4})(?:[^0-9-]|$)").unwrap());
    // (an error screen says little; a page full of text with such a number in it is something else)
    if lines.len() > 25 { return None; }
    let all = ocr::join(lines, " ").to_lowercase();
    let known = PHRASES.iter().any(|p| all.contains(p));
    let codes: Vec<String> = lines.iter().flat_map(|l| code.captures_iter(&l.text)).map(|c| c[1].to_string()).collect();
    // ("© 2017-2024": two years are no error code, unless the screen speaks of an error and has no other)
    let years = |c: &str| c.starts_with("20") && (c[5..].starts_with("20") || c[5..].starts_with("19"));
    let found = codes.iter().find(|c| !years(c)).or(codes.first().filter(|_| known || all.contains("error"))).cloned();
    match (found, known) {
        (Some(c), _) => Some(format!("Error {c}")),
        (None, true) => Some("The software closed with an error".into()),
        _ => None,
    }
}

fn file() -> std::path::PathBuf { crate::config::state_dir().join("crash-catcher.json") }
/// On unless the person turned it off.
pub fn load() -> bool {
    cfg!(test) || !std::fs::read(file()).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).is_some_and(|v| v["on"] == false)
}
pub fn save(on: bool) -> std::io::Result<()> { crate::config::write_json(&file(), &json!({"on": on})) }

const SAME_AGAIN: Duration = Duration::from_secs(120);

/// Watches one console's picture once a second. The text is read only when the picture has just
/// come to rest on something new, so a menu or a game costs next to nothing.
pub async fn watch(b: Arc<Bench>, c: Arc<Console>) {
    let mut last: Option<image::GrayImage> = None;
    let mut still_since = Instant::now();
    let mut read = true;                                  // this still picture was read
    let mut before: Option<(String, Instant)> = None;     // the last error said
    let mut pushes = 0u32;                                // seconds with input while nothing moved
    let mut told_frozen = false;
    let mut last_read: Option<Instant> = None;
    // (the Mac reads text in a moment; tesseract keeps a processor busy for a second or two)
    let every = Duration::from_secs(if matches!(b.ext.ocr(), Some(ocr::Engine::Vision)) { 4 } else { 12 });
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let on = b.crash_catcher.load(std::sync::atomic::Ordering::Relaxed);
        if !on || c.frames.idle() || c.power.lock().unwrap().0 == "asleep" { last = None; pushes = 0; continue; }
        let Some(f) = c.frames.latest().filter(|f| f.at.elapsed() < Duration::from_secs(3)) else { last = None; continue };
        let Ok(img) = crate::calib::small(&f).await else { continue };
        let moved = last.as_ref().is_none_or(|l| l.dimensions() != img.dimensions() || crate::calib::diff(l, &img) > 3.0);
        last = Some(img);
        if moved { still_since = Instant::now(); read = false; pushes = 0; told_frozen = false; continue; }
        if !read && still_since.elapsed() >= Duration::from_millis(1500) && last_read.is_none_or(|t| t.elapsed() >= every) && b.ext.ocr().is_some() {
            read = true;
            last_read = Some(Instant::now());
            let Ok(lines) = ocr::read(b.ext.ocr(), &f.jpeg, None, true).await else { continue };
            if let Some(what) = error_on(&lines) {
                // (the same error still on the screen, dimmed or not, is one crash)
                if let Some((_, t)) = before.as_mut().filter(|(w, t)| *w == what && t.elapsed() < SAME_AGAIN) { *t = Instant::now(); continue; }
                before = Some((what.clone(), Instant::now()));
                keep(&b, &c, &what, &f.jpeg, &lines).await;
            }
        }
        // Buttons are pressed, nothing moves and nothing is heard: it may have frozen.
        let here = b.controller_console().is_some_and(|x| x.id == c.id);
        if here && b.hub.idle_for() < Duration::from_millis(1100) { pushes += 1; }
        if pushes >= 6 && !told_frozen && still_since.elapsed() >= Duration::from_secs(20) && c.audio.silent_for(Duration::from_secs(20)) {
            told_frozen = true;
            b.logs.notify("bench", "warn", "The console may have frozen", format!("{}: buttons were pressed, but the picture hasn't changed for {} s and there is no sound", c.name(), still_since.elapsed().as_secs()));
        }
    }
}

async fn keep(b: &Bench, c: &Console, what: &str, jpeg: &[u8], lines: &[Line]) {
    let name = if b.list().len() > 1 { format!("{what} ({})", c.name()) } else { what.to_string() };
    let now = chrono::Local::now();
    let made = crate::testrun::new_dir(&crate::testrun::reports_dir(), &format!("{}-crash-{}", now.format("%Y%m%d-%H%M%S"), crate::testrun::slug(what)));
    let dir = match made { Ok(d) => d, Err(e) => { b.logs.error("bench", format!("{name}: noticed, but it could not be saved ({e})")); return; } };
    // the last inputs, oldest first
    let t = crate::logs::now();
    let steps: Vec<Value> = b.hub.events.lock().unwrap().iter().filter(|e| t - e.t < 120.0 && !matches!(e.action.as_str(), "manual_only")).enumerate().map(|(i, e)| {
        let mut d = Value::Object(e.detail.clone());
        let step = match e.action.as_str() {
            "press" => json!({"press": d["buttons"].take(), "hold_ms": d["hold_ms"].take()}),
            "hold" | "release" => json!({e.action.clone(): d["buttons"].take()}),
            a => json!({"note": format!("{a} {d}")}),
        };
        json!({"n": i + 1, "step": step, "ok": true, "detail": format!("{} · {:.1} s before", e.source, t - e.t), "ms": 0})
    }).collect();
    let mut shots = vec![];
    if std::fs::write(dir.join("01-error-screen.jpg"), jpeg).is_ok() { shots.push("01-error-screen.jpg".to_string()); }
    let _ = std::fs::write(dir.join("screen.txt"), ocr::join(lines, "\n"));
    if let Ok((clip, _)) = c.dvr.save(Some(30.0), Some(dir.join("before-the-error.mp4")), "crash", Some(&c.audio), Some(b.hub.pads())).await {
        shots.extend(clip.file_name().map(|n| n.to_string_lossy().into_owned()));
    }
    let log: Vec<String> = b.logs.all().iter().rev().take(200).rev().map(|e| format!("[{}] {}", e.source, e.text)).collect();
    let _ = std::fs::write(dir.join("logs.txt"), log.join("\n"));
    let sum = json!({"name": name, "passed": false, "crash": true, "duration_s": 0, "at": now.format("%Y-%m-%dT%H:%M:%S").to_string()});
    let mut report = sum.clone();
    report["steps"] = steps.into();
    report["screenshots"] = shots.into();
    report["text"] = ocr::join(lines, "\n").into();
    report["dir"] = dir.to_string_lossy().into();
    if let Err(e) = std::fs::write(dir.join("report.json"), report.to_string()) { b.logs.error("bench", format!("{name}: could not be saved ({e})")); return; }
    let _ = std::fs::write(dir.join("summary.json"), sum.to_string());
    let _ = tokio::task::spawn_blocking(crate::testrun::prune).await;
    b.logs.notify("bench", "error", "The console shows an error", format!("{name}: the clip, the screen and the last inputs were saved in {}", dir.display()));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(t: &[&str]) -> Vec<Line> { t.iter().map(|t| Line { text: t.to_string(), conf: None, bbox: None }).collect() }

    #[test]
    fn error_screens_and_others() {
        assert_eq!(error_on(&screen(&["Error Code: 2168-0002", "OK"])).unwrap(), "Error 2168-0002");
        assert_eq!(error_on(&screen(&["エラーコード 2811-1007", "とじる"])).unwrap(), "Error 2811-1007");
        assert!(error_on(&screen(&["The software was closed because", "an error occurred.", "OK"])).is_some());
        for other in [&["System Settings", "Serial 12168-00023"][..], &["Friend code SW-2168-0002-1111"], &["12:45", "2026-12-21"], &["No errors"], &["© 2017-2024 Nintendo", "PRESS A"], &["© 2023-2025"]] { assert_eq!(error_on(&screen(other)), None, "{other:?}"); }
        assert!(error_on(&screen(&["2168-0002"; 30])).is_none());
        assert_eq!(error_on(&screen(&["© 2017-2024", "Error Code: 2002-4064"])).unwrap(), "Error 2002-4064");
    }
}
