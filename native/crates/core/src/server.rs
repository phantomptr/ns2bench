//! HTTP server: browser UI, MJPEG + H.264 live view, JSON API, realtime WebSocket.
//! Shared routes and JSON contracts for the UI, MCP and scripts.

use crate::args;
use crate::bench::Bench;
use crate::inputs::{key_code, Conflict, Locked, Push};
use anyhow::Result;
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{SinkExt, StreamExt};
use rust_embed::RustEmbed;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(RustEmbed)]
#[folder = "../../../web/"]
struct Web;

pub type S = Arc<Bench>;

pub struct ApiError(pub StatusCode, pub String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}
impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        if let Some(c) = e.downcast_ref::<Conflict>() {
            return ApiError(StatusCode::CONFLICT, c.0.clone());
        }
        if e.downcast_ref::<Locked>().is_some() {
            return ApiError(StatusCode::CONFLICT, e.to_string());
        }
        let m = e.to_string();
        let code = if m.contains("not connected") || m.contains("no live video") || m.contains("no OCR") || m.contains("stopped") {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::BAD_REQUEST
        };
        ApiError(code, m)
    }
}
pub fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.into())
}
pub type R<T> = std::result::Result<T, ApiError>;

/// Secret the desktop app gives its own window (kept in memory only). When set, only
/// requests that carry it count as the person at the NS2Bench page, so a local script
/// or an agent with a shell can't pose as the page by faking an Origin header.
/// True once this process's own engine holds the port (the app only trusts its own engine).
pub static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static UI_KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_ui_key(key: String) {
    let _ = UI_KEY.set(key);
}

pub fn ui_key() -> Option<String> { UI_KEY.get().cloned() }

pub fn has_ui_key() -> bool {
    UI_KEY.get().is_some()
}

pub(crate) fn ui_key_ok(given: Option<&str>) -> bool {
    match UI_KEY.get() {
        Some(k) => given.is_some_and(|g| same(g.as_bytes(), k.as_bytes())),
        None => true,
    }
}

/// True only for the NS2Bench page: a same-origin browser request (`guard` has already
/// rejected any other Origin), carrying the app's UI key when the app set one.
pub fn from_browser(headers: &HeaderMap) -> bool {
    headers.contains_key(header::ORIGIN)
        && ui_key_ok(headers.get("x-ns2bench-ui").and_then(|v| v.to_str().ok()))
}

/// The page, also for a GET (which carries no Origin: browsers mark it same-origin instead, and
/// older web views send only the app window's key).
pub fn is_page(h: &HeaderMap) -> bool {
    let same_origin = h.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("same-origin");
    let key = h.get("x-ns2bench-ui").and_then(|v| v.to_str().ok());
    from_browser(h) || ((same_origin || has_ui_key()) && key.is_some() && ui_key_ok(key))
}

/// Reject cross-site browser requests and DNS-rebinding host names. A page on
/// another site must never drive the console, even when no token is configured.
pub fn guard_request(headers: &HeaderMap, path: &str) -> std::result::Result<(), &'static str> {
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = if host.starts_with('[') {
        host.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        host.rsplit_once(':').map_or(host, |(n, _)| n)
    };
    if !host.is_empty() && name != "localhost" && name.parse::<std::net::IpAddr>().is_err() {
        return Err("host name not allowed: open NS2Bench by its IP address or localhost");
    }
    // A cross-site <img> or link sends no Origin, but browsers label it: another site may not
    // make this engine take screenshots, list devices or build report bundles.
    // (following a link to the page itself is fine: that is a navigation, to the page or its files)
    let fetch = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let opening_the_page = fetch("sec-fetch-mode") == "navigate" && (path == "/" || path == "/phone" || path.starts_with("/static/"));
    if matches!(fetch("sec-fetch-site"), "cross-site" | "same-site") && !opening_the_page {
        return Err("cross-site request refused");
    }
    match headers.get(header::ORIGIN).map(|o| o.to_str().unwrap_or("")) {
        Some(o) if o != format!("http://{host}") => Err("cross-origin request refused"),
        None if path == "/ws" => Err("the UI socket is for the NS2Bench page only"),
        _ => Ok(()),
    }
}

pub fn source_of(headers: &HeaderMap, body: &Value) -> String {
    let s = body["source"].as_str().map(str::to_string)
        .or_else(|| headers.get("x-ns2bench-source").and_then(|v| v.to_str().ok()).map(str::to_string))
        .unwrap_or_else(|| "api".into())
        .to_lowercase();
    // Only the NS2Bench page itself may act as the person at the controls.
    if s == "ui" && !from_browser(headers) { return "api".into(); }
    if ["api", "mcp", "ui"].contains(&s.as_str()) { s } else { "api".into() }
}

pub fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

