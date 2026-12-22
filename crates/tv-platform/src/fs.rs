//! Files only their owner may read (sign-ins, pairings, request headers).
//!
//! Linux: mode 0600. Windows: a new file inherits its folder's access list,
//! and the user profile, where all of [`crate::dirs`] points, is closed to
//! other users. The text itself is not encrypted on either system.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Create `path` for its owner only. Fails when it already exists.
pub fn create_private(path: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// Write a private file in one step through `tmp` (in the same folder): a
/// reader never sees half a file.
pub fn write_private(path: &Path, tmp: &Path, text: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(tmp);
    // Closed before the rename: Windows refuses to move an open file.
    create_private(tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, path)
}

/// Make an existing file private. Nothing to do on Windows (see above).
pub fn make_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(path)
            && m.permissions().mode() & 0o077 != 0
        {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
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
