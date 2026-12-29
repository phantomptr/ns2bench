//! Where NS2Bench's release files come from: GitHub, GitHub's other address, and SourceForge.
//!
//! Some networks don't let github.com through while api.github.com and GitHub's file host answer.
//! So when github.com gives no answer, the same file is asked for at api.github.com, and then at
//! SourceForge, where every release is copied to. While github.com answers nobody else is asked:
//! a 404 there is an answer, not a reason to look elsewhere.
//!
//! Nothing a place says is believed by itself. Installers and the list of the other files carry
//! NS2Bench's signature (updates.rs, components.rs), whichever place they came from, and
//! SourceForge's `latest.json` counts only with a signature over its exact bytes.
use anyhow::{anyhow, bail, ensure, Context, Result};
use futures::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, Mutex}, time::{Duration, Instant}};
use tokio::io::AsyncWriteExt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place { GitHub, GitHubApi, SourceForge }
impl Place {
    /// What the page calls it.
    pub fn name(self) -> &'static str { if self == Place::SourceForge { "SourceForge" } else { "GitHub" } }
}
/// "Update from" in Settings → Updates. SourceForge: asked first, GitHub if it doesn't answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice { #[default] Automatic, GitHub, SourceForge }

/// The start of the error when no place gave an answer (the page has its own words for it).
pub const UNREACHABLE: &str = "No answer from GitHub or SourceForge";
/// How long the place that worked is asked first. github.com gets its turn again after that.
const REMEMBER: Duration = Duration::from_secs(3600);
/// Slower than this for a minute, and the next place gets a try (when there is another).
const SLOW: u64 = 20 * 1024 * 60;

#[derive(Default)]
struct Known { choice: Choice, worked: Option<(Place, Instant)> }

pub struct Sources {
    web: String,
    api: String,
    sourceforge: String,
    /// How long a place may take to start its answer.
    patience: Duration,
    known: Mutex<Known>,
}

pub fn sources() -> &'static Sources {
    static S: std::sync::OnceLock<Sources> = std::sync::OnceLock::new();
    S.get_or_init(|| Sources::at("https://github.com/phantomptr/ns2bench", "https://api.github.com/repos/phantomptr/ns2bench",
        "https://downloads.sourceforge.net/project/phantomptr/NS2Bench", Duration::from_secs(8)))
}

/// Why a place didn't give the file.
#[derive(Debug)]
pub enum Miss {
    /// No answer, a broken one, or a server in trouble: another place may have it.
    Silent(anyhow::Error),
    /// github.com says it isn't there.
    NotThere,
}

#[derive(Deserialize)]
struct Release { assets: Vec<Asset> }
#[derive(Deserialize)]
struct Asset { name: String, url: String }

