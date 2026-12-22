//! How smoothly a game runs, told from its picture: the console sends 60 pictures a second, and a
//! game that is slower sends the same one again. Counting how long each stays gives its frame rate
//! and its stutters.

use crate::bench::Bench;
use anyhow::{anyhow, Result};
use image::GrayImage;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const W: u32 = 320;
const H: u32 = 180;

/// Did anything move between two pictures? (any 10x10 part; the same picture twice is equal but for
/// a trace of noise)
fn moved(a: &GrayImage, b: &GrayImage) -> bool {
    const C: usize = 10;
    let cols = W as usize / C;
    let mut sums = vec![0u32; cols * (H as usize / C)];
    for (i, (p, q)) in a.as_raw().iter().zip(b.as_raw()).enumerate() {
        sums[i / W as usize / C * cols + i % W as usize / C] += p.abs_diff(*q) as u32;
    }
    sums.into_iter().any(|s| s as f64 / (C * C) as f64 > 0.8)
}

/// `fresh`: for every captured picture, whether it was a new one. `period`: ms between them.
pub fn report(fresh: &[bool], period: f64) -> Value {
    let round = |v: f64| (v * 10.0).round() / 10.0;
    let seconds = fresh.len() as f64 * period / 1000.0;
    // how many captured pictures each new one stayed (the cut-off ones at both ends left out)
    let at: Vec<usize> = fresh.iter().enumerate().filter(|(_, n)| **n).map(|(i, _)| i).collect();
    let stays: Vec<usize> = at.windows(2).map(|w| w[1] - w[0]).collect();
    let capture = round(1000.0 / period);
    if stays.len() < 10 || (stays.len() as f64) < seconds * 3.0 {
        return json!({"ok": false, "seconds": round(seconds), "capture_fps": capture,
            "message": "The picture hardly moved. Measure while something moves: turn the camera or walk around."});
    }
    let total: usize = stays.iter().sum();
    let mut slowest = stays.clone();
    slowest.sort_by(|a, b| b.cmp(a));
    let worst = &slowest[..(stays.len() / 100).max(1)];
    let mut counts = std::collections::BTreeMap::new();
    for s in &stays { *counts.entry(*s).or_insert(0usize) += 1; }
    let usual = counts.iter().max_by_key(|(_, n)| **n).map_or(1, |(s, _)| *s);
    let stutters = stays.iter().filter(|s| **s > usual * 2).count();
    let even = stays.iter().filter(|s| **s == usual).count();
    json!({"ok": true, "seconds": round(seconds), "capture_fps": capture,
        "fps": round(1000.0 * stays.len() as f64 / (total as f64 * period)),
        "low_fps": round(1000.0 * worst.len() as f64 / (worst.iter().sum::<usize>() as f64 * period)),
        "longest_ms": round(slowest[0] as f64 * period), "stutters": stutters,
        "even_percent": (even * 100 / stays.len()),
        "times": counts.iter().map(|(s, n)| json!({"ms": round(*s as f64 * period), "count": n})).collect::<Vec<_>>()})
}

/// The report as text, for agents and the command line.
pub fn lines(r: &Value) -> String {
    if r["ok"] != true { return r["message"].as_str().unwrap_or("nothing to measure").to_string(); }
    let mut out = vec![format!("{} fps over {} s; slowest 1%: {} fps; longest standstill {} ms; {} stutters; {}% evenly spaced (capture: {} fps)",
        r["fps"], r["seconds"], r["low_fps"], r["longest_ms"], r["stutters"], r["even_percent"], r["capture_fps"])];
    for t in r["times"].as_array().into_iter().flatten().take(12) { out.push(format!("  shown for {} ms: {}", t["ms"], t["count"])); }
    if let Some(n) = r["note"].as_str() { out.push(n.into()); }
    out.join("\n")
}

/// Watch the console's picture for a while.
pub async fn measure(b: &Bench, seconds: u64) -> Result<Value> {
    let c = b.target()?;
    let _viewer = c.frames.watch();
    c.frames.fresh(crate::server::LOOK_LIMIT).await;
    let mut rx = c.frames.latest.subscribe();
    rx.borrow_and_update();
    // The pictures are looked at beside the capture, so that a slow moment misses none of them.
    let (tx, work) = std::sync::mpsc::sync_channel::<bytes::Bytes>(240);
    let looking = tokio::task::spawn_blocking(move || {
        let (mut last, mut fresh): (Option<GrayImage>, Vec<bool>) = (None, vec![]);
        for j in work {
            let Ok(full) = crate::calib::luma(&j) else { continue };
            let img = crate::calib::shrink(&full, W, H);
            fresh.push(last.as_ref().is_none_or(|l| moved(l, &img)));
            last = Some(img);
        }
        fresh
    });
    let t0 = Instant::now();
    let (mut first, mut last, mut got, mut missed) = (None, t0, 0u64, 0u64);
    while t0.elapsed() < Duration::from_secs(seconds) {
        if tokio::time::timeout(Duration::from_secs(2), rx.changed()).await.is_err() { break; }
        let Some(f) = rx.borrow_and_update().clone() else { continue };
        if tx.try_send(f.jpeg.clone()).is_err() { missed += 1; continue; }
        first.get_or_insert(f.at);
        last = f.at;
        got += 1;
    }
    drop(tx);
    let fresh = looking.await?;
    let first = first.filter(|_| got > 30).ok_or_else(|| anyhow!("no live video to measure"))?;
    let mut r = report(&fresh, last.duration_since(first).as_secs_f64() * 1000.0 / (got - 1) as f64);
    if missed * 20 > got { r["note"] = "This computer was too busy to look at every picture, so the result is rough.".into(); }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_rates_and_stutters() {
        // 30 pictures a second on a 60 Hz output, with one that stayed for 200 ms
        let mut v: Vec<bool> = (0..600).map(|i| i % 2 == 0).collect();
        for x in &mut v[301..312] { *x = false; }
        let r = report(&v, 1000.0 / 60.0);
        assert!((r["fps"].as_f64().unwrap() - 29.5).abs() < 0.3, "{r}");
        assert_eq!((r["longest_ms"].as_f64().unwrap(), r["stutters"].as_u64().unwrap()), (200.0, 1), "{r}");
        assert!(r["low_fps"].as_f64().unwrap() < 10.0, "{r}");
        // every picture new; and a still one
        assert_eq!(report(&[true; 600], 1000.0 / 60.0)["fps"], 60.0);
        assert_eq!(report(&[false; 600], 1000.0 / 60.0)["ok"], false);
    }
    #[test]
    fn a_small_move_is_seen_and_the_same_picture_is_not() {
        let img = |x0: u32| GrayImage::from_fn(W, H, |x, y| image::Luma([if (x0..x0 + 6).contains(&x) && (80..92).contains(&y) { 200 } else { 40 }]));
        assert!(moved(&img(100), &img(102)));
        assert!(!moved(&img(100), &img(100)));
    }
}
