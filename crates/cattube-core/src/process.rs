//! Running external system tools safely.
//!
//! * No shell is involved: arguments are passed as a list, so nothing in them
//!   can be read as shell syntax.
//! * The input is closed, so no tool can wait for a key.
//! * Every command has a timeout, also when something that it started stays.

use crate::error::{Error, Result};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

/// How long a command may take when nothing else is said.
const QUICK: Duration = Duration::from_secs(4);
/// How long the output may stay open after the command has ended. A program
/// that it started can hold it.
const REST: Duration = Duration::from_secs(2);

/// A fully specified external command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
    pub timeout: Duration,
}

impl Cmd {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            timeout: QUICK,
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Run it to its end, or stop it when its time is over.
    pub fn run(&self) -> Result<Output> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        tv_platform::process::hide_console(&mut command);
        let mut child = command.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::msg(format!("{} is not installed", self.program))
            } else {
                Error::msg(format!("could not start {}: {e}", self.program))
            }
        })?;
        // Read while it runs, or a full pipe would hold it up.
        let stdout = child.stdout.take().map(read);
        let stderr = child.stderr.take().map(read);
        let start = Instant::now();
        let (code, timed_out) = loop {
            match child.try_wait()? {
                Some(status) => break (status.code(), false),
                None if start.elapsed() >= self.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break (None, true);
                }
                None => thread::sleep(Duration::from_millis(10)),
            }
        };
        let text = |from: Option<Receiver<Vec<u8>>>| {
            let bytes = from.and_then(|f| f.recv_timeout(REST).ok());
            String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned()
        };
        Ok(Output {
            code,
            stdout: text(stdout),
            stderr: text(stderr),
            timed_out,
        })
    }
}

fn read(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (to, all) = channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        let _ = to.send(bytes);
    });
    all
}

/// Result of running a [`Cmd`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    /// `None` when it was stopped.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// Why it failed, for the log.
    pub fn failure_reason(&self) -> String {
        let said = self.stderr.trim();
        match self.code {
            _ if self.timed_out => format!("timed out {said}"),
            Some(code) => format!("exit code {code}: {said}"),
            None => format!("ended early: {said}"),
        }
    }
}

pub use tv_platform::process::find_executable;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_a_readable_error() {
        let error = Cmd::new("definitely-not-a-real-tool-xyz")
            .run()
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "definitely-not-a-real-tool-xyz is not installed"
        );
    }

    #[test]
    fn commands_run_and_time_out() {
        let cmd = |line: &str| Cmd::new("cmd").args(["/c", line]);
        let out = cmd("echo hi& exit 3").run().unwrap();
        assert_eq!((out.stdout.trim(), out.code), ("hi", Some(3)));
        // `pause` waits for a key; its input is closed, so it ends at once.
        let start = Instant::now();
        cmd("pause").run().unwrap();
        assert!(start.elapsed() < Duration::from_secs(3));
        // What the command started goes on and holds the output.
        let start = Instant::now();
        let hung = cmd("ping -n 20 127.0.0.1").timeout(Duration::from_millis(200));
        assert!(hung.run().unwrap().timed_out);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
