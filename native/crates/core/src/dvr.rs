//! Rolling recorder: always keeps the last N seconds of video (and console audio) so the
//! moments *before* a problem can be saved after it happens.
//! Config "dvr": {"seconds": 30, "fps": 20, "max_mb": 100}. Frames are the live-view JPEGs (no
//! extra encoding while recording). Saving encodes an MP4 (H.264 + AAC) with ffmpeg; without
//! ffmpeg the frames go into a zip of JPEGs (plus audio.wav).

use crate::audio::{AudioHub, CHANNELS, RATE};
use crate::config::state_dir;
use crate::video::FrameHub;
use anyhow::{bail, Result};
use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

pub fn clips_dir() -> PathBuf {
    state_dir().join("clips")
}

pub struct Dvr {
    pub seconds: f64,
    pub fps: f64,
    max_bytes: f64,
    buf: Mutex<(VecDeque<(f64, Bytes)>, usize)>,
}

impl Dvr {
    pub fn new(cfg: Option<&Value>) -> Arc<Dvr> {
        let g = |k: &str, d: f64| cfg.and_then(|c| c[k].as_f64()).unwrap_or(d);
        Arc::new(Dvr { seconds: g("seconds", 30.0), fps: g("fps", 20.0), max_bytes: g("max_mb", 100.0) * 1e6, buf: Mutex::default() })
    }

    pub async fn run(self: Arc<Self>, frames: Arc<FrameHub>) {
        let mut rx = frames.latest.subscribe();
        let interval = 1.0 / self.fps;
        let mut next_at = 0.0;
        loop {
            if rx.changed().await.is_err() {
                return;
            }
            let Some(f) = rx.borrow_and_update().clone() else { continue };
            let now = crate::logs::steady();
            if now < next_at {
                continue;
            }
            next_at = now + interval * 0.9;
            let mut b = self.buf.lock().unwrap();
            b.1 += f.jpeg.len();
            b.0.push_back((now, f.jpeg));
            while b.0.front().is_some_and(|(t, _)| now - t > self.seconds) || b.1 as f64 > self.max_bytes {
                let Some((_, j)) = b.0.pop_front() else { break };
                b.1 -= j.len();
            }
        }
    }

    pub fn status(&self) -> Value {
        let b = self.buf.lock().unwrap();
        let span = match (b.0.front(), b.0.back()) {
            (Some(a), Some(z)) => z.0 - a.0,
            _ => 0.0,
        };
        json!({"seconds_kept": (span * 10.0).round() / 10.0, "frames": b.0.len(), "mb": (b.1 as f64 / 1e5).round() / 10.0,
               "fps": self.fps, "limit_s": self.seconds, "limit_mb": (self.max_bytes / 1e6).round()})
    }