pub fn router(bench: S) -> Router {
    let token = bench.cfg.token();
    let bench_logs = bench.logs.clone();
    let mut r = Router::new()
        .route("/", get(index))
        .route("/static/{*path}", get(asset))
        .route("/stream.mjpg", get(stream))
        .route("/ws", get(ws_ui))
        .route("/video", get(crate::h264::ws_video))
        .route("/audio", get(crate::audio::ws_audio))
        .route("/api/integrations", get(crate::settings::integrations))
        // GET would open a server-to-client stream, which this server has no use for.
        .route("/mcp", post(crate::mcp::http).get(|| async { StatusCode::METHOD_NOT_ALLOWED }))
        .route("/api/input", get(crate::settings::get_input).post(crate::settings::set_input))
        .route("/api/network", get(crate::settings::get_network).post(crate::settings::set_network))
        .route("/api/network/interfaces", get(crate::shared_net::get_interfaces))
        .route("/api/network/shared", post(crate::shared_net::set_shared))
        .route("/api/status", get(status))
        .route("/api/events", get(events))
        .route("/api/logs", get(logs))
        .route("/api/screenshot", get(screenshot))
        .route("/api/control", post(control))
        .route("/api/press", post(press))
        .route("/api/hold", post(hold))
        .route("/api/release", post(release))
        .route("/api/stick", post(stick))
        .route("/api/key", post(key))
        .route("/api/type", post(type_text))
        .route("/api/mouse", post(mouse))
        .route("/api/click", post(click))
        .route("/api/sequence", post(sequence))
        .route("/api/video", get(get_video).post(post_video))
        .route("/api/consoles", get(get_consoles).post(post_consoles));
    r = crate::phone::routes(crate::schedule::routes(crate::macros::routes(crate::testlib::routes(crate::features::routes(r)))));
    // Innermost: which console a request is about, and whether input may go there. (Inside the
    // activity layer below, so it also holds for input run to completion in its own task.)
    let r = r.layer(axum::middleware::from_fn_with_state(bench.clone(), console_layer));
    let activity = bench.clone();
    let r = r.with_state(bench).layer(axum::middleware::from_fn(move |req: axum::extract::Request, next: axum::middleware::Next| {
        let bench = activity.clone();
        async move {
            struct Operation(Option<S>);
            impl Drop for Operation {
                fn drop(&mut self) { if let Some(b) = &self.0 { b.active_operations.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); } }
            }
            let busy = req.method() == axum::http::Method::POST;
            let path = req.uri().path().to_string();
            if !busy {
                let res = next.run(req).await;
                if res.status().is_server_error() && path.starts_with("/api/") {
                    bench.logs.warn("api", format!("GET {path} → {}", res.status()));
                }
                return res;
            }
            let who = if from_browser(req.headers()) { "ui".to_string() } else {
                req.headers().get("x-ns2bench-source").and_then(|v| v.to_str().ok()).unwrap_or("api").chars().take(16).collect()
            };
            let logs = bench.logs.clone();
            bench.active_operations.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let operation = Operation(Some(bench));
            let t0 = std::time::Instant::now();
            // Run to completion even if the client goes away: a timed press must
            // always reach its release, whatever happens to the HTTP connection.
            // Read-only waits stop when the client goes away; anything that drives input runs
            // to completion (detached), so a timed press always reaches its release.
            let res = if matches!(path.as_str(), "/api/wait_text" | "/api/wait_screen") {
                let _operation = operation;
                next.run(req).await
            } else {
                tokio::spawn(async move { let _operation = operation; next.run(req).await })
                    .await
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
            };
            let line = format!("{who}: POST {path} → {} in {} ms", res.status().as_u16(), t0.elapsed().as_millis());
            if res.status().is_client_error() || res.status().is_server_error() { logs.warn("api", line) } else { logs.debug("api", line) }
            res
        }
    }));
    let token_logs = bench_logs.clone();
    let r = match token {
        Some(t) => r.layer(axum::middleware::from_fn(move |req: axum::extract::Request, next: axum::middleware::Next| {
            let t = t.clone();
            let logs = token_logs.clone();
            async move {
                let p = req.uri().path().to_string();
                let public = p == "/" || p.starts_with("/static/") || p == "/favicon.ico";
                let q = Query::<HashMap<String, String>>::try_from_uri(req.uri()).map(|q| q.0).unwrap_or_default();
                let given = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
                    .map(|v| v.trim_start_matches("Bearer ").trim().to_string())
                    .or_else(|| q.get("token").cloned())
                    .unwrap_or_default();
                if !public && !same(given.as_bytes(), t.as_bytes()) {
                    if !logs.throttled("api-token", 10.0) {
                        logs.warn("api", format!("refused {p}: wrong or missing API token (unauthorized)"));
                    }
                    return (StatusCode::UNAUTHORIZED, "token required").into_response();
                }
                next.run(req).await
            }
        })),
        None => r,
    };
    let guard_logs = bench_logs;
    r.layer(axum::middleware::from_fn(move |req: axum::extract::Request, next: axum::middleware::Next| {
      let logs = guard_logs.clone();
      async move {
        if let Err(e) = guard_request(req.headers(), req.uri().path()) {
            if !logs.throttled(&format!("guard-{e}"), 10.0) {
                let origin = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()).unwrap_or("-").chars().take(80).collect::<String>();
                logs.warn("api", format!("refused {} {}: {e} (origin {origin}). Another web page tried to use NS2Bench; it was blocked.", req.method(), req.uri().path()));
            }
            return (StatusCode::FORBIDDEN, e).into_response();
        }
        let mut res = next.run(req).await;
        // No other site may frame the UI (clickjacking the driving controls).
        let h = res.headers_mut();
        h.insert(header::X_FRAME_OPTIONS, header::HeaderValue::from_static("DENY"));
        h.insert(header::CONTENT_SECURITY_POLICY, header::HeaderValue::from_static("frame-ancestors 'none'"));
        h.insert(header::X_CONTENT_TYPE_OPTIONS, header::HeaderValue::from_static("nosniff"));
        h.insert(header::REFERRER_POLICY, header::HeaderValue::from_static("no-referrer"));
        res
      }
    }))
}

/// Constant-time comparison for tokens.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn no_cache(mut r: Response) -> Response {
    r.headers_mut().insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    r
}

async fn index() -> Response {
    asset_named("index.html")
}

pub fn page(path: &str) -> Response { asset_named(path) }

fn asset_named(path: &str) -> Response {
    match Web::get(path) {
        Some(f) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            no_cache(([(header::CONTENT_TYPE, mime.as_ref().to_string())], f.data.into_owned()).into_response())
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn asset(axum::extract::Path(path): axum::extract::Path<String>) -> Response {
    asset_named(&path)
}

async fn status(State(b): State<S>) -> Json<Value> {
    Json(b.status())
}

async fn events(State(b): State<S>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let after: f64 = q.get("after").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let limit: usize = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(200).clamp(1, 200);
    let source = q.get("source").filter(|s| !s.is_empty());
    let v: Vec<_> = b.hub.events.lock().unwrap().iter().filter(|e| e.t > after && source.is_none_or(|s| &e.source == s)).cloned().collect();
    Json(serde_json::to_value(&v[v.len().saturating_sub(limit)..]).unwrap())
}

async fn logs(State(b): State<S>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let entries = b.logs.query_level(q.get("source").map(String::as_str).filter(|s| !s.is_empty()),
        q.get("after").and_then(|v| v.parse().ok()).unwrap_or(0),
        q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(200),
        q.get("contains").map(String::as_str).filter(|s| !s.is_empty()),
        q.get("level").map(String::as_str).filter(|s| crate::logs::LEVELS.contains(s)));
    Json(json!({"run": b.logs.run, "sources": b.logs.sources(), "levels": b.logs.level_counts(), "entries": entries}))
}

/// How long an agent's look waits for a card that was closed while its console slept.
pub const LOOK_LIMIT: Duration = Duration::from_secs(6);

pub fn encode_image(jpeg: &[u8], fmt: &str, max_width: Option<u32>) -> Result<(Vec<u8>, &'static str)> {
    if fmt != "png" && max_width.is_none() {
        return Ok((jpeg.to_vec(), "image/jpeg"));
    }
    let mut img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)?;
    if let Some(w) = max_width {
        if img.width() > w {
            let h = (img.height() as f64 * w as f64 / img.width() as f64).round() as u32;
            // (small pictures, like the console strip's every two seconds: the cheap filter is plenty)
            let filter = if w <= 480 { image::imageops::FilterType::Triangle } else { image::imageops::FilterType::Lanczos3 };
            img = img.resize_exact(w, h, filter);
        }
    }
    let mut out = std::io::Cursor::new(vec![]);
    if fmt == "png" {
        img.write_to(&mut out, image::ImageFormat::Png)?;
        Ok((out.into_inner(), "image/png"))
    } else {
        let rgb = img.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&rgb)?;
        Ok((out.into_inner(), "image/jpeg"))
    }
}

