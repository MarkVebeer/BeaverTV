//! Colours and fonts. The base palette comes from CatTube (MIT, see
//! `LICENSE-CatTube.txt`).

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

pub const BG_TOP: Color32 = Color32::from_rgb(15, 18, 28);
pub const BG_BOTTOM: Color32 = Color32::from_rgb(6, 8, 13);
pub const PANEL: Color32 = Color32::from_rgb(27, 32, 47);
pub const TEXT: Color32 = Color32::from_rgb(245, 246, 250);
pub const TEXT_DIM: Color32 = Color32::from_rgb(164, 168, 182);

const SEMIBOLD: &str = "inter-semibold";

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Blend two opaque colours.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

/// Install fonts and base colours. Call once, before the first frame.
pub fn setup(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, name, bytes) in [
        (
            FontFamily::Proportional,
            "inter-regular",
            &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            FontFamily::Name(SEMIBOLD.into()),
            SEMIBOLD,
            &include_bytes!("../assets/fonts/Inter-SemiBold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut list = vec![name.to_owned()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_BOTTOM;
    ctx.set_visuals(visuals);
}
