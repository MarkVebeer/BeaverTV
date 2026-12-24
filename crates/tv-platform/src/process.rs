//! Finding, starting and ending programs.

use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

/// Long enough for Windows to end a program, unless a driver holds it.
const KILL: Duration = Duration::from_secs(2);

/// A program that we started. It never outlives this value, nor the app, also
/// when the app crashes: many have no window, so nobody would notice one that
/// stays behind.
pub struct Held {
    pub child: Child,
    _job: Option<job::Job>,
}

impl Held {
    pub fn start(command: &mut Command) -> io::Result<Self> {
        let child = command.spawn()?;
        let job = job::Job::holding(&child);
        if let Err(e) = &job {
            crate::log!("a program may outlive the app: {e}");
        }
        Ok(Self {
            child,
            _job: job.ok(),
        })
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// How it ended, `None` while it runs.
    pub fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Wait for it to end by itself, then end it.
    pub fn finish(&mut self, grace: Duration) {
        if !self.wait(grace) {
            let _ = self.child.kill();
            self.wait(KILL);
        }
    }

    /// False when it still runs after `limit`.
    fn wait(&mut self, limit: Duration) -> bool {
        let start = Instant::now();
        while matches!(self.ended(), Ok(None)) {
            if start.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.finish(Duration::ZERO);
    }
}

/// What a program prints, like [`Command::output`]. It has to end within
/// `limit`.
pub fn output(command: &mut Command, limit: Duration) -> io::Result<Output> {
    fn read(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut text);
            }
            text
        })
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut program = Held::start(command)?;
    let stdout = read(program.child.stdout.take());
    let stderr = read(program.child.stderr.take());
    if !program.wait(limit) {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let status = program.child.wait()?;
    // Ends what the program itself has started, which may hold the pipes.
    drop(program);
    Ok(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// Keep a console tool (curl, yt-dlp) from flashing a console window over the
/// full-screen app.
pub fn hide_console(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

/// Wait until another process has ended, but not longer than `limit`.
pub fn wait_for(process: u32, limit: Duration) {
    // SAFETY: the handle is checked, used here only, and closed.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if !handle.is_null() {
            WaitForSingleObject(handle, limit.as_millis() as u32);
            CloseHandle(handle);
        }
    }
}

/// The file itself when it is an `.exe`, else the same name with `.exe`.
fn runnable(p: PathBuf) -> Option<PathBuf> {
    let is_exe = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let p = if is_exe {
        p
    } else {
        let mut name = p.into_os_string();
        name.push(".exe");
        PathBuf::from(name)
    };
    p.is_file().then_some(p)
}

/// The folders on `PATH`. A stray quote in one entry must not hide the rest, as
/// it does with `std::env::split_paths`: real PCs have such entries, and
/// Windows itself copes with them.
pub fn path_dirs() -> Vec<PathBuf> {
    split_dirs(
        &std::env::var_os("PATH")
            .unwrap_or_default()
            .to_string_lossy(),
    )
}

fn split_dirs(path: &str) -> Vec<PathBuf> {
    path.split(';')
        .map(|dir| PathBuf::from(dir.replace('"', "").trim()))
        .filter(|dir| dir.is_absolute())
        .collect()
}

/// Find an executable on `PATH` (or check an absolute/relative path).
pub fn find_executable(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.contains(std::path::is_separator) || Path::new(name).is_absolute() {
        return runnable(PathBuf::from(name));
    }
    path_dirs()
        .into_iter()
        .find_map(|dir| runnable(dir.join(name)))
}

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

    /// Ends the program when ours ends for any reason, a crash included.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stray_quote_on_path_does_not_hide_later_folders() {
        let dirs = split_dirs(r#"C:\A;"C:\B b";C:\GitHub CLI";;relative;D:\mpv"#);
        let want = [r"C:\A", r"C:\B b", r"C:\GitHub CLI", r"D:\mpv"];
        assert_eq!(dirs, want.map(PathBuf::from));
    }

    fn cmd(line: &str) -> Command {
        let mut command = Command::new("cmd");
        command.args(["/c", line]);
        command
    }

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let done = output(&mut cmd("echo hello"), Duration::from_secs(20)).unwrap();
        assert!(done.status.success());
        assert_eq!(done.stdout.trim_ascii(), b"hello");
        let start = Instant::now();
        let hangs = output(&mut cmd("ping -n 30 127.0.0.1"), Duration::from_millis(300));
        assert_eq!(hangs.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_held_program_ends_with_its_value() {
        let mut command = cmd("ping -n 30 127.0.0.1");
        let mut held = Held::start(command.stdout(Stdio::null())).unwrap();
        assert!(held.ended().unwrap().is_none());
        assert!(held._job.is_some());
        let start = Instant::now();
        wait_for(held.id(), Duration::from_millis(100));
        assert!(start.elapsed() >= Duration::from_millis(90));
        held.finish(Duration::ZERO);
        wait_for(held.id(), Duration::from_secs(20));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(held.ended().unwrap().is_some());
    }

    #[test]
    fn finds_the_system_shell() {
        let found = find_executable("cmd").unwrap();
        assert!(found.is_file());
        // The full path it gave is found again.
        assert!(find_executable(found.to_str().unwrap()).is_some());
        assert!(find_executable("no-such-binary-tv").is_none());
        assert!(find_executable("").is_none());
    }
}