async fn screenshot(State(b): State<S>, h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> R<Response> {
    let c = b.target()?;
    // (an agent or a script wants to see it now; the page's own tiles don't keep a card open)
    if h.get("sec-fetch-site").is_none() && !h.contains_key("x-ns2bench-ui") { c.frames.fresh(LOOK_LIMIT).await; }
    let f = c.frames.latest().filter(|f| f.at.elapsed() < Duration::from_secs(5))
        .ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, format!("no live video ({})",
            c.frames.error.lock().unwrap().clone().unwrap_or("waiting".into()))))?;
    let fmt = q.get("format").map(|s| s.to_lowercase()).unwrap_or("jpeg".into());
    if !["jpeg", "jpg", "png"].contains(&fmt.as_str()) {
        return Err(bad("format must be jpeg or png"));
    }
    let mw: Option<u32> = q.get("max_width").and_then(|v| v.parse().ok());
    if mw.is_some_and(|w| !(16..=8192).contains(&w)) {
        return Err(bad("max_width must be 16-8192"));
    }
    let region = crate::ocr::parse_region(&q.get("region").map(|s| Value::String(s.clone())).unwrap_or(Value::Null))?;
    let jpeg = f.jpeg.clone();
    let (data, ct) = tokio::task::spawn_blocking(move || -> anyhow::Result<(Vec<u8>, &'static str)> {
        let src = match region { Some(r) => crate::ocr::crop(&jpeg, r)?, None => jpeg.to_vec() };
        let fmt = if region.is_some() && fmt != "png" && mw.is_none() { "jpeg".to_string() } else { fmt };
        encode_image(&src, &fmt, mw)
    }).await.map_err(|e| bad(e.to_string()))??;
    Ok(([(header::CONTENT_TYPE, ct.to_string()), (header::CACHE_CONTROL, "no-store".into()),
         (header::HeaderName::from_static("x-frame-seq"), f.seq.to_string()),
         (header::HeaderName::from_static("x-frame-age-ms"), f.at.elapsed().as_millis().to_string())], data).into_response())
}

/// ?width=960&fps=24: a smaller, lighter picture (for a phone on Wi-Fi).
async fn stream(State(b): State<S>, Query(q): Query<HashMap<String, String>>, phone: Option<axum::Extension<crate::phone::Phone>>) -> Response {
    let width: Option<u32> = q.get("width").and_then(|v| v.parse().ok()).map(|w: u32| w.clamp(160, 3840));
    let gap = Duration::from_secs_f64(1.0 / q.get("fps").and_then(|v| v.parse::<f64>().ok()).filter(|f| f.is_finite()).unwrap_or(240.0).clamp(1.0, 240.0));
    let c = match b.target() { Ok(c) => c, Err(e) => return (StatusCode::NOT_FOUND, e.to_string()).into_response() };
    let rx = (c.frames.latest.subscribe(), c.frames.watch());
    let s = futures::stream::unfold((rx, std::time::Instant::now()), move |((mut rx, watching), next)| {
      let phone = phone.clone();
      async move {
        tokio::time::sleep_until(next.into()).await;
        // (a phone view that is turned off ends within a second, also while no picture comes)
        loop {
            if !crate::phone::alive(&phone) { return None; }
            match tokio::time::timeout(Duration::from_secs(1), rx.changed()).await { Ok(r) => { r.ok()?; break; } Err(_) => continue }
        }
        // (from now: a slow line gets fewer pictures, not old ones)
        let next = std::time::Instant::now() + gap.mul_f64(0.9);
        let mut f = rx.borrow_and_update().clone()?;
        if let Some(w) = width {
            let j = f.jpeg.clone();
            if let Ok(Ok(small)) = tokio::task::spawn_blocking(move || lighter(&j, w)).await { f.jpeg = small.into(); }
        }
        // Header, the shared frame (no copy per viewer) and the trailer as separate chunks.
        let head = Bytes::from(format!("--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", f.jpeg.len()));
        let parts = [head, f.jpeg.clone(), Bytes::from_static(b"\r\n")].map(Ok::<Bytes, std::io::Error>);
        Some((futures::stream::iter(parts), ((rx, watching), next)))
      }
    }).flatten();
    Response::builder()
        .header(header::CONTENT_TYPE, "multipart/x-mixed-replace; boundary=frame")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from_stream(s))
        .unwrap()
}

/// A narrower copy of a picture, quickly: whole blocks of pixels averaged.
fn lighter(jpeg: &[u8], width: u32) -> Result<Vec<u8>> {
    let im = image::load_from_memory(jpeg)?.to_rgb8();
    let k = (im.width() as f64 / width as f64).round().max(1.0) as u32;
    let small = if k == 1 { im } else { image::imageops::thumbnail(&im, im.width() / k, im.height() / k) };
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 70).encode_image(&small)?;
    Ok(out)
}

