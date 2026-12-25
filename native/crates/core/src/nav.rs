//! Reading the screen and moving between screens: classify by text (profile "screens"),
//! and profile "routes" made of sequence steps plus ensure/select.

use crate::bench::Bench;
use crate::ocr::{self, Line};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const BUILTIN_PROFILES: &[(&str, &str)] = &[
    ("switch2", include_str!("../../../../profiles/switch2.json")),
    ("switch1", include_str!("../../../../profiles/switch1.json")),
];

pub fn load_profile(name: &str) -> Value {
    let custom = crate::config::state_dir().join("profiles").join(format!("{name}.json"));
    std::fs::read_to_string(custom).ok()
        .or_else(|| BUILTIN_PROFILES.iter().find(|(n, _)| *n == name).map(|(_, s)| s.to_string()))
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({"screens": {}, "routes": {}}))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// Said when a menu wasn't recognised: the likeliest reason nobody thinks of.
const ENGLISH: &str = "(Menu routes read the screen: they need the console's language set to English)";

/// The real words of a reading: icons are read as a few letters that differ from one time to the next.
fn words(lines: &[Line]) -> String {
    let text = ocr::join(lines, " ").to_lowercase();
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).collect::<Vec<_>>().join(" ")
}

/// Whether two readings show the same item: one word in common is enough, because a row of icons is read as
/// other nonsense each time. (Two readings without any word are the same too.)
fn same(a: &str, b: &str) -> bool {
    (a.is_empty() && b.is_empty()) || a.split(' ').any(|w| !w.is_empty() && b.split(' ').any(|x| x == w))
}

/// The direction that undoes one step of `way`.
fn opposite(way: &str) -> &str {
    match way {
        "LEFT" => "RIGHT",
        "RIGHT" => "LEFT",
        "UP" => "DOWN",
        "DOWN" => "UP",
        other => other,
    }
}

impl Bench {
    pub async fn read_screen(&self, region: Option<[f64; 4]>, fast: bool) -> Result<Vec<Line>> {
        let c = self.target()?;
        c.frames.fresh(crate::server::LOOK_LIMIT).await;
        let f = c.frames.latest().filter(|f| f.at.elapsed() < Duration::from_secs(5)).ok_or_else(|| {
            anyhow!("no live video ({})", c.frames.error.lock().unwrap().clone().unwrap_or("waiting".into()))
        })?;
        ocr::read(self.ext.ocr(), &f.jpeg, region, fast).await
    }

    pub fn classify(&self, lines: &[Line]) -> Vec<String> {
        let text = ocr::join(lines, " ").to_lowercase();
        let mut found = vec![];
        let profile = self.target().map(|c| c.profile.lock().unwrap().clone()).unwrap_or_default();
        if let Some(screens) = profile["screens"].as_object() {
            for (name, rule) in screens {
                let all = strings(&rule["all"]);
                let any = strings(&rule["any"]);
                let res = strings(&rule["re"]);
                let hit = (!all.is_empty() && all.iter().all(|t| text.contains(&t.to_lowercase())))
                    || (!any.is_empty() && any.iter().any(|t| text.contains(&t.to_lowercase())))
                    || res.iter().any(|r| regex::RegexBuilder::new(r).case_insensitive(true).build().is_ok_and(|re| re.is_match(&text)));
                if hit {
                    found.push(name.clone());
                }
            }
        }
        found
    }

    pub async fn where_(&self) -> Result<Value> {
        let lines = self.read_screen(None, false).await?;
        Ok(json!({"screens": self.classify(&lines), "text": ocr::join(&lines, "\n")}))
    }

    fn screens_of(w: &Value) -> Vec<String> {
        strings(&w["screens"])
    }

    /// Get to a screen only if not already there (HOME toggles, so never press it blindly).
    pub async fn ensure(&self, screen: &str, source: &str) -> Result<()> {
        for _ in 0..3 {
            if Self::screens_of(&self.where_().await?).iter().any(|s| s == screen) {
                return Ok(());
            }
            if screen != "home" {
                bail!("cannot ensure {screen:?}: only home is supported");
            }
            self.hub.press(&["HOME".into()], 100, source, false).await?;
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        bail!("could not reach {screen}: it was not recognised on screen. {ENGLISH}")
    }

    /// Wait until the words in `region` have stood still for a moment. The press before may not be in the
    /// picture yet: taken for the answer to the next one, it would leave every reading one press behind.
    async fn settled(&self, region: Option<[f64; 4]>) -> Result<()> {
        let began = Instant::now();
        let (mut seen, mut since) = (words(&self.read_screen(region, false).await?), Instant::now());
        while since.elapsed() < Duration::from_millis(1200) && began.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let now = words(&self.read_screen(region, false).await?);
            if !same(&seen, &now) {
                since = Instant::now();
            }
            seen = now;
        }
        Ok(())
    }

