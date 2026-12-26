//! Drawing the home screen, after CatOS TV's: the selected app large at the
//! top, the app tiles under it, light that drifts slowly behind.

use crate::shell::{App, Shell};
use eframe::egui::Align2;
use std::time::Duration;
use tv_ui::canvas::Canvas;
use tv_ui::theme::{self, Weight};
use tv_ui::{icons, motion, widgets};

const MARGIN: f32 = 64.0;
const GAP: f32 = 24.0;
const TILE_H: f32 = 168.0;
const TILE_Y: f32 = 446.0;
const RADIUS: f32 = 26.0;
/// The tiles are wide, so they grow less than CatOS TV's small ones.
const GROW: f32 = 0.08;

pub fn draw(c: &Canvas, shell: &Shell) {
    let on_menu = shell.on_menu() && !shell.menu().is_open();
    top_bar(c, on_menu, shell.menu().has_update());
    hero(c, shell.current());
    widgets::section(c, MARGIN, 404.0, "Apps");
    tiles(c, shell);
    // The light behind the page drifts slowly, 30 frames a second are enough.
    c.ctx.request_repaint_after(Duration::from_millis(33));
}

fn top_bar(c: &Canvas, on_menu: bool, notice: bool) {
    let (y, h) = (24.0, 52.0);
    let cy = y + h / 2.0;
    let name_w = c.text_width("BeaverTV", 18.0, Weight::Semibold);
    c.glass(c.r(52.0, y, 56.0 + name_w + 22.0, h), h / 2.0);
    let mark = c.r(64.0, cy - 16.0, 32.0, 32.0);
    c.fill(mark, 9.6, theme::accent());
    icons::draw(c, "tv", 80.0, cy + 1.0, 18.0, theme::on_accent());
    c.text(
        108.0,
        cy,
        Align2::LEFT_CENTER,
        "BeaverTV",
        18.0,
        theme::text(),
        Weight::Semibold,
    );

    let w = clock(c);
    menu_button(c, 1228.0 - w - 12.0, y, h, on_menu, notice);
}

/// The time in the top right corner, also of the settings. Returns its width.
pub fn clock(c: &Canvas) -> f32 {
    let (y, h) = (24.0, 52.0);
    let time = chrono::Local::now().format("%H:%M").to_string();
    let w = c.text_width(&time, 17.0, Weight::Semibold) + 44.0;
    c.glass(c.r(1228.0 - w, y, w, h), h / 2.0);
    c.text(
        1228.0 - w / 2.0,
        y + h / 2.0,
        Align2::CENTER_CENTER,
        &time,
        17.0,
        theme::text(),
        Weight::Semibold,
    );
    w
}

/// A quiet word beside the clock: the remote's menu button does the same. It
/// is brighter and has a dot when the menu has a `notice`.
fn menu_button(c: &Canvas, right: f32, y: f32, h: f32, focused: bool, notice: bool) {
    let t = c.anim("menu-button", if focused { 1.0 } else { 0.0 });
    let w = c.text_width("Menu", 15.0, Weight::Medium) + 62.0;
    let rect = c.r(right - w, y, w, h);
    widgets::focus_pill(c, rect, h / 2.0, t);
    let rest = if notice {
        theme::text2()
    } else {
        theme::text3()
    };
    let ink = widgets::mix(rest, theme::text(), t);
    let (x, cy) = (right - w + 20.0, y + h / 2.0);
    for line in [-5.0, 0.0, 5.0] {
        c.segment((x, cy + line), (x + 15.0, cy + line), 1.8, ink);
    }
    c.text(
        x + 24.0,
        cy,
        Align2::LEFT_CENTER,
        "Menu",
        15.0,
        ink,
        Weight::Medium,
    );
    if notice {
        widgets::notice_dot(c, right - 16.0, cy - 8.0);
    }
}

fn hero(c: &Canvas, app: &App) {
    let k = motion::ease_out(c.appear(("hero", app.name), 0.35));
    let slide = 14.0 * (1.0 - k);
    c.text(
        MARGIN - slide,
        150.0,
        Align2::LEFT_TOP,
        app.name,
        58.0,
        theme::rgba(theme::INK, (255.0 * k) as u8),
        Weight::Semibold,
    );
    c.text(
        MARGIN + 2.0 - slide,
        226.0,
        Align2::LEFT_TOP,
        app.subtitle,
        19.0,
        theme::rgba(theme::INK, (165.0 * k) as u8),
        Weight::Regular,
    );
    let card = c.r(946.0, 118.0, 220.0, 220.0);
    c.shadow(card, 52.0, 18.0, 60.0, theme::rgba(app.tint, 80));
    c.fill(card, 52.0, theme::rgba(theme::BG_TOP, 230));
    c.fill(card, 52.0, theme::rgba(app.tint, 26));
    c.frost_edge(card, 52.0, 1.6);
    icon(c, app, 1056.0, 228.0, 124.0 * (0.92 + 0.08 * k));
}

fn icon(c: &Canvas, app: &App, x: f32, y: f32, size: f32) {
    icons::draw(c, app.icon, x, y, size, theme::text());
}

fn tiles(c: &Canvas, shell: &Shell) {
    let count = shell.apps().len() as f32;
    let w = (1280.0 - 2.0 * MARGIN - (count - 1.0) * GAP) / count;
    for (i, app) in shell.apps().iter().enumerate() {
        // The neighbours make room for the selected tile.
        let push = match i.cmp(&shell.focus()) {
            std::cmp::Ordering::Less => -w * GROW * 0.4,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => w * GROW * 0.4,
        };
        let (push, _) = c.spring(("tile-x", i), push, 0.42, 0.86);
        // Tiles rise into place one after another when the page opens.
        let shown = c.appear(("tile", i), 0.45 + 0.12 * i as f32);
        let shown = motion::ease_out(shown);
        let x = MARGIN + i as f32 * (w + GAP) + push;
        let y = TILE_Y + 26.0 * (1.0 - shown);
        let focused = i == shell.focus() && !shell.on_menu();
        let (t, _) = c.spring(("tile-t", i), if focused { 1.0 } else { 0.0 }, 0.42, 0.62);

        let rect = widgets::lifted_by(c, c.r(x, y, w, TILE_H), t, GROW);
        widgets::home_glow(c, rect, RADIUS, t.min(1.0), app.tint);
        widgets::focus_lift(c, rect, RADIUS, t.min(1.0));
        c.fill(rect, RADIUS, theme::rgba(theme::BG_TOP, 235));
        c.fill(
            rect,
            RADIUS,
            theme::rgba(app.tint, (22.0 + 10.0 * t.clamp(0.0, 1.0)) as u8),
        );
        c.frost_edge(rect, RADIUS, 1.0);
        widgets::focus_sheen(c, rect, RADIUS, t.min(1.0));
        let (cx, cy) = c.to_design(rect.center());
        icon(c, app, cx, cy, TILE_H * 0.5);
        c.text(
            cx,
            TILE_Y + TILE_H + 14.0 + 4.0 * t,
            Align2::CENTER_TOP,
            app.name,
            17.0,
            widgets::mix(theme::text2(), theme::text(), t),
            Weight::Medium,
        );
    }
}
