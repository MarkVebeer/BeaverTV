//! What to do when a video gets stuck: load it again with new addresses, then
//! in a lower quality, and give up only after that.

use std::time::{Duration, Instant};

/// Playing this much further (seconds) proves that the last step worked.
const PROGRESS: f64 = 30.0;
/// Steps at one place before giving up.
const TRIES: u32 = 4;
/// Pauses for data within `RECENT` before the quality goes down.
const PAUSES: usize = 4;
const RECENT: Duration = Duration::from_secs(120);
/// One pause this long is as bad.
const LONG_PAUSE: Duration = Duration::from_secs(20);
/// After a start or a jump, waiting for data is normal.
const WARM_UP: Duration = Duration::from_secs(8);
/// How long a jump may take. mpv does not count a jump that hangs as waiting
/// for data.
const SEEK_STALL: Duration = Duration::from_secs(8);

/// Heights to step down through. Below the last one it looks bad on a TV.
const LADDER: [u32; 5] = [2160, 1440, 1080, 720, 480];

/// The quality below `height`.
pub fn lower(height: u32) -> Option<u32> {
    LADDER.into_iter().find(|h| *h < height)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Remedy {
    /// The same again, with new addresses.
    Again,
    Lower(u32),
    GiveUp,
}

#[derive(Debug, Default)]
pub struct Rescue {
    tries: u32,
    at: Option<f64>,
}

impl Rescue {
    /// It got stuck at `pos` while playing at `height`.
    pub fn next(&mut self, pos: f64, height: u32) -> Remedy {
        if self.at.is_none_or(|at| (pos - at).abs() >= PROGRESS) {
            self.tries = 0;
        }
        self.at = Some(pos);
        self.tries += 1;
        match self.tries {
            1 => Remedy::Again,
            n if n > TRIES => Remedy::GiveUp,
            _ => lower(height).map_or(Remedy::Again, Remedy::Lower),
        }
    }
}

/// Notices a connection that is too slow for the quality.
#[derive(Debug, Default)]
pub struct Slowness {
    pauses: Vec<Instant>,
    /// Waiting for data since.
    waiting: Option<Instant>,
    /// The last start or jump.
    moved: Option<Instant>,
}

impl Slowness {
    /// The video starts or jumps.
    pub fn moved(&mut self, now: Instant) {
        self.moved = Some(now);
        self.waiting = None;
    }

    /// One look at the player. True when the quality should go down.
    pub fn look(&mut self, waiting: bool, now: Instant) -> bool {
        let since = |at: Instant| now.duration_since(at);
        if !waiting {
            self.waiting = None;
            return false;
        }
        if self.waiting.is_none() {
            self.waiting = Some(now);
            if self.moved.is_none_or(|at| since(at) > WARM_UP) {
                self.pauses.push(now);
            }
        }
        self.pauses.retain(|at| since(*at) < RECENT);
        let slow =
            self.pauses.len() >= PAUSES || self.waiting.is_some_and(|at| since(at) >= LONG_PAUSE);
        if slow {
            *self = Self::default();
        }
        slow
    }
}

/// Watches for jumps that never arrive.
#[derive(Debug, Default)]
pub struct SeekWatch {
    /// Jumping since, to this place.
    since: Option<(Instant, f64)>,
}

impl SeekWatch {
    /// One look at the player; `target` is where the jump goes. True when it
    /// hangs.
    pub fn look(&mut self, seeking: bool, target: f64, now: Instant) -> bool {
        if !seeking {
            self.since = None;
            return false;
        }
        match self.since {
            // Another press moves the target: the wait starts again.
            Some((since, to)) if (to - target).abs() < 0.01 => {
                let hangs = now.duration_since(since) >= SEEK_STALL;
                if hangs {
                    self.since = None;
                }
                hangs
            }
            _ => {
                self.since = Some((now, target));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_goes_down_before_giving_up() {
        let mut r = Rescue::default();
        assert_eq!(r.next(100.0, 2160), Remedy::Again);
        assert_eq!(r.next(101.0, 2160), Remedy::Lower(1440));
        assert_eq!(r.next(102.0, 1440), Remedy::Lower(1080));
        assert_eq!(r.next(103.0, 1080), Remedy::Lower(720));
        assert_eq!(r.next(104.0, 720), Remedy::GiveUp);
        // Further on it has all its tries again.
        assert_eq!(r.next(200.0, 480), Remedy::Again);
        assert_eq!(r.next(200.0, 480), Remedy::Again, "nothing lower");
        assert_eq!(lower(1080), Some(720));
        assert_eq!(lower(360), None);
    }

    #[test]
    fn repeated_pauses_mean_slow() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut w = Slowness::default();
        w.moved(at(0));
        // Right after the start it does not count.
        assert!(!w.look(true, at(1)));
        assert!(!w.look(false, at(2)));
        for s in [20, 40, 60] {
            assert!(!w.look(true, at(s)));
            assert!(!w.look(true, at(s + 1)), "still the same pause");
            assert!(!w.look(false, at(s + 2)));
        }
        assert!(w.look(true, at(80)));
        assert!(!w.look(false, at(81)));
        // Far apart they are no pattern, one long pause is.
        assert!(!w.look(true, at(300)));
        assert!(!w.look(true, at(319)));
        assert!(w.look(true, at(320)));
    }

    #[test]
    fn a_hanging_jump_is_noticed() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut w = SeekWatch::default();
        assert!(!w.look(true, 300.0, at(0)));
        // Pressing on moves the target and restarts the wait.
        assert!(!w.look(true, 310.0, at(7)));
        assert!(!w.look(true, 310.0, at(14)));
        assert!(w.look(true, 310.0, at(15)));
        // The reloaded video has its own time.
        assert!(!w.look(true, 310.0, at(20)));
        assert!(!w.look(false, 311.0, at(27)));
        assert!(!w.look(true, 310.0, at(28)));
    }
}
