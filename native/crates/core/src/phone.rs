//! The phone view: a second address on the home network, for a phone or tablet. It is off until the
//! person at the bench turns it on, needs the code in its link (a new one each time), and serves only
//! the phone page: the picture, the sound and, if allowed, the controller, macros and waking up.
//! Settings, tests, logs and everything else stay at the computer.

use crate::bench::Bench;
use crate::server::{same, R, S};
use anyhow::{anyhow, Result};
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One phone session, carried by its requests: what is open ends when `live` turns false.
#[derive(Clone)]
pub struct Phone { pub live: Arc<AtomicBool>, pub drive: bool }
/// `None`, or a session that is still on.
pub fn alive(p: &Option<axum::Extension<Phone>>) -> bool { p.as_ref().is_none_or(|p| p.0.live.load(Ordering::Relaxed)) }

#[derive(Default)]
pub struct Access { token: String, drive: bool, session: Option<Session> }
struct Session { live: Arc<AtomicBool>, task: tokio::task::JoinHandle<()>, at: Arc<Mutex<Result<SocketAddr, String>>> }
impl Session { fn end(self) { self.live.store(false, Ordering::Relaxed); self.task.abort(); } }

pub fn routes(r: Router<S>) -> Router<S> {
    r.route("/api/phone", get(status).post(set)).route("/phone", get(|| async { crate::server::page("phone.html") }))
}

/// This computer's address on the home network: where its traffic to elsewhere would leave from.
/// (Nothing is sent: a UDP "connection" only looks up the route.)
fn home_address(b: &Bench) -> Result<IpAddr> {
    if let Some(ip) = b.cfg.server["phone_host"].as_str() { return Ok(ip.parse()?); }
    let routed = UdpSocket::bind("0.0.0.0:0").and_then(|s| { s.connect("192.0.2.1:9")?; s.local_addr() }).ok().map(|a| a.ip());
    let private = |ip: &IpAddr| matches!(ip, IpAddr::V4(v) if v.is_private());
    // (no way out, as on a network without internet: any private address but the console's own link)
    let consoles: Vec<Ipv4Addr> = b.list().iter().filter_map(|c| c.network_ip.lock().unwrap().as_ref()?.parse().ok()).collect();
    let near = |ip: &Ipv4Addr| consoles.iter().any(|c| c.octets()[..3] == ip.octets()[..3]);
    routed.filter(private).or_else(|| crate::shared_net::interfaces().iter().filter_map(|i| i["address"].as_str()?.parse::<Ipv4Addr>().ok()).find(|ip| !near(ip)).map(IpAddr::V4))
        .ok_or_else(|| anyhow!("This computer is not on a home network (Wi-Fi or cable)."))
}

fn info(b: &Bench, page: bool) -> Value {
    let st = b.phone.lock().unwrap();
    let Some(s) = &st.session else { return json!({"on": false, "drive": st.drive}) };
    let at = s.at.lock().unwrap().clone();
    match at {
        // (the link opens the console: only the page at the computer is told)
        Ok(a) if page => {
            let url = format!("http://{a}/phone?token={}", st.token);
            let qr = qrcode::QrCode::new(&url).map(|q| q.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).build()).unwrap_or_default();
            json!({"on": true, "drive": st.drive, "url": url, "qr": qr})
        }
        Ok(_) => json!({"on": true, "drive": st.drive}),
        Err(e) => json!({"on": true, "drive": st.drive, "error": e}),
    }
}

async fn status(State(b): State<S>, h: HeaderMap) -> Json<Value> { Json(info(&b, crate::server::is_page(&h))) }

