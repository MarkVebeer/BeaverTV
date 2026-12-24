//! Files only their owner may read (sign-ins, pairings, request headers).
//!
//! A new file inherits its folder's access list, and the user profile, where
//! all of [`crate::dirs`] points, is closed to other users. The text itself is
//! not encrypted: [`crate::secret`] does that for what stays on the disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};

/// Create `path`. Fails when it already exists, so nobody can put a file with
/// a looser access list there first.
pub fn create_private(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Write a private file in one step through `tmp` (in the same folder): a
/// reader never sees half a file, and the old one stays when the disk is full
/// or the power goes.
pub fn write_private(path: &Path, tmp: &Path, text: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(tmp);
    let written = create_private(tmp).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        // Else the new name can be on the disk before the text is.
        file.sync_all()
    });
    // The file is closed by now: Windows refuses to move an open one.
    let result = written.and_then(|()| patiently(|| std::fs::rename(tmp, path)));
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

/// Write a file with settings the same way, and make its folder.
pub fn write_settings(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    write_private(path, &path.with_extension("tmp"), text)
}

/// Do something with a file again when it is refused: a virus scanner may
/// have a new file open for a moment.
pub(crate) fn patiently<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    const TRIES: u32 = 5;
    for _ in 1..TRIES {
        match work() {
            Err(e) if is_busy(&e) => std::thread::sleep(Duration::from_millis(20)),
            result => return result,
        }
    }
    work()
}

fn is_busy(e: &io::Error) -> bool {
    [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION]
        .map(|code| Some(code as i32))
        .contains(&e.raw_os_error())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn private_file_replaces_the_old_one() {
        let dir = std::env::temp_dir().join(format!("tv-private-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (p, tmp) = (dir.join("a.conf"), dir.join("a.tmp"));
        std::fs::write(&tmp, "left over from a crash").unwrap();
        write_private(&p, &tmp, "one").unwrap();
        write_private(&p, &tmp, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "two");
        assert!(!tmp.exists());
        assert!(create_private(&p).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_make_their_folder_and_survive_a_write_that_fails() {
        let dir = std::env::temp_dir().join(format!("tv-settings-{}", std::process::id()));
        let file = dir.join("new").join("a.conf");
        write_settings(&file, "one").unwrap();
        // Someone has the file open and shares it with nobody.
        let open = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert!(write_settings(&file, "two").is_err());
        drop(open);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
        assert_eq!(std::fs::read_dir(dir.join("new")).unwrap().count(), 1);
        write_settings(&file, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
