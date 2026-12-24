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

/// An AppImage runs from a mount that another process keeps up. Logging out (or stopping the
/// whole session unit) ends that process at the same moment as this one, and the first piece of
/// code not yet in memory is then a SIGBUS: the end was asked for, but it looked like a crash
/// (journal, and "ended unexpectedly" at the next start). So the moment the request arrives the
/// `marker` goes, and a SIGBUS after it is a quiet end. The normal way out still runs when it can;
/// what it would let go of on the console, the Bridge lets go of by itself when we are gone.
#[cfg(target_os = "linux")]
pub fn end_quietly_when_asked(marker: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    if appdir().is_none() { return; }
    let Ok(path) = std::ffi::CString::new(marker.as_os_str().as_bytes()) else { return };
    quiet::install(path, &[libc::SIGTERM, libc::SIGHUP, libc::SIGINT]);
}

#[cfg(target_os = "linux")]
mod quiet {
    use std::{ffi::{c_char, c_int, CString}, ptr::{null, null_mut}, sync::atomic::{AtomicPtr, AtomicUsize, Ordering}};

    static MARKER: AtomicPtr<c_char> = AtomicPtr::new(null_mut());
    /// What handled SIGHUP (1) .. SIGTERM (15) before: the async runtime, when it was first.
    static BEFORE: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
    type Handler = extern "C" fn(c_int, *mut libc::siginfo_t, *mut libc::c_void);

    // Both run in a signal handler: only async-signal-safe calls, and only libc's (the system's
    // own file, not the AppImage's) until the marker is gone and SIGBUS is taken care of.
    extern "C" fn asked(signal: c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
        let marker = MARKER.load(Ordering::Relaxed);
        // SAFETY: the string is never freed; unlink, signal and __errno_location are async-signal-safe.
        unsafe {
            let errno = libc::__errno_location();
            let before = *errno;
            if !marker.is_null() { libc::unlink(marker); }
            libc::signal(libc::SIGBUS, gone as *const () as libc::sighandler_t);
            *errno = before;
            // SAFETY: only handlers installed with SA_SIGINFO are kept, so the signature is right.
            let next = BEFORE.get(signal as usize).map_or(0, |b| b.load(Ordering::Relaxed));
            if next != 0 { std::mem::transmute::<usize, Handler>(next)(signal, info, context); }
        }
    }
    extern "C" fn gone(_: c_int) {
        // SAFETY: _exit is async-signal-safe and does not return.
        unsafe { libc::_exit(0) }
    }

    /// Works before or after the async runtime starts listening to the same signals: whoever comes
    /// second calls the handler it found.
    pub fn install(marker: CString, signals: &[c_int]) {
        let old = MARKER.swap(marker.into_raw(), Ordering::Relaxed);
        if !old.is_null() { return; }
        // SAFETY: plain calls on our own code's pages and handlers with the right signature.
        unsafe {
            // (kept in memory: they run when the file they came from may be gone)
            let page = libc::sysconf(libc::_SC_PAGESIZE).max(4096) as usize;
            for f in [asked as *const () as usize, gone as *const () as usize] {
                libc::mlock((f & !(page - 1)) as *const _, 2 * page);
            }
            let mut act: libc::sigaction = std::mem::zeroed();
            act.sa_sigaction = asked as *const () as usize;
            act.sa_flags = libc::SA_RESTART | libc::SA_SIGINFO;
            libc::sigemptyset(&mut act.sa_mask);
            for s in signals {
                let mut old: libc::sigaction = std::mem::zeroed();
                libc::sigaction(*s, null(), &mut old);
                if old.sa_flags & libc::SA_SIGINFO != 0 && old.sa_sigaction > libc::SIG_IGN {
                    if let Some(b) = BEFORE.get(*s as usize) { b.store(old.sa_sigaction, Ordering::Relaxed); }
                }
                libc::sigaction(*s, &act, null_mut());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // The runtime listens before our handler goes in, or after: it hears the signal either way.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn being_asked_to_end_removes_the_marker_and_is_passed_on() {
        use tokio::signal::unix::{signal, SignalKind};
        let marker = std::env::temp_dir().join(format!("ns2bench-quiet-{}", std::process::id()));
        std::fs::write(&marker, "1").unwrap();
        let path = std::ffi::CString::new(marker.to_str().unwrap()).unwrap();
        // (numbers below 16 only are passed on: SIGALRM and SIGUSR2 are unused here)
        let mut first = signal(SignalKind::alarm()).unwrap();
        super::quiet::install(path, &[libc::SIGALRM, libc::SIGUSR2]);
        let mut second = signal(SignalKind::user_defined2()).unwrap();
        for (raise, heard) in [(libc::SIGALRM, &mut first), (libc::SIGUSR2, &mut second)] {
            std::fs::write(&marker, "1").unwrap();
            // SAFETY: a signal this test handles.
            unsafe { libc::raise(raise); }
            tokio::time::timeout(std::time::Duration::from_secs(5), heard.recv()).await.expect("passed on");
            assert!(!marker.exists());
        }
        // SAFETY: back to the default for the rest of the tests.
        unsafe { libc::signal(libc::SIGBUS, libc::SIG_DFL); }
    }

    #[test]
    fn the_appimages_folders_are_left_out() {
        let d = "/tmp/.mount_x";
        assert_eq!(super::without("/tmp/.mount_x/usr/bin/:/tmp/.mount_x//usr/sbin:/usr/bin::/usr/local/bin", d), "/usr/bin:/usr/local/bin");
        assert_eq!(super::without("/tmp/.mount_xy/bin", d), "/tmp/.mount_xy/bin");
        assert_eq!(super::without("/tmp/.mount_x/usr/share", d), "");
    }
}
