//! Records what the person at the page plays (buttons, sticks, keys, mouse) and turns it into the
//! steps of a test. The hub hands over every change it sent; nothing else is listened to.

use crate::inputs::{key_name, CENTER, MAX_HOLD_MS};
use crate::server::MAX_WAIT_MS;
use serde_json::{json, Value};
use std::time::Instant;

/// A recording ends by itself after this long, or this many changes.
pub const MAX_MS: u64 = 5 * 60_000;
const MAX_ITEMS: usize = 60_000;
/// A stick is noted at most this often, and only when it moved this far (of 255), so that a
/// recording stays a readable list and not every tremble of a thumb.
const STICK_MS: u64 = 100;
const STICK_MOVE: u8 = 10;
/// Mouse movement within this long is one step.
const MOUSE_MS: u64 = 50;

/// What the person holds at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub buttons: u32,
    pub dpad: u8,
    pub sticks: [u8; 4],
    pub mods: u8,
    pub keys: Vec<u8>,
}

impl Default for Held {
    fn default() -> Held { Held { buttons: 0, dpad: 0, sticks: [CENTER; 4], mods: 0, keys: vec![] } }
}

#[derive(Clone, Debug)]
pub enum Item {
    Held(Held),
    Mouse { dx: i32, dy: i32, wheel: i32, buttons: u8 },
    /// The person asked to check the screen here: the text that was on it, and a small picture.
    Look(Vec<String>, String),
}

pub struct Recording {
    start: Instant,
    /// The controller's place when it began: moved to another console, the recording ends.
    generation: u64,
    items: Vec<(u64, Item)>,
    last: Held,
    presses: u32,
    /// It becomes a macro, not a test.
    pub is_macro: bool,
    /// It ended by itself: why, and when.
    ended: Option<(&'static str, u64)>,
}

impl Recording {
    pub fn new(generation: u64) -> Recording {
        Recording { start: Instant::now(), generation, items: vec![], last: Held::default(), presses: 0, is_macro: false, ended: None }
    }

    pub fn ms(&self) -> u64 { self.start.elapsed().as_millis() as u64 }

    fn open(&mut self, generation: u64) -> Option<u64> {
        if self.ended.is_some() { return None; }
        let t = self.ms();
        let why = if generation != self.generation { "moved" } else if t > MAX_MS || self.items.len() >= MAX_ITEMS { "full" } else { return Some(t) };
        self.ended = Some((why, t.min(MAX_MS)));
        None
    }

    pub fn held(&mut self, now: Held, generation: u64) {
        let Some(t) = self.open(generation) else { return };
        if now == self.last { return; }
        if now.buttons & !self.last.buttons != 0 || now.dpad & !self.last.dpad != 0 || now.keys.iter().any(|k| !self.last.keys.contains(k)) { self.presses += 1; }
        self.last = now.clone();
        self.items.push((t, Item::Held(now)));
    }

    pub fn mouse(&mut self, dx: i32, dy: i32, wheel: i32, buttons: u8, generation: u64) {
        let Some(t) = self.open(generation) else { return };
        if let Some((t0, Item::Mouse { dx: x, dy: y, wheel: w, buttons: b })) = self.items.last_mut() {
            if *b == buttons && t < *t0 + MOUSE_MS { *x += dx; *y += dy; *w += wheel; return; }
        }
        self.items.push((t, Item::Mouse { dx, dy, wheel, buttons }));
    }

    /// `t`: when the person asked (reading the screen takes a moment, and they may play on).
    /// False: the recording had ended meanwhile, and the check is not in it.
    pub fn look(&mut self, t: u64, lines: Vec<String>, picture: String) -> bool {
        if self.ended.is_some() { return false; }
        let at = self.items.iter().rposition(|(x, _)| *x <= t).map_or(0, |i| i + 1);
        self.items.insert(at, (t, Item::Look(lines, picture)));
        true
    }

    pub fn status(&mut self, generation: u64) -> Value {
        self.open(generation);
        let ms = self.ended.map_or_else(|| self.ms(), |e| e.1);
        json!({"seconds": ms / 1000, "presses": self.presses, "macro": self.is_macro, "ended": self.ended.map(|e| e.0),
               "checks": self.items.iter().filter(|(_, i)| matches!(i, Item::Look(..))).count()})
    }

