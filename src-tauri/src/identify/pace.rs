//! How auto mode paces itself. Every request counts against the user's AudD quota, so auto mode
//! waits between tries and gives up after a while instead of listening forever. Pure.

use std::time::Duration;

/// Requests one auto run may make before it stops by itself.
pub const AUTO_MAX_TRIES: u32 = 20;
/// After a match: the song is playing for a while yet, so wait before listening again.
const AFTER_MATCH: Duration = Duration::from_secs(90);
/// After no match: the song may just have changed.
const AFTER_MISS: Duration = Duration::from_secs(30);
/// After silence or a network problem: nothing was sent (or it failed), so try again soon.
const AFTER_QUIET: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Matched,
    NoMatch,
    /// Nothing audible; nothing was sent.
    Silent,
    /// Network trouble.
    Failed,
    /// Needs the user (no token, token refused, quota used up): trying again can't help.
    Blocked,
}

/// How long auto mode waits before its next try, or None when it should stop.
/// `tries` is how many requests this run has made so far.
pub fn next_wait(outcome: Outcome, tries: u32) -> Option<Duration> {
    if outcome == Outcome::Blocked || tries >= AUTO_MAX_TRIES {
        return None;
    }
    Some(match outcome {
        Outcome::Matched => AFTER_MATCH,
        Outcome::NoMatch => AFTER_MISS,
        Outcome::Silent | Outcome::Failed => AFTER_QUIET,
        Outcome::Blocked => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_after_a_match_than_after_a_miss() {
        let m = next_wait(Outcome::Matched, 1).unwrap();
        let n = next_wait(Outcome::NoMatch, 1).unwrap();
        let s = next_wait(Outcome::Silent, 1).unwrap();
        assert!(m > n && n > s);
    }

    #[test]
    fn stops_when_blocked_or_after_the_try_limit() {
        assert_eq!(next_wait(Outcome::Blocked, 0), None);
        assert!(next_wait(Outcome::NoMatch, AUTO_MAX_TRIES - 1).is_some());
        assert_eq!(next_wait(Outcome::NoMatch, AUTO_MAX_TRIES), None);
        assert_eq!(next_wait(Outcome::Matched, AUTO_MAX_TRIES + 5), None);
    }
}
