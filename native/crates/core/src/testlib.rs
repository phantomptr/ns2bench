//! The page's "Tests & clips" screen: saved tests (~/.ns2bench/tests/<id>.json), the recorder, and
//! the files of reports and clips. Changing or deleting any of it is for the person at the page.

use crate::server::{bad, from_browser, ApiError, R, S};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::io::SeekFrom;
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Tests that come with NS2Bench: (id, file).
const EXAMPLES: &[(&str, &str)] = &[
    ("example-settings-smoke", include_str!("../../../../examples/tests/settings-smoke.json")),
    ("example-controllers-screen", include_str!("../../../../examples/tests/controllers-screen.json")),
    ("example-all-buttons", include_str!("../../../../examples/tests/all-buttons.json")),
];

pub fn tests_dir() -> PathBuf { crate::config::state_dir().join("tests") }

/// Only the name of something directly in its folder: no path, nothing hidden.
pub(crate) fn plain(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0'])
}

pub(crate) fn file_in(dir: &std::path::Path, id: &str) -> R<PathBuf> {
    if !plain(id) { return Err(bad("not the id of something saved here")); }
    Ok(dir.join(format!("{id}.json")))
}
fn file_of(id: &str) -> R<PathBuf> { file_in(&tests_dir(), id) }

pub(crate) fn missing(what: &str) -> ApiError { ApiError(StatusCode::NOT_FOUND, format!("{what} not found")) }

pub(crate) fn page_only(h: &HeaderMap) -> R<()> {
    if from_browser(h) { return Ok(()); }
    Err(ApiError(StatusCode::FORBIDDEN, "only the person at the NS2Bench page can do this".into()))
}

/// A saved test or one of the examples.
pub fn load(id: &str) -> R<Value> {
    if let Some((_, text)) = EXAMPLES.iter().find(|e| e.0 == id) { return serde_json::from_str(text).map_err(|e| bad(e.to_string())); }
    let text = std::fs::read_to_string(file_of(id)?).map_err(|_| missing("this test"))?;
    let t: Value = serde_json::from_str(&text).map_err(|e| bad(format!("{id}.json: {e}")))?;
    if !t.is_object() { return Err(bad(format!("{id}.json is not a test: it looks like {{\"name\": \"…\", \"steps\": […]}}"))); }
    Ok(t)
}

pub fn routes(r: Router<S>) -> Router<S> {
    // (a test can hold pictures: more than the usual 2 MB of a request)
    r.route("/api/tests", get(list).post(save).layer(axum::extract::DefaultBodyLimit::max(32 << 20)))
        .route("/api/tests/{id}", get(one))
        .route("/api/tests/delete", post(delete_test))
        .route("/api/test/stop", post(stop))
        .route("/api/record", post(record))
        .route("/api/agent_run", post(agent_run))
        .route("/api/crash_catcher", post(crash_catcher))
        .route("/api/reports/{name}", get(report))
        .route("/api/reports/delete", post(delete_report))
        .route("/api/compare", get(compare))
        .route("/api/look", post(look))
        .route("/api/places", post(remember))
        .route("/api/places/delete", post(forget))
        .route("/api/smoothness", post(smoothness))
        .route("/reports/{name}/{file}", get(report_file))
        .route("/api/clips/delete", post(delete_clip))
}

async fn list() -> Json<Value> {
    let mut tests: Vec<Value> = tokio::task::spawn_blocking(|| {
        // (a file that is no test is listed too, or nobody would find out why it is missing)
        read_all(&tests_dir()).into_iter().map(|(id, p, t)| json!({"id": id, "name": t["name"].as_str().unwrap_or(&id), "steps": t["steps"].as_array().map(Vec::len), "path": p})).collect::<Vec<_>>()
    }).await.unwrap_or_default();
    tests.extend(EXAMPLES.iter().map(|(id, text)| {
        let t: Value = serde_json::from_str(text).unwrap_or_default();
        json!({"id": id, "name": t["name"], "steps": t["steps"].as_array().map(Vec::len), "example": true})
    }));
    Json(json!({"dir": tests_dir(), "tests": tests}))
}

/// One test. What the person typed while recording is for the page only: it can be a password.
async fn one(h: HeaderMap, Path(id): Path<String>) -> R<Json<Value>> {
    let mut test = load(&id)?;
    if !crate::server::is_page(&h) { hide_typed(&mut test); }
    Ok(Json(json!({"id": id, "test": test})))
}

pub(crate) fn hide_typed(test: &mut Value) {
    for s in test["steps"].as_array_mut().into_iter().flatten() {
        if s["type"].is_string() { s["type"] = "(hidden)".into(); }
        if s["expect_picture"].is_string() { s["expect_picture"] = "(picture)".into(); }
        for k in ["key", "key_down", "key_up"] { if let Some(n) = s[k].as_str().map(|n| crate::inputs::shown_key(n).to_string()) { s[k] = n.into(); } }
    }
}