/// {"on": true, "drive": true}
async fn set(State(b): State<S>, h: HeaderMap, Json(v): Json<Value>) -> R<Json<Value>> {
    crate::testlib::page_only(&h)?;
    let old = b.phone.lock().unwrap().session.take();
    let was_on = old.is_some();
    if let Some(old) = old { old.end(); }
    if v["on"] == true {
        let (live, at) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Err("starting".to_string()))));
        let drive = v["drive"] == true;
        let token = {
            let mut st = b.phone.lock().unwrap();
            // (only "may it press buttons" changed: the phone keeps its link)
            if !was_on || st.token.is_empty() { st.token = rand::random::<[u8; 16]>().iter().map(|x| format!("{x:02x}")).collect(); }
            st.drive = drive;
            st.token.clone()
        };
        let first = Arc::new(tokio::sync::Notify::new());
        let task = tokio::spawn(serve(b.clone(), Phone { live: live.clone(), drive }, token, drive, at.clone(), first.clone()));
        b.phone.lock().unwrap().session = Some(Session { live, task, at });
        let _ = tokio::time::timeout(Duration::from_secs(3), first.notified()).await;
        b.logs.add("bench", format!("phone view: on ({})", if drive { "it may press buttons" } else { "watching only" }));
    } else if was_on { b.logs.add("bench", "phone view: off"); }
    Ok(Json(info(&b, true)))
}

