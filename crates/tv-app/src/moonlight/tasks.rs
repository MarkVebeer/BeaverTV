//! What Moonlight does for us without a stream: pairing with a PC and closing
//! the game on it.
//!
//! Moonlight opens a small window for both. It stays off the screen, and this
//! app shows what happens instead.

use super::hosts;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tv_platform::windows;

const LOOK_EVERY: Duration = Duration::from_millis(10);
/// Moonlight needs this long to find a PC that is on, at the very most.
const START: Duration = Duration::from_secs(35);
/// How long to wait for the user to enter the code.
const ENTER: Duration = Duration::from_secs(300);
/// Failures come right after the last request of a pairing, if at all.
const SETTLE: Duration = Duration::from_millis(1500);
const CLOSE: Duration = Duration::from_secs(20);

/// Moonlight with its window off the screen. It ends with this value.
struct Hidden {
    child: Child,
    app: isize,
}

impl Hidden {
    fn start(mut command: Command, app: isize) -> std::io::Result<Self> {
        let child = command.stdin(Stdio::null()).stdout(Stdio::null()).spawn()?;
        Ok(Self { child, app })
    }

    /// Keep the window away and our own in front. Call it all the time.
    fn hide(&self) {
        let mut moved = false;
        for window in windows::of_process(self.child.id()) {
            moved |= window.move_away();
        }
        if moved || windows::front_process() == self.child.id() {
            windows::bring_to_front(self.app);
        }
    }

    /// Whether it ended by itself, and well. `None` while it runs.
    fn ended(&mut self) -> Option<bool> {
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => Some(status.success()),
            Err(_) => Some(false),
        }
    }

    /// End it as its close button does, so that it saves its settings.
    fn close(&mut self) {
        let start = Instant::now();
        while self.ended().is_none() && start.elapsed() < Duration::from_secs(8) {
            for window in windows::of_process(self.child.id()) {
                window.close();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if self.ended().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// What a line of Moonlight's log means for the pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The PC waits for the code.
    Waiting,
    /// The last request is on its way.
    Last,
    Failed(&'static str),
}

const AGAIN: &str = "Pairing failed. Please try again.";

fn step(line: &str) -> Option<Step> {
    let has = |text: &str| line.contains(text);
    if has("Pairing with server generation") {
        Some(Step::Waiting)
    } else if has("Incorrect PIN") {
        Some(Step::Failed("That code was wrong. Please try again."))
    } else if has("already pairing") {
        Some(Step::Failed("The PC is still busy with another pairing."))
    } else if has("Executing request") && has("phrase=pairchallenge") {
        Some(Step::Last)
    } else if has("Failed pairing")
        || has("Failed to parse plaincert")
        || has("Invalid challengeresponse")
        || has("Invalid pairingsecret")
        || has("MITM detected")
        || ((has("request failed") || has("Request failed")) && has("pair"))
        || (has("Aborting timed out request") && has("/pair?"))
    {
        Some(Step::Failed(AGAIN))
    } else {
        None
    }
}

/// Pair with a PC (its id or its address). The user enters `pin` on that PC
/// meanwhile. `stop` ends the wait. `None` when it was stopped.
pub fn pair(
    program: &Path,
    app: isize,
    pc: &str,
    pin: &str,
    stop: &AtomicBool,
) -> Option<Result<(), String>> {
    let _alone = hosts::one_at_a_time();
    let mut command = Command::new(program);
    command
        .args(["pair", pc, "--pin", pin])
        .stderr(Stdio::piped());
    let mut moonlight = match Hidden::start(command, app) {
        Ok(moonlight) => moonlight,
        Err(e) => return Some(Err(format!("Moonlight did not start ({e})"))),
    };
    let steps = read_steps(&mut moonlight.child);
    let start = Instant::now();
    let mut waiting = false;
    let mut last: Option<Instant> = None;
    loop {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        moonlight.hide();
        while let Ok(step) = steps.try_recv() {
            match step {
                Step::Waiting => waiting = true,
                Step::Last => last = Some(Instant::now()),
                Step::Failed(why) => return Some(Err(why.into())),
            }
        }
        if last.is_some_and(|at| at.elapsed() > SETTLE) {
            moonlight.close();
            return Some(Ok(()));
        }
        if moonlight.ended().is_some() {
            return Some(Err(AGAIN.into()));
        }
        if !waiting && start.elapsed() > START {
            return Some(Err("The PC does not answer".into()));
        }
        if start.elapsed() > ENTER {
            return Some(Err("The code was not entered in time".into()));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Read the log to its end, or Moonlight would wait for us.
fn read_steps(child: &mut Child) -> Receiver<Step> {
    let (send, steps) = channel();
    if let Some(log) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut log = BufReader::new(log);
            let mut line = Vec::new();
            while log.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                if let Some(step) = step(&String::from_utf8_lossy(&line)) {
                    let _ = send.send(step);
                }
                line.clear();
            }
        });
    }
    steps
}

/// Close the game that runs on a PC.
pub fn close_game(program: &Path, app: isize, uuid: &str) -> bool {
    let _alone = hosts::one_at_a_time();
    let mut command = Command::new(program);
    command.args(["quit", uuid]).stderr(Stdio::null());
    let Ok(mut moonlight) = Hidden::start(command, app) else {
        return false;
    };
    let start = Instant::now();
    while start.elapsed() < CLOSE {
        if let Some(ok) = moonlight.ended() {
            return ok;
        }
        moonlight.hide();
        std::thread::sleep(LOOK_EVERY);
    }
    false
}

/// A new code of four digits.
pub fn pin() -> String {
    let mut random = [0u8; 4];
    // Without a random number the code is only easier to guess.
    let _ = tv_platform::system::fill_random(&mut random);
    format!("{:04}", u32::from_le_bytes(random) % 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_pairing_in_the_log() {
        // In the words of Moonlight 6.2.0.
        let log = [
            (
                "00:00:01 - Qt Info: Pairing with server generation: 7",
                Some(Step::Waiting),
            ),
            (
                "Qt Info: Executing request: \"http://pc:47989/pair?uniqueid=0&devicename=roth&updateState=1&phrase=getservercert\"",
                None,
            ),
            (
                "Qt Critical: Incorrect PIN",
                Some(Step::Failed("That code was wrong. Please try again.")),
            ),
            (
                "Qt Critical: Failed pairing at stage #3",
                Some(Step::Failed(AGAIN)),
            ),
            (
                "Qt Warning: \"pair\" request failed with error: QNetworkReply::ConnectionRefusedError",
                Some(Step::Failed(AGAIN)),
            ),
            (
                "Qt Warning: \"serverinfo\" request failed with error: QNetworkReply::TimeoutError",
                None,
            ),
            (
                "Qt Info: Executing request: \"https://pc:47984/pair?uniqueid=0&devicename=roth&updateState=1&phrase=pairchallenge\"",
                Some(Step::Last),
            ),
        ];
        for (line, want) in log {
            assert_eq!(step(line), want, "{line}");
        }
    }

    #[test]
    fn a_code_has_four_digits() {
        for _ in 0..50 {
            let pin = pin();
            assert!(pin.len() == 4 && pin.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