async fn control(State(b): State<S>, h: HeaderMap, Json(body): Json<Value>) -> R<Json<Value>> {
    let who = source_of(&h, &body);
    let blocked = who != "ui" && b.hub.manual_only.load(std::sync::atomic::Ordering::Relaxed);
    // Checked before anything in this request is applied.
    if body["manual_only"].as_bool() == Some(false) && !from_browser(&h) {
        return Err(ApiError(StatusCode::FORBIDDEN, "only the person at the NS2Bench page can turn off manual-only mode".into()));
    }
    if let Some(m) = body["usb_mode"].as_str() {
        if !["standard", "hori", "pro", "pro1"].contains(&m) {
            return Err(bad("usb_mode must be standard, hori, pro (Switch 2 Pro Controller) or pro1 (Switch 1 Pro Controller)"));
        }
        if blocked {
            return Err(ApiError(StatusCode::CONFLICT, "manual-only mode is on: only the person at the NS2Bench page can switch the USB mode".into()));
        }
        crate::settings::agents_blocked(&b, &h, &body)?;
        // Not in the middle of an agent's input: the controller disconnects during the switch.
        let _quiet = b.hub.configuration_guard().map_err(|e| ApiError(StatusCode::CONFLICT, e.to_string()))?;
        // (kept as the board's start-up mode only when the person picked it on the page)
        b.hub.switch_usb_mode_as(m, from_browser(&h))?;
        // Picked on the page for the console the controller is on: that's its choice from now on
        // (saved in its profile). Anything else stays a hand-picked mode until the next placement.
        let saved = b.controller_console().filter(|_| from_browser(&h))
            .filter(|c| crate::console::mode_for(&c.model.lock().unwrap(), crate::console::controller_of(m)) == m);
        match saved {
            Some(c) => {
                // (recorded only: the switch above is already under way)
                *c.controller.lock().unwrap() = crate::console::controller_of(m).to_string();
                b.hub.manual_mode.store(false, std::sync::atomic::Ordering::SeqCst);
                let _ = b.save_consoles();
                b.logs.add("bench", format!("{}: controller set to {}", c.name(), if m == "standard" || m == "hori" { "controller + keyboard" } else { "Pro Controller" }));
            }
            None => b.hub.manual_mode.store(true, std::sync::atomic::Ordering::SeqCst),
        }
        b.logs.add("bench", format!("board USB mode -> {m} (the console sees the controller reconnect)"));
    }
    if let Some(on) = body["screen_log"].as_bool() {
        if blocked {
            return Err(ApiError(StatusCode::CONFLICT, "manual-only mode is on: only the person at the NS2Bench page can change this".into()));
        }
        b.screen_log.store(on, std::sync::atomic::Ordering::Relaxed);
        b.logs.add("bench", format!("screen log {}", if on { "on" } else { "off" }));
    }
    if let Some(on) = body["manual_only"].as_bool() {
        b.hub.manual_only.store(on, std::sync::atomic::Ordering::Relaxed);
        b.hub.log(&source_of(&h, &body), "manual_only", json!({"on": on}));
        if on { b.hub.clear_agent(); }
        crate::settings::save_blocked(&b, on);
    }
    Ok(Json(b.status()))
}

fn done(b: &Bench) -> Json<Value> {
    Json(json!({"ok": true, "input": b.hub.status()}))
}

/// Those fields of a request that are given (as a step has them).
fn picked(v: &Value, keys: &[&str], or: &[(&str, Value)]) -> Value {
    let mut o: serde_json::Map<String, Value> = or.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    for k in keys { if let Some(x) = v.get(*k).filter(|x| !x.is_null()) { o.insert(k.to_string(), x.clone()); } }
    Value::Object(o)
}

async fn press(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.press(&args::some_names(&v, "buttons")?, args::whole(&v, "hold_ms")?.unwrap_or(100), &source_of(&h, &v), false).await?;
    b.agent_did(&source_of(&h, &v), json!({"press": args::some_names(&v, "buttons")?, "hold_ms": args::whole(&v, "hold_ms")?.unwrap_or(100)}));
    Ok(done(&b))
}
async fn hold(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.hold(&args::some_names(&v, "buttons")?, &source_of(&h, &v))?;
    b.agent_did(&source_of(&h, &v), json!({"hold": args::some_names(&v, "buttons")?}));
    Ok(done(&b))
}
async fn release(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    let names = args::names(&v, "buttons")?;
    let who = source_of(&h, &v);
    b.hub.release(if names.is_empty() { None } else { Some(&names) }, &who)?;
    // the person's "let go of everything" means everything, an agent's held button too
    if names.is_empty() && who == "ui" { b.hub.clear_agent(); b.hub.release_source("test"); }
    b.agent_did(&source_of(&h, &v), json!({"release": names}));
    Ok(done(&b))
}
async fn stick(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.stick(v["stick"].as_str().unwrap_or("left"), args::num(&v, "x")?.unwrap_or(0.0), args::num(&v, "y")?.unwrap_or(0.0),
        args::whole(&v, "hold_ms")?, &source_of(&h, &v)).await?;
    b.agent_did(&source_of(&h, &v), picked(&v, &["stick", "x", "y", "hold_ms"], &[("stick", json!("left"))]));
    Ok(done(&b))
}
async fn key(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.key(v["key"].as_str().ok_or_else(|| bad("key required"))?, &args::names(&v, "modifiers")?, args::whole(&v, "hold_ms")?.unwrap_or(60), &source_of(&h, &v)).await?;
    b.agent_did(&source_of(&h, &v), picked(&v, &["key", "modifiers", "hold_ms"], &[]));
    Ok(done(&b))
}
async fn type_text(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.type_text(v["text"].as_str().ok_or_else(|| bad("text required"))?, args::whole(&v, "delay_ms")?.unwrap_or(40), &source_of(&h, &v)).await?;
    b.agent_did(&source_of(&h, &v), json!({"type": v["text"], "delay_ms": args::whole(&v, "delay_ms")?.unwrap_or(40)}));
    Ok(done(&b))
}
async fn mouse(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.mouse(args::signed(&v, "dx")?, args::signed(&v, "dy")?, args::signed(&v, "wheel")?, args::bits(&v, "buttons")?, &source_of(&h, &v))?;
    b.agent_did(&source_of(&h, &v), json!({"mouse": picked(&v, &["dx", "dy", "wheel", "buttons"], &[])}));
    Ok(done(&b))
}
async fn click(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    b.hub.click(v["button"].as_str().unwrap_or("left"), args::whole(&v, "hold_ms")?.unwrap_or(60), &source_of(&h, &v)).await?;
    b.agent_did(&source_of(&h, &v), json!({"click": v["button"].as_str().unwrap_or("left"), "hold_ms": args::whole(&v, "hold_ms")?.unwrap_or(60)}));
    Ok(done(&b))
}

/// What a step can do in a sequence; a test has more (crate::testrun::ACTIONS).
pub const ACTIONS: &[&str] = &["press", "hold", "release", "stick", "key", "key_down", "key_up", "type", "mouse", "click"];

/// The longest wait one step can have.
pub const MAX_WAIT_MS: u64 = 300_000;