    /// {steps, checks: [{step, lines}], seconds, ended}: `checks` has, for every check, the lines
    /// that were on the screen, to pick the one to look for.
    pub fn finish(mut self) -> Value {
        self.open(self.generation);
        let ms = self.ended.map_or_else(|| self.ms(), |e| e.1);
        let (steps, checks) = steps(&self.items, ms);
        json!({"steps": steps, "checks": checks, "macro": self.is_macro, "seconds": ms / 1000, "ended": self.ended.map(|e| e.0)})
    }
}

pub(crate) const NAMES: [&str; 17] = ["Y", "B", "A", "X", "L", "R", "ZL", "ZR", "MINUS", "PLUS", "LSTICK", "RSTICK", "HOME", "CAPTURE", "C", "GL", "GR"];
/// Modifiers in the USB numbering of keys: Ctrl is 0xE0, the right Meta key 0xE7.
const MOD: u8 = 0xE0;
pub(crate) const DPAD: [&str; 4] = ["UP", "RIGHT", "DOWN", "LEFT"];
const MODIFIERS: [&str; 8] = ["CTRL", "SHIFT", "ALT", "META", "RCTRL", "RSHIFT", "RALT", "RMETA"];

pub(crate) fn picked(bits: u32, names: &[&'static str]) -> Vec<&'static str> {
    names.iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, n)| *n).collect()
}
fn button_names(b: (u32, u8)) -> Vec<&'static str> {
    let mut v = picked(b.0, &NAMES);
    v.extend(picked(b.1 as u32, &DPAD));
    v
}

/// The step value (-1..1) that `inputs::axis` turns back into this position.
fn tilt(v: u8) -> f64 {
    let x = ((v as f64 - CENTER as f64 + 0.5) / 127.5 * 100.0).round() / 100.0;
    if x == 0.0 { 0.0 } else { x.clamp(-1.0, 1.0) }
}

#[derive(Debug, PartialEq)]
enum Ev {
    Down((u32, u8)),
    Up((u32, u8)),
    Stick(usize, [u8; 2]),
    /// A key (or, 0xE0 up, a modifier) goes down or up.
    Key { code: u8, down: bool },
    Mouse { dx: i32, dy: i32, wheel: i32, buttons: u8 },
    Look(Vec<String>, String),
}

/// One stick's positions, thinned: at once when it leaves or returns to its centre, else at most
/// every STICK_MS and only when it moved. Where it comes to rest is always kept.
fn thin(samples: &[(u64, [u8; 2])]) -> Vec<(u64, [u8; 2])> {
    const C: [u8; 2] = [CENTER; 2];
    let mut out: Vec<(u64, [u8; 2])> = vec![];
    let mut late: Option<[u8; 2]> = None;       // seen too soon after the last one: due when it's time
    for (t, p) in samples {
        let last = out.last().copied().unwrap_or((0, C));
        if let Some(q) = late { if *t >= last.0 + STICK_MS { out.push((last.0 + STICK_MS, q)); } }
        let last = out.last().copied().unwrap_or((0, C));
        let moved = last.1[0].abs_diff(p[0]).max(last.1[1].abs_diff(p[1]));
        // (a worn stick can flicker at its centre: not faster than the console could notice)
        if ((*p == C) != (last.1 == C) && (out.is_empty() || *t >= last.0 + 30)) || (moved >= STICK_MOVE && *t >= last.0 + STICK_MS) { out.push((*t, *p)); late = None; }
        else if moved >= STICK_MOVE || (*p == C) != (last.1 == C) { late = Some(*p); }
        else { late = None; }
    }
    if let (Some(q), Some(last)) = (late, out.last().copied()) { out.push((last.0 + STICK_MS, q)); }
    out
}