    /// Press `move` until OCR in `region` shows the `select` label. The picture can come late, so a
    /// label only counts if it is still there a moment later; if it was passed already, go back.
    async fn select(&self, step: &Value, source: &str) -> Result<()> {
        let target = step["select"].as_str().unwrap_or("");
        let region = ocr::parse_region(&step["region"])?;
        let mut mv = step["move"].as_str().unwrap_or("RIGHT").to_string();
        let (mut pace, mut before) = (450, String::new());
        self.settled(region).await?;
        for _ in 0..=crate::args::whole(step, "max")?.unwrap_or(12) {
            let mut lines = self.read_screen(region, false).await?;
            // (nothing changed since the last press: that picture may still be on its way)
            for _ in 0..3 {
                if before.is_empty() || !same(&before, &words(&lines)) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                lines = self.read_screen(region, false).await?;
            }
            if ocr::matches(&lines, target, false).is_some() {
                tokio::time::sleep(Duration::from_millis(700)).await;
                lines = self.read_screen(region, false).await?;
                if ocr::matches(&lines, target, false).is_some() {
                    return Ok(());
                }
                self.logs.add("bench", format!("{source}: the picture comes late: {target:?} was passed, going back"));
                (mv, pace) = (opposite(&mv).to_string(), pace + 900);
            }
            before = words(&lines);
            self.hub.press(std::slice::from_ref(&mv), 100, source, false).await?;
            tokio::time::sleep(Duration::from_millis(pace)).await;
        }
        bail!("could not find {target:?} on screen. {ENGLISH}")
    }

    pub fn routes(&self) -> Value {
        let p = &self.target().map(|c| c.profile.lock().unwrap().clone()).unwrap_or_default();
        let routes: serde_json::Map<String, Value> = p["routes"].as_object().map(|m| m.iter()
            .map(|(k, v)| (k.clone(), json!({"expect": v["expect"], "note": v["note"]}))).collect()).unwrap_or_default();
        let screens: Vec<&String> = p["screens"].as_object().map(|m| m.keys().collect()).unwrap_or_default();
        let places: Vec<Value> = crate::places::all().iter().map(|p| json!({"name": p["name"], "presses": p["steps"].as_array().map(Vec::len), "at": p["at"], "model": p["model"]})).collect();
        json!({"profile": p["name"], "screens": screens, "routes": routes, "places": places})
    }