/// Every step, checked before the first one runs: a typo in the last step must not be found
/// with half of the presses already made. A step does one thing, and may then wait (`wait_ms`).
pub fn check_steps(steps: &[Value], more: &[&str]) -> Result<()> {
    for (i, s) in steps.iter().enumerate() {
        check_step(s, more).map_err(|e| anyhow::anyhow!("step {}: {e}", i + 1))?;
    }
    Ok(())
}

fn check_step(s: &Value, more: &[&str]) -> Result<()> {
    use crate::inputs::{char_to_key, parse_buttons};
    let o = s.as_object().ok_or_else(|| anyhow::anyhow!("a step looks like {{\"press\": [\"A\"]}}, not {s}"))?;
    let does: Vec<&str> = ACTIONS.iter().chain(more).copied().filter(|k| o.contains_key(*k)).collect();
    // (too long is said here: cut short in silence, everything after it would come too early)
    for (k, most) in [("wait_ms", MAX_WAIT_MS), ("hold_ms", crate::inputs::MAX_HOLD_MS), ("delay_ms", 2000), ("timeout_ms", MAX_WAIT_MS)] {
        if let Some(n) = args::whole(s, k)? {
            anyhow::ensure!(n <= most, "{k} is at most {most}{}", if k == "hold_ms" { " (longer: hold, wait_ms and release)" } else { "" });
        }
    }
    let text = |k: &str| s[k].as_str().ok_or_else(|| anyhow::anyhow!("{k} must be text, not {}", s[k]));
    match does[..] {
        [] if o.contains_key("wait_ms") || (!more.is_empty() && o.contains_key("note")) => {}
        [] => anyhow::bail!("unknown step {s}: use {}, wait_ms", ACTIONS.iter().chain(more).copied().collect::<Vec<_>>().join(", ")),
        [k @ ("press" | "hold" | "probe")] => { parse_buttons(&args::some_names(s, k)?)?; }
        ["release"] => { parse_buttons(&args::names(s, "release")?)?; }
        ["stick"] => {
            anyhow::ensure!(["left", "right", "l", "r"].contains(&text("stick")?.to_lowercase().as_str()), "stick must be \"left\" or \"right\"");
            args::num(s, "x")?;
            args::num(s, "y")?;
        }
        ["key"] => { key_code(text("key")?)?; args::names(s, "modifiers")?; }
        ["key_down" | "key_up"] => { let n = text(does[0])?; if crate::inputs::modifier_bit(n).is_none() { key_code(n)?; } }
        ["type"] => { text("type")?.chars().try_for_each(|c| char_to_key(c).map(|_| ()))?; }
        ["click"] => anyhow::ensure!(["left", "right", "middle"].contains(&text("click")?), "click is left, right or middle"),
        ["mouse"] => {
            anyhow::ensure!(s["mouse"].is_object(), "mouse looks like {{\"dx\": 40, \"dy\": 0}}");
            for k in ["dx", "dy", "wheel"] { args::signed(&s["mouse"], k)?; }
            args::bits(&s["mouse"], "buttons")?;
        }
        ["screenshot"] => {}
        ["expect_picture"] => {
            crate::picture::small(&crate::picture::jpeg_of(text("expect_picture")?)?)?;
            crate::ocr::parse_region(&s["region"])?;
            if let Some(n) = args::num(s, "tolerance")? { anyhow::ensure!((1.0..=255.0).contains(&n), "tolerance is 1 to 255"); }
        }
        ["wait_screen"] => anyhow::ensure!(["stable", "change"].contains(&text("wait_screen")?), "wait_screen is stable or change"),
        ["select"] => {
            anyhow::ensure!(!text("select")?.trim().is_empty(), "select needs the text to go to");
            if o.contains_key("then") { parse_buttons(&[text("then")?.to_string()])?; }
            if o.contains_key("direction") { anyhow::ensure!(["UP", "DOWN", "LEFT", "RIGHT"].contains(&text("direction")?.to_uppercase().as_str()), "direction is UP, DOWN, LEFT or RIGHT"); }
            args::whole(s, "max")?;
        }
        [k] => {
            let t = text(k)?;
            if s["regex"] == true { regex::Regex::new(t).map_err(|e| anyhow::anyhow!("invalid regex: {e}"))?; }
        }
        _ => anyhow::bail!("it does more than one thing ({}): make each its own step", does.join(", ")),
    }
    Ok(())
}

pub async fn run_sequence(b: &Bench, steps: &Value, source: &str) -> Result<()> {
    let steps = steps.as_array().ok_or_else(|| anyhow::anyhow!("steps must be a list"))?;
    if steps.len() > 200 { anyhow::bail!("at most 200 steps"); }
    check_steps(steps, &[])?;
    for s in steps {
        if let Err(e) = run_step(b, s, source).await {
            // a failed step must not leave a hold from an earlier step down on the console
            b.hub.release_source(source);
            return Err(e);
        }
    }
    Ok(())
}

async fn run_step(b: &Bench, s: &Value, source: &str) -> Result<()> {
    if s.get("press").is_some() {
        b.hub.press(&args::some_names(s, "press")?, args::whole(s, "hold_ms")?.unwrap_or(100), source, false).await?;
    } else if s.get("hold").is_some() {
        b.hub.hold(&args::some_names(s, "hold")?, source)?;
    } else if s.get("release").is_some() {
        let n = args::names(s, "release")?;
        b.hub.release(if n.is_empty() { None } else { Some(&n) }, source)?;
    } else if let Some(st) = s["stick"].as_str() {
        b.hub.stick(st, args::num(s, "x")?.unwrap_or(0.0), args::num(s, "y")?.unwrap_or(0.0), args::whole(s, "hold_ms")?, source).await?;
    } else if let Some(k) = s["key"].as_str() {
        b.hub.key(k, &args::names(s, "modifiers")?, args::whole(s, "hold_ms")?.unwrap_or(60), source).await?;
    } else if let Some(k) = s["key_down"].as_str() {
        b.hub.key_hold(k, true, source)?;
    } else if let Some(k) = s["key_up"].as_str() {
        b.hub.key_hold(k, false, source)?;
    } else if let Some(t) = s["type"].as_str() {
        b.hub.type_text(t, args::whole(s, "delay_ms")?.unwrap_or(40), source).await?;
    } else if let Some(m) = s.get("mouse") {
        b.hub.mouse(args::signed(m, "dx")?, args::signed(m, "dy")?, args::signed(m, "wheel")?, args::bits(m, "buttons")?, source)?;
    } else if let Some(c) = s["click"].as_str() {
        b.hub.click(c, args::whole(s, "hold_ms")?.unwrap_or(60), source).await?;
    }
    // ({"press": ["A"], "wait_ms": 500}: press, then wait)
    if let Some(w) = args::whole(s, "wait_ms")? {
        tokio::time::sleep(Duration::from_millis(w.min(MAX_WAIT_MS))).await;
    }
    Ok(())
}

