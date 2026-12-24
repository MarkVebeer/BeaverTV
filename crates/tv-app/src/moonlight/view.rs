//! Drawing for the Moonlight part.

use super::hosts::Host;
use super::settings::{LINES, Line, Settings};
use super::state::{ADD, Menu, Pairing, Screen, State, Status};
use crate::browse::Row;
use eframe::egui::{Align2, Color32};
use tv_input::osk::Osk;
use tv_ui::canvas::Canvas;
use tv_ui::images::Images;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ButtonStyle, ListRow, RowKind};
use tv_ui::{icons, motion};

const MARGIN: f32 = 64.0;
/// Covers are 3:4.
const TILE_W: f32 = 168.0;
const TILE_H: f32 = 224.0;
const STEP: f32 = TILE_W + 28.0;
const ROW_STEP: f32 = 336.0;
/// Top of the tiles in the selected row.
const ROW_TOP: f32 = 182.0;
const RADIUS: f32 = 22.0;

pub fn draw(c: &Canvas, s: &State, images: &Images, now: f64) {
    c.glow(1000.0, 120.0, 760.0, theme::accent_rgb(), 34);
    let page = match s.screen {
        Screen::Tiles => 0,
        Screen::Address { .. } => 1,
        Screen::Pair(_) => 2,
        Screen::Settings { .. } => 3,
    };
    let enter = c.entrance("moon-page", page, motion::PAGE);
    let c = &c.translated(0.0, 14.0 * (1.0 - enter)).opacity(enter);
    match &s.screen {
        Screen::Tiles => tiles(c, s, images, now),
        Screen::Address { osk, busy, error } => address(c, osk, *busy, error.as_deref(), now),
        Screen::Pair(pairing) => pair(c, pairing, now),
        Screen::Settings { index } => settings(c, &s.settings, *index),
    }
    if let Some(m) = &s.menu {
        menu(c, m);
    }
}

fn center(c: &Canvas, y: f32, text: &str, size: f32, color: Color32, weight: Weight) {
    let text = c.fit(text, 720.0, size, weight);
    c.text(640.0, y, Align2::CENTER_CENTER, &text, size, color, weight);
}

/// The PCs and their games.
fn tiles(c: &Canvas, s: &State, images: &Images, now: f64) {
    icons::draw(c, "moonlight", MARGIN + 18.0, 56.0, 36.0, theme::text());
    widgets::title(c, MARGIN + 50.0, 36.0, "Moonlight", 34.0);
    if !s.installed {
        c.text(
            MARGIN,
            166.0,
            Align2::LEFT_CENTER,
            "Moonlight is not installed on this PC. Get it from moonlight-stream.org",
            22.0,
            theme::text2(),
            Weight::Medium,
        );
        let again = ListRow {
            title: "Try again",
            subtitle: "When it is installed",
            value: "",
            kind: Some(RowKind::Action),
            icon: Some("refresh"),
            disabled: false,
        };
        return widgets::list_row(c, c.r(MARGIN, 206.0, 520.0, 66.0), &again, 1.0);
    }
    let b = &s.browse;
    // Whole rows scroll away, and no more than needed to see the last one.
    let bottom = |first: usize| {
        let last = b.rows().len() - 1;
        let height = b.rows().last().map_or(0.0, |r| match s.host(&r.id) {
            Some(_) => TILE_H,
            None => 32.0,
        });
        ROW_TOP + (last - first) as f32 * ROW_STEP + height
    };
    let first = (0..b.row())
        .find(|r| bottom(*r) <= 690.0)
        .unwrap_or(b.row());
    let scroll = c.anim("moon-rows", first as f32 * ROW_STEP);
    let list = c.clipped(0.0, 100.0, 1280.0, 620.0);
    for (r, row) in b.rows().iter().enumerate() {
        let y = ROW_TOP + r as f32 * ROW_STEP - scroll;
        if !(-ROW_STEP..720.0 + ROW_STEP).contains(&y) {
            continue;
        }
        let here = r == b.row();
        // Rows that scrolled past fade out instead of being cut.
        let past = list.anim(("moon-past", &row.id), f32::from(u8::from(r < first)));
        if past > 0.99 {
            continue;
        }
        let list = list.opacity(1.0 - past);
        let col = here.then_some(b.col(r));
        match s.host(&row.id) {
            Some(host) => {
                label(&list, y - 38.0, s, host, here, now);
                games(&list, s, images, row, b.col(r), here, y);
            }
            None => options(&list, row, col, y - 34.0, s.hosts.is_empty()),
        }
    }
}

