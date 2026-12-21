//! Time in which NS2Bench itself didn't run: the computer slept, or the system stopped the
//! program for a while (macOS does that to an app whose window is hidden). The clocks went on
//! meanwhile, so everything timed looks long overdue at once: no picture for an hour, a Bridge
//! that didn't answer, a capture that sends nothing. None of that happened.

use std::future::Future;
use std::time::{Duration, Instant};

/// Loops here look every few seconds at most: this much more between two looks is a pause.
const PAUSED: Duration = Duration::from_secs(10);

/// Notices a pause in a loop that looks every few seconds.
pub struct Pace(Instant);

impl Default for Pace { fn default() -> Self { Pace(Instant::now()) } }

impl Pace {
    /// Called once a round: true when far more time passed since the last one than a round takes.
    pub fn paused(&mut self) -> bool { self.paused_at(Instant::now()) }
    fn paused_at(&mut self, now: Instant) -> bool {
        now.duration_since(std::mem::replace(&mut self.0, now)) > PAUSED
    }
}

/// Like `tokio::time::timeout`, but only time in which NS2Bench ran counts: waited in short
/// slices, each worth no more than its own length however long the clock says it took.
pub async fn timeout<F: Future>(limit: Duration, f: F) -> Option<F::Output> {
    const SLICE: Duration = Duration::from_secs(1);
    let mut f = std::pin::pin!(f);
    let mut left = limit;
    loop {
        let slice = left.min(SLICE);
        if let Ok(v) = tokio::time::timeout(slice, &mut f).await { return Some(v); }
        left -= slice;
        if left.is_zero() { return None; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_gap_between_two_looks_is_a_pause_once() {
        let t = Instant::now();
        let mut p = Pace(t);
        assert!(!p.paused_at(t + Duration::from_secs(2)));
        assert!(!p.paused_at(t + Duration::from_secs(9)), "a slow round isn't");
        assert!(p.paused_at(t + Duration::from_secs(3600)));
        assert!(!p.paused_at(t + Duration::from_secs(3602)));
    }

    #[tokio::test]
    async fn time_the_program_was_stopped_is_not_waited_time() {
        assert_eq!(timeout(Duration::from_secs(5), async { 7 }).await, Some(7));
        assert!(timeout(Duration::from_millis(30), std::future::pending::<()>()).await.is_none());
        // stopped for 1.6 s (nothing runs, the clock goes on), then the answer comes 0.2 s later:
        // over the 1.5 s limit by the clock, well within it by the time actually waited
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let waiting = tokio::spawn(timeout(Duration::from_millis(1500), rx));
        tokio::time::sleep(Duration::from_millis(20)).await;
        std::thread::sleep(Duration::from_millis(1600));
        tokio::time::sleep(Duration::from_millis(200)).await;
        tx.send(()).unwrap();
        assert_eq!(waiting.await.unwrap(), Some(Ok(())));
    }
}