async fn sequence(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    run_sequence(&b, &v["steps"], &source_of(&h, &v)).await?;
    for step in v["steps"].as_array().into_iter().flatten() { b.agent_did(&source_of(&h, &v), step.clone()); }
    Ok(done(&b))
}

async fn get_video(State(b): State<S>) -> R<Json<Value>> {
    let con = b.target()?;
    let c = con.video_cfg.lock().unwrap().clone();
    // cards other consoles use (each console needs its own)
    let in_use: Vec<Value> = b.list().iter().filter(|o| o.id != con.id)
        .filter_map(|o| o.video_cfg.lock().unwrap()["device"].as_str().map(|d| json!({"device": d, "console": o.name()}))).collect();
    Ok(Json(json!({"console": con.id, "in_use": in_use, "settings": {"backend": c["backend"], "device": c["device"], "device_name": c["device_name"], "width": c["width"], "height": c["height"],
        "fps": c["fps"], "quality": c["quality"], "codec": c["codec"], "audio_device": c["audio_device"]},
        // Listing can be slow the first time (macOS builds its capture helper): never hang the caller.
        "devices": tokio::time::timeout(Duration::from_secs(8), crate::video::list_devices()).await.unwrap_or_else(|_| json!([]))})))
}

async fn post_video(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    if source_of(&h, &v) != "ui" && b.hub.manual_only.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(ApiError(StatusCode::CONFLICT, "manual-only mode is on: only the person at the NS2Bench page can change video settings".into()));
    }
    let mut v = v;
    if let Some(o) = v.as_object_mut() { o.remove("source"); }
    let c = b.target()?;
    b.set_video(&c, v).await?;
    Ok(Json(json!({"ok": true})))
}

/// POST routes that can't press anything on a console, or see to it themselves (doctor and power
/// press only when the controller is in the console they are about). Every other POST counts as input (fails
/// closed: a new route that presses is guarded without anyone remembering to list it), and only
/// goes through for the console the controller is plugged into.
const NOT_INPUT: &[&str] = &["/api/release", "/api/control", "/api/clip", "/api/wait_screen", "/api/wait_text", "/mcp",
    "/api/network/shared", "/api/power", "/api/power/settings", "/api/doctor", "/api/input", "/api/network", "/api/video", "/api/consoles", "/api/prefs",
    "/api/tests", "/api/tests/delete", "/api/agent_run", "/api/crash_catcher", "/api/test/stop", "/api/record", "/api/reports/delete", "/api/clips/delete",
    "/api/look", "/api/places", "/api/places/delete", "/api/smoothness", "/api/macros", "/api/macros/delete", "/api/schedule", "/api/phone"];

async fn console_layer(State(b): State<S>, req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let sel = crate::console::requested(&req);
    // An agent is still there (what it holds stays held): any request that isn't the page's own,
    // but for the ones a monitor repeats by itself.
    let from_page = req.headers().contains_key("sec-fetch-site") || req.headers().contains_key("x-ns2bench-ui");
    if !from_page && !matches!(req.uri().path(), "/api/status" | "/api/health" | "/api/logs" | "/api/events") { b.hub.agent_seen(); }
    crate::console::SELECTED.scope(sel, async move {
        let input = req.method() == axum::http::Method::POST && !NOT_INPUT.contains(&req.uri().path());
        if input {
            if let Err(e) = b.check_input_target() {
                return ApiError::from(e).into_response();
            }
        }
        // While this request runs, the controller must stay where it was: moving it (or the
        // cable moving) stops a long sequence or test instead of it pressing on the new console.
        let generation = b.hub.generation.load(std::sync::atomic::Ordering::SeqCst);
        crate::inputs::RUN_GENERATION.scope(input.then_some(generation), next.run(req)).await
    }).await
}

async fn get_consoles(State(b): State<S>) -> Json<Value> {
    let on = b.controller_on.lock().unwrap().clone();
    Json(json!({"consoles": b.infos(on.as_deref()),
        "controller_on": on, "controller_follows_view": crate::console::FOLLOW_VIEW.load(std::sync::atomic::Ordering::Relaxed),
        "keep_awake": crate::console::KEEP_AWAKE.load(std::sync::atomic::Ordering::Relaxed),
        "models": crate::console::MODELS.iter().map(|m| json!({"id": m.0, "name": m.1, "mode": m.2})).collect::<Vec<_>>()}))
}

