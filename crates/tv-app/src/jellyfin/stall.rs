//! Notices that the server went away while a video plays.
//!
//! mpv tries again for a few seconds. After that a file simply ends where the
//! data ended, and a converted video waits for good.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// How long a video waits for data before the server is asked whether it is
/// there. The same again after every answer.
const ASK_AFTER: Duration = Duration::from_secs(10);
/// A server that needs longer than this for the next part will not make it.
const GIVE_UP: Duration = Duration::from_secs(60);
/// The length in a file is not exact, and here only the credits are missed.
const END: f64 = 30.0;

/// The video ended at `position`, which is long before its end.
pub fn cut_off(position: f64, duration: Option<f64>) -> bool {
    duration.is_some_and(|d| position < d - END)
}

#[derive(Default)]
pub struct Stall {
    since: Option<Instant>,
    asked: Option<(Instant, Receiver<bool>)>,
}

impl Stall {
    /// Call often. `waiting`: the video stands still for want of data. A
    /// little of it can still come, so only the time counts. `ask` finds out
    /// in the background whether the server is there. True when it is not, or
    /// does not give enough.
    pub fn look(
        &mut self,
        waiting: bool,
        now: Instant,
        ask: impl FnOnce() -> Receiver<bool>,
    ) -> bool {
        if !waiting {
            *self = Self::default();
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) >= GIVE_UP {
            return true;
        }
        match &self.asked {
            Some((at, answer)) => match answer.try_recv() {
                Ok(here) => return !here,
                Err(TryRecvError::Disconnected) if now.duration_since(*at) >= ASK_AFTER => {
                    self.asked = Some((now, ask()));
                }
                Err(_) => {}
            },
            None if now.duration_since(since) >= ASK_AFTER => self.asked = Some((now, ask())),
            None => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_video_that_ends_too_soon_was_cut_off() {
        assert!(cut_off(56.0, Some(600.0)));
        assert!(!cut_off(580.0, Some(600.0)));
        assert!(!cut_off(56.0, None) && !cut_off(1.0, Some(20.0)));
    }

    #[test]
    fn the_server_is_asked_before_giving_up() {
        let start = Instant::now();
        let mut stall = Stall::default();
        let mut asked = 0;
        let mut look = |stall: &mut Stall, secs: u64, waiting, here: bool| {
            stall.look(waiting, start + Duration::from_secs(secs), || {
                asked += 1;
                let (send, answer) = channel();
                send.send(here).unwrap();
                answer
            })
        };
        assert!(!look(&mut stall, 0, true, false));
        assert!(!look(&mut stall, 9, true, false));
        // It went on for a moment, so it starts over.
        assert!(!look(&mut stall, 10, false, false));
        assert!(!look(&mut stall, 11, true, false));
        assert!(!look(&mut stall, 20, true, false));
        assert!(!look(&mut stall, 21, true, false));
        assert!(look(&mut stall, 22, true, false));
        // It is there, so it gets more time, but not for ever.
        let mut stall = Stall::default();
        for secs in 0..60 {
            assert!(!look(&mut stall, secs, true, true), "{secs}");
        }
        assert!(look(&mut stall, 60, true, true));
        assert!(!look(&mut stall, 61, false, true));
        assert!((3..9).contains(&asked), "{asked}");
    }
}
