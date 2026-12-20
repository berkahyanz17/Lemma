//! What the lyrics and cover workers do next.
//!
//! The track on screen comes first, and only the newest one matters. A lookup for it that failed
//! because of the network is retried with growing pauses while it is still playing. Background
//! "warm" lookups (the next few tracks in VLC's playlist) only run when nothing else is waiting,
//! and not too fast. Pure, so it is unit-tested without threads or a clock.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::lyrics::lrc::Query;

/// Pauses before successive retries of a failed lookup for the track on screen.
pub const RETRY_DELAYS: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(20),
    Duration::from_secs(60),
    Duration::from_secs(180),
];

/// Minimum time between two background lookups that went to the network.
pub const WARM_GAP: Duration = Duration::from_millis(1500);

/// How many background lookups may wait at once.
const MAX_WARM: usize = 32;

/// Sent to a worker.
#[derive(Clone, Debug)]
pub enum Msg {
    /// The track on screen: look it up, tell the UI, retry if the network failed.
    Show(Query),
    /// A track that will play soon: look it up so it is stored. Nothing is shown.
    Warm(Query),
}

/// One thing to do.
#[derive(Clone, Debug)]
pub struct Task {
    pub query: Query,
    /// Retries already made for this track (0 for the first attempt).
    pub attempt: usize,
    /// True for the track on screen, false for a background lookup.
    pub show: bool,
}

/// How long the worker may sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Nothing to do until a message arrives.
    Idle,
    /// Work is ready now.
    Now,
    /// Something is due after this long.
    For(Duration),
}

