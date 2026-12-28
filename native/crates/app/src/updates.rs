//! Release manifest, verified downloads and platform installers.
//! Only the fixed project release endpoint is accepted; never accepts a renderer URL/path.
use anyhow::{bail, ensure, Context, Result};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{AppHandle, Manager, State};
use tokio::io::AsyncWriteExt;
const MANIFEST: &str =
    "https://github.com/phantomptr/ns2bench/releases/latest/download/latest.json";
const MAX_DOWNLOAD: u64 = 1024 * 1024 * 1024;
/// Designated requirement every released macOS build meets: the app identifier signed by
/// the NS2Bench certificate (SHA-1 of the certificate in ~/.ns2bench/signing, CI secret).
#[cfg(target_os = "macos")]
const RELEASE_REQUIREMENT: &str = "-R=identifier \"io.github.phantomptr.ns2bench\" and certificate leaf = H\"6b2b62e6d97e5a307b41534ba2c5d1baf5e35455\"";
/// Ed25519 key that signs every release (private half: CI secret NS2BENCH_UPDATE_KEY, backup in
/// ~/.ns2bench/signing/update-ed25519.pem). A manifest is only trusted with its signature: the
/// checksum next to an installer can't prove who put it there.
pub(crate) const UPDATE_KEY: &str = "5lU1976+dXXch6e5zkyqqM+R8fTCQpfcWAsP+Pxst8g=";
#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: String,
    assets: HashMap<String, String>,
    sha256: HashMap<String, String>,
    #[serde(default)]
    signatures: HashMap<String, String>,
}
/// What is signed for one platform (scripts/release-manifest.mjs builds the same text).
fn signed_text(version: &str, platform: &str, url: &str, hash: &str) -> String {
    format!("ns2bench update\n{version}\n{platform}\n{url}\n{hash}\n")
}
pub(crate) fn signature_ok(public_b64: &str, text: &str, sig_b64: &str) -> bool {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(pk), Ok(sig)) = (b64.decode(public_b64), b64.decode(sig_b64)) else { return false };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pk).verify(text.as_bytes(), &sig).is_ok()
}
#[derive(Default, Clone, Serialize)]
pub struct Update {
    current_version: String,
    latest_version: Option<String>,
    available: bool,
    notes: String,
    message: String,
    downloaded: bool,
    /// The app can't install this one itself (a Linux system package): the person downloads it.
    manual: bool,
    /// Installing it asks for the person's password (a Linux .deb), so only the button does it:
    /// never as NS2Bench quits or while nobody is there.
    password: bool,
    /// The last install of a version that is still newer than this one didn't work out. That
    /// version is only installed again when the person asks for it.
    failed: Option<Failed>,
    #[serde(skip)]
    url: Option<String>,
    #[serde(skip)]
    hash: Option<String>,
    #[serde(skip)]
    path: Option<PathBuf>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
struct Failed {
    version: String,
    reason: String,
    /// Not told yet (true once).
    new: bool,
}
/// An install that was started, written before it starts and judged at the next start: running
/// that version means it worked, still the old one means it didn't.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Attempt {
    to: String,
    /// Unix seconds.
    started: u64,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    told: bool,
}
#[derive(Debug, PartialEq)]
enum Outcome { Installed, UnderWay, Failed(String) }
/// The Windows setup works on after NS2Bench has closed: opened again meanwhile, nothing failed yet.
const SETUP_TAKES: u64 = if cfg!(target_os = "windows") { 90 } else { 0 };
fn judge(a: &Attempt, current: &str, log: Option<&str>, now: u64, takes: u64) -> Outcome {
    let v = |s: &str| semver::Version::parse(s).ok();
    if v(&a.to).is_none() || v(&a.to) <= v(current) { return Outcome::Installed; }
    if let Some(e) = &a.error { return Outcome::Failed(e.clone()); }
    if now.saturating_sub(a.started) < takes { return Outcome::UnderWay; }
    Outcome::Failed(log.and_then(|l| l.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or("The installer did not finish").trim().to_string())
}
fn updates_dir() -> PathBuf { ns2bench_core::config::state_dir().join("updates") }
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
fn write_attempt(dir: &Path, a: &Attempt) {
    let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join("install.json"), serde_json::to_vec(a).unwrap_or_default()));
}
fn forget_attempt(dir: &Path) {
    for f in ["install.json", "install.log"] { let _ = std::fs::remove_file(dir.join(f)); }
}
/// The last install, if it failed. `tell`: the page shows it now, so it isn't new next time.
fn last_failure(dir: &Path, current: &str, tell: bool) -> Option<Failed> {
    let mut a: Attempt = serde_json::from_slice(&std::fs::read(dir.join("install.json")).ok()?).ok()?;
    let log = std::fs::read_to_string(dir.join("install.log")).ok();
    match judge(&a, current, log.as_deref(), now(), SETUP_TAKES) {
        Outcome::Installed => { forget_attempt(dir); None }
        Outcome::UnderWay => None,
        Outcome::Failed(reason) => {
            let new = !a.told;
            if tell && new { a.told = true; write_attempt(dir, &a); }
            Some(Failed { version: a.to, reason, new })
        }
    }
}
/// Notes the install, then starts it. What goes wrong while NS2Bench is still open is noted too.
/// `watched`: the person asked for it and sees the error, so it isn't told again at the next start.
async fn install_update(path: &Path, version: &str, package: Option<&str>, relaunch: bool, watched: bool) -> Result<()> {
    let dir = updates_dir();
    forget_attempt(&dir);
    let mut a = Attempt { to: version.into(), started: now(), error: None, told: watched };
    write_attempt(&dir, &a);
    let r = match package { Some(hash) => install_package(path, hash).await, None => install(path, relaunch).await };
    match &r {
        Ok(()) => { a.told = false; write_attempt(&dir, &a); }
        Err(e) if e.is::<PromptClosed>() => forget_attempt(&dir),
        Err(e) => { a.error = Some(e.to_string()); write_attempt(&dir, &a); }
    }
    r
}
/// The person closed the password prompt: a "no", not a failure.
#[derive(Debug)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct PromptClosed;
impl std::fmt::Display for PromptClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("The password prompt was closed: nothing was installed") }
}
impl std::error::Error for PromptClosed {}
#[derive(Default)]
pub struct Updates(pub tokio::sync::Mutex<Update>);
fn platform() -> String {
    format!(
        "{}-{}",
        if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else {
            "linux"
        },
        std::env::consts::ARCH
    )
}
/// The program as the .deb installs it, and the package's name.
#[cfg(target_os = "linux")]
const PACKAGED_APP: &str = "/usr/bin/ns2bench-app";
/// This copy is the .deb's: it runs from the package's place and dpkg knows that file.
#[cfg(target_os = "linux")]
fn packaged() -> bool {
    static PACKAGED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // (asked once, at the start: an update replaces the file under the running program)
    *PACKAGED.get_or_init(|| {
        appimage().is_none()
            && std::env::current_exe().is_ok_and(|e| e == Path::new(PACKAGED_APP))
            && std::process::Command::new("dpkg-query").args(["-S", PACKAGED_APP])
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
    })
}
#[cfg(not(target_os = "linux"))]
fn packaged() -> bool { false }
/// A .deb copy that can install the next .deb itself (pkexec shows the password prompt).
fn installs_package() -> bool { packaged() && ns2bench_core::ocr::which("pkexec") }
/// The manifest's name for the installer this copy takes.
fn installer_key(package: bool) -> String {
    if package { format!("{}-deb", platform()) } else { platform() }
}
fn asset_url(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("github.com")
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.path()
                .starts_with("/phantomptr/ns2bench/releases/download/")
            && u.query().is_none()
            && u.fragment().is_none()
    })
}
fn select(m: Manifest, key: &str, current: &str) -> Result<Update> {
    select_with(m, key, current, UPDATE_KEY)
}
fn select_with(m: Manifest, key: &str, current: &str, public_key: &str) -> Result<Update> {
    let latest = semver::Version::parse(m.version.trim_start_matches('v'))?;
    let available = latest > semver::Version::parse(current)? && latest.pre.is_empty();
    let mut u = Update {
        current_version: current.into(),
        latest_version: Some(latest.to_string()),
        available,
        notes: m.notes,
        ..Default::default()
    };
    if available {
        let url = m
            .assets
            .get(key)
            .context("This release has no installer for your platform")?;
        ensure!(asset_url(url), "release asset URL is not trusted");
        // the installer must come from the release it claims to be (no older one under a new number)
        ensure!(url.contains(&format!("/releases/download/v{latest}/")), "release asset is from another version");
        let hash = m.sha256.get(key).context("Release checksum is missing")?;
        ensure!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid SHA-256"
        );
        let sig = m.signatures.get(key).context("This release is not signed")?;
        ensure!(
            signature_ok(public_key, &signed_text(&latest.to_string(), key, url, hash), sig),
            "The release signature does not match: not installing it"
        );
        u.url = Some(url.clone());
        u.hash = Some(hash.to_lowercase());
    }
    u.message = if available {
        "Update available"
    } else {
        "You are up to date"
    }
    .into();
    Ok(u)
}
pub(crate) fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("NS2Bench/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        // Idle timeout, not a total one: a large installer on a slow link must still finish.
        .read_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            let u = a.url();
            if a.previous().len() < 5
                && u.scheme() == "https"
                && matches!(
                    u.host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()?)
}
async fn check() -> Result<Update> {
    let response = client()?.get(MANIFEST).send().await?;
    if response.status() == 404 {
        return Ok(Update {
            current_version: env!("CARGO_PKG_VERSION").into(),
            message: "No published update manifest yet".into(),
            ..Default::default()
        });
    }
    let mut body = Vec::new();
    let mut chunks = response.error_for_status()?.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk?);
        ensure!(body.len() <= 1024 * 1024, "manifest too large");
    }
    let mut u = select(
        serde_json::from_slice(&body)?,
        &installer_key(installs_package()),
        env!("CARGO_PKG_VERSION"),
    )?;
    u.password = installs_package();
    Ok(u)
}
/// Bytes of the installer received so far, and its size (0 when the server doesn't say), for
/// the progress bar in Settings → Updates.
static RECEIVED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Cancel was clicked while downloading.
static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

