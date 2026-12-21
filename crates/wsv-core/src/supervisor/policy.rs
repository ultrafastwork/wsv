//! When the supervisor restarts a service it keeps: right away the first
//! time, then after 2, 4, 8 and 16 s while it keeps failing; after
//! [`MAX_RESTARTS`] restarts within [`WINDOW`] it gives up until someone
//! starts the service again. Pure (time comes in), so it is tested here.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const MAX_RESTARTS: usize = 5;
pub const WINDOW: Duration = Duration::from_secs(10 * 60);
/// The wait before restart number `n + 1` within the window.
const DELAYS: [Duration; MAX_RESTARTS] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
];

/// One service as the supervisor keeps it.
#[derive(Debug, Default, Clone)]
pub struct Keeper {
    /// Someone started it (or it ran when the supervisor started): keep it up.
    pub wanted: bool,
    /// Restarts within the last [`WINDOW`].
    restarts: VecDeque<Instant>,
    /// Since when it is seen down (while wanted).
    down_since: Option<Instant>,
    /// Too many restarts: left alone until it is wanted again.
    pub gave_up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Up, not wanted, held, or given up on.
    Idle,
    /// Down, and restarting it is off: it is no longer kept.
    Dropped,
    /// Down; the next restart comes after the backoff.
    Wait,
    /// Restart it now: attempt `n` (1-based) within the window.
    Restart(usize),
    /// Down again after too many restarts: it is no longer restarted.
    GiveUp,
}

impl Keeper {
    /// A client started it (`true`) or stopped it: the history starts over.
    pub fn want(&mut self, on: bool) {
        *self = Self {
            wanted: on,
            ..Self::default()
        };
    }

    /// Restarts within the window as of `now`.
    pub fn recent_restarts(&self, now: Instant) -> usize {
        self.restarts
            .iter()
            .filter(|t| now.duration_since(**t) < WINDOW)
            .count()
    }

    /// Something else (a client's start or install) has the service: what
    /// is seen meanwhile isn't a crash.
    pub fn pause(&mut self) {
        self.down_since = None;
    }

    /// What to do, seeing it `up` (or not) at `now`. `restart`: the
    /// setting; off, a service that goes down is only reported.
    pub fn observe(&mut self, now: Instant, up: bool, restart: bool) -> Step {
        while self
            .restarts
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            self.restarts.pop_front();
        }
        if !self.wanted || self.gave_up {
            return Step::Idle;
        }
        if up {
            self.down_since = None;
            return Step::Idle;
        }
        if !restart {
            self.want(false);
            return Step::Dropped;
        }
        if self.restarts.len() >= MAX_RESTARTS {
            self.gave_up = true;
            self.down_since = None;
            return Step::GiveUp;
        }
        let since = *self.down_since.get_or_insert(now);
        if now.duration_since(since) < DELAYS[self.restarts.len()] {
            return Step::Wait;
        }
        self.restarts.push_back(now);
        // A start that fails leaves it down: the next wait counts from here.
        self.down_since = None;
        Step::Restart(self.restarts.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, secs: u64) -> Instant {
        t0 + Duration::from_secs(secs)
    }

    #[test]
    fn restarts_with_backoff_then_gives_up() {
        let t0 = Instant::now();
        let mut k = Keeper::default();
        assert_eq!(k.observe(t0, false, true), Step::Idle, "not wanted");
        k.want(true);
        assert_eq!(k.observe(t0, true, true), Step::Idle);
        // Crashes: at once, then 2, 4, 8, 16 s after each failed restart.
        assert_eq!(k.observe(at(t0, 1), false, true), Step::Restart(1));
        assert_eq!(k.observe(at(t0, 2), false, true), Step::Wait);
        assert_eq!(k.observe(at(t0, 4), false, true), Step::Restart(2));
        assert_eq!(k.observe(at(t0, 6), false, true), Step::Wait);
        assert_eq!(k.observe(at(t0, 10), false, true), Step::Restart(3));
        assert_eq!(k.observe(at(t0, 20), false, true), Step::Wait);
        assert_eq!(k.observe(at(t0, 30), false, true), Step::Restart(4));
        assert_eq!(k.observe(at(t0, 60), false, true), Step::Wait);
        assert_eq!(k.observe(at(t0, 70), false, true), Step::Wait);
        assert_eq!(k.observe(at(t0, 76), false, true), Step::Restart(5));
        assert_eq!(k.observe(at(t0, 100), false, true), Step::GiveUp);
        assert!(k.gave_up);
        assert_eq!(k.observe(at(t0, 200), false, true), Step::Idle);
        // Started again by hand: kept again, from scratch.
        k.want(true);
        assert_eq!(k.observe(at(t0, 201), false, true), Step::Restart(1));
    }

    #[test]
    fn restarts_expire_after_the_window() {
        let t0 = Instant::now();
        let mut k = Keeper::default();
        k.want(true);
        assert_eq!(k.observe(t0, false, true), Step::Restart(1));
        assert_eq!(k.observe(at(t0, 1), true, true), Step::Idle);
        assert_eq!(k.recent_restarts(at(t0, 1)), 1);
        // A crash much later is a first crash again: no wait.
        let later = at(t0, WINDOW.as_secs() + 5);
        assert_eq!(k.observe(later, false, true), Step::Restart(1));
        assert_eq!(k.recent_restarts(later), 1);
    }

    #[test]
    fn up_resets_the_wait_and_off_drops_it() {
        let t0 = Instant::now();
        let mut k = Keeper::default();
        k.want(true);
        assert_eq!(k.observe(t0, false, true), Step::Restart(1));
        assert_eq!(k.observe(at(t0, 1), false, true), Step::Wait);
        k.pause();
        // Seen down again after the pause: the 2 s count from now.
        assert_eq!(k.observe(at(t0, 2), false, true), Step::Wait);
        assert_eq!(k.observe(at(t0, 4), false, true), Step::Restart(2));

        let mut k = Keeper::default();
        k.want(true);
        assert_eq!(k.observe(t0, false, false), Step::Dropped);
        assert!(!k.wanted);
        assert_eq!(k.observe(at(t0, 5), false, false), Step::Idle);
    }
}