#[derive(Default)]
pub struct Queue {
    show: Option<Query>,
    retry: Option<(Query, usize, Instant)>,
    warm: VecDeque<Query>,
    warm_not_before: Option<Instant>,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, msg: Msg) {
        match msg {
            Msg::Show(q) => {
                // A new track on screen replaces the old one and ends its retries.
                self.retry = None;
                self.warm.retain(|w| w.key != q.key);
                self.show = Some(q);
            }
            Msg::Warm(q) => {
                let known = self.warm.iter().any(|w| w.key == q.key)
                    || self.show.as_ref().is_some_and(|s| s.key == q.key)
                    || self.retry.as_ref().is_some_and(|(r, _, _)| r.key == q.key);
                if !known && self.warm.len() < MAX_WARM {
                    self.warm.push_back(q);
                }
            }
        }
    }

    /// The next task to run now, if any: the track on screen, then a retry that is due, then a
    /// background lookup.
    pub fn next(&mut self, now: Instant) -> Option<Task> {
        if let Some(query) = self.show.take() {
            return Some(Task {
                query,
                attempt: 0,
                show: true,
            });
        }
        if self.retry.as_ref().is_some_and(|(_, _, due)| *due <= now) {
            let (query, attempt, _) = self.retry.take()?;
            return Some(Task {
                query,
                attempt,
                show: true,
            });
        }
        if self.warm_ready(now) {
            let query = self.warm.pop_front()?;
            return Some(Task {
                query,
                attempt: 0,
                show: false,
            });
        }
        None
    }

    fn warm_ready(&self, now: Instant) -> bool {
        !self.warm.is_empty() && self.warm_not_before.map_or(true, |t| t <= now)
    }

    /// The lookup for the track on screen failed: try again later, or give up after the last delay.
    /// `attempt` is the number from the `Task` that failed.
    pub fn retry_later(&mut self, query: Query, attempt: usize, now: Instant) {
        if self.show.is_some() {
            return; // a newer track is already waiting
        }
        if let Some(delay) = RETRY_DELAYS.get(attempt) {
            self.retry = Some((query, attempt + 1, now + *delay));
        }
    }

    /// A background lookup went to the network: wait a little before the next one.
    pub fn pause_warm(&mut self, now: Instant) {
        self.warm_not_before = Some(now + WARM_GAP);
    }

    /// Drop everything that is waiting (the library folder changed, say).
    pub fn clear(&mut self) {
        self.show = None;
        self.retry = None;
        self.warm.clear();
    }

    pub fn wait(&self, now: Instant) -> Wait {
        if self.show.is_some() {
            return Wait::Now;
        }
        let mut due: Option<Instant> = self.retry.as_ref().map(|(_, _, d)| *d);
        if !self.warm.is_empty() {
            let w = self.warm_not_before.unwrap_or(now);
            due = Some(due.map_or(w, |d| d.min(w)));
        }
        match due {
            None => Wait::Idle,
            Some(d) if d <= now => Wait::Now,
            Some(d) => Wait::For(d - now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(key: &str) -> Query {
        Query {
            key: key.into(),
            title: key.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_newest_track_on_screen_wins() {
        let mut s = Queue::new();
        let t = Instant::now();
        s.push(Msg::Show(q("a")));
        s.push(Msg::Show(q("b")));
        let task = s.next(t).unwrap();
        assert_eq!(task.query.key, "b");
        assert!(task.show && task.attempt == 0);
        assert!(s.next(t).is_none());
    }

    #[test]
    fn background_lookups_wait_for_the_track_on_screen_and_are_not_repeated() {
        let mut s = Queue::new();
        let t = Instant::now();
        s.push(Msg::Warm(q("w1")));
        s.push(Msg::Warm(q("w1")));
        s.push(Msg::Warm(q("w2")));
        s.push(Msg::Show(q("now")));
        assert_eq!(s.next(t).unwrap().query.key, "now");
        assert_eq!(s.next(t).unwrap().query.key, "w1");
        assert_eq!(s.next(t).unwrap().query.key, "w2");
        assert!(s.next(t).is_none());
    }

    #[test]
    fn a_track_that_starts_playing_leaves_the_background_list() {
        let mut s = Queue::new();
        let t = Instant::now();
        s.push(Msg::Warm(q("a")));
        s.push(Msg::Warm(q("b")));
        s.push(Msg::Show(q("a")));
        assert_eq!(s.next(t).unwrap().query.key, "a");
        assert_eq!(s.next(t).unwrap().query.key, "b");
        assert!(s.next(t).is_none(), "a was not looked up twice");
        s.push(Msg::Show(q("c")));
        s.push(Msg::Warm(q("c")));
        assert_eq!(s.next(t).unwrap().query.key, "c");
        assert!(
            s.next(t).is_none(),
            "warming the track on screen does nothing"
        );
    }

    #[test]
    fn failures_are_retried_with_growing_pauses_and_then_given_up() {
        let mut s = Queue::new();
        let t0 = Instant::now();
        s.push(Msg::Show(q("a")));
        let mut task = s.next(t0).unwrap();
        let mut now = t0;
        let mut waited = Vec::new();
        loop {
            s.retry_later(task.query.clone(), task.attempt, now);
            match s.wait(now) {
                Wait::For(d) => {
                    waited.push(d.as_secs());
                    now += d;
                }
                Wait::Idle => break,
                Wait::Now => panic!("a retry can't be due immediately"),
            }
            assert!(
                s.next(now - Duration::from_millis(1)).is_none(),
                "not before it is due"
            );
            task = s.next(now).unwrap();
            assert!(task.show);
        }
        assert_eq!(waited, vec![5, 20, 60, 180]);
    }

    #[test]
    fn a_new_track_cancels_the_retry_and_a_late_failure_does_not_revive_it() {
        let mut s = Queue::new();
        let t = Instant::now();
        s.push(Msg::Show(q("a")));
        let task = s.next(t).unwrap();
        s.retry_later(task.query.clone(), 0, t);
        s.push(Msg::Show(q("b")));
        assert_eq!(s.next(t + Duration::from_secs(1)).unwrap().query.key, "b");
        assert!(s.next(t + Duration::from_secs(600)).is_none());

        // a failure reported after the next track was already queued is dropped
        s.push(Msg::Show(q("c")));
        s.retry_later(task.query, 0, t);
        assert_eq!(s.next(t).unwrap().query.key, "c");
        assert!(s.next(t + Duration::from_secs(600)).is_none());
    }

    #[test]
    fn background_network_lookups_are_spaced_out() {
        let mut s = Queue::new();
        let t = Instant::now();
        s.push(Msg::Warm(q("w1")));
        s.push(Msg::Warm(q("w2")));
        assert_eq!(s.wait(t), Wait::Now);
        s.next(t).unwrap();
        s.pause_warm(t);
        assert_eq!(s.wait(t), Wait::For(WARM_GAP));
        assert!(s.next(t).is_none());
        assert_eq!(s.next(t + WARM_GAP).unwrap().query.key, "w2");
        // the track on screen is not held up by the gap
        s.pause_warm(t + WARM_GAP);
        s.push(Msg::Show(q("now")));
        assert_eq!(s.wait(t + WARM_GAP), Wait::Now);
    }

    #[test]
    fn idle_and_clear() {
        let mut s = Queue::new();
        let t = Instant::now();
        assert_eq!(s.wait(t), Wait::Idle);
        s.push(Msg::Warm(q("w")));
        s.push(Msg::Show(q("a")));
        s.clear();
        assert_eq!(s.wait(t), Wait::Idle);
        assert!(s.next(t).is_none());
    }

    #[test]
    fn the_background_list_is_capped() {
        let mut s = Queue::new();
        let t = Instant::now();
        for i in 0..100 {
            s.push(Msg::Warm(q(&format!("w{i}"))));
        }
        let mut n = 0;
        while s.next(t).is_some() {
            n += 1;
        }
        assert_eq!(n, MAX_WARM);
    }
}
