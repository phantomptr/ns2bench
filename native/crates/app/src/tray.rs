//! Close / minimize to the system tray. NS2Bench keeps running (agents, tests and
//! the engine carry on) and its icon brings the window back.
//!
//! * macOS: the menu bar. Closing hides the window and its Dock icon; the menu bar icon,
//!   opening NS2Bench again, or Show brings it back. Minimizing stays the system's (the Dock).
//! * Windows: the notification area. Linux: the AppIndicator tray, which needs
//!   libayatana-appindicator3 (or libappindicator3); without it there is no tray, and closing
//!   quits as before: a window is never hidden where it can't be found again.
//!
//! The page sets the two switches (and the menu's words in its language) with `tray_configure`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime, Window, WindowEvent};

const TRAY_ID: &str = "ns2bench-main";
static MINIMIZE: AtomicBool = AtomicBool::new(false);
static CLOSE: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
static LABELS: Mutex<Option<Labels>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Labels {
    pub show: String,
    pub quit: String,
    pub tooltip: String,
}

/// Whether this system can show a tray icon (Linux needs the AppIndicator library).
pub fn available() -> bool {
    #[cfg(target_os = "linux")]
    {
        // The library alone doesn't show an icon: stock GNOME has no tray without an extension,
        // and closing to the tray there would hide the window with nothing to bring it back.
        // Asked over the session bus, once (other desktops fall back to a classic tray icon).
        // (a host that is there is remembered; "none yet" is asked again: at login the tray
        // extension may register after this app has started)
        static HOST_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let gnome = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase().contains("GNOME");
        let no_host = gnome && !HOST_SEEN.load(std::sync::atomic::Ordering::Relaxed) && {
            let mut ask = std::process::Command::new("dbus-send");
            ns2bench_core::sysenv::clean(&mut ask);
            let none = ask.args(["--session", "--dest=org.freedesktop.DBus", "--type=method_call", "--print-reply", "--reply-timeout=1500",
                "/org/freedesktop/DBus", "org.freedesktop.DBus.NameHasOwner", "string:org.kde.StatusNotifierWatcher"])
                .stdin(std::process::Stdio::null()).output().ok().filter(|o| o.status.success())
                .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("boolean false"));
            if !none { HOST_SEEN.store(true, std::sync::atomic::Ordering::Relaxed); }
            none
        };
        if no_host { return false; }
        ["libayatana-appindicator3.so.1", "libayatana-appindicator3.so", "libappindicator3.so.1", "libappindicator3.so"].iter().any(|name| {
            let Ok(c) = std::ffi::CString::new(*name) else { return false };
            // SAFETY: dlopen/dlclose with a valid C string; the handle is only closed again.
            unsafe {
                let h = libc::dlopen(c.as_ptr(), libc::RTLD_LAZY);
                if h.is_null() { false } else { libc::dlclose(h); true }
            }
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// Whether minimizing can be noticed: Wayland never tells an app that it was minimized.
fn sees_minimize() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("WAYLAND_DISPLAY").is_none() || std::env::var("GDK_BACKEND").is_ok_and(|b| b.starts_with("x11"))
}

/// Bring the main window back (from the tray, a second launch, the Dock).
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(true);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn hide_main<R: Runtime>(window: &Window<R>) {
    let _ = window.hide();
    #[cfg(target_os = "macos")]
    let _ = window.app_handle().set_dock_visibility(false);
}

fn build<R: Runtime>(app: &AppHandle<R>, labels: &Labels) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "tray-show", &labels.show, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray-quit", &labels.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(&labels.tooltip)
        .menu(&menu)
        // Windows / Linux: a click shows the window, the menu is on right-click. macOS: a click
        // opens the menu, as menu bar icons do.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-show" => show_main(app),
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                if !cfg!(target_os = "macos") {
                    show_main(tray.app_handle());
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

/// Turn the two switches on or off. The icon is up while either is on.
#[tauri::command]
pub fn tray_configure(app: AppHandle, minimize: bool, close: bool, labels: Labels) -> Result<serde_json::Value, String> {
    let (available, minimize) = (available(), minimize && sees_minimize());
    let want = available && (minimize || close);
    let mut current = LABELS.lock().unwrap_or_else(|e| e.into_inner());
    if want && (!SHOWN.load(Ordering::SeqCst) || current.as_ref() != Some(&labels)) {
        let _ = app.remove_tray_by_id(TRAY_ID);
        // A tray library that loads but fails (some Linux desktops) must not take the app down.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&app, &labels))) {
            Ok(Ok(())) => {
                SHOWN.store(true, Ordering::SeqCst);
                *current = Some(labels);
            }
            Ok(Err(e)) => {
                SHOWN.store(false, Ordering::SeqCst);
                return Err(format!("could not add the tray icon: {e}"));
            }
            Err(_) => {
                SHOWN.store(false, Ordering::SeqCst);
                return Err("could not add the tray icon".into());
            }
        }
    } else if !want && SHOWN.swap(false, Ordering::SeqCst) {
        let _ = app.remove_tray_by_id(TRAY_ID);
        *current = None;
        show_main(&app);
    }
    MINIMIZE.store(minimize, Ordering::SeqCst);
    CLOSE.store(close, Ordering::SeqCst);
    Ok(serde_json::json!({"available": available, "minimize": sees_minimize(), "active": SHOWN.load(Ordering::SeqCst)}))
}

/// The main window's events: close and minimize go to the tray when asked and the icon is up.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if window.label() != "main" || !SHOWN.load(Ordering::SeqCst) {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } if CLOSE.load(Ordering::SeqCst) => {
            api.prevent_close();
            hide_main(window);
            // (the page says so when an update is waiting for the quit that this wasn't)
            if let Some(w) = window.app_handle().get_webview_window("main") {
                let _ = w.eval("document.dispatchEvent(new CustomEvent('ns2bench:to-tray'))");
            }
        }
        // Minimizing shows up as a resize on Windows and Linux; on macOS it stays the Dock's.
        WindowEvent::Resized(_) if !cfg!(target_os = "macos") && MINIMIZE.load(Ordering::SeqCst) && window.is_minimized().unwrap_or(false) => {
            hide_main(window);
        }
        _ => {}
    }
}
