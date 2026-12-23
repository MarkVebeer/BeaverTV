//! The real logos of the services, built in. Where they come from and their
//! licenses are in `assets/logos/README.md`.

use crate::canvas::Canvas;
use crate::images::shrink;
use egui::{Color32, ColorImage, Id, TextureHandle, TextureOptions};

/// Side of the square PNGs, and the width of the logo inside. The clear rim
/// keeps the edges smooth.
const SIDE: u32 = 512;
const LOGO: f32 = 480.0;
/// The smallest texture.
const MIN_SIDE: u32 = 32;

fn png(name: &str) -> &'static [u8] {
    match name {
        "youtube" => include_bytes!("../assets/logos/youtube.png"),
        "jellyfin" => include_bytes!("../assets/logos/jellyfin.png"),
        _ => include_bytes!("../assets/logos/moonlight.png"),
    }
}

/// The logo at `side` pixels. The pixels are averaged with their opacity
/// already in them, so the edges do not turn dark.
fn load(name: &str, side: u32) -> Option<ColorImage> {
    let full = image::load_from_memory(png(name)).ok()?.into_rgba8();
    let (w, h) = full.dimensions();
    let full = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &full);
    let (w, h, px) = shrink(w, h, full.as_raw().to_vec(), side);
    let size = [w as usize, h as usize];
    Some(ColorImage::from_rgba_premultiplied(size, &px))
}

/// The texture side for a logo drawn `pixels` wide with its rim: halves of
/// the PNG, never smaller than what is drawn. egui has no mipmaps on wgpu.
fn texture_side(pixels: f32) -> u32 {
    (pixels.ceil() as u32)
        .next_power_of_two()
        .clamp(MIN_SIDE, SIDE)
}

/// The logo `size` design units wide, centred on (cx, cy). Only the opacity
/// of `color` counts.
pub fn draw(c: &Canvas, name: &str, cx: f32, cy: f32, size: f32, color: Color32) {
    let full = size * SIDE as f32 / LOGO;
    let rect = c.r(cx - full / 2.0, cy - full / 2.0, full, full);
    let side = texture_side(rect.width() * c.ctx.pixels_per_point());
    let id = Id::new(("logo", name, side));
    let texture = c.ctx.data(|d| d.get_temp::<TextureHandle>(id));
    let Some(texture) = texture.or_else(|| {
        let image = load(name, side)?;
        let texture = c.ctx.load_texture(name, image, TextureOptions::LINEAR);
        c.ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
        Some(texture)
    }) else {
        return;
    };
    c.image(rect, texture.id(), Color32::from_white_alpha(color.a()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_logo_loads_at_every_size() {
        for name in ["youtube", "jellyfin", "moonlight"] {
            for side in [32, 64, 128, 256, 512] {
                let image = load(name, side).unwrap();
                assert_eq!(image.size, [side as usize; 2], "{name}");
                assert_eq!(image.pixels[0], Color32::TRANSPARENT, "{name}");
            }
        }
    }

    #[test]
    fn textures_are_not_smaller_than_the_drawing() {
        let sides = [10.0, 32.0, 33.0, 300.0, 900.0].map(texture_side);
        assert_eq!(sides, [32, 32, 64, 512, 512]);
    }
}
