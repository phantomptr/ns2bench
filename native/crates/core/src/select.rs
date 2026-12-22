//! "Go to this text": move the highlight to an item by what it says, in any menu and language.
//! Nothing about the menu is known in advance. After each press the picture is compared with the
//! one before: the lines of text that stayed where they are, but whose surroundings changed above
//! and below, are where the highlight was and where it is now.

use crate::bench::Bench;
use crate::calib;
use crate::ocr::{self, Line};
use anyhow::{bail, Result};
use image::GrayImage;
use serde_json::{json, Value};

type Box4 = [f64; 4];
type At = (f64, f64);

struct Look {
    lines: Vec<Line>,
    img: GrayImage,
    /// How else this screen looks while nobody touches it (the glow of a highlight nobody located).
    rest: Vec<GrayImage>,
}

impl Look {
    fn new(lines: Vec<Line>, img: GrayImage) -> Look { Look { lines, img, rest: vec![] } }
    /// How different this picture is from anything the screen shows by itself.
    fn differs(&self, img: &GrayImage) -> f64 { self.rest.iter().chain([&self.img]).map(|r| most_changed(r, img)).fold(f64::MAX, f64::min) }
}

const W: u32 = 480;
const H: u32 = 270;

fn center(b: &Box4) -> At { (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0) }

/// Mean change of brightness in part of the picture (fractions of it).
fn change(a: &GrayImage, b: &GrayImage, x: f64, y: f64, w: f64, h: f64) -> f64 {
    let px = |v: f64, n: u32| (v.clamp(0.0, 1.0) * n as f64) as u32;
    let (x0, x1, y0, y1) = (px(x, W), px(x + w, W).max(px(x, W) + 1).min(W), px(y, H), px(y + h, H).max(px(y, H) + 1).min(H));
    let (mut sum, mut n) = (0u64, 0u64);
    for yy in y0..y1 { for xx in x0..x1 { sum += (a.get_pixel(xx, yy)[0] as i32 - b.get_pixel(xx, yy)[0] as i32).unsigned_abs() as u64; n += 1; } }
    if n == 0 { 0.0 } else { sum as f64 / n as f64 }
}

/// The strongest single row of pixels: a highlight can be a border one or two pixels thin.
fn strip(a: &GrayImage, b: &GrayImage, x: f64, w: f64, y: f64, h: f64) -> f64 {
    let row = 1.0 / H as f64;
    let n = (h / row).ceil().max(1.0) as usize;
    (0..n).map(|i| y + i as f64 * row).filter(|y| (0.0..1.0).contains(y)).map(|y| change(a, b, x, y, w, row)).fold(0.0, f64::max)
}

/// The strongest change in any small square of the picture (a thin border fills little of it).
fn most_changed(a: &GrayImage, b: &GrayImage) -> f64 {
    const C: u32 = 10;
    let (cols, rows) = (W / C, H / C);
    let mut sums = vec![0u32; (cols * rows) as usize];
    for (i, (p, q)) in a.as_raw().iter().zip(b.as_raw()).enumerate() {
        let (x, y) = (i as u32 % W / C, i as u32 / W / C);
        sums[(y * cols + x) as usize] += p.abs_diff(*q) as u32;
    }
    sums.into_iter().max().unwrap_or(0) as f64 / (C * C) as f64
}
const MOVED: f64 = 7.0;

/// Where the highlight went with this press: the item that changed, furthest in its direction.
fn highlight(before: &Look, after: &Look, dir: &str) -> Option<At> {
    let same = |a: &Line, b: &Line| match (a.bbox, b.bbox) {
        (Some(p), Some(q)) => a.text == b.text && (p[0] - q[0]).abs() < 0.012 && (p[1] - q[1]).abs() < 0.012,
        _ => false,
    };
    // (a border is up to about 4% of the height away from its text)
    const REACH: f64 = 0.042;
    let sides: Vec<(At, f64, f64)> = after.lines.iter().filter(|l| before.lines.iter().any(|b| same(b, l))).filter_map(|l| {
        let b = l.bbox?;
        let up = strip(&before.img, &after.img, b[0], b[2], b[1] - REACH, REACH);
        let down = strip(&before.img, &after.img, b[0], b[2], b[1] + b[3], REACH);
        Some((center(&b), up, down))
    }).collect();
    const LEAST: f64 = 8.0;
    let mut hits: Vec<(At, f64)> = sides.iter().map(|(at, up, down)| (*at, up.min(*down))).collect();
    let most = hits.iter().map(|h| h.1).fold(0.0, f64::max);
    if most < LEAST {
        // Items that touch share a line: it was the lower edge of one and is the upper edge of the
        // other, and doesn't change. What is left are the outer edges of the two, and the new item
        // is inside the outermost one.
        let edges = |s: &&(At, f64, f64)| match dir { "DOWN" => s.2 >= LEAST, "UP" => s.1 >= LEAST, _ => false };
        if sides.iter().filter(edges).count() > 3 { return None; }
        return sides.iter().filter(edges).max_by(|a, b| if dir == "DOWN" { a.0.1.total_cmp(&b.0.1) } else { b.0.1.total_cmp(&a.0.1) }).map(|s| s.0);
    }
    hits.retain(|h| h.1 >= most * 0.4);
    // (nearly everything changed: another screen, not a highlight that moved)
    if hits.len() > 4 { return None; }
    let along = |p: &At| match dir { "DOWN" => p.1, "UP" => -p.1, "RIGHT" => p.0, _ => -p.0 };
    hits.into_iter().max_by(|a, b| along(&a.0).total_cmp(&along(&b.0))).map(|h| h.0)
}

