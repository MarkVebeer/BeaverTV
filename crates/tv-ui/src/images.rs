//! Pictures (posters, backdrops, episode stills) as GPU textures.
//!
//! Decoded lazily on first use and cached for the life of the process. A
//! path that fails to load is remembered as missing so a bad file is not
//! re-read every frame; the caller then draws a placeholder.

use egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Largest side kept in memory. Bigger pictures (backdrops) are scaled down.
const MAX_SIDE: u32 = 1600;
const TEXTURE_BUDGET: usize = 256 * 1024 * 1024;
/// Pictures bigger than this many bytes are decoded on a worker thread, so
/// scrolling through posters never stalls a frame.
const ASYNC_BYTES: u64 = 16 * 1024;
/// Never decode anything larger than this (a broken or hostile file).
const DECODE_LIMIT: u32 = 8192;
/// Pictures decoded at the same time, and how many decoded ones may wait for
/// the next frame.
const AT_ONCE: usize = 4;
const WAITING: usize = 2 * AT_ONCE;

type Decoded = Arc<Mutex<HashMap<String, Option<ColorImage>>>>;

#[derive(Default)]
pub struct Images {
    cache: RefCell<HashMap<String, Option<TextureHandle>>>,
    touched: RefCell<HashMap<String, u64>>,
    clock: Cell<u64>,
    /// Big pictures being decoded right now (shared with the worker threads).
    pending: Arc<Mutex<HashSet<String>>>,
    /// Big pictures decoded by worker threads, waiting to become textures.
    decoded: Decoded,
}

impl Images {
    pub fn new() -> Self {
        Self::default()
    }

    /// Texture for a picture file at up to `MAX_SIDE`. Small files load at
    /// once, big ones on a worker.
    pub fn get(&self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        self.get_inner(ctx, path, MAX_SIDE, false)
    }

    /// Width and height of a picture that [`Images::get`] has loaded.
    pub fn size(&self, path: &str) -> Option<[usize; 2]> {
        self.cache
            .borrow()
            .get(path)
            .and_then(|t| t.as_ref().map(|t| t.size()))
    }

    /// Texture for a poster or a backdrop, decoded on a worker thread. Until
    /// then it is `None`. Full-screen art keeps its 4K pixels, small cards use
    /// a smaller texture of the same file.
    pub fn get_art(
        &self,
        ctx: &egui::Context,
        path: &str,
        max_side: u32,
    ) -> Option<egui::TextureId> {
        self.get_inner(ctx, path, max_side.clamp(1, 3840), true)
    }

    fn touch(&self, key: &str) {
        let tick = self.clock.get().wrapping_add(1);
        self.clock.set(tick);
        self.touched.borrow_mut().insert(key.to_string(), tick);
    }

    fn cache_texture(&self, key: String, tex: Option<TextureHandle>, budget: usize) {
        self.touch(&key);
        let mut cache = self.cache.borrow_mut();
        cache.insert(key.clone(), tex);
        let mut touched = self.touched.borrow_mut();
        let bytes = |entry: &Option<TextureHandle>| {
            entry.as_ref().map_or(0, |t| {
                let [w, h] = t.size();
                w * h * 4
            })
        };
        while cache.values().map(bytes).sum::<usize>() > budget {
            let oldest = cache
                .iter()
                .filter(|(k, v)| **k != key && v.is_some())
                .min_by_key(|(k, _)| touched.get(*k).copied().unwrap_or(0))
                .map(|(k, _)| k.clone());
            let Some(oldest) = oldest else { break };
            cache.remove(&oldest);
            touched.remove(&oldest);
        }
    }

    fn get_inner(
        &self,
        ctx: &egui::Context,
        path: &str,
        max_side: u32,
        force_async: bool,
    ) -> Option<egui::TextureId> {
        let key = if max_side == MAX_SIDE {
            path.to_string()
        } else {
            format!("{path}#texture-{max_side}")
        };
        self.touch(&key);
        if let Some(entry) = self.cache.borrow().get(&key) {
            return entry.as_ref().map(|t| t.id());
        }
        let file = path.to_string();
        // A big file: decode on a worker thread, upload when it is ready.
        let ready = self
            .decoded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        let img = match ready {
            Some(img) => img,
            None if force_async
                || std::fs::metadata(&file).is_ok_and(|m| m.len() > ASYNC_BYTES) =>
            {
                self.decode_later(ctx, &key, file, max_side);
                return None;
            }
            None => load(&file, max_side),
        };
        let tex = img.map(|img| ctx.load_texture(&key, img, TextureOptions::LINEAR));
        let id = tex.as_ref().map(|t| t.id());
        self.cache_texture(key, tex, TEXTURE_BUDGET);
        id
    }

