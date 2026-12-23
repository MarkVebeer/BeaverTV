//! Finding, starting and stopping the mpv process.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tv_platform::process::Held;

const MPV: &str = "mpv.exe";

/// The bundled mpv (`mpv/` next to our program), else one on the PATH.
pub fn find_mpv() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("mpv").join(MPV)));
    let on_path = tv_platform::process::path_dirs()
        .into_iter()
        .map(|dir| dir.join(MPV));
    beside.into_iter().chain(on_path).find(|p| p.is_file())
}

pub struct Process(Held);

impl Process {
    pub fn start(program: &Path, args: &[String]) -> io::Result<Self> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Held::start(&mut command).map(Self)
    }

    /// Why the process is gone, or `None` while it runs.
    pub fn exit_status(&mut self) -> Option<std::process::ExitStatus> {
        self.0.ended().ok().flatten()
    }

    /// Lets the next window mpv opens come to the front. Windows refuses that
    /// to a background process, and an mpv that has been idle is one.
    pub fn allow_foreground(&self) {
        tv_platform::windows::allow_front(self.0.id());
    }

    /// Waits for mpv to quit by itself, then ends it.
    pub fn finish(&mut self, grace: Duration) {
        self.0.finish(grace);
    }
}