/// {"action": "add"|"update"|"remove"|"controller", ...}. The page only: agents can read the
/// consoles, but where the controller is plugged in (and what the bench is) is the person's call.
async fn post_consoles(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    crate::settings::agents_blocked(&b, &h, &v)?;
    if !from_browser(&h) {
        return Err(ApiError(StatusCode::FORBIDDEN, "only the person at the NS2Bench page can change the consoles or say where the controller is".into()));
    }
    let id = v["id"].as_str().unwrap_or("");
    match v["action"].as_str().unwrap_or("") {
        "add" => { let c = b.add_console(&v)?; Ok(Json(json!({"ok": true, "id": c.id}))) }
        "update" => { b.update_console(id, &v)?; Ok(Json(json!({"ok": true}))) }
        "remove" => { b.remove_console(id)?; Ok(Json(json!({"ok": true}))) }
        "controller" => { b.set_controller_on(if id.is_empty() { None } else { Some(id) })?; Ok(Json(json!({"ok": true}))) }
        // the page switched to this console: the shared controller follows when set to
        "follow" => { let moved = b.follow_view(id)?; Ok(Json(json!({"ok": true, "moved": moved}))) }
        "order" => {
            let ids: Vec<String> = v["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            b.reorder(&ids)?;
            Ok(Json(json!({"ok": true})))
        }
        "settings" => {
            if let Some(f) = v["controller_follows_view"].as_bool() {
                crate::console::FOLLOW_VIEW.store(f, std::sync::atomic::Ordering::Relaxed);
                b.save_consoles()?;
            }
            if let Some(k) = v["keep_awake"].as_bool() {
                crate::console::KEEP_AWAKE.store(k, std::sync::atomic::Ordering::Relaxed);
                b.save_consoles()?;
                b.logs.add("bench", if k { "keep awake: on (the controller's console gets a small stick nudge after 4 minutes without input)" } else { "keep awake: off" });
            }
            Ok(Json(json!({"ok": true})))
        }
        other => Err(bad(format!("unknown action {other:?}: add, update, remove, controller, follow, order or settings"))),
    }
}

async fn ws_ui(State(b): State<S>, Query(q): Query<HashMap<String, String>>, phone: Option<axum::Extension<crate::phone::Phone>>, ws: WebSocketUpgrade) -> Response {
    // Without the app's UI key the socket still shows status and logs, but can't drive.
    let drive = ui_key_ok(q.get("ui").map(String::as_str)) && phone.as_ref().is_none_or(|p| p.0.drive);
    ws.on_upgrade(move |sock| ui_socket(b, sock, drive, phone))
}

async fn ui_socket(b: S, sock: WebSocket, drive: bool, phone: Option<axum::Extension<crate::phone::Phone>>) {
    b.logs.debug("bench", "a NS2Bench page connected");
    struct Gone(S);
    impl Drop for Gone { fn drop(&mut self) { self.0.logs.debug("bench", "a NS2Bench page disconnected"); } }
    let _gone = Gone(b.clone());
    let (mut tx, mut rx) = sock.split();
    let mut pushes = b.hub.tx.subscribe();
    let mut logs = b.logs.tx.subscribe();
    let b2 = b.clone();
    let on_phone = phone.is_some();
    let sender = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            let msg = tokio::select! {
                p = pushes.recv() => match p {
                    Ok(Push::Pad { pad, agent }) => json!({"t": "pad", "pad": pad, "agent": agent}),
                    Ok(Push::Event(e)) => json!({"t": "event", "event": e}),
                    Err(_) => continue,
                },
                l = logs.recv() => match l { Ok(e) => json!({"t": "log", "entry": e}), Err(_) => continue },
                _ = tick.tick() => json!({"t": "status", "status": b2.status(), "drive": drive}),
            };
            // (a phone shows the console, not the logs or who did what)
            if on_phone && (msg["t"] == "log" || msg["t"] == "event") { continue; }
            if tx.send(Message::Text(msg.to_string().into())).await.is_err() {
                break;
            }
        }
    });
    // While something is held, the page says so every second. A page that falls silent then (a
    // laptop asleep, Wi-Fi gone: the connection can stay half-open for minutes) has let go.
    let mut last = std::time::Instant::now();
    static PAGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let me = PAGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let owner = |b: &S| b.hub.ui_owner.load(std::sync::atomic::Ordering::Relaxed) == me;
    loop {
        if !crate::phone::alive(&phone) { break; }
        let m = match tokio::time::timeout(Duration::from_secs(1), rx.next()).await {
            Err(_) => {
                if drive && owner(&b) && last.elapsed() > Duration::from_secs(4) && b.hub.ui_active() {
                    b.logs.warn("bench", "the NS2Bench page went silent while holding input: released");
                    b.hub.release_ui();
                }
                continue;
            }
            Ok(Some(Ok(m))) => m,
            Ok(_) => break,
        };
        last = std::time::Instant::now();
        let Message::Text(t) = m else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        if !drive { continue; }
        let r = match v["t"].as_str() {
            Some("state") => {
                let keys: Vec<u8> = strs(&v["keynames"]).iter().filter_map(|k| key_code(k).ok()).collect();
                let sticks = v["sticks"].as_array().filter(|a| a.len() == 4)
                    .map(|a| [0, 1, 2, 3].map(|i| a[i].as_u64().unwrap_or(128).min(255) as u8));
                let (buttons, dpad, mods) = (v["buttons"].as_u64().unwrap_or(0) as u32, v["dpad"].as_u64().unwrap_or(0) as u8, v["mods"].as_u64().unwrap_or(0) as u8);
                // (a page that opens or reconnects says "nothing held": not about what the person
                // holds in another window)
                let nothing = buttons == 0 && dpad == 0 && mods == 0 && keys.is_empty() && sticks.is_none_or(|s| s == [crate::inputs::CENTER; 4]);
                if nothing && !owner(&b) { continue; }
                b.hub.set_ui_state(buttons, dpad, sticks, mods, keys)
            }
            Some("mouse") if !owner(&b) && ["dx", "dy", "wheel", "buttons"].iter().all(|k| v[*k].as_i64().unwrap_or(0) == 0) => continue,
            Some("mouse") => b.hub.mouse(v["dx"].as_i64().unwrap_or(0) as i32, v["dy"].as_i64().unwrap_or(0) as i32,
                v["wheel"].as_i64().unwrap_or(0) as i32, v["buttons"].as_u64().map(|x| x as u8), "ui"),
            _ => Ok(()),
        };
        let _ = r; // errors surface through status (input offline) rather than per message
        // this page now holds something: it's the one whose silence or closing lets go
        if b.hub.ui_active() { b.hub.ui_owner.store(me, std::sync::atomic::Ordering::Relaxed); }
    }
    sender.abort();
    // tab closed: release what it was holding (not what another open page holds)
    if drive && (owner(&b) || b.hub.ui_owner.load(std::sync::atomic::Ordering::Relaxed) == 0) { b.hub.release_ui(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::Request};
    use tower::ServiceExt;

    #[test]
    fn cross_site_and_rebinding_requests_are_refused() {
        let h = |pairs: &[(&str, &str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs { m.insert(axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap()); }
            m
        };
        assert!(guard_request(&h(&[("host", "127.0.0.1:7630")]), "/api/press").is_ok());
        assert!(guard_request(&h(&[("host", "localhost:7630"), ("origin", "http://localhost:7630")]), "/ws").is_ok());
        assert!(guard_request(&h(&[("host", "[::1]:7630"), ("origin", "http://[::1]:7630")]), "/ws").is_ok());
        assert!(guard_request(&h(&[("host", "127.0.0.1:7630"), ("origin", "https://evil.example")]), "/api/press").is_err());
        assert!(guard_request(&h(&[("host", "127.0.0.1:7630"), ("origin", "null")]), "/api/press").is_err());
        assert!(guard_request(&h(&[("host", "rebind.evil.example:7630")]), "/api/status").is_err());
        assert!(guard_request(&h(&[("host", "127.0.0.1:7630")]), "/ws").is_err());
        // Only the page itself is "ui"; scripts claiming it are agents.
        assert_eq!(source_of(&h(&[]), &json!({"source":"ui"})), "api");
        assert_eq!(source_of(&h(&[("origin", "http://127.0.0.1:7630")]), &json!({"source":"ui"})), "ui");
    }

    #[tokio::test]
    async fn cancelled_press_still_releases() {
        // (a board that answers: a press that can't be sent at all isn't held any more)
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let (r, mut w) = s.into_split();
            let mut lines = tokio::io::BufReader::new(r).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let v: Value = serde_json::from_str(&line).unwrap_or_default();
                let reply = if v.get("hello").is_some() { Some(r#"{"ok":"ready","udc":"configured","devices":["pad","kbd"],"mode":"pro"}"#.to_string()) }
                    else { v["ping"].as_u64().map(|n| format!(r#"{{"pong":{n}}}"#)) };
                if let Some(reply) = reply { if w.write_all(format!("{reply}\n").as_bytes()).await.is_err() { break; } }
            }
        });
        let b = Bench::new(crate::Config::from_raw(None, json!({"input":{"backend":"hidd","host":"127.0.0.1","port":port},"video":{"backend":"none"}})));
        for _ in 0..100 {
            if b.hub.status()["connected"] == true { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(b.hub.status()["connected"], true, "the test board should be connected");
        let app = router(b.clone());
        let request = Request::builder().method("POST").uri("/api/press").header("host", "127.0.0.1:7630")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"buttons":["A"],"hold_ms":300}"#)).unwrap();
        // The client gives up after 50 ms, mid-press.
        let _ = tokio::time::timeout(Duration::from_millis(50), app.oneshot(request)).await;
        assert_ne!(b.hub.status()["pad"][0], json!(0), "A should be down mid-press");
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(b.hub.status()["pad"][0], json!(0), "A must be released after the hold");
    }

    #[tokio::test]
    async fn active_api_operation_is_visible_until_it_finishes() {
        let b = Bench::new(crate::Config::from_raw(None,json!({"input":{"backend":"none"},"video":{"backend":"none"}})));
        let app = router(b.clone());
        let request = Request::builder().method("POST").uri("/api/sequence").header("content-type","application/json")
            .body(Body::from(r#"{"steps":[{"wait_ms":300}]}"#)).unwrap();
        let task=tokio::spawn(app.oneshot(request));
        tokio::time::timeout(Duration::from_secs(1),async {
            while b.status()["active_operations"] != 1 { tokio::task::yield_now().await; }
        }).await.unwrap();
        assert_eq!(task.await.unwrap().unwrap().status(),StatusCode::OK);
        assert_eq!(b.status()["active_operations"],0);
    }

    #[tokio::test]
    async fn assets_status_screenshot_auth_and_input_contract() {
        let cfg = crate::config::Config::from_raw(None, json!({
            "server":{"token":"synthetic-api-token"}, "video":{"backend":"none"},
            "input":{"backend":"none"}, "audio":{"enabled":false}
        }));
        let mut bench = Bench::new(cfg);
        let (hub, mut rx) = crate::inputs::tests::fake();
        Arc::get_mut(&mut bench).unwrap().hub = hub;
        let mut jpeg=Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode(&[32,64,96], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
        bench.list()[0].frames.push(Bytes::from(jpeg.clone()));
        let app=router(bench.clone());
        let call = |method: &str, path: &str, body: Value, auth: bool| {
            let mut req=Request::builder().method(method).uri(path).header("content-type","application/json");
            if auth { req=req.header("authorization","Bearer synthetic-api-token"); }
            app.clone().oneshot(req.body(Body::from(body.to_string())).unwrap())
        };
        let home=call("GET","/",Value::Null,false).await.unwrap();
        assert_eq!(home.status(),StatusCode::OK);
        assert!(to_bytes(home.into_body(),1024*1024).await.unwrap().len()>100);
        assert_eq!(call("GET","/api/status",Value::Null,false).await.unwrap().status(),StatusCode::UNAUTHORIZED);
        let status=call("GET","/api/status",Value::Null,true).await.unwrap();
        assert_eq!(status.status(),StatusCode::OK);
        let data:Value=serde_json::from_slice(&to_bytes(status.into_body(),1024*1024).await.unwrap()).unwrap();
        assert_eq!(data["engine"],"native");
        for endpoint in ["/api/integrations", "/api/input", "/api/network"] {
            assert_eq!(call("GET",endpoint,Value::Null,false).await.unwrap().status(),StatusCode::UNAUTHORIZED);
            let response=call("GET",endpoint,Value::Null,true).await.unwrap();
            assert_eq!(response.status(),StatusCode::OK);
            let body=to_bytes(response.into_body(),1024*1024).await.unwrap();
            assert!(!String::from_utf8_lossy(&body).contains("synthetic-api-token"));
        }
        let shot=call("GET","/api/screenshot",Value::Null,true).await.unwrap();
        assert_eq!(shot.status(),StatusCode::OK);
        assert_eq!(&to_bytes(shot.into_body(),1024*1024).await.unwrap()[..2],&[0xff,0xd8]);
        assert_eq!(call("POST","/api/press",json!({"buttons":["NOPE"]}),true).await.unwrap().status(),StatusCode::BAD_REQUEST);
        assert_eq!(call("POST","/api/press",json!({"buttons":["A"],"hold_ms":16}),true).await.unwrap().status(),StatusCode::OK);
        assert!(matches!(rx.try_recv().unwrap(),crate::inputs::Msg::State([4,..],_)));
        assert!(matches!(rx.try_recv().unwrap(),crate::inputs::Msg::State(crate::inputs::NEUTRAL_PAD,_)));
        // the person's "let go of everything" at the page: what an agent holds too
        assert_eq!(call("POST","/api/hold",json!({"buttons":["A"],"source":"mcp"}),true).await.unwrap().status(),StatusCode::OK);
        assert_eq!(bench.hub.status()["pad"][0],4);
        let letgo=Request::builder().method("POST").uri("/api/release").header("content-type","application/json").header("host","127.0.0.1:7630")
            .header("origin","http://127.0.0.1:7630").header("authorization","Bearer synthetic-api-token").header("x-ns2bench-source","ui").body(Body::from("{}")).unwrap();
        assert_eq!(app.clone().oneshot(letgo).await.unwrap().status(),StatusCode::OK);
        assert_eq!(bench.hub.status()["pad"][0],0);
        assert_eq!(call("POST","/api/control",json!({"manual_only":true}),true).await.unwrap().status(),StatusCode::OK);
        assert_eq!(call("POST","/api/press",json!({"buttons":["A"],"source":"mcp"}),true).await.unwrap().status(),StatusCode::CONFLICT);
    }
}