fn plain(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl Sources {
    fn at(web: &str, api: &str, sourceforge: &str, patience: Duration) -> Self {
        Self { web: web.into(), api: api.into(), sourceforge: sourceforge.into(), patience, known: Mutex::default() }
    }
    fn known(&self) -> std::sync::MutexGuard<'_, Known> { self.known.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn choose(&self, choice: Choice) {
        let mut k = self.known();
        if k.choice != choice { *k = Known { choice, worked: None }; }
    }
    fn worked(&self, place: Place) { self.known().worked = (place != Place::GitHub).then(|| (place, Instant::now())); }
    /// The places to ask, in order.
    pub fn order(&self) -> Vec<Place> {
        use Place::*;
        let k = self.known();
        let mut o = match k.choice {
            Choice::Automatic => vec![GitHub, GitHubApi, SourceForge],
            Choice::GitHub => vec![GitHub, GitHubApi],
            Choice::SourceForge => vec![SourceForge, GitHub, GitHubApi],
        };
        if let Some((p, _)) = k.worked.filter(|(_, at)| at.elapsed() < REMEMBER) {
            if let Some(i) = o.iter().position(|x| *x == p) { let p = o.remove(i); o.insert(0, p); }
        }
        o
    }
    /// Redirects stay on the hosts each place really uses, and never leave HTTPS.
    fn client(&self, place: Place) -> Result<reqwest::Client> {
        let scheme = self.web.split(':').next().unwrap_or("https").to_string();
        Ok(reqwest::Client::builder()
            .user_agent(concat!("NS2Bench/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            // Idle timeout, not a total one: a large installer on a slow link must still finish.
            .read_timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(move |a| {
                let host = a.url().host_str().unwrap_or("");
                let ok = match place {
                    Place::SourceForge => host == "downloads.sourceforge.net" || host.ends_with(".dl.sourceforge.net"),
                    _ => matches!(host, "github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"),
                };
                if a.previous().len() < 5 && a.url().scheme() == scheme && ok { a.follow() } else { a.stop() }
            }))
            .build()?)
    }
    async fn send(&self, place: Place, r: reqwest::RequestBuilder) -> Result<reqwest::Response, Miss> {
        let r = tokio::time::timeout(self.patience, r.send()).await
            .map_err(|_| Miss::Silent(anyhow!("{place:?} did not answer")))?
            .map_err(|e| Miss::Silent(anyhow::Error::from(e.without_url())))?;
        match r.status() {
            s if s.is_success() => Ok(r),
            reqwest::StatusCode::NOT_FOUND if place == Place::GitHub => Err(Miss::NotThere),
            s => Err(Miss::Silent(anyhow!("{place:?} answered {s}"))),
        }
    }
    /// Ask one place for a release's file. `version`: None is the newest release.
    pub async fn open(&self, place: Place, version: Option<&str>, name: &str) -> Result<reqwest::Response, Miss> {
        if !plain(name) || version.is_some_and(|v| !plain(v)) { return Err(Miss::Silent(anyhow!("bad file name"))); }
        let c = self.client(place).map_err(Miss::Silent)?;
        match place {
            Place::GitHub => self.send(place, c.get(match version {
                Some(v) => format!("{}/releases/download/v{v}/{name}", self.web),
                None => format!("{}/releases/latest/download/{name}", self.web),
            })).await,
            Place::GitHubApi => {
                let r = self.send(place, c.get(match version {
                    Some(v) => format!("{}/releases/tags/v{v}", self.api),
                    None => format!("{}/releases/latest", self.api),
                }).header("Accept", "application/vnd.github+json")).await?;
                let body = read(r, 4 * 1024 * 1024).await.map_err(Miss::Silent)?;
                let release: Release = serde_json::from_slice(&body).map_err(|e| Miss::Silent(e.into()))?;
                let url = release.assets.into_iter().find(|a| a.name == name).map(|a| a.url)
                    .filter(|u| u.starts_with(&format!("{}/releases/assets/", self.api)))
                    .ok_or_else(|| Miss::Silent(anyhow!("the release has no {name}")))?;
                self.send(place, c.get(url).header("Accept", "application/octet-stream")).await
            }
            // (the newest release's latest.json and its signature lie at the top, each release in its folder)
            Place::SourceForge => self.send(place, c.get(match version {
                Some(v) => format!("{}/{v}/{name}", self.sourceforge),
                None => format!("{}/{name}", self.sourceforge),
            })).await,
        }
    }
    /// A small file from the first place that has it, and `check` accepts. None: github.com says
    /// there is no such file.
    pub async fn small(&self, version: Option<&str>, name: &str, max: usize, check: impl Fn(&[u8]) -> Result<()>) -> Result<Option<Vec<u8>>> {
        let mut why = None;
        for place in self.order() {
            let got = async {
                let body = read(self.open(place, version, name).await?, max).await.map_err(Miss::Silent)?;
                check(&body).map_err(Miss::Silent)?;
                Ok(body)
            }.await;
            match got {
                Ok(body) => { self.worked(place); return Ok(Some(body)); }
                Err(Miss::NotThere) => return Ok(None),
                Err(Miss::Silent(e)) => { why.get_or_insert(e); }
            }
        }
        Err(unreachable(why))
    }
    /// The newest release's `latest.json` and where it came from.
    pub async fn manifest(&self, signed: impl Fn(&[u8], &str) -> bool) -> Result<Option<(Vec<u8>, Place)>> {
        const MAX: usize = 1024 * 1024;
        let mut why = None;
        for place in self.order() {
            let got = async {
                let body = read(self.open(place, None, "latest.json").await?, MAX).await.map_err(Miss::Silent)?;
                if place == Place::SourceForge {
                    let sig = read(self.open(place, None, "latest.json.sig").await?, 1024).await.map_err(Miss::Silent)?;
                    if !signed(&body, String::from_utf8_lossy(&sig).trim()) { return Err(Miss::Silent(anyhow!("SourceForge's update list doesn't carry NS2Bench's signature"))); }
                }
                Ok(body)
            }.await;
            match got {
                Ok(body) => { self.worked(place); return Ok(Some((body, place))); }
                Err(Miss::NotThere) => return Ok(None),
                Err(Miss::Silent(e)) => { why.get_or_insert(e); }
            }
        }
        Err(unreachable(why))
    }
    /// A large file into `to`, place after place until it is there whole with the SHA-256 `want`.
    /// None: cancelled. Nothing stays behind unless it worked.
    pub async fn save(&self, version: &str, name: &str, to: &Path, want: &str, max: u64, p: &Progress) -> Result<Option<Place>> {
        let (order, mut why, mut broke) = (self.order(), None, None);
        for (i, place) in order.iter().copied().enumerate() {
            let r = match self.open(place, Some(version), name).await {
                Ok(r) => r,
                Err(Miss::NotThere) => bail!("The {version} release has no {name}"),
                Err(Miss::Silent(e)) => { why.get_or_insert(e); continue; }
            };
            match save_one(r, to, want, max, i + 1 < order.len(), p).await {
                Ok(true) => { self.worked(place); return Ok(Some(place)); }
                Ok(false) => { let _ = tokio::fs::remove_file(to).await; return Ok(None); }
                Err(e) => { let _ = tokio::fs::remove_file(to).await; broke = Some(e); }
            }
        }
        Err(broke.unwrap_or_else(|| unreachable(why)))
    }
}
/// What the page asks about while a file is on its way.
pub struct Progress { pub received: AtomicU64, pub total: AtomicU64, pub cancel: AtomicBool }

/// true: whole and right. false: cancelled. `another`: a place is left, so a crawl may be given up.
async fn save_one(r: reqwest::Response, to: &Path, want: &str, max: u64, another: bool, p: &Progress) -> Result<bool> {
    ensure!(r.content_length().is_none_or(|n| n <= max), "installer too large");
    p.total.store(r.content_length().unwrap_or(0), Relaxed);
    p.received.store(0, Relaxed);
    let mut file = tokio::fs::File::create(to).await?;
    let (mut chunks, mut hash, mut size, mut pace) = (r.bytes_stream(), Sha256::new(), 0, Pace::new());
    loop {
        // (a stalled connection doesn't hold up Cancel)
        let next = tokio::time::timeout(Duration::from_millis(250), chunks.next()).await;
        if p.cancel.load(Relaxed) { return Ok(false); }
        let got = match next {
            Err(_) => 0,
            Ok(None) => break,
            Ok(Some(chunk)) => {
                let chunk = chunk.map_err(|e| e.without_url()).context("the connection broke")?;
                size += chunk.len() as u64;
                p.received.store(size, Relaxed);
                ensure!(size <= max, "installer too large");
                hash.update(&chunk);
                file.write_all(&chunk).await?;
                chunk.len() as u64
            }
        };
        ensure!(!(pace.slow(got) && another), "the download was too slow");
    }
    file.sync_all().await?;
    ensure!(crate::updates::hex(&hash.finalize()) == want, "SHA-256 mismatch; installer discarded");
    Ok(true)
}
fn unreachable(why: Option<anyhow::Error>) -> anyhow::Error { anyhow!("{UNREACHABLE} ({:#})", why.unwrap_or_else(|| anyhow!("nobody asked"))) }

async fn read(r: reqwest::Response, max: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut chunks = r.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk.map_err(|e| e.without_url()).context("the connection broke")?);
        if body.len() > max { bail!("the file is too large"); }
    }
    Ok(body)
}

