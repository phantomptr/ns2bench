//! The person's own tests, run by themselves at a set time (say, every night at three).
//! Kept in ~/.ns2bench/schedule.json; results are under Results like any other run's.

use crate::bench::Bench;
use crate::server::{bad, R, S};
use anyhow::{ensure, Result};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Datelike, Timelike};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// Missed (the person was playing, the computer slept): still run this long after the set time.
const LATE: i64 = 120;
/// The console must have been left alone this long (config "schedule": {"quiet_s": …}).
fn quiet(b: &Bench) -> Duration { Duration::from_secs(b.cfg.raw["schedule"]["quiet_s"].as_u64().unwrap_or(600)) }

fn file() -> std::path::PathBuf { crate::config::state_dir().join("schedule.json") }
fn load() -> Value {
    std::fs::read(file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).filter(Value::is_object).unwrap_or_else(|| json!({"on": false, "time": "03:00", "days": [0, 1, 2, 3, 4, 5, 6], "wake": true, "sleep": false}))
}
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Change some of it (the page's form and the outcome of a run must not undo each other).
fn change(f: impl FnOnce(&mut Value)) -> std::io::Result<Value> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load();
    f(&mut v);
    crate::config::write_json(&file(), &v)?;
    Ok(v)
}

/// "03:00" -> minutes since midnight.
fn minutes(t: &str) -> Option<i64> {
    let (h, m) = t.split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

/// The run that is due now, as the date it is for ("2026-12-22"); None: nothing to do.
/// `day`: days since some Sunday; `minute`: since midnight. A run at 23:30 may still start at 0:30.
fn due(s: &Value, day: i64, minute: i64) -> Option<i64> {
    if s["on"] != true { return None; }
    let at = minutes(s["time"].as_str()?)?;
    [(day, minute - at), (day - 1, minute + 24 * 60 - at)].into_iter()
        .find(|(d, late)| (0..LATE).contains(late) && s["days"].as_array().is_some_and(|x| x.iter().any(|v| v.as_i64() == Some(d.rem_euclid(7)))))
        .map(|(d, _)| d).filter(|d| s["done"].as_i64().is_none_or(|last| last < *d))
}
fn now() -> (i64, i64) {
    let n = chrono::Local::now();
    // (day 0 is a Sunday: 1 CE's 31 December before, by chrono's count from 1 January of year 1, a Monday)
    (n.date_naive().num_days_from_ce() as i64, n.hour() as i64 * 60 + n.minute() as i64)
}

pub fn routes(r: Router<S>) -> Router<S> { r.route("/api/schedule", get(|| async { Json(load()) }).post(set)) }

async fn set(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    crate::testlib::page_only(&h)?;
    let time = v["time"].as_str().filter(|t| minutes(t).is_some()).ok_or_else(|| bad("time looks like 03:00"))?.to_string();
    let days: Vec<i64> = v["days"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|d| (0..7).contains(d)).collect();
    if v["on"] == true && days.is_empty() { return Err(bad("Pick at least one day.")); }
    let saved = change(|s| {
        // (turned on, moved or given another day after its time today: from the next time on, not at once)
        let (day, minute) = now();
        let at = minutes(&time).unwrap_or(0);
        if s["on"] != v["on"] || s["time"] != time || s["days"] != json!(days) { s["done"] = if minute >= at { day } else { day - 1 }.into(); }
        s["on"] = (v["on"] == true).into();
        s["time"] = time.clone().into();
        s["days"] = days.clone().into();
        s["wake"] = (v["wake"] == true).into();
        s["sleep"] = (v["sleep"] == true).into();
    }).map_err(|e| bad(e.to_string()))?;
    b.logs.add("bench", if saved["on"] == true { format!("scheduled tests: every chosen day at {time}") } else { "scheduled tests: off".into() });
    Ok(Json(saved))
}

pub async fn watch(b: Arc<Bench>) {
    if cfg!(test) { return; }
    let mut told = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        let s = load();
        let (day, minute) = now();
        let Some(which) = due(&s, day, minute) else { continue };
        let busy = b.hub.ui_active() || b.hub.idle_for() < quiet(&b) || b.test_now.lock().unwrap().is_some()
            || b.hub.record_status().is_some_and(|r| r["ended"].is_null()) || b.active_operations.load(std::sync::atomic::Ordering::Relaxed) > 0;
        if busy {
            if told != which { told = which; b.logs.add("bench", "scheduled tests: waiting until nobody has used the console for 10 minutes (for up to 2 hours)"); }
            continue;
        }
        // (done before it starts: a run that takes the computer down must not start over and over)
        if let Err(e) = change(|s| s["done"] = which.into()) { b.logs.error("bench", format!("scheduled tests: not run, their file can't be written ({e})")); tokio::time::sleep(Duration::from_secs(600)).await; continue; }
        // The controller must stay where it is while they run, as for any request that presses.
        let generation = b.hub.generation.load(std::sync::atomic::Ordering::SeqCst);
        let r = crate::inputs::RUN_GENERATION.scope(Some(generation), run(&b, &s)).await;
        let at = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let last = match r {
            Ok((passed, total)) => {
                let text = format!("scheduled tests: {passed} of {total} passed");
                b.logs.notify("bench", if passed == total { "info" } else { "error" }, if passed == total { "Scheduled tests passed" } else { "Scheduled tests failed" }, text);
                json!({"at": at, "passed": passed, "total": total})
            }
            Err(e) => { b.logs.notify("bench", "error", "Scheduled tests could not run", format!("scheduled tests: {e}")); json!({"at": at, "error": e.to_string()}) }
        };
        let _ = change(|s| s["last"] = last);
    }
}

