//! What an AppImage sets for itself must not reach the programs NS2Bench starts: its older
//! libraries make the system's curl, ssh or a browser fail, and its files are gone once it quits.

use std::path::Path;
use std::process::Command;

const FOR_ITSELF: [&str; 24] = ["LD_LIBRARY_PATH", "LD_PRELOAD", "PYTHONHOME", "PYTHONPATH", "PYTHONDONTWRITEBYTECODE", "PERLLIB",
    "GTK_THEME", "GTK_PATH", "GTK_DATA_PREFIX", "GTK_EXE_PREFIX", "GTK_IM_MODULE_FILE", "GDK_PIXBUF_MODULE_FILE", "GDK_PIXBUF_MODULEDIR",
    "GIO_MODULE_DIR", "GIO_EXTRA_MODULES", "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH", "QT_PLUGIN_PATH",
    "GST_PLUGIN_PATH", "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_SCANNER", "GST_PLUGIN_SCANNER_1_0"];

/// The folder the AppImage is mounted at, if this is one.
pub fn appdir() -> Option<String> {
    if !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_none() { return None; }
    std::env::var("APPDIR").ok().filter(|d| !d.is_empty())
}

/// A list like PATH without the AppImage's own folders.
pub fn without(list: &str, appdir: &str) -> String {
    list.split(':').filter(|d| !d.is_empty() && !Path::new(d).starts_with(appdir)).collect::<Vec<_>>().join(":")
}

/// The computer's own environment for `c`. Call before setting anything else on it.
pub fn clean(c: &mut Command) -> &mut Command {
    let Some(dir) = appdir() else { return c };
    for v in FOR_ITSELF { c.env_remove(v); }
    for v in ["PATH", "XDG_DATA_DIRS"] {
        match std::env::var(v).map(|l| without(&l, &dir)) {
            Ok(l) if !l.is_empty() => { c.env(v, l); }
            _ => { c.env_remove(v); }
        }
    }
    c
}

/// Start it and forget it, without leaving a dead entry in the process list once it ends.
pub fn launch(c: &mut Command) -> std::io::Result<()> {
    let mut child = clean(c).spawn()?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

/// Resolves when the computer or the person asks this program to end: Ctrl+C, `kill`, a service
/// that is stopped, the terminal closed.
pub async fn asked_to_end() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let (Ok(mut term), Ok(mut hup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {}, _ = hup.recv() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_appimages_folders_are_left_out() {
        let d = "/tmp/.mount_x";
        assert_eq!(super::without("/tmp/.mount_x/usr/bin/:/tmp/.mount_x//usr/sbin:/usr/bin::/usr/local/bin", d), "/usr/bin:/usr/local/bin");
        assert_eq!(super::without("/tmp/.mount_xy/bin", d), "/tmp/.mount_xy/bin");
        assert_eq!(super::without("/tmp/.mount_x/usr/share", d), "");
    }
}
