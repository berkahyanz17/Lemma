//! When to start a download: after the same song has really played for a while. Pure.

pub mod downloadrun;
pub mod kind;
pub mod sha256;
pub mod tags;
pub mod ytdlp;

use std::time::Duration;

/// Playing time on one track before it is worth saving (skipping through a playlist saves nothing).
pub const AFTER: Duration = Duration::from_secs(20);

pub struct Trigger {
    after: Duration,
    key: String,
    played: Duration,
    fired: bool,
}

impl Default for Trigger {
    fn default() -> Self {
        Self::new(AFTER)
    }
}

impl Trigger {
    /// Fires after `after` of playing time on one track.
    pub fn new(after: Duration) -> Self {
        Self {
            after,
            key: String::new(),
            played: Duration::ZERO,
            fired: false,
        }
    }

    /// Call on every poll with the time since the last one. `eligible` says the item is a song
    /// from a streaming service. Returns true once per track, when it has played for `AFTER`.
    pub fn tick(&mut self, key: &str, eligible: bool, playing: bool, dt: Duration) -> bool {
        if self.key != key {
            self.key = key.to_string();
            self.played = Duration::ZERO;
            self.fired = false;
        }
        if !eligible || self.fired || !playing {
            return false;
        }
        self.played += dt;
        if self.played >= self.after {
            self.fired = true;
            return true;
        }
        false
    }

    /// Forget the current track so it can fire again (used when downloads are turned on mid-song).
    pub fn reset(&mut self) {
        self.key.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLL: Duration = Duration::from_millis(400);

    fn run(t: &mut Trigger, key: &str, playing: bool, secs: u64) -> usize {
        (0..secs * 1000 / 400)
            .filter(|_| t.tick(key, true, playing, POLL))
            .count()
    }

    #[test]
    fn fires_once_after_twenty_seconds_of_playing() {
        let mut t = Trigger::default();
        assert_eq!(run(&mut t, "a", true, 19), 0);
        assert_eq!(run(&mut t, "a", true, 5), 1);
        assert_eq!(run(&mut t, "a", true, 60), 0);
    }

    #[test]
    fn skipping_and_pausing_do_not_count() {
        let mut t = Trigger::default();
        assert_eq!(run(&mut t, "a", true, 15), 0);
        assert_eq!(
            run(&mut t, "b", true, 15),
            0,
            "a new track starts from zero"
        );
        assert_eq!(run(&mut t, "b", false, 60), 0, "paused time doesn't count");
        assert_eq!(run(&mut t, "b", true, 6), 1);
    }

    #[test]
    fn not_eligible_never_fires_and_reset_allows_again() {
        let mut t = Trigger::default();
        assert!(!(0..100).any(|_| t.tick("a", false, true, POLL)));
        assert_eq!(run(&mut t, "a", true, 25), 1);
        t.reset();
        assert_eq!(run(&mut t, "a", true, 25), 1);
    }
}
