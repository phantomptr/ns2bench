//! Macros: named button sequences, played on a key, a gamepad button or by an agent. A macro is a
//! list of steps like a test's, without its checks and its report (~/.ns2bench/macros/<id>.json).

use crate::bench::Bench;
use crate::server::{bad, R, S};
use crate::testlib::{file_in, hide_typed, missing, page_only, put, read_all};
use crate::{testrun, args};
use anyhow::Result;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What a macro can do besides pressing.
const ACTIONS: &[&str] = &["wait_screen", "select", "navigate"];
/// An agent's macro plays at most this many times (a person can stop an endless one).
const MOST_ROUNDS: u64 = 1000;
/// ... and no longer than this: the person's own tests wait meanwhile.
const AGENT_LIMIT: Duration = Duration::from_secs(10 * 60);

fn dir() -> PathBuf { crate::config::state_dir().join("macros") }

pub fn routes(r: Router<S>) -> Router<S> {
    r.route("/api/macros", get(list).post(save))
        .route("/api/macros/{id}", get(one))
        .route("/api/macros/delete", post(delete))
        .route("/api/macros/play", post(play_one))
}

async fn list() -> Json<Value> {
    let v = tokio::task::spawn_blocking(|| read_all(&dir()).into_iter().map(|(id, _, m)| json!({"id": id, "name": m["name"].as_str().unwrap_or(&id),
        "steps": m["steps"].as_array().map(Vec::len), "repeat": m["repeat"].as_u64().unwrap_or(1)})).collect::<Vec<_>>()).await.unwrap_or_default();
    Json(json!({"dir": dir(), "macros": v}))
}

fn load(id: &str) -> R<Value> {
    let text = std::fs::read_to_string(file_in(&dir(), id)?).map_err(|_| missing("this macro"))?;
    serde_json::from_str(&text).map_err(|e| bad(format!("{id}.json: {e}")))
}

async fn one(h: HeaderMap, Path(id): Path<String>) -> R<Json<Value>> {
    let mut m = load(&id)?;
    if !crate::server::is_page(&h) { hide_typed(&mut m); }
    Ok(Json(json!({"id": id, "macro": m})))
}

fn steps_of(m: &Value) -> Result<Vec<Value>> {
    let steps = testrun::steps_of(m)?;
    crate::server::check_steps(&steps, ACTIONS)?;
    Ok(steps)
}

/// {"macro": {"name", "steps", "repeat": 1 (0: until stopped)}, "id": to change that one}
async fn save(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    let mut m = v["macro"].clone();
    steps_of(&m)?;
    m["repeat"] = args::whole(&m, "repeat")?.unwrap_or(1).min(MOST_ROUNDS).into();
    let (id, path) = put(&dir(), v["id"].as_str(), &mut m, &|id| id == "play" || id == "delete")?;
    Ok(Json(json!({"id": id, "path": path})))
}

async fn delete(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    std::fs::remove_file(file_in(&dir(), v["id"].as_str().unwrap_or(""))?).map_err(|_| missing("this macro"))?;
    Ok(Json(json!({"ok": true})))
}

/// {"id": "…"} or {"steps": […]}; "repeat" overrides the macro's own.
async fn play_one(State(b): State<S>, h: HeaderMap, phone: Option<axum::Extension<crate::phone::Phone>>, Json(v): Json<Value>) -> R<Json<Value>> {
    let who = crate::server::source_of(&h, &v);
    let source = crate::features::person_or_agent(&b, who.clone())?;
    let m = match v["id"].as_str() { Some(id) => load(id)?, None => v.clone() };
    let steps = steps_of(&m)?;
    let mut repeat = args::whole(&v, "repeat")?.or(args::whole(&m, "repeat")?).unwrap_or(1).min(MOST_ROUNDS);
    // (nobody is there to stop an agent's)
    if source != "test" { repeat = repeat.max(1); }
    let name = m["name"].as_str().unwrap_or("macro").to_string();
    let r = play(&b, &name, &v["id"], &steps, repeat, &source, phone.is_some()).await?;
    if r["stopped"] != true { for s in &steps { b.agent_did(&who, s.clone()); } }
    Ok(Json(r))
}

