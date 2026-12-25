//! Keeps the pictures on the disk from growing without an end.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// All pictures of YouTube and Jellyfin together.
const LIMIT: u64 = 500 * 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_secs(6 * 3600);
/// A picture in use is marked at most this often.
const MARK_EVERY: Duration = Duration::from_secs(24 * 3600);

/// Delete the pictures that were not shown for the longest time, when there
/// are too many. In the background, once the start is over, and then now and
/// again: the app can run for months.
pub fn keep_small() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(10));
        let folders = [
            cattube_core::env::cache_dir().join("images"),
            catfyn_core::env::cache_dir().join("images"),
        ];
        drop_pngs(&folders[1]);
        loop {
            let (count, bytes) = trim(&folders, LIMIT);
            if count > 0 {
                tv_platform::log!("deleted {count} old pictures, {} MB", bytes / 1024 / 1024);
            }
            std::thread::sleep(LOOK_EVERY);
        }
    });
}

/// The picture at `path`, if it is in the cache. This counts as showing it.
pub fn cached(path: &Path) -> bool {
    let Ok(about) = std::fs::metadata(path) else {
        return false;
    };
    let old = about
        .modified()
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > MARK_EVERY));
    if old && let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
    about.is_file()
}

/// Up to 1.2.0 the pictures of Jellyfin were large PNG files. Nothing asks for
/// them any more, so they would only fill the disk.
fn drop_pngs(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "png") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Delete the oldest files until the rest fits into `limit` bytes. Returns
/// how many files and bytes went.
fn trim(folders: &[PathBuf], limit: u64) -> (usize, u64) {
    let mut files: Vec<_> = folders
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let about = entry.metadata().ok().filter(|m| m.is_file())?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    let mut gone = (0, 0);
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
            gone = (gone.0 + 1, gone.1 + size);
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_old_png_files_of_jellyfin_go() {
        let dir = std::env::temp_dir().join(format!("tv-pngs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["old.png", "new.jpg"] {
            std::fs::write(dir.join(name), [0; 10]).unwrap();
        }
        drop_pngs(&dir);
        assert!(!dir.join("old.png").exists() && dir.join("new.jpg").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_pictures_unused_for_longest_go_first() {
        let dir = std::env::temp_dir().join(format!("tv-cache-{}", std::process::id()));
        let folders = [dir.join("a"), dir.join("b"), dir.join("missing")];
        let day = Duration::from_secs(24 * 3600);
        let make = |file: &Path, days: u32| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, [0; 100]).unwrap();
            let file = std::fs::File::options().write(true).open(file).unwrap();
            file.set_modified(SystemTime::now() - day * days).unwrap();
        };
        let (old, older, oldest) = (
            folders[0].join("old"),
            folders[1].join("older"),
            folders[0].join("oldest"),
        );
        make(&old, 3);
        make(&older, 5);
        make(&oldest, 9);
        assert_eq!(trim(&folders, 300), (0, 0));
        // Shown again, so it is the newest now.
        assert!(cached(&oldest));
        assert_eq!(trim(&folders, 250), (1, 100));
        assert!(!cached(&older) && old.is_file() && oldest.is_file());
        assert_eq!(trim(&folders, 100), (1, 100));
        assert!(!old.exists() && oldest.is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