/// How far the text moved, when the list scrolled under the highlight.
fn scrolled(before: &Look, after: &Look) -> Option<At> {
    let mut moves: Vec<At> = after.lines.iter().filter_map(|l| {
        let q = l.bbox?;
        let mut twins = before.lines.iter().filter(|b| b.text == l.text && l.text.chars().count() > 2).filter_map(|b| b.bbox);
        let p = twins.next()?;
        if twins.next().is_some() { return None; }
        Some((q[0] - p[0], q[1] - p[1]))
    }).filter(|m| m.0.abs() > 0.02 || m.1.abs() > 0.02).collect();
    if moves.len() < 2 { return None; }
    moves.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mid = moves[moves.len() / 2];
    (moves.iter().filter(|m| (m.0 - mid.0).abs() < 0.015 && (m.1 - mid.1).abs() < 0.015).count() * 3 >= moves.len() * 2).then_some(mid)
}

fn opposite(d: &str) -> &'static str { match d { "DOWN" => "UP", "UP" => "DOWN", "LEFT" => "RIGHT", _ => "LEFT" } }

/// Which way from the highlight to the target; None: it is there.
fn way(cur: At, target: &Box4) -> Option<[&'static str; 2]> {
    let t = center(target);
    let (dx, dy) = (t.0 - cur.0, t.1 - cur.1);
    if dy.abs() < 0.025 && dx.abs() < (target[2] / 2.0 + 0.02).max(0.03) { return None; }
    let v = if dy > 0.0 { "DOWN" } else { "UP" };
    let h = if dx > 0.0 { "RIGHT" } else { "LEFT" };
    // (items of one column start at one edge, so their centres differ a little: up or down first)
    let sideways = dy.abs() < 0.025 || (dx.abs() > 0.3 && dx.abs() > dy.abs());
    Some(if sideways { [h, v] } else { [v, h] })
}

async fn gray(jpeg: &bytes::Bytes) -> Result<GrayImage> {
    let j = jpeg.clone();
    tokio::task::spawn_blocking(move || anyhow::Ok(calib::shrink(&calib::luma(&j)?, W, H))).await?
}

fn near(a: At, b: At) -> bool { (a.0 - b.0).abs() < 0.012 && (a.1 - b.1).abs() < 0.012 }

/// The highlight of most consoles glows: before anything is pressed, what changes by itself around
/// a line of text is where it is.
/// (and whether anything glows at all: an icon does, with no text around it)
async fn glowing(b: &Bench, now: &Look) -> Result<(Option<At>, bool)> {
    let c = b.target()?;
    let t0 = std::time::Instant::now();
    let mut seq = c.frames.latest().map_or(0, |f| f.seq);
    let mut any = false;
    while t0.elapsed() < std::time::Duration::from_millis(1500) {
        let Ok(f) = calib::next_frame(&c.frames, seq, std::time::Duration::from_millis(400)).await else { continue };
        seq = f.seq;
        let img = gray(&f.jpeg).await?;
        if most_changed(&now.img, &img) > MOVED {
            any = true;
            if let Some(at) = highlight(now, &Look::new(now.lines.clone(), img), "DOWN") { return Ok((Some(at), true)); }
        }
    }
    Ok((None, any))
}

/// The faces of a screen that glows somewhere (one period is a second or so).
async fn faces(b: &Bench, now: &mut Look) -> Result<()> {
    let c = b.target()?;
    let t0 = std::time::Instant::now();
    let mut seq = c.frames.latest().map_or(0, |f| f.seq);
    while t0.elapsed() < std::time::Duration::from_millis(1400) && now.rest.len() < 12 {
        let Ok(f) = calib::next_frame(&c.frames, seq, std::time::Duration::from_millis(400)).await else { continue };
        seq = f.seq;
        let img = gray(&f.jpeg).await?;
        if now.differs(&img) > MOVED / 2.0 { now.rest.push(img); }
    }
    Ok(())
}

