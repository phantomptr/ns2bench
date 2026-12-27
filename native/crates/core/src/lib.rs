//! NS2Bench engine. See the repository README.
pub mod args;
pub mod audio;
pub mod bench;
pub mod calib;
pub mod ch9329;
pub mod client;
pub mod mcp;
pub mod doctor;
pub mod dvr;
pub mod nav;
pub mod pause;
pub mod nxlink;
pub mod ocr;
pub mod power;
pub mod testrun;
pub mod testlib;
pub mod record;
pub mod select;
pub mod crash;
pub mod agentrun;
pub mod picture;
pub mod smooth;
pub mod places;
pub mod compare;
pub mod macros;
pub mod schedule;
pub mod phone;
pub mod strip;
pub mod config;
pub mod crashlog;
pub mod report;
pub mod features;
pub mod h264;
pub mod inputs;
pub mod logs;
pub mod server;
pub mod transport;
pub mod video;

pub use bench::Bench;
pub use config::Config;

/// Linux: keep the memory of old pictures from piling up. glibc gives threads their own pools of
/// 64 MB, up to 8 per processor core, and a picture made in one and dropped by another thread
/// leaves holes there that are hardly ever given back: after a day the app held 14 GB. Two pools
/// for all threads: what one drops, the next picture takes. (Giving each picture back at once,
/// with M_MMAP_THRESHOLD, saves a little more and costs a third more processor time.)
/// Call it first thing in `main`.
pub fn steady_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: sets one limit of the C library's allocator. The library reads it once, when the
    // second thread first takes memory: call this before any thread is started.
    unsafe { libc::mallopt(libc::M_ARENA_MAX, 2); }
}

static RUNNING: std::sync::OnceLock<std::sync::Arc<Bench>> = std::sync::OnceLock::new();

/// The app is quitting: let go of everything on the console first (a CH9329 keeps its last key
/// down after its computer is gone). Takes well under a second; nothing when no engine runs here.
pub async fn release_before_exit() {
    if let Some(b) = RUNNING.get() { b.hub.stop().await; }
}

/// Build the bench, start its tasks and serve HTTP until the process exits.
pub async fn serve(cfg: Config) -> anyhow::Result<()> {
    let host = cfg.server["host"].as_str().unwrap_or("127.0.0.1").to_string();
    let port = cfg.server["port"].as_u64().unwrap_or(7630) as u16;
    if !config::is_loopback(&host) && cfg.token().is_none() {
        anyhow::bail!("binding to a non-loopback address requires server.token");
    }
    report::trace(format!("engine starting on {host}:{port}"));
    // (the port first: an engine that can't have it must not have taken the capture card and the
    // board from the one that does)
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await.inspect_err(|e| report::trace(format!("engine could not listen on {host}:{port}: {e}")))?;
    report::trace("engine listening");
    let bench = Bench::new(cfg.clone());
    bench.start();
    let app = server::router(bench.clone());
    server::SERVING.store(true, std::sync::atomic::Ordering::Relaxed);
    // Without the desktop app there is no window to trust, so the page proves it is the person
    // at the bench with a key from the link printed here (never logged, never served by the API):
    // another program that can reach the port can watch and use the API, but can't pose as you.
    if !server::has_ui_key() {
        let key = std::env::var("NS2BENCH_UI_KEY").ok().filter(|k| k.len() >= 8 && k.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or_else(|| rand::random::<[u8; 16]>().iter().map(|b| format!("{b:02x}")).collect());
        server::set_ui_key(key.clone());
        println!("NS2Bench: open {}/?ui={key}  (native engine; this link lets your browser drive)", cfg.url());
    } else {
        println!("NS2Bench: open {}/  (native engine)", cfg.url());
    }
    let _ = RUNNING.set(bench.clone());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let served = axum::serve(listener, app).with_graceful_shutdown(async move {
        sysenv::asked_to_end().await;
        bench.hub.stop().await;
        let _ = stop.send(());
    });
    // (an open page's picture never ends by itself: what is still open 2 s later is cut off)
    let late = async { let _ = stopped.await; tokio::time::sleep(std::time::Duration::from_secs(2)).await; };
    tokio::select! { r = served => r?, () = late => {} }
    report::trace("stopped (asked to end)");
    Ok(())
}

pub mod settings;
pub mod sysenv;
pub mod console;
pub mod detect;
pub mod netseen;
pub mod shared_net;