/// Every JSON file of a folder, by name: (id, path, content; Null when it can't be read).
pub(crate) fn read_all(dir: &std::path::Path) -> Vec<(String, PathBuf, Value)> {
    let mut v: Vec<(String, PathBuf, Value)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path();
        if p.extension()?.to_str()? != "json" { return None; }
        let id = p.file_stem()?.to_str()?.to_string();
        if !plain(&id) { return None; }
        let t: Value = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        Some((id, p, t))
    }).collect();
    v.sort_by_key(|(id, _, t)| t["name"].as_str().unwrap_or(id).to_lowercase());
    v
}

/// Write a new one (its id made from its name), or `id`'s new content. `taken`: other names in use.
pub(crate) fn put(dir: &std::path::Path, id: Option<&str>, doc: &mut Value, taken: &dyn Fn(&str) -> bool) -> R<(String, PathBuf)> {
    let name = doc["name"].as_str().unwrap_or("").trim().chars().take(100).collect::<String>();
    if name.is_empty() { return Err(bad("it needs a name")); }
    doc["name"] = name.clone().into();
    std::fs::create_dir_all(dir).map_err(|e| bad(e.to_string()))?;
    let id = match id {
        Some(id) => { if !file_in(dir, id)?.is_file() { return Err(missing("what you changed")); } id.to_string() }
        None => {
            let base = crate::testrun::slug(&name);
            (1..1000).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
                .find(|id| !dir.join(format!("{id}.json")).exists() && !taken(id)).ok_or_else(|| bad("too many of this name"))?
        }
    };
    let path = file_in(dir, &id)?;
    crate::config::write_json(&path, doc).map_err(|e| bad(e.to_string()))?;
    Ok((id, path))
}

/// {"test": {...}} a new test; with "id", that test's new content.
async fn save(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    let mut test = v["test"].clone();
    let steps = crate::testrun::steps_of(&test)?;
    crate::server::check_steps(&steps, crate::testrun::ACTIONS)?;
    let (id, path) = put(&tests_dir(), v["id"].as_str(), &mut test, &|id| id == "delete" || EXAMPLES.iter().any(|e| e.0 == id))?;
    Ok(Json(json!({"id": id, "path": path})))
}

async fn delete_test(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    std::fs::remove_file(file_of(v["id"].as_str().unwrap_or(""))?).map_err(|_| missing("this test"))?;
    Ok(Json(json!({"ok": true})))
}

/// Agents may stop a test too, unless they are blocked.
async fn stop(State(b): State<S>, h: HeaderMap, body: Option<Json<Value>>) -> R<Json<Value>> {
    crate::settings::agents_blocked(&b, &h, &body.map(|b| b.0).unwrap_or_default())?;
    b.test_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let running = b.test_now.lock().unwrap().is_some();
    Ok(Json(json!({"ok": true, "running": running})))
}

/// The screen now, as a check keeps it: its lines of text (none is fine) and a small picture.
async fn seen(b: &S) -> R<(Vec<String>, String)> {
    let c = b.target()?;
    c.frames.fresh(crate::server::LOOK_LIMIT).await;
    let f = c.frames.latest().filter(|f| f.at.elapsed() < std::time::Duration::from_secs(5)).ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, "no live video".into()))?;
    let j = f.jpeg.clone();
    let picture = tokio::task::spawn_blocking(move || crate::picture::to_text(&j)).await.map_err(|e| bad(e.to_string()))??;
    let lines = crate::ocr::read(b.ext.ocr(), &f.jpeg, None, false).await.unwrap_or_default();
    Ok((lines.into_iter().map(|l| l.text.trim().to_string()).filter(|t| t.chars().count() > 1).take(60).collect(), picture))
}

/// The screen now, for a check added in the editor.
async fn look(State(b): State<S>, h: HeaderMap) -> R<Json<Value>> {
    page_only(&h)?;
    let (lines, picture) = seen(&b).await?;
    Ok(Json(json!({"lines": lines, "picture": picture})))
}