/// `after`: the screen before a press, and where the highlight was. Slow menus react a moment later:
/// wait for that first (and don't take the glow of the highlight for it).
async fn look(b: &Bench, after: Option<(&Look, Option<At>)>) -> Result<Look> {
    let c = b.target()?;
    if let Some((old, cur)) = after {
        let t0 = std::time::Instant::now();
        let mut seq = c.frames.latest().map_or(0, |f| f.seq);
        while t0.elapsed() < std::time::Duration::from_millis(900) {
            let Ok(f) = calib::next_frame(&c.frames, seq, std::time::Duration::from_millis(400)).await else { continue };
            seq = f.seq;
            let img = gray(&f.jpeg).await?;
            if old.differs(&img) <= MOVED { continue; }
            // (in both directions: only the place where it was changed)
            let new = Look::new(old.lines.clone(), img);
            let glow = cur.is_some_and(|q| ["DOWN", "UP", "RIGHT", "LEFT"].iter().all(|d| highlight(old, &new, d).is_some_and(|p| near(p, q))));
            if !glow { break; }
        }
    }
    let f = calib::settle(&c.frames).await?;
    let lines = ocr::read(b.ext.ocr(), &f.jpeg, None, false).await?;
    Ok(Look::new(lines, gray(&f.jpeg).await?))
}

/// Reading has to be steady for this: a line that is missing or read differently for a moment looks
/// like a highlight that moved. The Mac's reader is; with tesseract it ended on the wrong item in
/// tests, so it is refused there rather than pressing something nobody meant.
pub fn supported(b: &Bench) -> bool { matches!(b.ext.ocr(), Some(ocr::Engine::Vision)) }

