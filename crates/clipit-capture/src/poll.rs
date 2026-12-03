//! How often a clipboard that sends no notice of a change is looked at.
//!
//! macOS tells nobody when the clipboard changes: a program has to ask for
//! its change counter. Asking is cheap but not free, so the pause between
//! two questions grows while nothing happens and falls back to the shortest
//! one as soon as something does: a user who copies several things in a row
//! is followed closely, and a clipboard left alone costs one question a second.

use std::time::Duration;

/// The pause right after a change.
pub(crate) const SHORTEST: Duration = Duration::from_millis(100);

/// The pause after a long time without changes.
pub(crate) const LONGEST: Duration = Duration::from_millis(1000);

/// How many questions without a change are asked at one pause before it grows.
const STEPS_BEFORE_GROWING: u32 = 20;

/// The pause between two looks at the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Backoff {
    pause: Duration,
    quiet: u32,
}

impl Backoff {
    pub(crate) fn new() -> Self {
        Self {
            pause: SHORTEST,
            quiet: 0,
        }
    }

    /// How long to wait before the next look.
    pub(crate) fn pause(self) -> Duration {
        self.pause
    }

    /// The clipboard changed: look often again.
    pub(crate) fn changed(&mut self) {
        *self = Self::new();
    }

    /// Nothing changed since the last look.
    pub(crate) fn unchanged(&mut self) {
        self.quiet += 1;
        if self.quiet >= STEPS_BEFORE_GROWING {
            self.quiet = 0;
            self.pause = (self.pause * 2).min(LONGEST);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pause_grows_while_nothing_happens_and_stops_at_the_longest() {
        let mut backoff = Backoff::new();
        assert_eq!(backoff.pause(), SHORTEST);
        let mut pauses = vec![backoff.pause()];
        for _ in 0..200 {
            backoff.unchanged();
            if pauses.last() != Some(&backoff.pause()) {
                pauses.push(backoff.pause());
            }
        }
        assert_eq!(
            pauses,
            [100, 200, 400, 800, 1000].map(Duration::from_millis)
        );
        backoff.unchanged();
        assert_eq!(backoff.pause(), LONGEST);
    }

    #[test]
    fn a_change_brings_the_shortest_pause_back() {
        let mut backoff = Backoff::new();
        for _ in 0..100 {
            backoff.unchanged();
        }
        assert!(backoff.pause() > SHORTEST);
        backoff.changed();
        assert_eq!(backoff, Backoff::new());
        // The first two seconds after a change are followed closely.
        for _ in 0..STEPS_BEFORE_GROWING - 1 {
            backoff.unchanged();
            assert_eq!(backoff.pause(), SHORTEST);
        }
    }
}