/// {"action": "start" | "check" | "stop" | "cancel"}
async fn record(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    let none = || ApiError(StatusCode::CONFLICT, "nothing is being recorded".into());
    match v["action"].as_str() {
        Some("start") => {
            b.check_input_target()?;
            if !b.hub.backend.status.lock().unwrap().connected { return Err(ApiError(StatusCode::CONFLICT, "The Bridge isn’t connected, so there is nothing to record yet.".into())); }
            if b.test_now.lock().unwrap().is_some() { return Err(ApiError(StatusCode::CONFLICT, "Another test is running: wait for it to finish, or stop it.".into())); }
            if !b.hub.record_start(v["macro"] == true) { return Err(ApiError(StatusCode::CONFLICT, "a recording is already running".into())); }
            b.logs.add("bench", "recording a test: started");
            Ok(Json(json!({"ok": true})))
        }
        Some("check") => {
            let at = b.hub.record_ms().ok_or_else(none)?;
            let (lines, picture) = seen(&b).await?;
            if !b.hub.record_look(at, lines.clone(), picture) { return Err(ApiError(StatusCode::CONFLICT, "The recording had already ended, so this screen is not in it.".into())); }
            Ok(Json(json!({"lines": lines})))
        }
        Some(a @ ("stop" | "cancel")) => {
            let r = b.hub.record_stop().ok_or_else(none)?;
            b.logs.add("bench", if a == "stop" { "recording a test: finished" } else { "recording a test: thrown away" });
            Ok(Json(r.finish()))
        }
        _ => Err(bad("action is start, check, stop or cancel")),
    }
}

/// What agents did last, as the steps of a test: {"action": "get" | "clear"}. For the page only: it
/// can hold what an agent typed.
async fn agent_run(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    if v["action"] == "clear" { b.agent_run.lock().unwrap().clear(); return Ok(Json(json!({"ok": true}))); }
    let mut steps = b.agent_run.lock().unwrap().steps();
    if steps.is_empty() { return Err(ApiError(StatusCode::CONFLICT, "No agent has done anything on the console yet.".into())); }
    // what is on the screen now is probably what the agent was after: offered as the last check
    let mut checks = vec![];
    if let Ok((lines, picture)) = seen(&b).await {
        steps.push(crate::record::check_of(&lines, &picture));
        checks.push(json!({"step": steps.len() - 1, "lines": lines, "picture": picture}));
    }
    Ok(Json(json!({"steps": steps, "checks": checks})))
}

async fn crash_catcher(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    let on = v["on"].as_bool().ok_or_else(|| bad("on is true or false"))?;
    crate::crash::save(on).map_err(|e| bad(e.to_string()))?;
    b.crash_catcher.store(on, std::sync::atomic::Ordering::Relaxed);
    Ok(Json(json!({"on": on})))
}

fn report_dir(name: &str) -> R<PathBuf> {
    let d = crate::testrun::reports_dir().join(name);
    // (only a run's folder: other files a person keeps there are not reports)
    if !plain(name) || !d.join("report.json").is_file() { return Err(missing("this result")); }
    Ok(d)
}

async fn report(Path(name): Path<String>) -> R<Json<Value>> {
    let text = tokio::fs::read(report_dir(&name)?.join("report.json")).await.map_err(|_| missing("this result"))?;
    Ok(Json(serde_json::from_slice(&text).map_err(|e| bad(e.to_string()))?))
}