async fn download(u: &mut Update) -> Result<()> {
    ensure!(u.available, "Check for an update first");
    let url = u.url.as_deref().context("No update asset")?;
    let suffix = if cfg!(target_os = "macos") {
        ".dmg"
    } else if cfg!(target_os = "windows") {
        ".exe"
    } else if u.password {
        ".deb"
    } else {
        ".AppImage"
    };
    ensure!(
        reqwest::Url::parse(url)?.path().ends_with(suffix),
        "Unsupported installer format"
    );
    let dir = ns2bench_core::config::state_dir().join("updates");
    tokio::fs::create_dir_all(&dir).await?;
    let path = dir.join(format!(
        "NS2Bench-{}{}",
        u.latest_version.as_deref().context("version missing")?,
        suffix
    ));
    // Already here from an earlier run (auto-download on, install-on-quit off or not possible)?
    // Checked against the signed hash, then used: no second 100 MB download on every start.
    if let Some(hash) = u.hash.as_deref() {
        if path.is_file() && verify(&path, hash).await.is_ok() {
            u.path = Some(path);
            u.downloaded = true;
            u.message = "Verified update ready to install".into();
            return Ok(());
        }
    }
    use std::sync::atomic::Ordering::Relaxed;
    CANCEL.store(false, Relaxed);
    let tmp = path.with_extension("partial");
    let response = client()?.get(url).send().await?.error_for_status()?;
    ensure!(
        response.content_length().is_none_or(|n| n <= MAX_DOWNLOAD),
        "installer too large"
    );
    TOTAL.store(response.content_length().unwrap_or(0), Relaxed);
    RECEIVED.store(0, Relaxed);
    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut chunks = response.bytes_stream();
    let mut hash = Sha256::new();
    let mut size = 0;
    let result: Result<bool> = async {
        loop {
            // (a stalled connection doesn't hold up Cancel)
            let next = tokio::time::timeout(Duration::from_millis(250), chunks.next()).await;
            if CANCEL.load(Relaxed) { return Ok(false); }
            let Ok(next) = next else { continue };
            let Some(chunk) = next else { break };
            let chunk = chunk?;
            size += chunk.len() as u64;
            RECEIVED.store(size, Relaxed);
            ensure!(size <= MAX_DOWNLOAD, "installer too large");
            hash.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.sync_all().await?;
        ensure!(
            hex(&hash.finalize()) == u.hash.as_deref().unwrap_or(""),
            "SHA-256 mismatch; installer discarded"
        );
        Ok(true)
    }
    .await;
    drop(file);
    if !matches!(result, Ok(true)) {
        let _ = tokio::fs::remove_file(&tmp).await;
        u.message = "Update available".into();
        return result.map(|_| ());
    }
    tokio::fs::rename(tmp, &path).await?;
    u.path = Some(path);
    u.downloaded = true;
    u.message = "Verified update ready to install".into();
    Ok(())
}
async fn verify(path: &Path, expected: &str) -> Result<()> {
    use tokio::io::AsyncReadExt;
    let mut file = tokio::fs::File::open(path).await?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    ensure!(
        hex(&hash.finalize()) == expected,
        "Downloaded installer changed; download it again"
    );
    Ok(())
}
#[cfg(target_os = "macos")]
async fn install(path: &Path, relaunch: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    let bundle = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .context("Run the packaged app to update")?;
    ensure!(
        bundle.file_name().is_some_and(|s| s == "NS2Bench.app"),
        "Unexpected app bundle"
    );
    let parent = bundle.parent().context("App folder missing")?;
    // Stage in the destination filesystem. A permission error occurs before quitting.
    let stage = parent.join(format!(".ns2bench-update-{}", std::process::id()));
    std::fs::create_dir(&stage)
        .context("App folder is not writable; move NS2Bench to Applications in your home folder")?;
    let mount = ns2bench_core::config::state_dir().join("updates/mount");
    std::fs::create_dir_all(&mount)?;
    // an image left mounted by an earlier attempt (a crash, a forced quit) would block this one
    let _ = tokio::process::Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&mount)
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().await;
    let attach = tokio::process::Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount)
        .arg(path)
        .output()
        .await?;
    if !attach.status.success() {
        let _ = std::fs::remove_dir(&stage);
        bail!(
            "Could not mount verified update: {}",
            String::from_utf8_lossy(&attach.stderr)
        );
    }
    let result = tokio::process::Command::new("/usr/bin/ditto")
        .arg(mount.join("NS2Bench.app"))
        .arg(stage.join("NS2Bench.app"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await;
    let _ = tokio::process::Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await;
    if !result.as_ref().is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_dir_all(&stage);
        anyhow::bail!("Could not stage update");
    }
    let plist = stage.join("NS2Bench.app/Contents/Info.plist");
    if !plist.is_file() {
        let _ = std::fs::remove_dir_all(&stage);
        anyhow::bail!("Update is missing its app bundle");
    }
    let signature = tokio::process::Command::new("/usr/bin/codesign")
        // Any valid signature isn't enough: it must be NS2Bench's own certificate
        // (scripts/with-signing.sh), so a swapped download can't install itself.
        .args(["--verify", "--deep", "--strict", RELEASE_REQUIREMENT])
        .arg(stage.join("NS2Bench.app"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await?;
    if !signature.success() {
        let _ = std::fs::remove_dir_all(&stage);
        anyhow::bail!("App signature verification failed");
    }
    let script = ns2bench_core::config::state_dir().join("updates/install.sh");
    // the staged copy is ~100 MB in the Applications folder: never leave it behind on an error
    let cleanup = |e: std::io::Error| { let _ = std::fs::remove_dir_all(&stage); e };
    // All paths are positional parameters; no path or release text is evaluated as shell code.
    std::fs::write(
        &script,
        r#"#!/bin/sh
pid=$1; app=$2; stage=$3; relaunch=$4; log=$5
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 60 ]; do sleep 0.5; n=$((n+1)); done
# still there after 30 s: it hung on the way out
if kill -0 "$pid" 2>/dev/null; then kill -9 "$pid"; sleep 1; fi
backup="$stage/previous.app"
if mv "$app" "$backup"; then
  if mv "$stage/NS2Bench.app" "$app"; then
    rm -rf "$stage"
    [ "$relaunch" = 1 ] && /usr/bin/open "$app"
    exit 0
  fi
  mv "$backup" "$app"
  echo "The new app could not be put in place of $app" > "$log"
else
  echo "macOS did not let NS2Bench replace $app" > "$log"
fi
rm -rf "$stage"
[ "$relaunch" = 1 ] && /usr/bin/open "$app"
exit 1
"#,
    ).map_err(cleanup)?;
    std::process::Command::new("/bin/sh")
        .arg(script)
        .arg(std::process::id().to_string())
        .arg(bundle)
        .arg(&stage)
        .arg(if relaunch { "1" } else { "0" })
        .arg(updates_dir().join("install.log"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn().map_err(cleanup)?;
    Ok(())
}
#[cfg(target_os = "windows")]
async fn install(path: &Path, relaunch: bool) -> Result<()> {
    // Tauri NSIS update mode: a progress bar, no questions; /R starts the
    // app again afterwards (not when installing as NS2Bench quits).
    let args: &[&str] = if relaunch { &["/P", "/R", "/UPDATE"] } else { &["/P", "/UPDATE"] };
    std::process::Command::new(path)
        .args(args)
        .spawn()?;
    Ok(())
}
#[cfg(target_os = "linux")]
async fn install(path: &Path, relaunch: bool) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let current = appimage().context("Automatic installation needs the AppImage build; use your package manager for a system package")?;
    let stage = current.with_extension("ns2bench-new");
    let backup = current.with_extension("ns2bench-backup");
    // The running AppImage is the proof the previous update worked: its backup is spent.
    let _ = std::fs::remove_file(&backup);
    // (an error, a full disk above all: no half copy stays next to the app)
    let cleanup = |e: std::io::Error| { let _ = std::fs::remove_file(&stage); e };
    tokio::fs::copy(path, &stage).await.map_err(cleanup)?;
    std::fs::set_permissions(&stage, std::fs::Permissions::from_mode(0o755)).map_err(cleanup)?;
    std::fs::rename(&current, &backup).map_err(cleanup)?;
    if let Err(e) = std::fs::rename(&stage, &current) {
        let _ = std::fs::rename(&backup, &current);
        return Err(e.into());
    }
    if let Err(e) = start_after_quit(&current, relaunch) {
        let _ = std::fs::rename(&backup, &current);
        return Err(e.into());
    }
    Ok(())
}
/// Waits for this process to end, then starts `app` (with `relaunch`).
#[cfg(target_os = "linux")]
fn start_after_quit(app: &Path, relaunch: bool) -> std::io::Result<()> {
    // (started as a service, everything in it ends with the app: the restart needs a place of its own)
    let service = std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|c| c.trim_end().ends_with(".service")) && ns2bench_core::ocr::which("systemd-run");
    let mut next = std::process::Command::new(if service { "systemd-run" } else { "/bin/sh" });
    ns2bench_core::sysenv::clean(&mut next);
    if service { next.args(["--user", "--quiet", "--collect", "--scope", "--", "/bin/sh"]); }
    next.arg("-c")
        .arg(r#"n=0; while kill -0 "$1" 2>/dev/null && [ "$n" -lt 60 ]; do sleep 0.5; n=$((n+1)); done
if kill -0 "$1" 2>/dev/null; then kill -9 "$1"; sleep 1; fi; [ "$3" = 1 ] && exec "$2""#)
        .arg("ns2bench-update")
        .arg(std::process::id().to_string())
        .arg(app)
        .arg(if relaunch { "1" } else { "0" })
        .spawn()?;
    Ok(())
}
/// What runs with admin rights: a copy nobody else can change is checked against the signed
/// SHA-256 (the download could be swapped while the password prompt is open), then installed.
/// $1 the .deb, $2 its SHA-256.
#[cfg(target_os = "linux")]
const INSTALL_PACKAGE: &str = r#"
d=$(mktemp -d /var/tmp/ns2bench-update.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT
chmod 755 "$d" && cp -- "$1" "$d/ns2bench.deb" && chmod 644 "$d/ns2bench.deb" || exit 1
echo "$2  $d/ns2bench.deb" | sha256sum -c --status || { echo "the downloaded package changed" >&2; exit 1; }
[ "$(dpkg-deb -f "$d/ns2bench.deb" Package)" = ns2-bench ] || { echo "not an NS2Bench package" >&2; exit 1; }
DEBIAN_FRONTEND=noninteractive apt-get -o DPkg::Lock::Timeout=60 install -y --no-remove "$d/ns2bench.deb" >&2
"#;
/// Installs the .deb while the app is still open (the running program keeps its old files), so a
/// cancelled prompt or a failed install leaves everything as it was and can be told.
#[cfg(target_os = "linux")]
async fn install_package(path: &Path, hash: &str) -> Result<()> {
    let out = tokio::process::Command::new("pkexec")
        .args(["/bin/sh", "-c", INSTALL_PACKAGE, "ns2bench-update"]).arg(path).arg(hash)
        .stdin(std::process::Stdio::null()).output().await.context("pkexec could not start")?;
    package_result(out.status.code(), &String::from_utf8_lossy(&out.stderr))?;
    start_after_quit(Path::new(PACKAGED_APP), true).context("The new version is installed, but could not be started: close NS2Bench and open it again")
}
#[cfg(target_os = "linux")]
fn package_result(code: Option<i32>, err: &str) -> Result<()> {
    match code {
        Some(0) => Ok(()),
        Some(126) => Err(PromptClosed.into()),
        Some(127) => bail!("Ubuntu could not ask for your password: nothing was installed. Download the new .deb from https://github.com/phantomptr/ns2bench/releases/latest"),
        _ => {
            // (apt's own reason is an "E:" line; the rest is progress)
            let why = err.lines().rev().find(|l| l.starts_with("E:")).or_else(|| err.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or("no reason given");
            bail!("The package could not be installed: {}", why.trim())
        }
    }
}
#[cfg(not(target_os = "linux"))]
async fn install_package(_: &Path, _: &str) -> Result<()> { bail!("Not a Linux package") }
/// Headless updates: `ns2bench-app update check|install`. Same checks as the UI:
/// manifest, platform asset, SHA-256 before and after download, then the
/// platform installer (which restarts the app once this process exits).
pub async fn cli(action: &str) -> Result<Value> {
    ensure!(matches!(action, "check" | "install"), "usage: ns2bench-app update check|install");
    let mut u = check().await?;
    if action == "check" || !u.available {
        return Ok(json!(u));
    }
    ensure!(action == "install", "usage: ns2bench-app update check|install");
    download(&mut u).await?;
    let path = u.path.clone().context("download produced no file")?;
    verify(&path, u.hash.as_deref().context("checksum missing")?).await?;
    install_update(&path, u.latest_version.as_deref().unwrap_or(""), u.hash.as_deref().filter(|_| u.password), true, true).await?;
    Ok(json!(u))
}

#[tauri::command]
pub async fn update_action(
    action: String,
    app: AppHandle,
    state: State<'_, Updates>,
) -> Result<Value, String> {
    // "Install when NS2Bench closes" (Settings → Updates), told by the page.
    if action == "quit_install_on" || action == "quit_install_off" {
        INSTALL_ON_QUIT.store(action == "quit_install_on", std::sync::atomic::Ordering::Relaxed);
        return Ok(json!({"install_on_quit": action == "quit_install_on"}));
    }
    // Asked while a download runs (which holds the lock): answered without waiting for it.
    if action == "progress" {
        use std::sync::atomic::Ordering::Relaxed;
        return Ok(json!({"received": RECEIVED.load(Relaxed), "total": TOTAL.load(Relaxed)}));
    }
    if action == "cancel" {
        CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
        return Ok(json!({}));
    }
    let mut u = state
        .0
        .try_lock()
        .map_err(|_| "An update operation is already running".to_string())?;
    let result: Result<()> = async {
        match action.as_str() {
            "status" => {
                if u.current_version.is_empty() {
                    u.current_version = env!("CARGO_PKG_VERSION").into();
                }
                u.password = installs_package();
            }
            "check" => {
                let fresh = check().await?;
                // A finished download of this same version stays (no second download).
                let keep = u.downloaded && fresh.latest_version == u.latest_version && fresh.hash == u.hash;
                let (path, downloaded) = (u.path.clone(), u.downloaded);
                *u = fresh;
                if keep {
                    u.path = path;
                    u.downloaded = downloaded;
                    u.message = "Verified update ready to install".into();
                }
                // The AppImage replaces itself, and a .deb is installed through the password prompt.
                // Any other copy (no pkexec, another package) is told where the new one is, instead
                // of downloading an AppImage it could never install.
                if cfg!(target_os = "linux") && appimage().is_none() && !u.password && u.available {
                    u.manual = true;
                    u.message = "This copy was installed as a system package: download the new .deb from https://github.com/phantomptr/ns2bench/releases/latest".into();
                }
                #[cfg(target_os = "linux")]
                if let Some(dir) = appimage().and_then(|p| p.parent().map(Path::to_path_buf)).filter(|d| u.available && !may_write(d)) {
                    u.manual = true;
                    u.message = format!("NS2Bench may not change files in {}, so it can't update itself there. Move the AppImage to a folder of yours, or download the new one from https://github.com/phantomptr/ns2bench/releases/latest", dir.display());
                }
            }
            "download" if u.manual => bail!("{}", u.message.clone()),
            "download" => download(&mut u).await?,
            "install" => {
                let path = u.path.clone().context("Download the update first")?;
                let path = path.as_path();
                if let Err(e) = verify(path, u.hash.as_deref().context("checksum missing")?).await {
                    // (the file is gone or damaged: it can be downloaded again, not stuck "ready")
                    u.downloaded = false;
                    u.path = None;
                    u.message = "The downloaded update is no longer usable; download it again".into();
                    return Err(e.context("The downloaded update could not be used; download it again"));
                }
                install_update(path, u.latest_version.as_deref().unwrap_or(""), u.hash.as_deref().filter(|_| u.password), true, true).await?;
                // Installing now: nothing left to install as NS2Bench quits (no second installer).
                INSTALLING.store(true, std::sync::atomic::Ordering::SeqCst);
                u.downloaded = false;
                app.exit(0);
            }
            _ => bail!("Unknown update action"),
        }
        Ok(())
    }
    .await;
    u.failed = last_failure(&updates_dir(), env!("CARGO_PKG_VERSION"), action == "status");
    if let Err(e) = result {
        u.message = e.to_string();
        return Err(e.to_string());
    }
    Ok(json!(*u))
}
#[cfg(target_os = "linux")]
fn may_write(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: access() with a valid C string.
    std::ffi::CString::new(dir.as_os_str().as_bytes()).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK | libc::X_OK) == 0 })
}
/// Lower-case hex of a digest (sha2 0.11 digests don't implement LowerHex).
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Install a downloaded update when NS2Bench quits (on by default).
static INSTALL_ON_QUIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// An installer already started (Restart now, or the idle install).
static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called as the app exits: if an update was downloaded and verified, and installing on quit is
/// on, start the installer without opening NS2Bench again (quitting still means quitting).
pub fn install_on_quit(app: &AppHandle) {
    if !INSTALL_ON_QUIT.load(std::sync::atomic::Ordering::Relaxed) || INSTALLING.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let state = app.state::<Updates>();
    let Ok(u) = state.0.try_lock() else { return };
    let (Some(path), Some(hash), Some(version)) = (u.path.clone(), u.hash.clone(), u.latest_version.clone()) else { return };
    // (a version that failed once isn't tried again on every quit)
    if !u.downloaded || u.manual || u.password || last_failure(&updates_dir(), env!("CARGO_PKG_VERSION"), false).is_some_and(|f| f.version == version) {
        return;
    }
    drop(u);
    let r = tauri::async_runtime::block_on(async move {
        verify(&path, &hash).await?;
        install_update(&path, &version, None, false, false).await
    });
    match r {
        Ok(()) => ns2bench_core::report::trace("update installs as NS2Bench quits"),
        Err(e) => ns2bench_core::report::trace(format!("update on quit failed: {e}")),
    }
}

/// The AppImage this app runs from, if it does. `APPIMAGE` alone isn't proof: a terminal or
/// launcher that is itself an AppImage passes its own on to what it starts, and the updater
/// would replace that program's file. This app must be running out of the mounted image.
pub fn appimage() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") { return None; }
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let mounted = PathBuf::from(std::env::var_os("APPDIR")?);
    let exe = std::env::current_exe().ok()?;
    // (both as the system resolves them: a temp folder behind a link would otherwise not match)
    let real = |p: PathBuf| std::fs::canonicalize(&p).unwrap_or(p);
    (real(exe).starts_with(real(mounted)) && image.is_file()).then_some(image)
}

