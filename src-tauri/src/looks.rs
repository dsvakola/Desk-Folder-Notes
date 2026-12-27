//! When to look at Explorer again.
//!
//! Windows says that something happened to an Explorer window, not what. A new window is
//! announced before Explorer can be asked which folder it shows, and a window that goes to
//! another folder may name the old one for a moment. So every event starts a series of looks,
//! close together at first, which ends once the window in front has said where it is.

use std::time::{Duration, Instant};

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Pauses before the looks of one series: about six seconds in all.
const PAUSES: [Duration; 15] = [
    ms(15),
    ms(35),
    ms(50),
    ms(75),
    ms(100),
    ms(125),
    ms(150),
    ms(200),
    ms(250),
    ms(300),
    ms(400),
    ms(500),
    ms(750),
    ms(1250),
    ms(1750),
];
/// Every series has at least this many looks (one second), as the first may come too early.
const AT_LEAST: usize = 8;
/// Two looks are never closer together than this, however many events arrive.
const APART: Duration = ms(40);
/// Looks after the program starts, while Windows may still be opening Explorer windows.
const START_PAUSE: Duration = ms(4000);
const START_LOOKS: u8 = 15;

/// Decides when the next look is due.
#[derive(Debug, Default)]
pub struct Looks {
    /// Looks made in the running series.
    made: usize,
    /// Next look of the running series.
    series: Option<Instant>,
    /// Next look after the program's start. Kept apart: it must never delay an event.
    start: Option<Instant>,
    start_left: u8,
    last: Option<Instant>,
}

impl Looks {
    /// The program has just started: look now, and now and then for the first minute.
    pub fn begin(now: Instant) -> Self {
        Self {
            series: Some(now),
            start: Some(now + START_PAUSE),
            start_left: START_LOOKS,
            ..Self::default()
        }
    }

    /// Something happened to an Explorer window: look very soon, then a few times more.
    pub fn event(&mut self, now: Instant) {
        self.made = 0;
        let mut at = now + PAUSES[0];
        if let Some(last) = self.last {
            at = at.max(last + APART);
        }
        self.series = Some(self.series.map_or(at, |s| s.min(at)));
    }

    /// A look was made. `known` tells whether the Explorer window in front (if there is one)
    /// has said which folder it shows.
    pub fn looked(&mut self, now: Instant, known: bool) {
        self.last = Some(now);
        if self.start.is_some_and(|t| t <= now) {
            self.start_left = self.start_left.saturating_sub(1);
            self.start = (self.start_left > 0).then(|| now + START_PAUSE);
        }
        if self.series.is_some_and(|t| t <= now) {
            self.made += 1;
            let more = !known || self.made < AT_LEAST;
            self.series = PAUSES
                .get(self.made)
                .filter(|_| more)
                .map(|p| now + (*p).max(APART));
        }
    }

    /// When the next look is due.
    pub fn next(&self) -> Option<Instant> {
        match (self.series, self.start) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// True for the first look of a series.
    pub fn is_first(&self) -> bool {
        self.made == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the looks until they end or `until`, and returns when they were made (ms).
    fn run(l: &mut Looks, t0: Instant, until: u64, known_from: u64) -> Vec<u64> {
        let mut at = Vec::new();
        while let Some(t) = l.next() {
            let off = t.saturating_duration_since(t0).as_millis() as u64;
            if off > until {
                break;
            }
            at.push(off);
            l.looked(t, off >= known_from);
        }
        at
    }

    #[test]
    fn an_event_is_looked_at_once_even_just_after_the_start() {
        let t0 = Instant::now();
        let mut l = Looks::begin(t0);
        run(&mut l, t0, 1500, 0);
        // The series is over; only the slow looks after the start are left.
        let left = l.next().unwrap() - t0;
        assert!(left > ms(2000));
        let now = t0 + ms(1600);
        l.event(now);
        assert!(l.next().unwrap() - now <= ms(20));
    }

    #[test]
    fn a_window_that_is_not_ready_is_asked_again_quickly() {
        let t0 = Instant::now();
        let mut l = Looks::default();
        l.event(t0);
        // Explorer names the folder 700 ms after the window appears.
        let at = run(&mut l, t0, 60_000, 700);
        let found = at.iter().find(|t| **t >= 700).unwrap();
        assert!(found - 700 <= 250, "found at {found}");
        // No gap in the first second is longer than a quarter of a second.
        for w in at.windows(2).take_while(|w| w[1] <= 1000) {
            assert!(w[1] - w[0] <= 250);
        }
    }

    #[test]
    fn the_looks_end() {
        let t0 = Instant::now();
        let mut l = Looks::default();
        assert_eq!(l.next(), None);
        l.event(t0);
        let known = run(&mut l, t0, 60_000, 0);
        assert_eq!(known.len(), AT_LEAST);
        assert!(*known.last().unwrap() <= 1200);
        // This PC and the like never name a folder: that series ends as well.
        l.event(t0 + ms(10_000));
        let never = run(&mut l, t0, 60_000, u64::MAX);
        assert_eq!(never.len(), PAUSES.len());
        assert_eq!(l.next(), None);
    }

    #[test]
    fn a_burst_of_events_neither_postpones_nor_floods() {
        let t0 = Instant::now();
        let mut l = Looks::default();
        let mut looks = 0;
        // An event every 2 ms for a second.
        for i in 0..500u64 {
            let now = t0 + ms(i * 2);
            if l.next().is_some_and(|t| t <= now) {
                l.looked(now, true);
                looks += 1;
            }
            l.event(now);
        }
        assert!((20..=26).contains(&looks), "{looks} looks in a second");
    }

    #[test]
    fn the_first_minute_is_watched() {
        let t0 = Instant::now();
        let mut l = Looks::begin(t0);
        let at = run(&mut l, t0, 600_000, 0);
        assert!(*at.last().unwrap() >= 55_000 && *at.last().unwrap() <= 65_000);
        assert_eq!(l.next(), None);
    }

    #[test]
    fn the_first_look_of_a_series_is_told_apart() {
        let t0 = Instant::now();
        let mut l = Looks::default();
        l.event(t0);
        assert!(l.is_first());
        l.looked(t0 + ms(15), true);
        assert!(!l.is_first());
        l.event(t0 + ms(30));
        assert!(l.is_first());
    }
}
