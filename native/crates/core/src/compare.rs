//! Two results of a test side by side: before and after an update, a new build, another console.
//! Which steps turned out differently, and which of the saved pictures look different.

use crate::picture;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

/// "07-settings.jpg" -> "settings": what a picture is of, without its place in the list. A check that
/// passed and the same one that failed are both the picture of that step.
fn subject(file: &str) -> String {
    let stem = file.strip_suffix(".jpg").unwrap_or(file);
    let what = match stem.split_once('-') { Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest, _ => stem };
    let step = what.strip_prefix("check-").or(what.strip_prefix("failed-step-")).filter(|n| n.bytes().all(|b| b.is_ascii_digit()));
    step.map_or_else(|| what.to_string(), |n| format!("step {n}"))
}

fn pictures(r: &Value) -> Vec<(String, String)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    r["screenshots"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .filter(|f| f.ends_with(".jpg") && !f.contains("-expected") && !f.contains(['/', '\\']))
        .map(|f| {
            let s = subject(f);
            let n = seen.entry(s.clone()).and_modify(|n| *n += 1).or_insert(1);
            (if *n == 1 { s } else { format!("{s} ({n})") }, f.to_string())
        }).collect()
}

/// Reads and decodes the pictures: not for an async worker.
pub fn compare(a: (&Path, &Value), b: (&Path, &Value)) -> Value {
    let (pa, pb) = (pictures(a.1), pictures(b.1));
    let look = |dir: &Path, f: &str| std::fs::read(dir.join(f)).ok().and_then(|j| picture::small(&j).ok());
    let mut shots = vec![];
    for (name, fa) in &pa {
        let Some((_, fb)) = pb.iter().find(|p| p.0 == *name) else { shots.push(json!({"name": name, "a": fa})); continue };
        let diff = match (look(a.0, fa), look(b.0, fb)) { (Some(x), Some(y)) => Some(picture::difference(&x, &y, None)), _ => None };
        shots.push(json!({"name": name, "a": fa, "b": fb, "difference": diff, "changed": diff.is_none_or(|d| d > picture::TOLERANCE)}));
    }
    shots.extend(pb.iter().filter(|p| !pa.iter().any(|q| q.0 == p.0)).map(|(name, f)| json!({"name": name, "b": f})));
    let steps = |r: &Value| r["steps"].as_array().cloned().unwrap_or_default();
    let (sa, sb) = (steps(a.1), steps(b.1));
    let what = |s: Option<&Value>| s.map(|s| json!({"ok": s["ok"], "detail": s["detail"]}));
    let changed: Vec<Value> = (0..sa.len().max(sb.len())).filter_map(|i| {
        let (x, y) = (sa.get(i), sb.get(i));
        let ok = |s: Option<&Value>| s.map(|s| s["ok"] == true);
        (ok(x) != ok(y)).then(|| json!({"n": i + 1, "step": x.or(y).map(|s| s["step"].clone()), "a": what(x), "b": what(y)}))
    }).take(200).collect();
    let head = |r: &Value| json!({"name": r["name"], "at": r["at"], "passed": r["passed"], "duration_s": r["duration_s"], "steps": r["steps"].as_array().map(Vec::len)});
    let same = changed.is_empty() && a.1["passed"] == b.1["passed"] && shots.iter().all(|s| s["changed"] == false);
    json!({"a": head(a.1), "b": head(b.1), "same": same, "same_test": a.1["name"] == b.1["name"], "pictures": shots, "steps": changed})
}

/// The comparison as text, for agents and the command line.
pub fn lines(c: &Value) -> String {
    let mut out = vec![if c["same"] == true { "no difference".to_string() } else { "different".to_string() }];
    for (k, name) in [("a", "before"), ("b", "after")] {
        out.push(format!("{name}: {} {} ({}, {} s)", if c[k]["passed"] == true { "PASS" } else { "FAIL" }, c[k]["name"].as_str().unwrap_or(""), c[k]["at"].as_str().unwrap_or(""), c[k]["duration_s"]));
    }
    let said = |s: &Value| if s.is_null() { "not run".to_string() } else { format!("{} {}", if s["ok"] == true { "ok" } else { "FAIL" }, s["detail"].as_str().unwrap_or("")) };
    for s in c["steps"].as_array().into_iter().flatten() { out.push(format!("step {}. {}: before {}; after {}", s["n"], s["step"], said(&s["a"]), said(&s["b"]))); }
    for p in c["pictures"].as_array().into_iter().flatten() {
        out.push(match (p["a"].is_null(), p["b"].is_null()) {
            (false, false) => format!("picture {}: {} (difference {}, up to {} is the same)", p["name"].as_str().unwrap_or(""), if p["changed"] == true { "CHANGED" } else { "same" }, p["difference"], picture::TOLERANCE),
            (false, true) => format!("picture {}: only before", p["name"].as_str().unwrap_or("")),
            _ => format!("picture {}: only after", p["name"].as_str().unwrap_or("")),
        });
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::tests::screen;
    #[test]
    fn finds_what_changed() {
        let root = std::env::temp_dir().join(format!("ns2bench-compare-{}", std::process::id()));
        let (da, db) = (root.join("a"), root.join("b"));
        for d in [&da, &db] { std::fs::create_dir_all(d).unwrap(); }
        let pic = |x| screen(640, 360, [40, 40, 40], (x, 0.3), [0, 120, 220]);
        std::fs::write(da.join("01-check-1.jpg"), pic(0.2)).unwrap();
        std::fs::write(da.join("02-end.jpg"), pic(0.2)).unwrap();
        std::fs::write(db.join("01-check-1.jpg"), pic(0.2)).unwrap();
        std::fs::write(db.join("03-end.jpg"), pic(0.7)).unwrap();
        std::fs::write(da.join("03-check-2.jpg"), pic(0.2)).unwrap();
        std::fs::write(db.join("02-failed-step-2.jpg"), pic(0.7)).unwrap();
        let run = |shots: Value, ok: bool| json!({"name": "t", "passed": ok, "duration_s": 1.0, "screenshots": shots, "steps": [{"step": {"press": ["A"]}, "ok": true, "detail": "ok"}, {"step": {"expect_text": "x"}, "ok": ok, "detail": "…"}]});
        let (ra, rb) = (run(json!(["01-check-1.jpg", "02-end.jpg", "03-check-2.jpg", "04-menu.jpg"]), true), run(json!(["01-check-1.jpg", "02-failed-step-2.jpg", "03-end.jpg"]), false));
        let c = compare((&da, &ra), (&db, &rb));
        let same = compare((&da, &ra), (&da, &ra));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(same["steps"].as_array().unwrap().is_empty(), "{same}");
        assert_eq!(c["same"], false);
        assert_eq!(c["steps"].as_array().unwrap().len(), 1);
        let shot = |n: &str| c["pictures"].as_array().unwrap().iter().find(|p| p["name"] == n).unwrap().clone();
        assert_eq!((shot("step 1")["changed"].clone(), shot("end")["changed"].clone()), (json!(false), json!(true)), "{c}");
        assert_eq!(shot("step 2")["changed"], true, "passed before, failed now: {c}");
        assert!(shot("menu")["b"].is_null());
        assert!(lines(&c).contains("picture end: CHANGED"), "{}", lines(&c));
    }
}