/// A PC's name and what it does.
fn label(c: &Canvas, y: f32, s: &State, host: &Host, here: bool, now: f64) {
    let ink = if here { theme::text() } else { theme::text2() };
    let name = c.fit(&host.name, 500.0, 20.0, Weight::Semibold);
    c.text(
        MARGIN,
        y,
        Align2::LEFT_CENTER,
        &name,
        20.0,
        ink,
        Weight::Semibold,
    );
    let x = MARGIN + c.text_width(&name, 20.0, Weight::Semibold) + 18.0;
    let closing = s.closing.as_deref() == Some(host.uuid.as_str());
    let (text, busy) = match s.live(&host.uuid).status {
        _ if closing => ("Closing the game…".into(), true),
        Status::Asking => ("Connecting…".into(), true),
        Status::NotPaired => ("Not paired".into(), false),
        Status::Offline => ("Off, or not on this network".into(), false),
        Status::Online => match s.running(&host.uuid) {
            Some(name) => (format!("{name} is running"), false),
            None => ("Online".into(), false),
        },
    };
    widgets::busy_line(c, x, y, &text, busy, now);
    if busy {
        c.ctx.request_repaint();
    }
}

fn games(c: &Canvas, s: &State, images: &Images, row: &Row, col: usize, here: bool, y: f32) {
    let live = s.live(&row.id);
    // One tile stays visible before the selected one.
    let width = row.tiles.len() as f32 * STEP - (STEP - TILE_W);
    let max = (width + 2.0 * MARGIN - 1280.0).max(0.0);
    let target = ((col as f32 - 1.0) * STEP).clamp(0.0, max);
    let scroll = c.anim(("moon-scroll", &row.id), target);
    for (i, tile) in row.tiles.iter().enumerate() {
        let x = MARGIN + i as f32 * STEP - scroll;
        let focused = here && i == col;
        let t = c.anim(
            ("moon-tile", &row.id, tile),
            if focused { 1.0 } else { 0.0 },
        );
        let rect = c.r(x, y, TILE_W, TILE_H);
        if !rect.expand(c.len(40.0)).intersects(c.screen) {
            continue;
        }
        let game = s.game(&row.id, tile);
        let rect = widgets::lifted(c, rect, t);
        widgets::focus_lift(c, rect, RADIUS, t);
        c.fill(rect, RADIUS, theme::rgba(theme::BG_TOP, 210));
        let picture = game
            .and_then(|g| g.picture.as_deref())
            .and_then(|path| images.get_art(&c.ctx, path, 800));
        if let Some(picture) = picture {
            // The tiles without focus are darker.
            let light = (190.0 + 65.0 * t) as u8;
            c.image_rounded(rect, RADIUS, picture, Color32::from_gray(light));
        } else {
            c.fill(rect, RADIUS, theme::accent_a((30.0 + 40.0 * t) as u8));
            let (cx, cy) = c.to_design(rect.center());
            let icon = match (game, live.status) {
                (Some(_), _) => "game",
                (None, Status::NotPaired) => "plus",
                (None, _) => "refresh",
            };
            icons::draw(c, icon, cx, cy, 52.0, theme::accent_a(170));
        }
        c.frost_edge(rect, RADIUS, 0.8);
        widgets::focus_sheen(c, rect, RADIUS, t);
        if game.is_some_and(|g| g.id == live.running) {
            let w = c.text_width("Running", 12.5, Weight::Semibold) + 22.0;
            let badge = c.r(x + 12.0, y + 12.0, w, 24.0);
            c.fill(badge, 12.0, theme::accent());
            c.text(
                x + 12.0 + w / 2.0,
                y + 24.0,
                Align2::CENTER_CENTER,
                "Running",
                12.5,
                theme::on_accent(),
                Weight::Semibold,
            );
        }
        let name = match (game, live.status) {
            (Some(game), _) => game.name.as_str(),
            (None, Status::NotPaired) => "Pair",
            (None, _) => "Try again",
        };
        c.text(
            x + TILE_W / 2.0,
            y + TILE_H + 16.0 + 4.0 * t,
            Align2::CENTER_TOP,
            &c.fit(name, TILE_W + 16.0, 15.0, Weight::Medium),
            15.0,
            widgets::mix(theme::text2(), theme::text(), t),
            Weight::Medium,
        );
    }
}