/// Installers of versions already installed (or older), and component files fetched for other
/// versions: about 100 MB per update otherwise stays in ~/.ns2bench for good.
pub fn remove_old_downloads() {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    let state = ns2bench_core::config::state_dir();
    let Ok(current) = semver::Version::parse(VERSION) else { return };
    for e in std::fs::read_dir(state.join("updates")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("NS2Bench-") else { continue };
        // "0.0.30.dmg", "0.0.30-setup.exe", "0.0.30.AppImage", "0.0.30.partial"
        let version: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if semver::Version::parse(version.trim_end_matches('.')).is_ok_and(|v| v <= current) && e.path().is_file() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    // (the AppImage before the last update: this one started, so that one is spent)
    if let Some(image) = appimage() {
        for left in ["ns2bench-backup", "ns2bench-new"] { let _ = std::fs::remove_file(image.with_extension(left)); }
    }
    // (macOS: a copy being made ready next to the app when the computer was shut down. Not one of
    // the last hour: that one may be under way.)
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.ancestors().find(|p| p.extension().is_some_and(|x| x == "app")).and_then(|b| b.parent().map(Path::to_path_buf))) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let ours = e.file_name().to_string_lossy().strip_prefix(".ns2bench-update-").is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()));
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 3600);
            if ours && old { let _ = std::fs::remove_dir_all(e.path()); }
        }
    }
    for e in std::fs::read_dir(state.join("downloads")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name != VERSION && semver::Version::parse(&name).is_ok() && e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn altered_installer_is_rejected_before_install() {
        let path = std::env::temp_dir().join(format!("ns2bench-hash-{}", std::process::id()));
        tokio::fs::write(&path, b"abc").await.unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(&path, hash).await.is_ok());
        tokio::fs::write(&path, b"changed").await.unwrap();
        assert!(verify(&path, hash).await.is_err());
        tokio::fs::remove_file(path).await.unwrap();
    }
    #[test]
    fn an_install_is_judged_at_the_next_start() {
        let a = |to: &str, error: Option<&str>| Attempt { to: to.into(), started: 1000, error: error.map(Into::into), told: false };
        assert_eq!(judge(&a("0.3.0", None), "0.3.0", None, 1001, 90), Outcome::Installed);
        assert_eq!(judge(&a("0.3.0", Some("x")), "0.4.0", None, 1001, 0), Outcome::Installed);
        assert_eq!(judge(&a("0.3.0", None), "0.2.0", None, 1010, 90), Outcome::UnderWay);
        assert_eq!(judge(&a("0.3.0", None), "0.2.0", Some("first\nlast\n\n"), 1100, 90), Outcome::Failed("last".into()));
        assert_eq!(judge(&a("0.3.0", None), "0.2.0", None, 1010, 0), Outcome::Failed("The installer did not finish".into()));
        assert_eq!(judge(&a("0.3.0", Some("disk full")), "0.2.0", None, 1001, 90), Outcome::Failed("disk full".into()));
    }
    #[test]
    fn a_failure_is_new_once_and_gone_after_the_update() {
        let d = std::env::temp_dir().join(format!("ns2bench-attempt-{}", std::process::id()));
        assert_eq!(last_failure(&d, "0.2.0", true), None);
        write_attempt(&d, &Attempt { to: "0.3.0".into(), started: 0, error: None, told: false });
        assert!(last_failure(&d, "0.2.0", false).unwrap().new && last_failure(&d, "0.2.0", true).unwrap().new);
        assert!(!last_failure(&d, "0.2.0", true).unwrap().new);
        assert_eq!(last_failure(&d, "0.3.0", true), None);
        assert!(!d.join("install.json").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn package_install_says_what_happened() {
        assert!(package_result(Some(0), "").is_ok());
        assert!(package_result(Some(126), "").unwrap_err().is::<PromptClosed>());
        let e = package_result(Some(100), "Reading package lists...\nE: Could not get lock\nW: note\n").unwrap_err().to_string();
        assert!(e.ends_with("E: Could not get lock"), "{e}");
        assert!(installer_key(true).ends_with("-deb") && !installer_key(false).ends_with("-deb"));
    }
    /// The admin part refuses a changed file and another package, and hands apt only its own copy.
    #[cfg(target_os = "linux")]
    #[test]
    fn package_script_checks_before_apt() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("ns2bench-deb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (tool, body) in [("dpkg-deb", "cat \"$2\""), ("apt-get", "echo \"$@\" > \"$NS2_LOG\"")] {
            std::fs::write(d.join(tool), format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(d.join(tool), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let (deb, log) = (d.join("it's new.deb"), d.join("log"));
        let run = |content: &str, hash: &str| {
            let _ = std::fs::remove_file(&log);
            std::fs::write(&deb, content).unwrap();
            let ok = std::process::Command::new("/bin/sh").args(["-c", INSTALL_PACKAGE, "t"]).arg(&deb).arg(hash)
                .env("PATH", format!("{}:/usr/bin:/bin", d.display())).env("NS2_LOG", &log)
                .stderr(std::process::Stdio::null()).status().unwrap().success();
            (ok, std::fs::read_to_string(&log).ok())
        };
        let sha = |s: &str| hex(&Sha256::digest(s.as_bytes()));
        // (the stand-in dpkg-deb prints the file, so the file's text is the package's name)
        let (ok, apt) = run("ns2-bench", &sha("ns2-bench"));
        let apt = apt.unwrap();
        assert!(ok && apt.contains("install -y --no-remove /var/tmp/ns2bench-update.") && !apt.contains("it's new"), "{apt}");
        assert_eq!(run("ns2-bench", &sha("something else")), (false, None));
        assert_eq!(run("other-package", &sha("other-package")), (false, None));
        std::fs::remove_dir_all(&d).unwrap();
    }
    // A throwaway key pair; the signature was made by Node's crypto.sign, as the release
    // workflow does, so this also checks both sides build the same signed text.
    const TEST_KEY: &str = "7PXDr6RIAyZig6k4QKsoEu4vN9qyxRHOILjZqT9j+jU=";
    const TEST_SIG: &str = "+ga34N7aIJyA926gphX7nzK8ei4NGly8eRJHnM182BfIaZHSjHSqnZzHdBno09Ky+umGWiEkmIziHdslk8HXCA==";
    fn select(m: Manifest, key: &str, current: &str) -> Result<Update> {
        super::select_with(m, key, current, TEST_KEY)
    }
    #[test]
    fn needs_a_valid_signature() {
        let url = "https://github.com/phantomptr/ns2bench/releases/download/v0.3.0/NS2Bench.dmg";
        let m = |sig: Option<&str>, hash: String| serde_json::from_value::<Manifest>(json!({"version":"0.3.0","assets":{"test":url},
            "sha256":{"test":hash}, "signatures": sig.map(|s| json!({"test": s})).unwrap_or(json!({}))})).unwrap();
        assert!(select(m(Some(TEST_SIG), "a".repeat(64)), "test", "0.2.0").unwrap().available);
        assert!(select(m(None, "a".repeat(64)), "test", "0.2.0").is_err());
        // a different installer (hash) under the same signature
        assert!(select(m(Some(TEST_SIG), "b".repeat(64)), "test", "0.2.0").is_err());
        // the real key doesn't accept the test signature
        assert!(super::select(m(Some(TEST_SIG), "a".repeat(64)), "test", "0.2.0").is_err());
    }
    #[test]
    fn rejects_missing_hash_external_asset_and_prerelease() {
        let manifest = |url: &str, hash: &str, version: &str| {
            serde_json::from_value::<Manifest>(
                json!({"version":version,"assets":{"test":url},"sha256":{"test":hash},"signatures":{"test":TEST_SIG}}),
            )
            .unwrap()
        };
        let url = "https://github.com/phantomptr/ns2bench/releases/download/v0.3.0/NS2Bench.dmg";
        assert!(
            select(manifest(url, &"a".repeat(64), "0.3.0"), "test", "0.2.0")
                .unwrap()
                .available
        );
        assert!(select(manifest(url, "", "0.3.0"), "test", "0.2.0").is_err());
        assert!(select(
            manifest("https://evil.test/x", &"a".repeat(64), "0.3.0"),
            "test",
            "0.2.0"
        )
        .is_err());
        assert!(
            !select(
                manifest(url, &"a".repeat(64), "0.3.0-beta.1"),
                "test",
                "0.2.0"
            )
            .unwrap()
            .available
        );
        assert!(!asset_url(
            "https://github.com/phantomptr/other/releases/download/v1/x"
        ));
        assert!(!asset_url(
            "http://github.com/phantomptr/ns2bench/releases/download/v1/x"
        ));
    }
}