fn events(items: &[(u64, Item)], end: u64) -> Vec<(u64, Ev)> {
    let mut out: Vec<(u64, Ev)> = vec![];
    let mut was = Held::default();
    let mut sticks: [Vec<(u64, [u8; 2])>; 2] = [vec![], vec![]];
    // (whatever was still held when it ended is let go there)
    let last = [(end, Item::Held(Held::default()))];
    for (t, item) in items.iter().chain(&last) {
        match item {
            Item::Held(h) => {
                let up = (was.buttons & !h.buttons, was.dpad & !h.dpad);
                let down = (h.buttons & !was.buttons, h.dpad & !was.dpad);
                if up != (0, 0) { out.push((*t, Ev::Up(up))); }
                for (i, s) in sticks.iter_mut().enumerate() {
                    let p = [h.sticks[i * 2], h.sticks[i * 2 + 1]];
                    if p != [was.sticks[i * 2], was.sticks[i * 2 + 1]] { s.push((*t, p)); }
                }
                if down != (0, 0) { out.push((*t, Ev::Down(down))); }
                // let go first, then a modifier before the key it is for
                let mods = |bits: u8, down: bool| (0..8u8).filter(move |i| bits >> i & 1 == 1).map(move |i| Ev::Key { code: MOD + i, down });
                out.extend(was.keys.iter().filter(|k| !h.keys.contains(k)).map(|k| (*t, Ev::Key { code: *k, down: false })));
                out.extend(mods(was.mods & !h.mods, false).map(|e| (*t, e)));
                out.extend(mods(h.mods & !was.mods, true).map(|e| (*t, e)));
                out.extend(h.keys.iter().filter(|k| !was.keys.contains(k)).map(|k| (*t, Ev::Key { code: *k, down: true })));
                was = h.clone();
            }
            Item::Mouse { dx, dy, wheel, buttons } => out.push((*t, Ev::Mouse { dx: *dx, dy: *dy, wheel: *wheel, buttons: *buttons })),
            Item::Look(lines, picture) => out.push((*t, Ev::Look(lines.clone(), picture.clone()))),
        }
    }
    for (i, s) in sticks.iter().enumerate() { out.extend(thin(s).into_iter().map(|(t, p)| (t.min(end), Ev::Stick(i, p)))); }
    out.sort_by_key(|(t, _)| *t);       // (stable: what happened at one moment keeps its order)
    out
}

/// A line worth looking for: the longest that is mostly letters (not a clock or a battery level).
pub fn best_line(lines: &[String]) -> String {
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
    lines.iter().filter(|l| l.chars().count() <= 60 && letters(l) * 2 > l.chars().count())
        .max_by_key(|l| letters(l)).or(lines.first()).cloned().unwrap_or_default()
}

/// The check of a screen: its most telling line, or its picture when it has no text.
pub fn check_of(lines: &[String], picture: &str) -> Value {
    if lines.is_empty() { json!({"expect_picture": picture, "timeout_ms": 10_000}) } else { json!({"expect_text": best_line(lines), "timeout_ms": 10_000}) }
}