pub async fn play(b: &Bench, name: &str, id: &Value, steps: &[Value], repeat: u64, source: &str, phone: bool) -> Result<Value> {
    let _run = testrun::begin(b, name, id, steps.len(), source, true)?;
    b.phone.lock().unwrap().started_run = phone;
    b.logs.add("bench", format!("{source}: macro {name} started ({} steps{})", steps.len(), if repeat == 0 { ", until stopped".into() } else if repeat > 1 { format!(", {repeat} times") } else { String::new() }));
    let (t0, mut due, mut round) = (Instant::now(), Instant::now(), 0u64);
    let mut end: Result<bool> = Ok(false);         // Ok(true): stopped by someone
    'all: while repeat == 0 || round < repeat {
        round += 1;
        for (i, step) in steps.iter().enumerate() {
            if source != "test" && t0.elapsed() > AGENT_LIMIT { end = Err(anyhow::anyhow!("macro {name}: stopped after {} minutes, the most an agent may play", AGENT_LIMIT.as_secs() / 60)); break 'all; }
            testrun::progress(b, i + 1, round);
            let (stop, ok, detail) = testrun::timed_step(b, step, 0, &PathBuf::new(), &mut vec![], source, &mut due).await;
            if stop { end = Ok(true); break 'all; }
            if !ok && step["optional"] != true { end = Err(anyhow::anyhow!("macro {name}, step {}: {}", i + 1, detail.trim_start_matches("error: "))); break 'all; }
        }
        // (steps that take no time at all must not spin)
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    b.hub.release_source(source);
    let seconds = (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    b.logs.add("bench", format!("macro {name} {} after {seconds} s", match &end { Ok(true) => "stopped", Ok(false) => "finished", Err(_) => "failed" }));
    Ok(json!({"ok": true, "stopped": end?, "rounds": round, "seconds": seconds}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn plays_repeats_and_stops() {
        let mut b = Bench::new(crate::Config::from_raw(None, json!({"input": {"backend": "none"}, "video": {"backend": "none"}})));
        let (hub, mut rx) = crate::inputs::tests::fake();
        std::sync::Arc::get_mut(&mut b).unwrap().hub = hub;
        let steps = steps_of(&json!({"steps": [{"press": ["A"], "hold_ms": 80, "wait_ms": 40}, {"press": ["B"], "hold_ms": 80, "wait_ms": 40}]})).unwrap();
        let r = play(&b, "ab", &Value::Null, &steps, 2, "test", false).await.unwrap();
        assert_eq!((r["rounds"].as_u64(), r["stopped"].as_bool()), (Some(2), Some(false)));
        let mut downs = vec![];
        while let Ok(m) = rx.try_recv() { if let crate::inputs::Msg::State(p, _) = m { if p[0] != 0 { downs.push(p[0]); } } }
        assert_eq!(downs, [4, 2, 4, 2]);
        // endless: until someone stops it, and nothing stays held
        let (b2, steps2) = (b.clone(), steps.clone());
        let t = tokio::spawn(async move { play(&b2, "ab", &json!("x"), &steps2, 0, "test", false).await });
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(b.test_now.lock().unwrap().as_ref().unwrap()["macro"], true);
        b.test_stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(tokio::time::timeout(Duration::from_secs(2), t).await.unwrap().unwrap().unwrap()["stopped"], true);
        assert_eq!(b.hub.status()["pad"][0], 0);
        assert!(b.test_now.lock().unwrap().is_none());
        // checks belong in a test
        assert!(steps_of(&json!({"steps": [{"expect_text": "x"}]})).is_err());
    }
}
