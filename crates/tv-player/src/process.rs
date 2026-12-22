//! Finding, starting and stopping the mpv process.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MPV: &str = if cfg!(windows) { "mpv.exe" } else { "mpv" };

/// The bundled mpv (`mpv/` next to our program), else one on the PATH.
pub fn find_mpv() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("mpv").join(MPV)));
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(MPV));
    beside.into_iter().chain(on_path).find(|p| p.is_file())
}

pub struct Process {
    child: Child,
    #[cfg(windows)]
    _job: Option<job::Job>,
}

impl Process {
    pub fn start(program: &Path, args: &[String]) -> io::Result<Self> {
        let child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            #[cfg(windows)]
            _job: job::Job::holding(&child).ok(),
            child,
        })
    }

    /// Why the process is gone, or `None` while it runs.
    pub fn exit_status(&mut self) -> Option<std::process::ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Lets the next window mpv opens come to the front. Windows refuses that
    /// to a background process, and an mpv that has been idle is one.
    pub fn allow_foreground(&self) {
        #[cfg(windows)]
        // SAFETY: no pointers involved. A refusal is harmless.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(self.child.id());
        }
    }

    /// Waits for mpv to quit by itself, then ends it.
    pub fn finish(&mut self, grace: Duration) {
        let deadline = Instant::now() + grace;
        while self.exit_status().is_none() {
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(windows)]
mod job {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;
    use std::ptr::null;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// Ends mpv when our process ends for any reason, a crash included. An
    /// idle mpv has no window, so nobody would notice it staying behind.
    pub struct Job(#[allow(dead_code)] OwnedHandle);

    impl Job {
        pub fn holding(child: &Child) -> io::Result<Self> {
            // SAFETY: the job handle is checked and owned here; `info` matches
            // the information class and the size given.
            unsafe {
                let handle = CreateJobObjectW(null(), null());
                if handle.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = OwnedHandle::from_raw_handle(handle);
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of_val(&info) as u32,
                ) == 0
                    || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(Self(job))
            }
        }
    }
}