/// The last row: add a PC, and the settings.
fn options(c: &Canvas, row: &Row, col: Option<usize>, y: f32, first: bool) {
    for (i, tile) in row.tiles.iter().enumerate() {
        let t = c.anim(("moon-option", i), if col == Some(i) { 1.0 } else { 0.0 });
        let (title, icon) = match tile.as_str() {
            ADD => ("Add a PC", "plus"),
            _ => ("Picture settings", "gear"),
        };
        let line = ListRow {
            title,
            subtitle: "",
            value: "",
            kind: Some(RowKind::Action),
            icon: Some(icon),
            disabled: false,
        };
        let rect = c.r(MARGIN + i as f32 * 400.0, y, 376.0, 66.0);
        widgets::list_row(c, rect, &line, t);
    }
    if first {
        c.text(
            MARGIN + 4.0,
            y + 98.0,
            Align2::LEFT_CENTER,
            "Add the PC with your games. It needs Sunshine or Apollo",
            16.0,
            theme::text3(),
            Weight::Regular,
        );
    }
}

fn menu(c: &Canvas, menu: &Menu) {
    let count = menu.entries.len() as f32;
    let m = widgets::modal(c, 560.0, 104.0 + count * 64.0);
    let (x, y) = c.to_design(m.min);
    c.text(
        x + 36.0,
        y + 46.0,
        Align2::LEFT_CENTER,
        &c.fit(&menu.title, 488.0, 21.0, Weight::Semibold),
        21.0,
        theme::text(),
        Weight::Semibold,
    );
    for (i, (title, _)) in menu.entries.iter().enumerate() {
        let t = c.anim(("moon-menu", i), if i == menu.index { 1.0 } else { 0.0 });
        let row = ListRow {
            title,
            subtitle: "",
            value: "",
            kind: None,
            icon: None,
            disabled: false,
        };
        let rect = c.r(x + 32.0, y + 80.0 + i as f32 * 64.0, 496.0, 54.0);
        widgets::list_row(c, rect, &row, t);
    }
}

fn address(c: &Canvas, osk: &Osk, busy: bool, error: Option<&str>, now: f64) {
    c.glass(c.r(240.0, 110.0, 800.0, 480.0), 32.0);
    let title = "Address of the PC";
    center(c, 156.0, title, 24.0, theme::text(), Weight::Semibold);
    widgets::keyboard(
        c,
        osk,
        280.0,
        196.0,
        720.0,
        "192.168.1.10",
        !busy,
        "moon-osk",
    );
    if busy {
        widgets::busy_line(c, 280.0, 554.0, "Looking for the PC…", true, now);
        c.ctx.request_repaint();
    } else if let Some(error) = error {
        let red = theme::rgb(theme::DANGER);
        center(c, 554.0, error, 17.0, red, Weight::Medium);
    }
}