    fn decode_later(&self, ctx: &egui::Context, path: &str, file: String, max_side: u32) {
        {
            let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            if p.len() >= AT_ONCE || !p.insert(path.to_string()) {
                return;
            }
        }
        let (pending, decoded) = (Arc::clone(&self.pending), Arc::clone(&self.decoded));
        let ctx = ctx.clone();
        let path = path.to_string();
        std::thread::spawn(move || {
            // A file that trips the decoder must not keep its place for good.
            let img = std::panic::catch_unwind(|| load(&file, max_side)).unwrap_or(None);
            {
                let mut ready = decoded.lock().unwrap_or_else(|e| e.into_inner());
                if ready.len() >= WAITING
                    && let Some(old) = ready.keys().next().cloned()
                {
                    ready.remove(&old);
                }
                ready.insert(path.clone(), img);
            }
            pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&path);
            ctx.request_repaint();
        });
    }
}

/// Apply dimension limits before allocating the decoded pixel buffer.
pub fn decode(path: &str) -> Option<image::DynamicImage> {
    // By content: a downloaded picture's name does not always tell its format.
    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(DECODE_LIMIT);
    limits.max_image_height = Some(DECODE_LIMIT);
    reader.limits(limits);
    reader.decode().ok()
}

fn load(path: &str, max_side: u32) -> Option<ColorImage> {
    let img = decode(path)?.into_rgba8();
    let (w, h) = img.dimensions();
    let (w, h, px) = shrink(w, h, img.into_raw(), max_side);
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &px,
    ))
}

/// Scale RGBA pixels down by a whole factor (box average) until both
/// sides fit in `max`. Pictures that already fit are returned as they are.
pub fn shrink(w: u32, h: u32, px: Vec<u8>, max: u32) -> (u32, u32, Vec<u8>) {
    let k = w.max(h).div_ceil(max.max(1));
    if k <= 1 {
        return (w, h, px);
    }
    let (nw, nh) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0u64; 4];
            let columns = (w - x * k).min(k);
            let rows = (h - y * k).min(k);
            for dy in 0..rows {
                for dx in 0..columns {
                    let i = (((y * k + dy) * w + x * k + dx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += u64::from(px[i + c]);
                    }
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / u64::from(columns * rows)) as u8;
            }
        }
    }
    (nw, nh, out)
}

#[cfg(test)]
mod tests {
    use super::shrink;

    #[test]
    fn shrink_includes_partial_blocks_on_single_pixel_strips() {
        let px: Vec<_> = [10, 20, 30, 40, 50]
            .into_iter()
            .flat_map(|v| [v; 4])
            .collect();
        let expected = [[15; 4], [35; 4], [50; 4]].concat();
        assert_eq!(shrink(5, 1, px.clone(), 3), (3, 1, expected.clone()));
        assert_eq!(shrink(1, 5, px, 3), (1, 3, expected));
    }

    #[test]
    fn shrink_box_averages_and_keeps_small_pictures() {
        let px = vec![10u8; 4 * 4 * 4];
        assert_eq!(shrink(4, 4, px.clone(), 8), (4, 4, px));
        let mut px = vec![0u8; 4 * 2 * 4];
        // Left 2×2 block white, right block black.
        for y in 0..2 {
            for x in 0..2 {
                let i = (y * 4 + x) * 4;
                px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let (w, h, out) = shrink(4, 2, px, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(&out[0..4], &[255, 255, 255, 255]);
        assert_eq!(&out[4..8], &[0, 0, 0, 0]);
    }
}

#[cfg(test)]
mod artwork_cache_tests {
    use super::*;

    #[test]
    fn texture_cache_evicts_old_images_and_keeps_recently_used_art() {
        let images = Images::new();
        let ctx = egui::Context::default();
        let texture = |name| {
            ctx.load_texture(
                name,
                ColorImage::from_rgba_unmultiplied([2, 2], &[255; 16]),
                TextureOptions::LINEAR,
            )
        };
        images.cache_texture("a".into(), Some(texture("a")), 32);
        images.cache_texture("b".into(), Some(texture("b")), 32);
        images.touch("a");
        images.cache_texture("c".into(), Some(texture("c")), 32);
        let cache = images.cache.borrow();
        assert!(cache.contains_key("a") && cache.contains_key("c"));
        assert!(!cache.contains_key("b"));
    }

    #[test]
    fn full_art_keeps_4k_width_while_cards_use_smaller_textures() {
        let path = std::env::temp_dir().join(format!(
            "{}-4k-{}.png",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        let pixels = vec![150u8; 3840 * 16 * 4];
        image::save_buffer(&path, &pixels, 3840, 16, image::ExtendedColorType::Rgba8).unwrap();
        let full = load(path.to_str().unwrap(), 3840).unwrap();
        let small = load(path.to_str().unwrap(), 1600).unwrap();
        assert_eq!(full.size, [3840, 16]);
        assert!(small.size[0] <= 1600);
        std::fs::remove_file(path).unwrap();
    }
}
