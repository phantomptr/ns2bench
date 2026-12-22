//! Remembers what agents did on the console (in memory only), so that the person can turn a run
//! that worked into a test: the same steps again, without the agent.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// After this long with no agent, the next one starts a new run.
const APART: Duration = Duration::from_secs(600);
const MOST: usize = 2000;

#[derive(Default)]
pub struct AgentRun { steps: Vec<(Instant, Value)> }

impl AgentRun {
    pub fn add(&mut self, step: Value) { self.add_at(Instant::now(), step) }

    fn add_at(&mut self, now: Instant, step: Value) {
        if self.steps.last().is_some_and(|(t, _)| now.duration_since(*t) > APART) { self.steps.clear(); }
        if self.steps.len() < MOST { self.steps.push((now, step)); }
    }
    pub fn len(&self) -> usize { self.steps.len() }
    pub fn is_empty(&self) -> bool { self.steps.is_empty() }
    pub fn clear(&mut self) { self.steps.clear(); }

    /// The steps of a test. An agent thinks for seconds between two presses: replayed, the test waits
    /// for the picture to come to rest instead.
    pub fn steps(&self) -> Vec<Value> {
        let took = |s: &Value| Duration::from_millis(s["hold_ms"].as_u64().unwrap_or(0) + s["wait_ms"].as_u64().unwrap_or(0));
        let mut out: Vec<Value> = vec![];
        for (i, (t, s)) in self.steps.iter().enumerate() {
            let gap = if i == 0 { Duration::ZERO } else { t.duration_since(self.steps[i - 1].0).saturating_sub(took(s)) };
            if gap > Duration::from_millis(600) { out.push(json!({"wait_screen": "stable", "timeout_ms": 5000})); }
            else if gap > Duration::from_millis(30) {
                if let Some(p) = out.last_mut().filter(|p| p.get("wait_ms").is_none()) { p["wait_ms"] = (gap.as_millis() as u64).into(); }
            }
            out.push(s.clone());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_run_becomes_a_test() {
        let (mut r, t) = (AgentRun::default(), Instant::now());
        let s = |x: u64| t + Duration::from_millis(x);
        r.add_at(s(0), json!({"press": ["X"]}));
        // a new run ten minutes later
        r.add_at(s(700_000), json!({"press": ["A"], "hold_ms": 100}));
        r.add_at(s(700_300), json!({"press": ["B"], "hold_ms": 100}));
        r.add_at(s(712_000), json!({"select": "Themes", "then": "A"}));
        assert_eq!(r.steps(), vec![json!({"press": ["A"], "hold_ms": 100, "wait_ms": 200}), json!({"press": ["B"], "hold_ms": 100}),
            json!({"wait_screen": "stable", "timeout_ms": 5000}), json!({"select": "Themes", "then": "A"})]);
        crate::server::check_steps(&r.steps(), crate::testrun::ACTIONS).unwrap();
    }
}