/// Move to the item that says `text`, then press `then` (if given).
/// {found, sure, moves, text, box}: not `sure` when the item only showed up as the name of what is
/// highlighted (as on the HOME Menu), which can't be told from an item that just came into view.
pub async fn go_to(b: &Bench, text: &str, regex: bool, first: Option<&str>, max: u64, then: Option<&str>, source: &str) -> Result<Value> {
    if text.trim().is_empty() { bail!("text required"); }
    if !supported(b) { bail!("going to a text works on macOS only for now: it needs the Mac's text recognition. Press the directions one by one instead"); }
    let first = match first.map(str::to_uppercase).as_deref() {
        None => None, Some("DOWN") => Some("DOWN"), Some("UP") => Some("UP"), Some("LEFT") => Some("LEFT"), Some("RIGHT") => Some("RIGHT"),
        Some(o) => bail!("direction is UP, DOWN, LEFT or RIGHT, not {o}"),
    };
    let find = |l: &Look| -> Option<Line> {
        // an item that says exactly this wins over a sentence with the word in it
        let hits: Vec<&Line> = l.lines.iter().filter(|x| x.bbox.is_some() && ocr::matches(std::slice::from_ref(*x), text, regex).is_some()).collect();
        hits.iter().find(|x| x.text.trim().eq_ignore_ascii_case(text.trim())).or(hits.iter().min_by_key(|x| x.text.len())).map(|x| (*x).clone())
    };
    let mut now = look(b, None).await?;
    let (mut cur, glows) = glowing(b, &now).await?;
    // where to look while the item isn't on the screen: one way to its end, then back, then the
    // other axis
    let start = first.unwrap_or("DOWN");
    let side = if matches!(start, "DOWN" | "UP") { "RIGHT" } else { "DOWN" };
    let mut sweep = vec![opposite(side), side, opposite(start), start];
    let mut stuck: Vec<&'static str> = vec![];      // ways that did nothing from here
    let mut trail: Vec<(i32, i32)> = vec![];
    let done = |l: &Line, sure: bool, moves: u64| json!({"found": true, "sure": sure, "moves": moves, "text": l.text, "box": l.bbox});
    let mut result = None;
    for moves in 0..=max.min(80) {
        let target = find(&now);
        let dir = match (&target, cur) {
            (Some(t), Some(at)) => match way(at, &t.bbox.unwrap()) {
                None => { result = Some(done(t, true, moves)); break; }
                Some(ways) => match ways.into_iter().chain(["DOWN", "RIGHT", "UP", "LEFT"]).find(|d| !stuck.contains(d)) { Some(d) => d, None => break },
            },
            // the item is there, but not where the highlight is: a press shows it
            (Some(_), None) => match [start, side, opposite(start), opposite(side)].into_iter().find(|d| !stuck.contains(d)) { Some(d) => d, None => break },
            (None, _) => match sweep.last() { Some(d) => d, None => break },
        };
        if moves == max.min(80) { break; }
        // (round in circles: this menu doesn't work the way its layout looks)
        if let Some(at) = cur {
            let spot = ((at.0 * 50.0) as i32, (at.1 * 50.0) as i32);
            trail.push(spot);
            if target.is_some() && trail.iter().filter(|s| **s == spot).count() > 4 { break; }
        }
        if glows && cur.is_none() && now.rest.is_empty() { faces(b, &mut now).await?; }
        b.hub.press(&[dir.to_string()], 100, source, false).await?;
        let judge = |next: &Look| {
            let (shift, seen) = (scrolled(&now, next), highlight(&now, next, dir));
            // (a highlight that glows changes the picture without going anywhere)
            let stays = matches!((seen, cur, shift), (Some(p), Some(q), None) if near(p, q));
            (shift, seen, stays || now.differs(&next.img) <= MOVED)
        };
        let mut next = look(b, Some((&now, cur))).await?;
        let (mut shift, mut seen, mut still) = judge(&next);
        // (a busy console can take a second or two: look again before calling this the end)
        if still { next = look(b, Some((&now, cur))).await?; (shift, seen, still) = judge(&next); }
        b.logs.debug("bench", format!("go to {text:?}: {dir}: highlight {cur:.2?} -> {seen:.2?}, scrolled {shift:.2?}, changed {:.0}", now.differs(&next.img)));
        if still {
            stuck.push(dir);
            if target.is_none() { sweep.pop(); }
        } else {
            stuck.clear();
            cur = match (seen, shift, cur) {
                (Some(at), ..) => Some(at),
                // the list moved under a highlight that stays where it is on the screen
                (None, Some(_), Some(at)) => Some(at),
                _ => None,
            };
            // Nothing scrolled and no item changed, yet there it is: the name of what is highlighted.
            if let (None, None, None, Some(t)) = (seen, shift, &target, find(&next)) {
                result = Some(done(&t, false, moves + 1));
                break;
            }
        }
        now = next;
    }
    let Some(mut r) = result else {
        let seen = find(&now).is_some();
        return Ok(json!({"found": false, "visible": seen, "screen": ocr::join(&now.lines, "\n"),
            "message": if seen { format!("{text:?} is on the screen, but the highlight could not be moved to it") } else { format!("{text:?} was not found by moving through this screen") }}));
    };
    if let Some(p) = then {
        b.hub.press(&[p.to_string()], 100, source, false).await?;
        r["pressed"] = p.into();
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    /// A list of rows with a border around one of them.
    fn menu(rows: &[&str], sel: usize, top: f64) -> Look {
        let mut img = GrayImage::from_pixel(W, H, Luma([40]));
        let lines = rows.iter().enumerate().map(|(i, t)| Line { text: t.to_string(), conf: None, bbox: Some([0.1, top + i as f64 * 0.09, 0.02 * t.len() as f64, 0.035]) }).collect::<Vec<_>>();
        let y = top + sel as f64 * 0.09;
        for yy in [((y - 0.027) * H as f64) as u32, ((y + 0.062) * H as f64) as u32] { for x in 30..300 { for d in 0..2 { img.put_pixel(x, yy + d, Luma([200])); } } }
        Look::new(lines, img)
    }
    const ROWS: [&str; 6] = ["Internet", "Controllers", "Themes", "Users", "Sleep Mode", "System"];

    #[test]
    fn the_highlight_is_found_from_what_changed() {
        for (from, to, dir) in [(1, 2, "DOWN"), (3, 2, "UP"), (4, 5, "DOWN")] {
            let at = highlight(&menu(&ROWS, from, 0.2), &menu(&ROWS, to, 0.2), dir).unwrap();
            assert!((at.1 - (0.2 + to as f64 * 0.09 + 0.0175)).abs() < 0.001, "{from}->{to}: {at:?}");
        }
        assert!(highlight(&menu(&ROWS, 2, 0.2), &menu(&ROWS, 2, 0.2), "DOWN").is_none());
        // another screen altogether
        let mut other = menu(&ROWS, 2, 0.2);
        for p in other.img.pixels_mut() { p[0] = 255 - p[0]; }
        assert!(highlight(&menu(&ROWS, 2, 0.2), &other, "DOWN").is_none());
    }

    #[test]
    fn a_scrolled_list_is_told_from_a_moved_highlight() {
        let m = scrolled(&menu(&ROWS, 4, 0.29), &menu(&ROWS, 5, 0.2)).unwrap();
        assert!((m.1 + 0.09).abs() < 0.001);
        assert!(scrolled(&menu(&ROWS, 1, 0.2), &menu(&ROWS, 2, 0.2)).is_none());
    }

    #[test]
    fn the_way_there() {
        let b = [0.1, 0.5, 0.2, 0.04];
        assert_eq!(way((0.15, 0.52), &b), None);
        assert_eq!(way((0.15, 0.2), &b).unwrap()[0], "DOWN");
        assert_eq!(way((0.9, 0.52), &b).unwrap()[0], "LEFT");
        assert_eq!(way((0.2, 0.9), &b).unwrap()[0], "UP");
    }
}
