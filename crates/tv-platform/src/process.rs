//! Finding and starting programs.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Keep a console tool (curl, yt-dlp) from flashing a console window over the
/// full-screen app. Only Windows does that.
pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

#[cfg(unix)]
fn runnable(p: PathBuf) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(&p)
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .then_some(p)
}

/// The file itself when it is an `.exe`, else the same name with `.exe`.
#[cfg(windows)]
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

/// Find an executable on `PATH` (or check an absolute/relative path).
pub fn find_executable(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.contains(std::path::is_separator) || Path::new(name).is_absolute() {
        return runnable(PathBuf::from(name));
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| runnable(dir.join(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_system_shell() {
        let shell = if cfg!(windows) { "cmd" } else { "sh" };
        let found = find_executable(shell).unwrap();
        assert!(found.is_file());
        // The full path it gave is found again.
        assert!(find_executable(found.to_str().unwrap()).is_some());
        assert!(find_executable("no-such-binary-tv").is_none());
        assert!(find_executable("").is_none());
    }
}