async fn run(b: &Arc<Bench>, s: &Value) -> Result<(usize, usize)> {
    let tests: Vec<(String, Value)> = crate::testlib::read_all(&crate::testlib::tests_dir()).into_iter().filter(|t| t.2["steps"].is_array()).map(|t| (t.0, t.2)).collect();
    ensure!(!tests.is_empty(), "there is no saved test yet");
    b.check_input_target()?;
    let c = b.target()?;
    let asleep = || c.power.lock().unwrap().0 == "asleep";
    // (a card that went quiet while the console slept leaves it "unknown": waking one that is on does no harm)
    let on = c.power.lock().unwrap().0 == "on";
    if !on && s["wake"] == true { crate::power::wake(b, "test", false).await; tokio::time::sleep(Duration::from_secs(10)).await; }
    ensure!(!asleep(), "the console is asleep");
    // (the Bridge starts with the console)
    for _ in 0..30 { if b.hub.status()["connected"] == true { break; } tokio::time::sleep(Duration::from_secs(1)).await; }
    ensure!(b.hub.status()["connected"] == true, "the Bridge isn’t connected");
    let (mut passed, mut done, total) = (0, 0, tests.len());
    let person = b.hub.person_moves();
    for (id, mut t) in tests {
        // (someone came to play: the console is theirs, and stays on)
        if b.hub.person_moves() != person { b.logs.add("bench", "scheduled tests: stopped, someone is using the console"); break; }
        t["id"] = id.into();
        // (one broken file must not stop the others)
        match crate::testrun::run_test(b, &t, "test", true).await {
            Ok(r) if r["stopped"] == true => break,
            Ok(r) => passed += usize::from(r["passed"] == true),
            Err(e) => b.logs.error("bench", format!("scheduled tests: {} could not run: {e}", t["name"].as_str().unwrap_or("?"))),
        }
        done += 1;
    }
    if s["sleep"] == true && done == total && b.hub.person_moves() == person { if let Err(e) = crate::power::sleep(b).await { b.logs.warn("bench", format!("scheduled tests: the console was not put to sleep ({e})")); } }
    Ok((passed, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn due_once_and_not_too_late() {
        let s = |days: Value, done: Value| json!({"on": true, "time": "23:30", "days": days, "done": done});
        let all = json!([0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(due(&s(all.clone(), Value::Null), 100, 23 * 60 + 29), None);
        assert_eq!(due(&s(all.clone(), json!(99)), 100, 23 * 60 + 30), Some(100));
        assert_eq!(due(&s(all.clone(), json!(100)), 100, 23 * 60 + 40), None, "ran already");
        // after midnight it is still the evening before's
        assert_eq!(due(&s(all.clone(), json!(99)), 101, 30), Some(100));
        assert_eq!(due(&s(all.clone(), json!(99)), 101, 3 * 60), None, "too late");
        assert_eq!(due(&s(json!([100i64.rem_euclid(7)]), json!(0)), 100, 23 * 60 + 31), Some(100));
        assert_eq!(due(&s(json!([(100i64 + 1).rem_euclid(7)]), json!(0)), 100, 23 * 60 + 31), None, "another day of the week");
        let mut off = s(all, Value::Null); off["on"] = false.into();
        assert_eq!(due(&off, 100, 23 * 60 + 31), None);
        // Sunday is 0, as on the page: 2026-12-20 is one
        assert_eq!(chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap().num_days_from_ce().rem_euclid(7), 0);
        assert_eq!((minutes("03:05"), minutes("24:00"), minutes("x")), (Some(185), None, None));
    }
}