/// The code to enter on the other PC, like the sign-in of Jellyfin.
fn pair(c: &Canvas, p: &Pairing, now: f64) {
    c.glass(c.r(250.0, 90.0, 780.0, 540.0), 32.0);
    icons::draw(c, "moonlight", 640.0, 146.0, 56.0, theme::text());
    let title = format!("Pair with {}", p.name);
    center(c, 204.0, &title, 28.0, theme::text(), Weight::Semibold);
    if let Some(error) = &p.error {
        icons::draw(c, "refresh", 640.0, 340.0, 30.0, theme::text3());
        center(c, 390.0, error, 19.0, theme::text2(), Weight::Medium);
    } else {
        let hint = "On that PC, or on your phone, open";
        center(c, 250.0, hint, 18.0, theme::text2(), Weight::Regular);
        center(c, 288.0, &p.page, 21.0, theme::text(), Weight::Semibold);
        let hint = "and enter this code";
        center(c, 326.0, hint, 18.0, theme::text2(), Weight::Regular);
        let k = motion::ease_out(c.appear(("moon-pin", &p.pin), 0.4));
        widgets::code(c, &p.pin, 366.0, 680.0, k);
        let text = "Waiting for you to enter it…";
        let w = c.text_width(text, 16.0, Weight::Medium) + 30.0;
        widgets::busy_line(c, 640.0 - w / 2.0, 482.0, text, true, now);
        c.ctx.request_repaint();
    }
    let width = |label: &str| c.text_width(label, 18.0, Weight::Semibold) + 56.0;
    let buttons = p.buttons();
    let gaps = 16.0 * (buttons.len() - 1) as f32;
    let mut x = 640.0 - (buttons.iter().map(|b| width(b)).sum::<f32>() + gaps) / 2.0;
    for (i, label) in buttons.iter().enumerate() {
        let here = i == p.index;
        let style = if here {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Secondary
        };
        let t = c.anim(("moon-pair", label), if here { 1.0 } else { 0.0 });
        widgets::button(c, c.r(x, 536.0, width(label), 54.0), label, style, t);
        x += width(label) + 16.0;
    }
}

fn settings(c: &Canvas, settings: &Settings, index: usize) {
    widgets::title(c, MARGIN, 36.0, "Picture settings", 34.0);
    for (i, line) in LINES.into_iter().enumerate() {
        let value = settings.value(line);
        let (title, subtitle, icon, kind) = match line {
            Line::Resolution => ("Resolution", "", "display", RowKind::Choice),
            Line::Rate => ("Frame rate", "", "play", RowKind::Choice),
            Line::Bitrate => (
                "Bitrate",
                "More is sharper, but needs a better network",
                "chip",
                RowKind::Choice,
            ),
            Line::Hdr => (
                "HDR",
                "If the game, both PCs and the screen support it",
                "hdr",
                RowKind::Toggle(Some(settings.hdr)),
            ),
        };
        let row = ListRow {
            title,
            subtitle,
            value: &value,
            kind: Some(kind),
            icon: Some(icon),
            disabled: false,
        };
        let t = c.anim(("moon-set", i), if i == index { 1.0 } else { 0.0 });
        let rect = c.r(MARGIN, 130.0 + i as f32 * 78.0, 760.0, 66.0);
        widgets::list_row(c, rect, &row, t);
    }
    c.text(
        MARGIN + 4.0,
        466.0,
        Align2::LEFT_CENTER,
        "Used from the next start of a game",
        15.0,
        theme::text3(),
        Weight::Regular,
    );
}

/// Behind Moonlight's window: while it starts, and if it is small.
pub fn running(c: &Canvas, title: &str, showing: bool, now: f64) {
    let k = motion::ease_out(c.appear("moon-running", 0.35));
    let c = &c.opacity(k);
    c.glow(640.0, 300.0, 620.0, theme::accent_rgb(), 44);
    icons::draw(c, "moonlight", 640.0, 270.0, 96.0, theme::text());
    c.text(
        640.0,
        366.0,
        Align2::CENTER_CENTER,
        &c.fit(title, 900.0, 34.0, Weight::Semibold),
        34.0,
        theme::text(),
        Weight::Semibold,
    );
    c.text(
        640.0,
        410.0,
        Align2::CENTER_CENTER,
        "Press Home to come back",
        18.0,
        theme::text2(),
        Weight::Regular,
    );
    // Drawing takes from the graphics card, so not during the game.
    if !showing {
        widgets::spinner(c, 640.0, 476.0, 18.0, now);
        c.ctx.request_repaint();
    }
}