    pub async fn navigate(&self, route: &str, source: &str) -> Result<Value> {
        let profile = self.target()?.profile.lock().unwrap().clone();
        let Some(r) = profile["routes"].get(route).cloned() else {
            let model = self.target()?.model.lock().unwrap().clone();
            if let Some(place) = crate::places::find(route, &model) { return crate::places::go(self, &place, source).await; }
            let known: Vec<String> = profile["routes"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
            return Err(crate::places::unknown(route, &known));
        };
        self.logs.add("bench", format!("{source}: navigate {route}"));
        // A route with "from" starts on that screen only: anywhere else its buttons would do something else.
        if let Some(from) = r["from"].as_str() {
            let w = self.where_().await?;
            let screens = Self::screens_of(&w);
            if r["expect"].as_str().is_some_and(|e| screens.iter().any(|s| s == e)) {
                return Ok(json!({"route": route, "arrived": true, "screens": screens, "text": w["text"], "note": r["note"]}));
            }
            if !screens.iter().any(|s| s == from) {
                bail!("{route} starts from {from}, which isn't on screen, so nothing was pressed. {}", r["note"].as_str().unwrap_or(""));
            }
        }
        let mut steps: Vec<Value> = r["steps"].as_array().cloned().unwrap_or_default();
        while steps.first().is_some_and(|s| s.get("ensure").is_some()) {
            let s = steps.remove(0);
            self.ensure(s["ensure"].as_str().unwrap_or(""), source).await?;
        }
        let mut chunk = vec![];
        for step in steps {
            if step.get("select").is_some() {
                if !chunk.is_empty() {
                    crate::server::run_sequence(self, &Value::Array(std::mem::take(&mut chunk)), source).await?;
                }
                self.select(&step, source).await?;
            } else {
                chunk.push(step);
            }
        }
        if !chunk.is_empty() {
            crate::server::run_sequence(self, &Value::Array(chunk), source).await?;
        }
        let expect = r["expect"].as_str();
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let w = self.where_().await?;
            let screens = Self::screens_of(&w);
            let ok = expect.is_none_or(|e| screens.iter().any(|s| s == e));
            if ok || Instant::now() > deadline {
                let msg = format!("navigate {route}: {} (screens: {})", if ok { "arrived" } else { "NOT verified" },
                    if screens.is_empty() { "unknown".into() } else { screens.join(", ") });
                if ok { self.logs.add("bench", msg) } else { self.logs.error("bench", msg) }
                return Ok(json!({"route": route, "arrived": ok, "screens": screens, "text": w["text"], "note": r["note"]}));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bench() -> std::sync::Arc<Bench> {
        Bench::new(crate::Config::from_raw(None, json!({"input": {"backend": "none"}, "video": {"backend": "none"}})))
    }
    fn lines(text: &[&str]) -> Vec<Line> {
        text.iter().map(|t| serde_json::from_value(json!({"text": t, "box": [0.0, 0.0, 0.1, 0.1]})).unwrap()).collect()
    }
    /// Two readings of one unchanged picture: only the icons were read differently.
    #[test]
    fn icons_read_as_letters_are_no_change() {
        assert_eq!(words(&lines(&["eee ES ee ee eee", "Controllers"])), words(&lines(&["Eee ES ee ee eee", "Controllers"])));
        assert_ne!(words(&lines(&["Controllers"])), words(&lines(&["System Settings"])));
    }
    /// Read one after the other from a real Switch 2's resting HOME menu (2026-12-24): only the icons differ.
    #[test]
    fn a_row_of_icons_is_no_change() {
        let online: Vec<String> = ["(Qj) 3d Omagh & Oo", "Bed omogi & oO", "Sued Omega & oO", "SPudd Omega & oO", "Spd did om@ogh & Oo", "jog dd OoOm@ogh & oO", "Budd om ogi & oO"]
            .iter().map(|icons| words(&lines(&[icons, "Nintendo Switch Online", "Mm OK"]))).collect();
        assert!(online.windows(2).all(|w| same(&w[0], &w[1])));
        let chat = words(&lines(&["2 CAE PM HR O", "GameChat", "Mm OK"]));
        assert!(same(&chat, &words(&lines(&["SOI CME PH RO", "GameChat", "Mm OK"]))));
        assert!(online.iter().all(|o| !same(o, &chat)), "the next item is a change");
        assert!(same("", "") && !same("", &chat));
    }
    /// What tesseract really read on a Switch 2 with hbmenu 3.6.1 (2026-12-23), mistakes included.
    #[tokio::test]
    async fn knows_hbmenu_from_netloader() {
        let b = bench();
        *b.target().unwrap().profile.lock().unwrap() = serde_json::from_str(BUILTIN_PROFILES[0].1).unwrap();
        let list = lines(&["hbmenu v3.", "SF 84% BF 42°C", "ounce-hbloader", "% OunceShell", "@upnstar", "Orheme Menu", "@)NetLoader", "®)Back", "@aunch", "sdmc:/switch"]);
        assert_eq!(b.classify(&list), ["hbmenu"]);
        let waiting = lines(&["hbmenu v3.", "12:43:04", "84% BF 41°C", "ounce-hbloader", "NetLoader", "Waiting for nxlink to connect...", "IP Addr: 192.168.86.251, Port: 28280", "sdmc:/switch"]);
        assert_eq!(b.classify(&waiting), ["netloader"]);
        // a file being received: neither, so nothing is pressed
        assert!(b.classify(&lines(&["hbmenu v3.", "ounce-hbloader", "NetLoader", "Transferring...", "sdmc:/switch"])).is_empty());
    }
    #[test]
    fn routes_name_screens_that_exist() {
        for (name, text) in BUILTIN_PROFILES {
            let p: Value = serde_json::from_str(text).unwrap();
            for (route, r) in p["routes"].as_object().unwrap() {
                for s in [&r["expect"], &r["from"]].into_iter().filter_map(|v| v.as_str()) { assert!(p["screens"].get(s).is_some(), "{name}: {route}: {s}"); }
            }
        }
    }
}
