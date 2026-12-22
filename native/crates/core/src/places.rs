//! Places: "remember this screen", and go there again later. The way is what was pressed since the
//! HOME Menu, by whoever pressed it; the screen is known again by the text on it.
//! Kept in ~/.ns2bench/places.json.

use crate::bench::Bench;
use crate::inputs::{Kbd, Pad, CENTER, NEUTRAL_KBD};
use crate::ocr::Line;
use anyhow::{anyhow, bail, ensure, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const MOST_PRESSES: usize = 80;
const MOST_PLACES: usize = 200;
/// A press held longer than this does something else (HOME opens the quick menu, a direction
/// runs on), and how far it ran can't be played again.
const TAP: Duration = Duration::from_millis(400);
const HOME: u32 = 1 << 12;

/// What was pressed since HOME.
#[derive(Default)]
pub struct Trail {
    steps: Vec<Vec<&'static str>>,
    /// HOME was pressed since NS2Bench started (or since the way was lost).
    known: bool,
    spoiled: Option<&'static str>,
    down: HashMap<u32, Instant>,
    held: u32,
}

/// All buttons and directions of a pad report as one set of bits (directions from bit 20).
fn bits(p: &Pad) -> u32 {
    const HAT: [u32; 9] = [1, 3, 2, 6, 4, 12, 8, 9, 0];
    p[0] | HAT[(p[1] as usize).min(8)] << 20
}

impl Trail {
    /// The console was sent another state.
    pub fn sent(&mut self, pad: &Pad, kbd: &Kbd, now: Instant) {
        let b = bits(pad);
        let (new, up) = (b & !self.held, self.held & !b);
        self.held = b;
        for i in 0..24 {
            if up >> i & 1 == 1 {
                if let Some(t) = self.down.remove(&i) { if now.duration_since(t) > TAP { self.spoil("a button was held"); } }
            }
            if new >> i & 1 == 1 { self.down.insert(i, now); }
        }
        if pad[2..].iter().any(|v| v.abs_diff(CENTER as u32) > 50) { self.spoil("a stick was used"); }
        if *kbd != NEUTRAL_KBD { self.spoil("the keyboard was used"); }
        if new & HOME != 0 { let (down, held) = (std::mem::take(&mut self.down), self.held); *self = Trail { known: true, down, held, ..Trail::default() }; return; }
        if new != 0 {
            if self.steps.len() >= MOST_PRESSES { self.spoil("it took too many presses"); return; }
            let mut names = crate::record::picked(new & 0xF_FFFF, &crate::record::NAMES);
            names.extend(crate::record::picked(new >> 20, &crate::record::DPAD));
            self.steps.push(names);
        }
    }
    pub fn spoil(&mut self, why: &'static str) { self.spoiled.get_or_insert(why); }
    /// The controller moved, or something else happened that nobody pressed.
    pub fn lost(&mut self) { *self = Trail::default(); }
    fn way(&self) -> Result<Vec<Vec<&'static str>>> {
        ensure!(self.known, "NS2Bench doesn’t know the way here yet. Press HOME, go to this screen with the buttons, then remember it.");
        if let Some(why) = self.spoiled { bail!("NS2Bench can’t repeat the way here: {why}. Press HOME, go there with single button presses, then remember it."); }
        Ok(self.steps.clone())
    }
}

fn file() -> std::path::PathBuf { crate::config::state_dir().join("places.json") }
pub fn all() -> Vec<Value> {
    std::fs::read(file()).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|v| v["places"].as_array().cloned()).unwrap_or_default()
}
fn save(places: &[Value]) -> std::io::Result<()> { crate::config::write_json(&file(), &json!({"places": places})) }
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn same(a: &str, b: &str) -> bool { a.trim().to_lowercase() == b.trim().to_lowercase() }
/// The remembered place of this name, for a console of this type.
pub fn find(name: &str, model: &str) -> Option<Value> {
    all().into_iter().find(|p| p["name"].as_str().is_some_and(|n| same(n, name)) && p["model"].as_str().is_none_or(|m| m == model))
}

/// The lines a screen is known by: words, not a clock, a battery level or a counter.
fn telling(lines: &[Line]) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for l in lines {
        let t = l.text.trim().to_lowercase();
        if t.chars().filter(|c| c.is_alphabetic()).count() >= 2 && !t.chars().any(|c| c.is_ascii_digit()) && !v.contains(&t) { v.push(t); }
    }
    v.truncate(40);
    v
}

/// How much of the remembered text is on the screen, 0 to 1.
fn likeness(want: &[String], lines: &[Line]) -> f64 {
    let now = telling(lines);
    if want.is_empty() { return 0.0; }
    want.iter().filter(|w| now.contains(w)).count() as f64 / want.len() as f64
}
const ENOUGH: f64 = 0.5;

/// `replace`: a place of this name may be overwritten (the person's call, not an agent's).
pub async fn remember(b: &Bench, name: &str, replace: bool) -> Result<Value> {
    let name = name.trim();
    ensure!(!name.is_empty() && name.chars().count() <= 60, "give the place a name (at most 60 characters)");
    b.check_input_target()?;
    let c = b.target()?;
    ensure!(c.profile.lock().unwrap()["routes"].get(name).is_none(), "NS2Bench already has a way called {name}: pick another name");
    if !replace && find(name, &c.model.lock().unwrap().clone()).is_some() { bail!(crate::inputs::Conflict(format!("there is already a place called {name}: pick another name"))); }
    let steps = b.hub.trail.lock().unwrap().way()?;
    crate::calib::settle(&c.frames).await?;
    let text = telling(&b.read_screen(None, false).await?);
    ensure!(text.len() >= 2, "There is too little text on this screen to know it again.");
    let model = c.model.lock().unwrap().clone();
    let place = json!({"name": name, "model": model, "steps": steps, "text": text, "at": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()});
    {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = all();
        list.retain(|p| !(p["name"].as_str().is_some_and(|n| same(n, name)) && p["model"] == place["model"]));
        ensure!(list.len() < MOST_PLACES, "at most {MOST_PLACES} places: delete one first");
        list.push(place);
        save(&list)?;
    }
    b.logs.add("bench", format!("place remembered: {name} ({} presses from HOME)", steps.len()));
    Ok(json!({"ok": true, "name": name, "presses": steps.len()}))
}