/// ?a=<result>&b=<result>: what is different in the second one.
async fn compare(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> R<Json<Value>> {
    let open = |k: &str| -> R<(PathBuf, Value)> {
        let d = report_dir(q.get(k).ok_or_else(|| bad("a and b are the names of two results"))?)?;
        let r = std::fs::read(d.join("report.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).ok_or_else(|| missing("this result"))?;
        Ok((d, r))
    };
    let (a, b) = (open("a")?, open("b")?);
    Ok(Json(tokio::task::spawn_blocking(move || crate::compare::compare((&a.0, &a.1), (&b.0, &b.1))).await.map_err(|e| bad(e.to_string()))?))
}

/// {"name": "…"}: remember the screen that is showing, and the way to it from the HOME Menu.
async fn remember(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    crate::settings::agents_blocked(&b, &h, &v)?;
    Ok(Json(crate::places::remember(&b, v["name"].as_str().unwrap_or(""), from_browser(&h)).await?))
}

async fn forget(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    crate::places::forget(v["name"].as_str().unwrap_or(""), v["model"].as_str())?;
    Ok(Json(json!({"ok": true})))
}

/// {"seconds": 10}: how smoothly the picture moves.
async fn smoothness(State(b): State<S>, Json(v): Json<Value>) -> R<Json<Value>> {
    let seconds = crate::args::whole(&v, "seconds")?.unwrap_or(10).clamp(3, 60);
    let r = crate::smooth::measure(&b, seconds).await.map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    b.logs.add("bench", format!("smoothness over {seconds} s: {}", if r["ok"] == true { format!("{} fps, slowest 1% {} fps, longest {} ms", r["fps"], r["low_fps"], r["longest_ms"]) } else { "the picture hardly moved".into() }));
    Ok(Json(r))
}

async fn report_file(Path((name, file)): Path<(String, String)>, h: HeaderMap) -> R<Response> {
    if !plain(&file) { return Err(missing("this file")); }
    Ok(send_file(report_dir(&name)?.join(file), &h).await)
}

async fn delete_report(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    let d = report_dir(v["name"].as_str().unwrap_or(""))?;
    // (a link to somewhere else is not a run's folder)
    if d.is_symlink() { return Err(missing("this result")); }
    tokio::fs::remove_dir_all(d).await.map_err(|e| bad(e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

async fn delete_clip(h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    page_only(&h)?;
    let p = crate::dvr::clip_file(v["name"].as_str().unwrap_or("")).ok_or_else(|| missing("this clip"))?;
    tokio::fs::remove_file(p).await.map_err(|e| bad(e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

/// "bytes=a-b", "bytes=a-" or "bytes=-n" of a file of `len`: first and last byte.
/// None: no (single) range asked for. Some(None): one the file doesn't have.
fn byte_range(h: Option<&str>, len: u64) -> Option<Option<(u64, u64)>> {
    let r = h?.trim().strip_prefix("bytes=")?;
    if r.contains(',') { return None; }
    let (a, b) = r.split_once('-')?;
    let (from, to) = match (a.trim(), b.trim()) {
        ("", n) => { let n: u64 = n.parse().ok()?; if n == 0 { return Some(None); } (len.saturating_sub(n), len.saturating_sub(1)) }
        (a, "") => (a.parse().ok()?, len.saturating_sub(1)),
        (a, b) => { let (a, b): (u64, u64) = (a.parse().ok()?, b.parse().ok()?); if b < a { return None; } (a, b.min(len.saturating_sub(1))) }
    };
    Some((from < len).then_some((from, to)))
}

/// A file, or the part of it that was asked for: Safari and the Mac app play no video without.
pub async fn send_file(path: PathBuf, h: &HeaderMap) -> Response {
    let gone = || (StatusCode::NOT_FOUND, "not found").into_response();
    let Ok(mut f) = tokio::fs::File::open(&path).await else { return gone() };
    let len = match f.metadata().await { Ok(m) if m.is_file() => m.len(), _ => return gone() };
    // (a report's own text files are shown as text)
    let mime = match path.extension().and_then(|e| e.to_str()) {
        Some("md" | "txt") => "text/plain; charset=utf-8".to_string(),
        _ => mime_guess::from_path(&path).first_or_octet_stream().to_string(),
    };
    let base = [(header::CONTENT_TYPE, mime), (header::ACCEPT_RANGES, "bytes".to_string())];
    let (from, to, status) = match byte_range(h.get(header::RANGE).and_then(|v| v.to_str().ok()), len) {
        Some(None) => return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{len}"))]).into_response(),
        Some(Some((a, b))) => (a, b + 1, StatusCode::PARTIAL_CONTENT),
        None => (0, len, StatusCode::OK),
    };
    let mut data = Vec::with_capacity((to - from) as usize);
    if f.seek(SeekFrom::Start(from)).await.is_err() || f.take(to - from).read_to_end(&mut data).await.is_err() { return gone(); }
    let mut r = (status, base, data).into_response();
    if status == StatusCode::PARTIAL_CONTENT {
        if let Ok(v) = format!("bytes {from}-{}/{len}", to - 1).parse() { r.headers_mut().insert(header::CONTENT_RANGE, v); }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(byte_range(None, 100), None);
        assert_eq!(byte_range(Some("bytes=0-1"), 100), Some(Some((0, 1))));
        assert_eq!(byte_range(Some("bytes=10-"), 100), Some(Some((10, 99))));
        assert_eq!(byte_range(Some("bytes=-5"), 100), Some(Some((95, 99))));
        assert_eq!(byte_range(Some("bytes=90-500"), 100), Some(Some((90, 99))));
        assert_eq!(byte_range(Some("bytes=100-"), 100), Some(None));
        assert_eq!(byte_range(Some("bytes=0-"), 0), Some(None));
        for odd in ["bytes=5-2", "bytes=0-1,4-5", "lines=1-2", "bytes=x-"] { assert_eq!(byte_range(Some(odd), 100), None, "{odd}"); }
    }

    #[test]
    fn names_stay_in_their_folder() {
        for bad in ["", "..", ".hidden", "a/b", "..\\x", "C:x", "/etc/passwd"] { assert!(!plain(bad), "{bad}"); }
        assert!(plain("20261221-101010-my-test"));
        assert!(load("../config").is_err());
    }

    #[test]
    fn examples_load() {
        for (id, _) in EXAMPLES { assert!(!load(id).ok().unwrap()["steps"].as_array().unwrap().is_empty()); }
    }
}
