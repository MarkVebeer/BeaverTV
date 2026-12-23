//! Thumbnails and channel pictures, kept in the cache folder.

use super::http::download;
use crate::cache::cached;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// `images/<hash>.<ext>` in the cache folder for a picture address.
fn image_path(cache: &Path, url: &str) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let ext = if url.contains(".webp") {
        "webp"
    } else if url.contains(".png") {
        "png"
    } else {
        "jpg"
    };
    cache.join("images").join(format!("{h:016x}.{ext}"))
}

/// A softened copy of a picture (backdrops): scaled down and blurred.
fn blur_into(src: &Path, out: &Path) -> Option<()> {
    let img = image::load_from_memory(&std::fs::read(src).ok()?).ok()?;
    let small = img.resize(480, 270, image::imageops::FilterType::Triangle);
    let soft = image::imageops::blur(&small.to_rgb8(), 7.0);
    soft.save_with_format(out, image::ImageFormat::Jpeg).ok()
}

/// Download a picture into the cache; returns its path. An address ending
/// in `#blur` gives the blurred copy (the picture behind a focused video).
pub fn fetch_image(cache: &Path, url: &str) -> Option<String> {
    if let Some(base) = url.strip_suffix("#blur") {
        let path = image_path(cache, url);
        if cached(&path) {
            return Some(path.to_string_lossy().into_owned());
        }
        let src = fetch_image(cache, base)?;
        blur_into(Path::new(&src), &path)?;
        return Some(path.to_string_lossy().into_owned());
    }
    if !cattube_core::mpv::is_playable_url(url) {
        return None;
    }
    let path = image_path(cache, url);
    if cached(&path) {
        return Some(path.to_string_lossy().into_owned());
    }
    let _ = std::fs::create_dir_all(path.parent()?);
    // Each download its own partial file: the card and the blurred
    // backdrop can ask for the same picture at once.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let part = path.with_extension(format!("{}-{n}.part", std::process::id()));
    // Windows does not replace a picture that is being read. The other
    // download has it then, which is just as good.
    if download(url, &part) && (std::fs::rename(&part, &path).is_ok() || path.is_file()) {
        let _ = std::fs::remove_file(&part);
        Some(path.to_string_lossy().into_owned())
    } else {
        let _ = std::fs::remove_file(&part);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_address_has_its_own_file() {
        let cache = Path::new("cache");
        let a = image_path(cache, "https://i.ytimg.com/vi/a/hq720.jpg");
        assert_eq!(a, image_path(cache, "https://i.ytimg.com/vi/a/hq720.jpg"));
        assert_ne!(
            a,
            image_path(cache, "https://i.ytimg.com/vi/a/hq720.jpg#blur")
        );
        assert!(a.extension().is_some_and(|e| e == "jpg"));
        let webp = image_path(cache, "https://i.ytimg.com/vi_webp/a/hq720.webp");
        assert!(webp.extension().is_some_and(|e| e == "webp"));
    }

    #[test]
    fn only_web_addresses_are_fetched() {
        assert_eq!(
            fetch_image(Path::new("cache"), "file:///c:/secret.png"),
            None
        );
    }
}
