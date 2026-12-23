//! Files only their owner may read (sign-ins, pairings, request headers).
//!
//! A new file inherits its folder's access list, and the user profile, where
//! all of [`crate::dirs`] points, is closed to other users. The text itself is
//! not encrypted: [`crate::secret`] does that for what stays on the disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Create `path`. Fails when it already exists, so nobody can put a file with
/// a looser access list there first.
pub fn create_private(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Write a private file in one step through `tmp` (in the same folder): a
/// reader never sees half a file.
pub fn write_private(path: &Path, tmp: &Path, text: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(tmp);
    // Closed before the rename: Windows refuses to move an open file.
    create_private(tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
