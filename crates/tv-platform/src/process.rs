//! Finding and starting programs.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Keep a console tool (curl, yt-dlp) from flashing a console window over the
/// full-screen app.
pub fn hide_console(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stray_quote_on_path_does_not_hide_later_folders() {
        let dirs = split_dirs(r#"C:\A;"C:\B b";C:\GitHub CLI";;relative;D:\mpv"#);
        let want = [r"C:\A", r"C:\B b", r"C:\GitHub CLI", r"D:\mpv"];
        assert_eq!(dirs, want.map(PathBuf::from));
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