/// Listens until aborted; the computer's address can change (another Wi-Fi), so it is looked up again.
async fn serve(b: S, phone: Phone, token: String, drive: bool, at: Arc<Mutex<Result<SocketAddr, String>>>, first: Arc<tokio::sync::Notify>) {
    let port = b.cfg.server["phone_port"].as_u64().unwrap_or_else(|| b.cfg.server["port"].as_u64().unwrap_or(7630) + 10) as u16;
    let app = crate::server::router(b.clone()).layer(axum::middleware::from_fn({
        let (b, phone) = (b.clone(), phone.clone());
        move |req, next| gate(b.clone(), phone.clone(), token.clone(), drive, req, next)
    }));
    loop {
        let bound = async { let ip = home_address(&b)?; anyhow::Ok((ip, tokio::net::TcpListener::bind((ip, port)).await.map_err(|e| anyhow!("port {port} on this computer can't be used: {e}"))?)) }.await;
        match bound {
            Ok((ip, listener)) => {
                *at.lock().unwrap() = Ok(SocketAddr::new(ip, port));
                first.notify_one();
                let moved = async { loop { tokio::time::sleep(Duration::from_secs(10)).await; if home_address(&b).ok() != Some(ip) { break; } } };
                tokio::select! { _ = async { axum::serve(listener, app.clone()).await } => {} _ = moved => {} }
            }
            Err(e) => { *at.lock().unwrap() = Err(e.to_string()); first.notify_one(); }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// What a phone may ask for. Anything not listed doesn't exist there.
fn allowed(m: &Method, path: &str, drive: bool) -> bool {
    match *m {
        Method::GET => matches!(path, "/phone" | "/favicon.ico" | "/ws" | "/stream.mjpg" | "/audio" | "/api/macros") || path.starts_with("/static/"),
        Method::POST => drive && matches!(path, "/api/macros/play" | "/api/test/stop" | "/api/power"),
        _ => false,
    }
}

async fn gate(b: S, phone: Phone, token: String, drive: bool, mut req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let no = |code, text: &'static str| (code, text).into_response();
    if !phone.live.load(Ordering::Relaxed) { return no(StatusCode::FORBIDDEN, "the phone view was turned off"); }
    let path = req.uri().path().to_string();
    if !allowed(req.method(), &path, drive) { return no(StatusCode::FORBIDDEN, "not available on a phone"); }
    let mut q = axum::extract::Query::<HashMap<String, String>>::try_from_uri(req.uri()).map(|q| q.0).unwrap_or_default();
    let given = q.remove("token").or_else(|| req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).map(|v| v.trim_start_matches("Bearer ").trim().to_string())).unwrap_or_default();
    let public = path == "/phone" || path == "/favicon.ico" || path.starts_with("/static/");
    if !public && !same(given.as_bytes(), token.as_bytes()) {
        if !b.logs.throttled("phone-token", 10.0) { b.logs.warn("api", format!("phone view: refused {path}: wrong or missing code")); }
        return no(StatusCode::UNAUTHORIZED, "wrong code: scan the QR code again");
    }
    // From here on it is the person, for these few things: the engine's own keys go with the
    // request, and nothing the phone claims about itself does.
    q.remove("ui");
    let key = if drive { crate::server::ui_key() } else { None };
    if let (Some(k), "/ws") = (&key, path.as_str()) { q.insert("ui".into(), k.clone()); }
    let main = b.cfg.token();
    if let Some(t) = &main { q.insert("token".into(), t.clone()); }
    let query = crate::client::query(&q.iter().map(|(k, v)| (k.as_str(), v.clone())).collect::<Vec<_>>());
    match format!("{path}{query}").parse::<Uri>() { Ok(u) => *req.uri_mut() = u, Err(_) => return no(StatusCode::BAD_REQUEST, "bad address") }
    let h = req.headers_mut();
    for name in ["authorization", "x-ns2bench-ui", "x-ns2bench-source"] { h.remove(name); }
    if let Some(v) = key.and_then(|k| HeaderValue::from_str(&k).ok()) { h.insert("x-ns2bench-ui", v); }
    if drive { h.insert("x-ns2bench-source", HeaderValue::from_static("ui")); }
    if let Some(v) = main.and_then(|t| HeaderValue::from_str(&format!("Bearer {t}")).ok()) { h.insert(header::AUTHORIZATION, v); }
    req.extensions_mut().insert(Phone { drive, ..phone });
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    #[test]
    fn only_the_phone_page_is_served() {
        for p in ["/phone", "/static/phone.js", "/ws", "/stream.mjpg", "/audio", "/api/macros"] { assert!(allowed(&Method::GET, p, false), "{p}"); }
        for p in ["/", "/api/status", "/api/logs", "/api/bundle", "/api/input", "/api/tests", "/api/phone", "/api/prefs", "/mcp", "/clips/x.mp4", "/video"] { assert!(!allowed(&Method::GET, p, true), "{p}"); }
        for p in ["/api/macros/play", "/api/power"] { assert!(allowed(&Method::POST, p, true) && !allowed(&Method::POST, p, false), "{p}"); }
        for p in ["/api/power/settings", "/api/input", "/api/macros", "/api/macros/delete", "/api/tests", "/api/control", "/api/phone", "/api/press", "/mcp"] { assert!(!allowed(&Method::POST, p, true), "{p}"); }
    }

    #[tokio::test]
    async fn the_code_is_needed_and_off_means_off() {
        let b = Bench::new(crate::Config::from_raw(None, json!({"server": {"token": "main-token"}, "input": {"backend": "none"}, "video": {"backend": "none"}})));
        let live = Arc::new(AtomicBool::new(true));
        let app = |drive| { let (b2, p) = (b.clone(), Phone { live: live.clone(), drive }); crate::server::router(b.clone()).layer(axum::middleware::from_fn(move |req, next| gate(b2.clone(), p.clone(), "phone-code".into(), drive, req, next))) };
        let ask = |drive, method: &str, path: &str| app(drive).oneshot(axum::http::Request::builder().method(method).uri(path).header("host", "192.168.1.5:7640").header("origin", "http://192.168.1.5:7640").header("content-type", "application/json").body(Body::from("{}")).unwrap());
        assert_eq!(ask(true, "GET", "/phone").await.unwrap().status(), StatusCode::OK);
        assert_eq!(ask(true, "GET", "/api/macros").await.unwrap().status(), StatusCode::UNAUTHORIZED);
        // (the computer's own token is not the phone's)
        assert_eq!(ask(true, "GET", "/api/macros?token=main-token").await.unwrap().status(), StatusCode::UNAUTHORIZED);
        assert_eq!(ask(true, "GET", "/api/macros?token=phone-code").await.unwrap().status(), StatusCode::OK);
        assert_eq!(ask(true, "GET", "/api/status?token=phone-code").await.unwrap().status(), StatusCode::FORBIDDEN);
        assert_eq!(ask(true, "POST", "/api/test/stop?token=phone-code").await.unwrap().status(), StatusCode::OK);
        assert_eq!(ask(false, "POST", "/api/test/stop?token=phone-code").await.unwrap().status(), StatusCode::FORBIDDEN);
        live.store(false, Ordering::Relaxed);
        assert_eq!(ask(true, "GET", "/phone").await.unwrap().status(), StatusCode::FORBIDDEN);
    }
}