/// Watches a transfer's speed: `slow` once a minute passed with too little.
struct Pace { since: Instant, bytes: u64 }
impl Pace {
    fn new() -> Self { Self { since: Instant::now(), bytes: 0 } }
    fn slow(&mut self, got: u64) -> bool {
        self.bytes += got;
        if self.since.elapsed() < Duration::from_secs(60) { return false; }
        let slow = self.bytes < SLOW;
        *self = Self::new();
        slow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, sync::Arc};
    use tokio::io::AsyncReadExt;
    /// A little web server: path -> (status, body). A path that isn't there is a 404, "silent" never answers.
    async fn serve(files: Vec<(&str, u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let files: Arc<HashMap<String, (u16, String)>> = Arc::new(files.into_iter().map(|(p, s, b)| (p.to_string(), (s, b.replace("BASE", &base)))).collect());
        let seen = Arc::new(Mutex::new(vec![]));
        let s = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let (files, seen) = (files.clone(), s.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0; 4096];
                    let n = c.read(&mut buf).await.unwrap_or(0);
                    let path = String::from_utf8_lossy(&buf[..n]).split(' ').nth(1).unwrap_or("").to_string();
                    seen.lock().unwrap().push(path.clone());
                    if files.contains_key("silent") { tokio::time::sleep(Duration::from_secs(30)).await; return; }
                    let (status, body) = files.get(&path).cloned().unwrap_or((404, "no".into()));
                    // (507: announces more than it sends)
                    let (status, len) = if status == 507 { (200, body.len() + 100) } else { (status, body.len()) };
                    let _ = c.write_all(format!("HTTP/1.1 {status} x\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}").as_bytes()).await;
                });
            }
        });
        (base, seen)
    }
    fn f(p: &str, s: u16, b: &str) -> (&'static str, u16, String) { (Box::leak(p.to_string().into_boxed_str()), s, b.into()) }
    fn at(web: &str, api: &str, sf: &str) -> Sources { Sources::at(web, api, sf, Duration::from_millis(400)) }
    fn sha(s: &str) -> String { crate::updates::hex(&Sha256::digest(s.as_bytes())) }
    const DEAD: &str = "http://127.0.0.1:1";
    const API: [(&str, &str); 2] = [("/releases/latest", r#"{"assets":[{"name":"latest.json","url":"BASE/releases/assets/7"}]}"#), ("/releases/assets/7", "from api")];
    fn api() -> Vec<(&'static str, u16, String)> { API.iter().map(|(p, b)| f(p, 200, b)).collect() }
    fn sf() -> Vec<(&'static str, u16, String)> { vec![f("/latest.json", 200, "from sf"), f("/latest.json.sig", 200, "good\n"), f("/1.2.3/a.bin", 200, "whole")] }
    const SIGNED: fn(&[u8], &str) -> bool = |_, s| s == "good";
    async fn text(s: &Sources) -> (String, Place) { let (b, p) = s.manifest(SIGNED).await.unwrap().unwrap(); (String::from_utf8(b).unwrap(), p) }

    #[tokio::test]
    async fn only_github_is_asked_while_it_answers() {
        let (web, _) = serve(vec![f("/releases/latest/download/latest.json", 200, "from web")]).await;
        let ((a, aseen), (s, sseen)) = (serve(api()).await, serve(sf()).await);
        assert_eq!(text(&at(&web, &a, &s)).await, ("from web".into(), Place::GitHub));
        // a 404 is an answer: there is no release list yet
        let (empty, _) = serve(vec![]).await;
        assert!(at(&empty, &a, &s).manifest(SIGNED).await.unwrap().is_none());
        assert!(aseen.lock().unwrap().is_empty() && sseen.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn silence_goes_to_the_other_address_then_to_sourceforge() {
        let ((a, _), (s, _), (silent, seen)) = (serve(api()).await, serve(sf()).await, serve(vec![f("silent", 0, "")]).await);
        let one = at(&silent, &a, &s);
        assert_eq!(text(&one).await, ("from api".into(), Place::GitHubApi));
        // what worked is asked first for a while: no second wait
        assert_eq!(one.order()[0], Place::GitHubApi);
        text(&one).await;
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(text(&at(DEAD, DEAD, &s)).await, ("from sf".into(), Place::SourceForge));
        let e = at(DEAD, DEAD, DEAD).manifest(SIGNED).await.unwrap_err().to_string();
        assert!(e.starts_with(UNREACHABLE) && !e.contains("127.0.0.1"), "{e}");
    }
    #[tokio::test]
    async fn sourceforge_counts_only_signed() {
        for bad in [vec![f("/latest.json", 200, "x")], vec![f("/latest.json", 200, "x"), f("/latest.json.sig", 200, "bad")]] {
            let (s, _) = serve(bad).await;
            assert!(at(DEAD, DEAD, &s).manifest(SIGNED).await.is_err());
        }
    }
    #[tokio::test]
    async fn the_choice_decides_the_order() {
        let ((web, wseen), (s, _)) = (serve(vec![f("/releases/latest/download/latest.json", 200, "from web")]).await, serve(sf()).await);
        let one = at(&web, DEAD, &s);
        one.choose(Choice::SourceForge);
        assert_eq!(text(&one).await.1, Place::SourceForge);
        assert!(wseen.lock().unwrap().is_empty());
        let two = at(&web, DEAD, DEAD);
        two.choose(Choice::SourceForge);
        assert_eq!(text(&two).await.1, Place::GitHub);
        let three = at(DEAD, DEAD, &s);
        three.choose(Choice::GitHub);
        assert!(three.manifest(SIGNED).await.is_err());
    }
    #[tokio::test]
    async fn a_file_that_breaks_off_or_is_wrong_comes_from_the_next_place() {
        let (s, _) = serve(sf()).await;
        for (status, body) in [(507, "wh"), (200, "wrong"), (503, "")] {
            let (web, _) = serve(vec![f("/releases/download/v1.2.3/a.bin", status, body)]).await;
            let one = at(&web, DEAD, &s);
            let whole = |b: &[u8]| if b == b"whole" { Ok(()) } else { bail!("wrong bytes") };
            assert_eq!(one.small(Some("1.2.3"), "a.bin", 100, whole).await.unwrap().unwrap(), b"whole");
            let to = std::env::temp_dir().join(format!("ns2bench-save-{}-{status}", std::process::id()));
            let p = Progress { received: 0.into(), total: 0.into(), cancel: false.into() };
            assert_eq!(at(&web, DEAD, &s).save("1.2.3", "a.bin", &to, &sha("whole"), 100, &p).await.unwrap(), Some(Place::SourceForge));
            assert_eq!((std::fs::read(&to).unwrap().as_slice(), p.received.load(Relaxed)), (&b"whole"[..], 5));
            // wrong everywhere, or cancelled: nothing stays behind
            assert!(at(&web, DEAD, &s).save("1.2.3", "a.bin", &to, &sha("other"), 100, &p).await.is_err() && !to.exists());
            p.cancel.store(true, Relaxed);
            assert_eq!(at(&web, DEAD, &s).save("1.2.3", "a.bin", &to, &sha("whole"), 100, &p).await.unwrap(), None);
            assert!(!to.exists());
        }
        // wrong everywhere: the reason is told, not "no answer"
        let (web, _) = serve(vec![f("/releases/download/v1.2.3/a.bin", 200, "wrong")]).await;
        let e = at(&web, DEAD, DEAD).small(Some("1.2.3"), "a.bin", 100, |_| bail!("wrong bytes")).await.unwrap_err().to_string();
        assert!(e.contains("wrong bytes"), "{e}");
    }
    #[tokio::test]
    async fn names_and_hosts_stay_ours() {
        let (s, seen) = serve(sf()).await;
        for n in ["../x", "a/b", "", ".hidden", "a?b"] { assert!(at(&s, &s, &s).open(Place::SourceForge, Some("1.2.3"), n).await.is_err()); }
        assert!(seen.lock().unwrap().is_empty());
        // an API answer that points elsewhere is not followed
        let (a, _) = serve(vec![f("/releases/latest", 200, r#"{"assets":[{"name":"latest.json","url":"http://evil.test/releases/assets/7"}]}"#)]).await;
        assert!(at(DEAD, &a, DEAD).manifest(SIGNED).await.is_err());
    }
}