    /// Write the last `seconds` (default: everything kept) to an MP4 (or zip). Returns (path, span).
    pub async fn save(&self, seconds: Option<f64>, path: Option<PathBuf>, label: &str, audio: Option<&AudioHub>, pads: Option<Vec<(f64, crate::inputs::Pad)>>) -> Result<(PathBuf, f64)> {
        let mut frames: Vec<(f64, Bytes)> = self.buf.lock().unwrap().0.iter().cloned().collect();
        if let Some(s) = seconds.filter(|s| *s > 0.0) {
            let cutoff = crate::logs::steady() - s;
            frames.retain(|f| f.0 >= cutoff);
        }
        if frames.len() < 2 {
            bail!("nothing recorded yet");
        }
        std::fs::create_dir_all(clips_dir())?;
        let stem = format!("{}-{label}", chrono::Local::now().format("%Y%m%d-%H%M%S%.3f"));
        let path = path.unwrap_or_else(|| clips_dir().join(format!("{stem}.mp4")));
        let (t0, t1) = (frames[0].0, frames[frames.len() - 1].0);
        let span = t1 - t0;
        let fps = if span > 0.0 { ((frames.len() - 1) as f64 / span).max(1.0) } else { self.fps };
        let pcm = audio.map(|a| place_pcm(a, t0, t1 + 1.0 / fps)).filter(|p| p.iter().any(|b| *b != 0));
        let span_r = (span * 10.0).round() / 10.0;

        let ff = crate::video::ffmpeg();
        let has_ffmpeg = ff.is_file() || crate::ocr::which("ffmpeg");
        // What was pressed, drawn under the picture (nothing pressed at all: no strip).
        let mut strip: Option<Strip> = None;
        if let Some(p) = pads.filter(|p| has_ffmpeg && p.iter().any(|x| x.0 >= t0 && x.1 != crate::inputs::NEUTRAL_PAD)) {
            let dir = path.with_extension("pads");
            let made = tokio::task::spawn_blocking(move || -> Result<Strip> {
                std::fs::create_dir_all(&dir)?;
                let mut s = Strip { dir, list: PathBuf::new() };
                s.list = crate::strip::write(&s.dir, &p, t0, t1 + 1.0 / fps)?;
                Ok(s)
            }).await?;
            strip = made.ok();
        }
        // (should the drawing fail, the clip is saved without it)
        loop {
            if !has_ffmpeg { break; }
            let wav = pcm.as_ref().map(|p| -> Result<PathBuf> {
                let w = path.with_extension("tmp.wav");
                if let Err(e) = std::fs::write(&w, wav_bytes(p)) { let _ = std::fs::remove_file(&w); return Err(e.into()); }
                Ok(w)
            }).transpose()?;
            let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y", "-f", "image2pipe", "-framerate"]
                .iter().map(|s| s.to_string()).collect();
            args.extend([format!("{fps:.3}"), "-i".into(), "-".into()]);
            if let Some(w) = &wav {
                args.extend(["-i".into(), w.to_string_lossy().into()]);
            }
            const EVEN: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
            if let Some(s) = &strip {
                let n = if wav.is_some() { 2 } else { 1 };
                // (as wide as the picture, whatever that is)
                let w = image::ImageReader::with_format(std::io::Cursor::new(&frames[0].1), image::ImageFormat::Jpeg).into_dimensions().map_or(1280, |d| d.0) / 2 * 2;
                let h = w * crate::strip::H / crate::strip::W / 2 * 2;
                args.extend(["-f".into(), "concat".into(), "-safe".into(), "0".into(), "-i".into(), slashes(&s.list), "-filter_complex".into(),
                    format!("[0:v]{EVEN},pad=iw:ih+{h}:0:0:0x141518[p];[{n}:v]scale={w}:{h}[s];[p][s]overlay=0:H-h:eof_action=repeat[v]"),
                    "-map".into(), "[v]".into()]);
                if wav.is_some() { args.extend(["-map".into(), "1:a".into()]); }
            } else { args.extend(["-vf".into(), EVEN.into()]); }
            // (options of the output: after every input)
            if wav.is_some() { args.extend(["-c:a", "aac", "-b:a", "160k", "-shortest"].map(str::to_string)); }
            args.extend(["-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-movflags", "+faststart"].iter().map(|s| s.to_string()));
            args.push(path.to_string_lossy().into());
            let mut child = crate::video::quiet(crate::video::ffmpeg()).args(&args).stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped()).kill_on_drop(true).spawn()
                .map_err(|_| anyhow::anyhow!("saving clips needs ffmpeg: {}", crate::video::ffmpeg_hint()))?;
            let mut stdin = child.stdin.take().unwrap();
            let fr = frames.clone();
            let feed = tokio::spawn(async move {
                for (_, j) in fr {
                    if stdin.write_all(&j).await.is_err() {
                        break;
                    }
                }
            });
            let out = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output()).await;
            let _ = feed.await;
            if let Some(w) = &wav {
                let _ = std::fs::remove_file(w);
            }
            if matches!(&out, Ok(Ok(o)) if o.status.success()) {
                return Ok((path, span_r));
            }
            // a half-written video would show up in the clip list: keep only the zip below
            let _ = std::fs::remove_file(&path);
            if strip.take().is_none() { break; }
        }
        let zpath = path.with_extension("zip");
        let zp = zpath.clone();
        let (unfinished, made) = (zpath.clone(), tokio::task::spawn_blocking(move || -> Result<()> {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zp)?);
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (i, (t, j)) in frames.iter().enumerate() {
                z.start_file(format!("{i:05}-{t:.3}.jpg"), opt)?;
                z.write_all(j)?;
            }
            if let Some(p) = pcm {
                z.start_file("audio.wav", opt)?;
                z.write_all(&wav_bytes(&p))?;
            }
            z.finish()?;
            Ok(())
        }).await?);
        // (a half-written one would show up in the clip list)
        if made.is_err() { let _ = std::fs::remove_file(&unfinished); }
        made?;
        Ok((zpath, span_r))
    }
}

/// The list names its pictures without a folder: ffmpeg finds them beside it by the last "/".
fn slashes(p: &Path) -> String { let s = p.to_string_lossy(); if cfg!(windows) { s.replace('\\', "/") } else { s.into_owned() } }