pub fn forget(name: &str, model: Option<&str>) -> Result<()> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = all();
    let before = list.len();
    list.retain(|p| !(p["name"].as_str().is_some_and(|n| same(n, name)) && (model.is_none() || p["model"].as_str() == model)));
    ensure!(list.len() < before, "no place called {name}");
    Ok(save(&list)?)
}

/// From the HOME Menu, press the remembered way and check that this is the screen.
pub async fn go(b: &Bench, place: &Value, source: &str) -> Result<Value> {
    let name = place["name"].as_str().unwrap_or("");
    let c = b.target()?;
    let want = crate::server::strs(&place["text"]);
    let steps: Vec<Vec<String>> = place["steps"].as_array().into_iter().flatten().map(crate::server::strs).collect();
    ensure!(!want.is_empty() && steps.iter().all(|s| crate::inputs::parse_buttons(s).is_ok()), "the place {name} is damaged: delete it and remember it again");
    b.logs.add("bench", format!("{source}: going to the place {name}"));
    if likeness(&want, &b.read_screen(None, false).await?) >= 0.9 { return Ok(json!({"route": name, "arrived": true, "place": true, "screens": [], "already": true})); }
    // HOME first, also on the HOME Menu: that puts the highlight back on its first icon.
    b.hub.press(&["HOME".into()], 100, source, false).await?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    b.ensure("home", source).await?;
    for s in &steps {
        b.hub.press(s, 100, source, false).await?;
        tokio::time::sleep(Duration::from_millis(200)).await;
        crate::calib::settle(&c.frames).await?;
    }
    // (a screen that is still loading gets a few seconds)
    let t0 = Instant::now();
    loop {
        let lines = b.read_screen(None, false).await?;
        let like = likeness(&want, &lines);
        let ok = like >= ENOUGH;
        if ok || t0.elapsed() > Duration::from_secs(6) {
            let msg = format!("place {name}: {} ({:.0}% of its text is there)", if ok { "arrived" } else { "NOT reached" }, like * 100.0);
            if ok { b.logs.add("bench", msg) } else { b.logs.error("bench", msg) }
            return Ok(json!({"route": name, "arrived": ok, "place": true, "screens": b.classify(&lines), "text": crate::ocr::join(&lines, "\n")}));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// The way to `name`, whatever kind: for the error when there is none.
pub fn unknown(name: &str, routes: &[String]) -> anyhow::Error {
    let places: Vec<String> = all().iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect();
    anyhow!("unknown route {name:?}; known: {}", [routes, &places[..]].concat().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::NEUTRAL_PAD;
    fn pad(buttons: u32, hat: u32) -> Pad { [buttons, hat, 128, 128, 128, 128] }

    #[test]
    fn the_way_from_home() {
        let (mut t, t0) = (Trail::default(), Instant::now());
        let at = |ms| t0 + Duration::from_millis(ms);
        let tap = |t: &mut Trail, p: Pad, ms: u64| { t.sent(&p, &NEUTRAL_KBD, at(ms)); t.sent(&NEUTRAL_PAD, &NEUTRAL_KBD, at(ms + 100)); };
        tap(&mut t, pad(4, 8), 0);
        assert!(t.way().is_err(), "no HOME yet");
        tap(&mut t, pad(HOME, 8), 1000);
        tap(&mut t, pad(0, 4), 2000);
        tap(&mut t, pad(0, 2), 3000);
        tap(&mut t, pad(4, 8), 4000);
        assert_eq!(t.way().unwrap(), [vec!["DOWN"], vec!["RIGHT"], vec!["A"]]);
        // a direction that ran on, a stick, a key: not to be repeated
        t.sent(&pad(0, 4), &NEUTRAL_KBD, at(5000));
        t.sent(&NEUTRAL_PAD, &NEUTRAL_KBD, at(6500));
        assert!(t.way().unwrap_err().to_string().contains("held"));
        tap(&mut t, pad(HOME, 8), 7000);
        assert!(t.way().unwrap().is_empty());
        t.sent(&[0, 8, 255, 128, 128, 128], &NEUTRAL_KBD, at(8000));
        assert!(t.way().unwrap_err().to_string().contains("stick"));
        // HOME held opens the quick menu
        t.sent(&NEUTRAL_PAD, &NEUTRAL_KBD, at(8500));
        t.sent(&pad(HOME, 8), &NEUTRAL_KBD, at(9000));
        t.sent(&NEUTRAL_PAD, &NEUTRAL_KBD, at(10000));
        assert!(t.way().is_err());
    }

    #[test]
    fn a_screen_is_known_by_its_words() {
        let lines = |v: &[&str]| v.iter().map(|t| Line { text: t.to_string(), conf: None, bbox: None }).collect::<Vec<_>>();
        let want = telling(&lines(&["Themes", "12:45 PM", "Basic White", "Basic Black", "87%", "Basic White"]));
        assert_eq!(want, ["themes", "basic white", "basic black"]);
        assert!(likeness(&want, &lines(&["Themes", "1:02 AM", "Basic Black"])) > ENOUGH);
        assert!(likeness(&want, &lines(&["Internet", "Themes"])) < ENOUGH);
    }
}