fn steps(items: &[(u64, Item)], end: u64) -> (Vec<Value>, Vec<Value>) {
    let evs = events(items, end);
    let (mut out, mut checks): (Vec<Value>, Vec<Value>) = (vec![], vec![]);
    // (the wait before the first input is thinking time, not part of the test)
    let mut at = evs.first().map_or(0, |e| e.0);
    let mut i = 0;
    while i < evs.len() {
        let (t, ev) = &evs[i];
        // the wait since the last step goes with that step
        let mut gap = t.saturating_sub(at);
        while gap > 0 {
            let w = gap.min(MAX_WAIT_MS);
            match out.last_mut() {
                Some(s) if s.get("wait_ms").is_none() => s["wait_ms"] = w.into(),
                _ => out.push(json!({"wait_ms": w})),
            }
            gap -= w;
        }
        at = at.max(*t);
        i += 1;
        match ev {
            Ev::Down(b) => match evs.get(i) {
                // pressed and let go with nothing in between: one press
                Some((t2, Ev::Up(u))) if u == b && t2 - t <= MAX_HOLD_MS => {
                    out.push(json!({"press": button_names(*b), "hold_ms": t2 - t}));
                    at = at.max(*t2);
                    i += 1;
                }
                _ => out.push(json!({"hold": button_names(*b)})),
            },
            Ev::Up(b) => out.push(json!({"release": button_names(*b)})),
            Ev::Stick(which, p) => out.push(json!({"stick": if *which == 0 { "left" } else { "right" }, "x": tilt(p[0]), "y": tilt(p[1])})),
            Ev::Key { code, down } => {
                let Some(name) = (if *code >= MOD { Some(MODIFIERS[(*code - MOD) as usize].to_string()) } else { key_name(*code) }) else { continue };
                match evs.get(i) {
                    // down and up with nothing in between: a tap
                    Some((t2, Ev::Key { code: c, down: false })) if *down && c == code && *code < MOD && t2 - t <= MAX_HOLD_MS => {
                        out.push(json!({"key": name, "hold_ms": t2 - t}));
                        at = at.max(*t2);
                        i += 1;
                    }
                    _ => out.push(if *down { json!({"key_down": name}) } else { json!({"key_up": name}) }),
                }
            }
            Ev::Mouse { dx, dy, wheel, buttons } => out.push(json!({"mouse": {"dx": dx, "dy": dy, "wheel": wheel, "buttons": buttons}})),
            Ev::Look(lines, picture) => {
                out.push(check_of(lines, picture));
                checks.push(json!({"step": out.len() - 1, "lines": lines, "picture": picture}));
            }
        }
    }
    (out, checks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(buttons: u32, dpad: u8) -> Item { Item::Held(Held { buttons, dpad, ..Default::default() }) }
    fn left(x: u8, y: u8) -> Item { Item::Held(Held { sticks: [x, y, 128, 128], ..Default::default() }) }
    fn keys(mods: u8, k: &[u8]) -> Item { Item::Held(Held { mods, keys: k.to_vec(), ..Default::default() }) }
    const A: u32 = 4;
    const ZL: u32 = 64;

    #[test]
    fn taps_become_presses_with_the_wait_after_them() {
        let (s, _) = steps(&[(5000, held(A, 0)), (5080, held(0, 0)), (5500, held(0, 4)), (5600, held(0, 0))], 9000);
        assert_eq!(s, vec![json!({"press": ["A"], "hold_ms": 80, "wait_ms": 420}), json!({"press": ["DOWN"], "hold_ms": 100})], "the wait before the first and after the last press is no part of the test");
    }

    #[test]
    fn a_held_button_with_another_pressed_keeps_its_timing() {
        let (s, _) = steps(&[(0, held(ZL, 0)), (200, held(ZL | A, 0)), (300, held(ZL, 0)), (500, held(0, 0))], 500);
        assert_eq!(s, vec![json!({"hold": ["ZL"], "wait_ms": 200}), json!({"press": ["A"], "hold_ms": 100, "wait_ms": 200}), json!({"release": ["ZL"]})]);
    }

    #[test]
    fn nothing_stays_held_at_the_end_and_long_waits_and_holds_are_split() {
        let (s, _) = steps(&[(0, held(A, 0))], 12_000);
        assert_eq!(s, vec![json!({"hold": ["A"], "wait_ms": 12000}), json!({"release": ["A"]})]);
        let (s, _) = steps(&[(0, held(A, 0)), (50, held(0, 0)), (70_050, held(A, 0)), (70_100, held(0, 0))], 70_100);
        assert_eq!(s.iter().map(|s| s["wait_ms"].as_u64().unwrap_or(0)).sum::<u64>(), 70_000);
        assert!(s.iter().all(|s| s["wait_ms"].as_u64().unwrap_or(0) <= MAX_WAIT_MS));
    }

    #[test]
    fn sticks_are_thinned_but_leave_return_and_rest_are_kept() {
        // 200 samples in 2 s, then still, then back to the centre
        let mut items: Vec<(u64, Item)> = (0..200u64).map(|i| (i * 10, left(128 + (i * 127 / 199) as u8, 128))).collect();
        items.push((2500, left(128, 128)));
        let (s, _) = steps(&items, 3000);
        assert!(s.len() < 25, "{}", s.len());
        assert!(s.iter().all(|x| x["stick"] == "left"));
        let xs: Vec<f64> = s.iter().map(|x| x["x"].as_f64().unwrap()).collect();
        assert!(xs[xs.len() - 2] > 0.9 && xs[xs.len() - 1] == 0.0, "{xs:?}");
        // a flick that is over before the next sample is due still happens
        let (s, _) = steps(&[(0, left(255, 128)), (40, left(128, 128))], 100);
        assert_eq!(s, vec![json!({"stick": "left", "x": 1.0, "y": 0.0, "wait_ms": 40}), json!({"stick": "left", "x": 0.0, "y": 0.0})]);
    }

    #[test]
    fn stick_values_come_back_as_they_were() {
        for v in 0..=255u8 { assert!(crate::inputs::axis(tilt(v)).abs_diff(v) <= 1, "{v}"); }
        assert_eq!((crate::inputs::axis(tilt(0)), crate::inputs::axis(tilt(128)), crate::inputs::axis(tilt(255))), (0, 128, 255));
    }

    #[test]
    fn keys_are_held_as_long_as_they_were() {
        // h down, i down before h is up; then Shift+A
        let (s, _) = steps(&[(0, keys(0, &[0x0b])), (60, keys(0, &[0x0b, 0x0c])), (80, keys(0, &[0x0c])), (140, keys(0, &[])), (300, keys(2, &[4])), (400, keys(0, &[]))], 400);
        assert_eq!(s, vec![json!({"key_down": "H", "wait_ms": 60}), json!({"key_down": "I", "wait_ms": 20}), json!({"key_up": "H", "wait_ms": 60}), json!({"key_up": "I", "wait_ms": 160}),
            json!({"key_down": "SHIFT"}), json!({"key": "A", "hold_ms": 100}), json!({"key_up": "SHIFT"})]);
        // W held while the mouse moves stays held, and Shift alone counts
        let m = |t| (t, Item::Mouse { dx: 5, dy: 0, wheel: 0, buttons: 0 });
        let (s, _) = steps(&[(0, keys(0, &[0x1a])), m(500), m(900), (3000, keys(0, &[])), (3500, keys(2, &[])), (4000, keys(0, &[]))], 4000);
        assert_eq!((&s[0], &s[3], &s[4], &s[5]), (&json!({"key_down": "W", "wait_ms": 500}), &json!({"key_up": "W", "wait_ms": 500}), &json!({"key_down": "SHIFT", "wait_ms": 500}), &json!({"key_up": "SHIFT"})));
    }

    #[test]
    fn a_check_looks_for_words_not_the_clock() {
        let lines = vec!["12:45".to_string(), "System Settings".into(), "87%".into()];
        let (s, c) = steps(&[(0, held(A, 0)), (100, held(0, 0)), (1000, Item::Look(lines.clone(), "pic".into())), (4000, held(A, 0)), (4100, held(0, 0))], 4100);
        assert_eq!(s[1], json!({"expect_text": "System Settings", "timeout_ms": 10000, "wait_ms": 3000}));
        assert_eq!(c, vec![json!({"step": 1, "lines": lines, "picture": "pic"})]);
    }

    #[test]
    fn what_is_recorded_is_a_valid_test() {
        let mut r = Recording::new(1);
        for b in 0..17 { r.held(Held { buttons: 1 << b, ..Default::default() }, 1); r.held(Held::default(), 1); }
        for k in 4..=0x52u8 { if key_name(k).is_some() { r.held(Held { mods: 0xFF, keys: vec![k], ..Default::default() }, 1); r.held(Held::default(), 1); } }
        r.mouse(3, -4, 0, 0, 1);
        r.mouse(3, -4, 1, 0, 1);
        r.mouse(0, 0, 0, 1, 1);
        r.look(0, vec!["Hello there".into()], "pic".into());
        let v = r.finish();
        let s = v["steps"].as_array().unwrap();
        crate::server::check_steps(s, crate::testrun::ACTIONS).unwrap();
        assert!(s.iter().any(|s| s["mouse"]["dx"] == 6 && s["mouse"]["wheel"] == 1), "movement in one moment is one step");
    }

    #[test]
    fn it_ends_when_the_controller_moves() {
        let mut r = Recording::new(1);
        r.held(Held { buttons: 4, ..Default::default() }, 1);
        r.held(Held::default(), 2);
        r.held(Held { buttons: 1, ..Default::default() }, 2);
        assert_eq!(r.status(2)["ended"], "moved");
        assert_eq!(r.status(2)["presses"], 1);
    }
}