/// The drawn buttons of one clip; gone with it.
struct Strip { dir: PathBuf, list: PathBuf }
impl Drop for Strip { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

/// PCM covering [from, to], each captured chunk at its own time, silence where nothing was captured.
fn place_pcm(a: &AudioHub, from: f64, to: f64) -> Vec<u8> {
    let bps = (RATE * CHANNELS * 2) as f64;
    let frame = CHANNELS * 2;
    let total = (((to - from) * bps) as usize) / frame * frame;
    let mut out = vec![0u8; total];
    let chunk_s = crate::audio::CHUNK as f64 / bps;
    for (end, d) in a.chunks_between(from - chunk_s, to + chunk_s) {
        let start = end - d.len() as f64 / bps;
        let off = ((start - from) * bps) as i64 / frame as i64 * frame as i64;
        for (i, b) in d.iter().enumerate() {
            let p = off + i as i64;
            if p >= 0 && (p as usize) < total {
                out[p as usize] = *b;
            }
        }
    }
    out
}

fn wav_bytes(pcm: &[u8]) -> Vec<u8> {
    let mut h = Vec::with_capacity(44 + pcm.len());
    let byte_rate = (RATE * CHANNELS * 2) as u32;
    h.extend(b"RIFF");
    h.extend((36 + pcm.len() as u32).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend((CHANNELS as u16).to_le_bytes());
    h.extend((RATE as u32).to_le_bytes());
    h.extend(byte_rate.to_le_bytes());
    h.extend(((CHANNELS * 2) as u16).to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend((pcm.len() as u32).to_le_bytes());
    h.extend_from_slice(pcm);
    h
}

pub fn list_clips() -> Value {
    let mut v: Vec<(String, u64)> = std::fs::read_dir(clips_dir()).map(|d| d.filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| (e.file_name().to_string_lossy().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    Value::Array(v.into_iter().take(500).map(|(n, s)| json!({"name": n, "path": clips_dir().join(&n), "url": format!("/clips/{n}"), "mb": (s as f64 / 1e5).round() / 10.0})).collect())
}

pub fn clip_file(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() != 1 || name.starts_with('.') {
        return None;
    }
    let f = clips_dir().join(p);
    f.is_file().then_some(f)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_clip_shows_the_buttons_under_the_picture() {
        if !(crate::video::ffmpeg().is_file() || crate::ocr::which("ffmpeg")) { return; }
        let d = super::Dvr::new(None);
        let jpeg = bytes::Bytes::from(crate::picture::tests::screen(640, 360, [200, 200, 200], (0.4, 0.4), [0, 0, 0]));
        let t0 = crate::logs::steady() - 3.0;
        d.buf.lock().unwrap().0.extend((0..40).map(|i| (t0 + i as f64 * 0.05, jpeg.clone())));
        let dir = std::env::temp_dir().join(format!("ns2bench-clip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pads = vec![(t0 + 0.5, [4, 8, 128, 128, 128, 128]), (t0 + 1.0, crate::inputs::NEUTRAL_PAD)];
        // (with sound: that is another input of ffmpeg's)
        let sound = crate::audio::AudioHub::new(None, 60.0);
        for i in 0..100 { sound.captured(t0 + (i + 1) as f64 * 0.02, bytes::Bytes::from(vec![40u8; crate::audio::CHUNK])); }
        let (p, _) = d.save(None, Some(dir.join("x.mp4")), "x", Some(&sound), Some(pads)).await.unwrap();
        let about = crate::video::quiet(crate::video::ffmpeg()).args(["-i", p.to_str().unwrap()]).output().await.unwrap();
        assert!(String::from_utf8_lossy(&about.stderr).contains("Audio: aac"), "{}", String::from_utf8_lossy(&about.stderr));
        // a frame while A was down, and one after
        let mut seen = vec![];
        for at in ["0.75", "1.5"] {
            let out = dir.join(format!("{at}.png"));
            let r = crate::video::quiet(crate::video::ffmpeg()).args(["-loglevel", "error", "-ss", at, "-i", p.to_str().unwrap(), "-frames:v", "1", out.to_str().unwrap()]).status().await.unwrap();
            assert!(r.success());
            let im = image::open(&out).unwrap().to_rgb8();
            // (the A button, on a strip half as wide as it is drawn)
            seen.push((im.dimensions(), im.get_pixel(1072 / 2, 360 + 58 / 2)[0]));
        }
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(p.extension().unwrap(), "mp4", "{left:?}");
        assert_eq!(seen[0].0, (640, 360 + 58));
        assert!(seen[0].1 > 180 && seen[1].1 < 100, "{seen:?}");
        assert_eq!(left.len(), 3, "the drawn buttons are cleaned up: {left:?}");
    }
    #[test]
    fn wav_header() {
        let w = super::wav_bytes(&[0u8; 8]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 52);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 8);
    }
}
