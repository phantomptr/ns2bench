//! The buttons drawn under a clip: a flat controller, lit where something was pressed at that moment.

use crate::inputs::{Pad, CENTER, NEUTRAL_PAD};
use image::{Rgb, RgbImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const W: u32 = 1280;
pub const H: u32 = 116;
const BACK: Rgb<u8> = Rgb([20, 21, 24]);
const IDLE: Rgb<u8> = Rgb([61, 64, 72]);
const LEFT: Rgb<u8> = Rgb([44, 203, 227]);
const RIGHT: Rgb<u8> = Rgb([255, 106, 69]);
const DARK: Rgb<u8> = Rgb([12, 14, 18]);
const LIGHT: Rgb<u8> = Rgb([238, 240, 244]);

/// 5x7 letters, a row a byte (the lowest five bits).
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17], 'B' => [30, 17, 17, 30, 17, 17, 30], 'X' => [17, 17, 10, 4, 10, 17, 17], 'Y' => [17, 17, 10, 4, 4, 4, 4],
        'L' => [16, 16, 16, 16, 16, 16, 31], 'R' => [30, 17, 17, 30, 20, 18, 17], 'Z' => [31, 1, 2, 4, 8, 16, 31], 'G' => [14, 17, 16, 23, 17, 17, 14],
        'C' => [14, 17, 16, 16, 16, 17, 14], '+' => [0, 4, 4, 31, 4, 4, 0], '-' => [0, 0, 0, 31, 0, 0, 0], 'H' => [4, 14, 31, 31, 27, 27, 27], 'o' => [0, 14, 17, 17, 17, 14, 0],
        '^' => [0, 4, 14, 31, 31, 0, 0], 'v' => [0, 31, 31, 14, 4, 0, 0], '<' => [2, 6, 14, 30, 14, 6, 2], '>' => [8, 12, 14, 15, 14, 12, 8], _ => [0; 7],
    }
}

struct Canvas(RgbImage);
impl Canvas {
    /// A rounded box around (x, y); with r = half its size, a circle.
    fn shape(&mut self, (x, y): (i32, i32), (w, h): (i32, i32), r: i32, c: Rgb<u8>) {
        for yy in y - h / 2..y + h / 2 { for xx in x - w / 2..x + w / 2 {
            let dx = ((xx - x).abs() - (w / 2 - r)).max(0);
            let dy = ((yy - y).abs() - (h / 2 - r)).max(0);
            if dx * dx + dy * dy <= r * r && xx >= 0 && yy >= 0 && (xx as u32) < W && (yy as u32) < H { self.0.put_pixel(xx as u32, yy as u32, c); }
        } }
    }
    fn text(&mut self, x: i32, y: i32, s: &str, k: i32, c: Rgb<u8>) {
        let n = s.chars().count() as i32;
        let left = x - (n * 6 - 1) * k / 2;
        for (i, ch) in s.chars().enumerate() { for (row, bits) in glyph(ch).into_iter().enumerate() { for col in 0..5 {
            if bits >> (4 - col) & 1 == 0 { continue; }
            for a in 0..k { for b in 0..k {
                let (px, py) = (left + (i as i32 * 6 + col) * k + a, y - 7 * k / 2 + row as i32 * k + b);
                if px >= 0 && py >= 0 && (px as u32) < W && (py as u32) < H { self.0.put_pixel(px as u32, py as u32, c); }
            } }
        } } }
    }
    fn key(&mut self, (x, y): (i32, i32), (w, h): (i32, i32), label: &str, on: bool, lit: Rgb<u8>) {
        self.shape((x, y), (w, h), h.min(w) / 2, if on { lit } else { IDLE });
        self.text(x, y, label, if label.len() > 1 { 2 } else { 3 }, if on { DARK } else { LIGHT });
    }
}

pub fn draw(p: &Pad) -> RgbImage {
    let mut c = Canvas(RgbImage::from_pixel(W, H, BACK));
    let b = |n: u32| p[0] >> n & 1 == 1;
    const HAT: [u32; 9] = [1, 3, 2, 6, 4, 12, 8, 9, 0];
    let d = HAT[(p[1] as usize).min(8)];
    let mid = H as i32 / 2;
    c.key((70, 32), (84, 38), "ZL", b(6), LEFT);
    c.key((70, 84), (84, 38), "L", b(4), LEFT);
    for (x, y, l, bit) in [(230, 24, "^", 1), (230, 92, "v", 4), (196, mid, "<", 8), (264, mid, ">", 2)] { c.key((x, y), (34, 34), l, d & bit != 0, LEFT); }
    c.key((1210, 32), (84, 38), "ZR", b(7), RIGHT);
    c.key((1210, 84), (84, 38), "R", b(5), RIGHT);
    for (x, y, l, bit) in [(1050, 24, "X", 3), (1050, 92, "B", 1), (1016, mid, "Y", 0), (1084, mid, "A", 2)] { c.key((x, y), (34, 34), l, b(bit), RIGHT); }
    for (x, ax, press, lit) in [(390, 2, 10, LEFT), (890, 4, 11, RIGHT)] {
        c.shape((x, mid), (100, 100), 50, lit);
        c.shape((x, mid), (92, 92), 46, BACK);
        let at = |v: u32| (v as i32 - CENTER as i32) * 24 / 128;
        let away = at(p[ax]) != 0 || at(p[ax + 1]) != 0;
        c.shape((x + at(p[ax]), mid + at(p[ax + 1])), (46, 46), 23, if b(press) { LIGHT } else if away { lit } else { IDLE });
    }
    for (x, y, l, bit) in [(530, 32, "-", 8), (530, 84, "o", 13), (750, 32, "+", 9), (750, 84, "H", 12)] { c.key((x, y), (40, 40), l, b(bit), LIGHT); }
    // (only a Pro Controller has these: shown when they were pressed)
    for (x, l, bit) in [(600, "GL", 15), (640, "C", 14), (680, "GR", 16)] { if b(bit) { c.key((x, mid), (36, 34), l, true, LIGHT); } }
    c.0
}

/// Pictures of the pad between `from` and `to`, and ffmpeg's list of how long each is shown.
/// `pads`: (when, what was sent). Everything is written into `dir`.
pub fn write(dir: &Path, pads: &[(f64, Pad)], from: f64, to: f64) -> std::io::Result<PathBuf> {
    // (a stick in motion: a few positions are enough, 20 a second at most)
    let rough = |p: &Pad| { let mut q = *p; for v in &mut q[2..] { *v = if v.abs_diff(CENTER as u32) < 12 { CENTER as u32 } else { *v / 32 * 32 + 16 }; } q };
    let before = pads.iter().rev().find(|p| p.0 <= from).map_or(NEUTRAL_PAD, |p| p.1);
    let mut shown: Vec<(f64, Pad)> = vec![(from, rough(&before))];
    for (t, p) in pads.iter().filter(|p| p.0 > from && p.0 < to) {
        let (p, last) = (rough(p), *shown.last().unwrap());
        if p == last.1 { continue; }
        // (what changed only for an instant is still seen: buttons always, sticks when there is time)
        if t - last.0 < 0.05 && p[..2] == last.1[..2] { shown.last_mut().unwrap().1 = p; } else { shown.push((*t, p)); }
    }
    let mut files: HashMap<Pad, String> = HashMap::new();
    let mut list = String::from("ffconcat version 1.0\n");
    let mut name = String::new();
    for (i, (t, p)) in shown.iter().enumerate() {
        name = match files.get(p) { Some(f) => f.clone(), None => {
            let f = format!("pad-{}.png", files.len());
            draw(p).save(dir.join(&f)).map_err(std::io::Error::other)?;
            files.insert(*p, f.clone());
            f
        } };
        let end = shown.get(i + 1).map_or(to, |n| n.0);
        list += &format!("file {name}\nduration {:.3}\n", (end - t).max(0.001));
    }
    // (ffmpeg takes the last one's length only when it is named once more)
    list += &format!("file {name}\n");
    let path = dir.join("pads.txt");
    std::fs::write(&path, list)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_press_lights_up_and_the_list_adds_up() {
        let (idle, a) = (draw(&NEUTRAL_PAD), draw(&[4, 8, 128, 128, 128, 128]));
        assert_eq!((idle.get_pixel(1072, 58), a.get_pixel(1072, 58)), (&IDLE, &RIGHT));
        assert_ne!(draw(&[0, 8, 255, 128, 128, 128]), idle);
        let dir = std::env::temp_dir().join(format!("ns2bench-strip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let press = [4, 8, 128, 128, 128, 128];
        let list = std::fs::read_to_string(write(&dir, &[(1.0, press), (11.0, NEUTRAL_PAD), (12.0, press), (12.02, NEUTRAL_PAD), (99.0, press)], 10.0, 15.0).unwrap()).unwrap();
        let pictures = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        let total: f64 = list.lines().filter_map(|l| l.strip_prefix("duration ")).map(|n| n.parse::<f64>().unwrap()).sum();
        assert!((total - 5.0).abs() < 0.01, "{list}");
        assert_eq!(list.lines().filter(|l| l.starts_with("duration")).count(), 4, "held from before, let go, a short press, let go: {list}");
        assert_eq!(pictures, 3, "two pictures and the list");
    }
}
