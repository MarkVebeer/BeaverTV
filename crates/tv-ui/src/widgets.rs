//! Shared TV components drawn on a [`Canvas`]. All sizes in design units.
//!
//! Focus language: the focused element lifts
//! ~5 %, its glass brightens, it gets a bright specular ring and a soft
//! coloured bloom underneath (the accent, or the app's colour on app
//! tiles). Everything else keeps a quiet hairline. Controls are pills;
//! cards are rounded squircles. Motion is a 0.18 s ease.

use crate::canvas::Canvas;
use crate::icons;
use crate::theme::{self, Weight};
use egui::{Align2, Color32, Rect};
use tv_input::osk::{KeyKind, Osk, ROW_UNITS, accents_of};

/// How a list row behaves (and what it shows on its right).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// On/off; OK toggles. `None` = state unknown.
    Toggle(Option<bool>),
    /// A value picked with Left/Right.
    Choice,
    /// OK does something.
    Action,
    /// The main action of a page: an accent button.
    Primary,
}

// ---------------------------------------------------------------- focus
//
// One focus language for every screen. It starts from CatOS TV's and is
// stronger, so that the selected thing is obvious from the sofa. Three things
// mark it everywhere: a white ring around it, light in the accent colour
// behind it, and everything else staying darker.
//
// * Rows, list items, buttons, keys, chips and sheet cards: [`focus_pill`]
//   fills the element with the accent and draws the ring.
// * Tiles and posters: [`lifted`] the rect, draw [`focus_lift`] (shadow and
//   light) before the tile and [`focus_sheen`] (the ring; a shade on every
//   other tile) after its picture.
// * Motion: `Canvas::anim` moves the scale, the ring and the fill together.

/// Room the ring takes outside the element. Lists that clip need as much.
pub const RING: f32 = 5.0;

/// The white ring around the selected element. A dark line inside it keeps it
/// visible on bright pictures.
pub fn focus_ring(c: &Canvas, rect: Rect, radius: f32, t: f32) {
    if t <= 0.01 {
        return;
    }
    let a = |v: f32| (v * t.min(1.0)) as u8;
    let ring = |out: f32, width: f32, color: Color32| {
        c.outline(rect.expand(c.len(out)), radius + out, width, color);
    };
    ring(2.0, 2.0, theme::rgba(theme::BG_BOTTOM, a(230.0)));
    ring(RING, 3.0, theme::rgba(theme::WHITE, a(255.0)));
}

/// Focus of a row / button / key / chip / card. Draw it before the label.
pub fn focus_pill(c: &Canvas, rect: Rect, radius: f32, t: f32) {
    if t <= 0.01 {
        return;
    }
    let a = |v: f32| (v * t.min(1.0)) as u8;
    c.soft_shadow(rect, radius, 12.0, 0.0, theme::accent_a(a(110.0)));
    c.fill(rect, radius, theme::accent_a(a(170.0)));
    c.rounded_gradient(rect, radius, theme::WHITE, a(36.0), a(10.0));
    focus_ring(c, rect, radius, t);
}

/// Colour between `a` and `b` (t = 0 → a, 1 → b).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        lerp(a.r(), b.r(), t),
        lerp(a.g(), b.g(), t),
        lerp(a.b(), b.b(), t),
        lerp(a.a(), b.a(), t),
    )
}

/// The top bar's focus: a pill that is solid accent with a soft
/// accent glow while focused (`t` = 1) and quiet frosted glass otherwise,
/// so moving up from the rows into the bar is obvious.
pub fn bar_pill(c: &Canvas, rect: Rect, radius: f32, t: f32) {
    if t > 0.01 {
        c.soft_shadow(rect, radius, 18.0, 2.0, theme::accent_a((130.0 * t) as u8));
    }
    c.fill(
        rect,
        radius,
        theme::rgba(theme::WHITE, (40.0 * (1.0 - t)) as u8),
    );
    c.fill(rect, radius, theme::accent_a((255.0 * t) as u8));
    c.rounded_gradient(rect, radius, theme::WHITE, (40.0 * t) as u8, 0);
    c.top_highlight(
        rect,
        radius,
        theme::rgba(theme::WHITE, (60.0 + 100.0 * t) as u8),
    );
    focus_ring(c, rect, radius, t);
}

/// How much a focused tile grows.
pub const LIFT: f32 = 0.08;

/// A focused tile's rect: scaled up 8 % and lifted.
pub fn lifted(c: &Canvas, rect: Rect, t: f32) -> Rect {
    lifted_by(c, rect, t, LIFT)
}

/// [`lifted`], growing by `grow` (×1.14 for 0.14) when focused.
pub fn lifted_by(c: &Canvas, rect: Rect, t: f32, grow: f32) -> Rect {
    rect.scale_from_center(1.0 + grow * t)
        .translate(egui::vec2(0.0, -c.len(4.0 + 40.0 * grow) * t))
}

/// Home screen only: a soft glow in the app's own colour around the focused
/// tile. Draw before the tile.
pub fn home_glow(c: &Canvas, rect: Rect, radius: f32, t: f32, tint: theme::Rgb) {
    if t <= 0.01 {
        return;
    }
    c.soft_shadow(
        rect,
        radius,
        20.0,
        4.0,
        theme::rgba(lighten(tint, 0.3), (110.0 * t) as u8),
    );
}

/// The shadow and the light behind a focused tile (draw before the tile).
pub fn focus_lift(c: &Canvas, rect: Rect, radius: f32, t: f32) {
    if t <= 0.01 {
        return;
    }
    c.soft_shadow(
        rect,
        radius,
        16.0,
        12.0 * t,
        theme::rgba(theme::BLACK, (150.0 * t) as u8),
    );
    c.soft_shadow(rect, radius, 18.0, 0.0, theme::accent_a((150.0 * t) as u8));
}

/// The ring on a focused tile and the shade on the others (draw after the
/// tile's picture).
pub fn focus_sheen(c: &Canvas, rect: Rect, radius: f32, t: f32) {
    let shade = 80.0 * (1.0 - t.clamp(0.0, 1.0));
    c.fill(rect, radius, theme::rgba(theme::BLACK, shade as u8));
    if t <= 0.01 {
        return;
    }
    c.rounded_gradient(rect, radius, theme::WHITE, (31.0 * t) as u8, 0);
    focus_ring(c, rect, radius, t);
}

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)) as u8
}

/// Brighter version of an RGB colour (towards white by `k`).
pub fn lighten(c: theme::Rgb, k: f32) -> theme::Rgb {
    (lerp(c.0, 255, k), lerp(c.1, 255, k), lerp(c.2, 255, k))
}

/// Small caps-style section label ("AVAILABLE NETWORKS").
pub fn section(c: &Canvas, x: f32, y: f32, text: &str) {
    c.text(
        x,
        y,
        Align2::LEFT_CENTER,
        &text.to_uppercase(),
        12.5,
        theme::text3(),
        Weight::Semibold,
    );
}

/// Selectable filter chip (Store categories): selected = solid light pill
/// with dark text; focus = [`focus_pill`].
pub fn filter_chip(c: &Canvas, rect: Rect, label: &str, selected: bool, t: f32) {
    let r = rect.height() / c.s / 2.0;
    if selected {
        c.fill(rect, r, theme::rgba(theme::INK, lerp(245, 0, t)));
    } else {
        c.fill(rect, r, theme::rgba(theme::WHITE, 14));
        c.outline(rect, r, 1.0, theme::border());
    }
    focus_pill(c, rect, r, t);
    c.painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        c.font(
            15.0,
            if selected {
                Weight::Semibold
            } else {
                Weight::Medium
            },
        ),
        if t > 0.5 {
            theme::text()
        } else if selected {
            theme::rgb((12, 14, 22))
        } else {
            theme::text2()
        },
    );
}

/// Width a [`filter_chip`] needs for `label`.
pub fn filter_chip_width(c: &Canvas, label: &str) -> f32 {
    c.text_width(label, 15.0, Weight::Semibold) + 44.0
}

/// The pane of a tile in the quick menu. One that is `on` has a little of the
/// accent, only the selected one is filled with it.
pub fn quick_pane(c: &Canvas, rect: Rect, on: bool, t: f32) {
    c.fill(rect, TILE_RADIUS, theme::rgba(theme::WHITE, 12));
    if on {
        c.fill(rect, TILE_RADIUS, theme::accent_a(56));
    }
    c.outline(rect, TILE_RADIUS, 1.0, theme::rgba(theme::WHITE, 18));
    focus_pill(c, rect, TILE_RADIUS, t);
}

/// Corner radius of the tiles in the quick menu.
const TILE_RADIUS: f32 = 22.0;

/// A tile of the quick menu: its icon, its name, and its `value` below.
pub fn quick_tile(c: &Canvas, rect: Rect, icon: &str, title: &str, value: &str, on: bool, t: f32) {
    quick_pane(c, rect, on, t);
    let (x, y) = c.to_design(rect.min);
    let (w, h) = c.dsize(rect);
    icon_badge(c, x + 36.0, y + 36.0, 19.0, icon, false, t);
    let line = |y: f32, text: &str, size: f32, color: Color32| {
        c.text(
            x + 18.0,
            y,
            Align2::LEFT_CENTER,
            &c.fit(text, w - 30.0, size, Weight::Medium),
            size,
            color,
            Weight::Medium,
        );
    };
    let bright = |k: f32| mix(theme::text2(), theme::text(), k);
    let title_y = if value.is_empty() { 26.0 } else { 45.0 };
    line(
        y + h - title_y,
        title,
        16.0,
        bright(if on { 1.0 } else { t }),
    );
    line(y + h - 22.0, value, 14.0, bright(t));
}

/// Round icon badge (settings rows, quick settings, store cards).
pub fn icon_badge(c: &Canvas, cx: f32, cy: f32, r: f32, icon: &str, active: bool, t: f32) {
    if icons::is_logo(icon) {
        // A logo keeps its colours, so its disc is dark on every row.
        c.circle(cx, cy, r, theme::rgb(theme::BG_TOP));
        icons::draw(c, icon, cx, cy, r * 1.2, theme::text());
    } else if active {
        c.circle(cx, cy, r, theme::accent());
        icons::draw(c, icon, cx, cy, r * 0.95, theme::on_accent());
    } else {
        c.circle(cx, cy, r, theme::rgba(theme::WHITE, lerp(16, 34, t)));
        icons::draw(
            c,
            icon,
            cx,
            cy,
            r * 0.95,
            if t > 0.5 {
                theme::text()
            } else {
                theme::text2()
            },
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
}

pub fn button(c: &Canvas, rect: Rect, label: &str, style: ButtonStyle, t: f32) {
    let radius = rect.height() / c.s / 2.0;
    let (fill, ink) = match style {
        // Full accent only with focus: next to a focused button, a full one
        // would look selected as well.
        ButtonStyle::Primary => (
            theme::accent_a(lerp(100, 255, t)),
            if t > 0.5 {
                theme::on_accent()
            } else {
                theme::text()
            },
        ),
        ButtonStyle::Secondary => (
            theme::rgba(theme::WHITE, lerp(12, 44, t)),
            if t > 0.5 {
                theme::text()
            } else {
                theme::text2()
            },
        ),
    };
    c.fill(rect, radius, fill);
    match style {
        ButtonStyle::Secondary => {
            c.outline(rect, radius, 1.0, theme::rgba(theme::WHITE, 40));
            focus_pill(c, rect, radius, t);
        }
        _ if t > 0.01 => {
            c.rounded_gradient(rect, radius, theme::WHITE, (34.0 * t) as u8, 0);
            focus_ring(c, rect, radius, t);
        }
        _ => {}
    }
    c.painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        c.font(16.0, Weight::Semibold),
        ink,
    );
}

/// Width a tab needs for `label`.
pub fn tab_width(c: &Canvas, label: &str) -> f32 {
    c.text_width(label, 16.0, Weight::Semibold) + 40.0
}

/// A frosted pill tab bar centred on `cx` with one accent pill that
/// slides between tabs. The pill sits on `focus` while the bar has focus,
/// otherwise on `selected` (the page you are on). Returns each tab's
/// rect, for hit areas.
#[allow(clippy::too_many_arguments)]
pub fn tab_bar(
    c: &Canvas,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    cx: f32,
    y: f32,
    h: f32,
    labels: &[&str],
    selected: Option<usize>,
    focus: Option<usize>,
    // Focus is on another control of the same bar (the account button):
    // the open tab keeps only its dot, so the pill does not look like it
    // is still there.
    elsewhere: bool,
) -> Vec<Rect> {
    let widths: Vec<f32> = labels.iter().map(|l| tab_width(c, l)).collect();
    let pad = 6.0;
    let total: f32 = widths.iter().sum::<f32>() + pad * (widths.len() as f32 + 1.0);
    let nav = c.r(cx - total / 2.0, y, total, h);
    c.glass(nav, h / 2.0);
    let tf = c.anim((id, "tab-focus"), if focus.is_some() { 1.0 } else { 0.0 });
    if tf > 0.01 {
        c.outline(nav, h / 2.0, 1.5, theme::accent_a((150.0 * tf) as u8));
    }
    let mut rects = Vec::with_capacity(labels.len());
    let mut x = cx - total / 2.0 + pad;
    for w in &widths {
        rects.push(c.r(x, y + pad, *w, h - 2.0 * pad));
        x += w + pad;
    }
    let r = (h - 2.0 * pad) / 2.0;
    let cur = focus
        .or(selected.filter(|_| !elsewhere))
        .filter(|i| *i < rects.len());
    let pill = cur.map(|i| {
        let target = rects[i];
        let (tx, _) = c.to_design(target.min);
        let (tw, _) = c.dsize(target);
        // Slide (and stretch) from wherever it was.
        let px = c.anim((id, "tab-pill-x"), tx);
        let pw = c.anim((id, "tab-pill-w"), tw);
        let pill = c.r(px, y + pad, pw, h - 2.0 * pad);
        bar_pill(c, pill, r, tf);
        pill
    });
    for (i, (label, rect)) in labels.iter().zip(&rects).enumerate() {
        let (x, y) = c.to_design(rect.min);
        let (w, h) = c.dsize(*rect);
        // How much of this tab the pill covers decides its ink.
        let cover = pill
            .map(|p| {
                let o = (p.max.x.min(rect.max.x) - p.min.x.max(rect.min.x)).max(0.0);
                (o / rect.width().max(1.0)).clamp(0.0, 1.0)
            })
            .unwrap_or(0.0);
        let on = mix(theme::text(), theme::on_accent(), tf);
        let off = if Some(i) == selected && focus.is_some() {
            theme::text()
        } else {
            theme::text2()
        };
        let ink = Color32::from_rgba_unmultiplied(
            lerp(off.r(), on.r(), cover),
            lerp(off.g(), on.g(), cover),
            lerp(off.b(), on.b(), cover),
            255,
        );
        c.text(
            x + w / 2.0,
            y + h / 2.0,
            Align2::CENTER_CENTER,
            label,
            16.0,
            ink,
            if cover > 0.5 {
                Weight::Semibold
            } else {
                Weight::Medium
            },
        );
        // Where you are, while the pill is away: a small dot.
        if Some(i) == selected && cover < 0.5 {
            c.circle(
                x + w / 2.0,
                y + h - 5.0,
                2.0,
                theme::rgba(theme::WHITE, (160.0 * (1.0 - cover * 2.0)) as u8),
            );
        }
    }
    rects
}

/// iOS/Material-style switch. `None` draws a neutral unknown state.
pub fn toggle(c: &Canvas, x: f32, y: f32, on: Option<bool>) {
    let track = c.r(x, y, 44.0, 26.0);
    let (fill, knob_x) = match on {
        Some(true) => (theme::accent(), x + 31.0),
        Some(false) => (theme::rgba(theme::WHITE, 40), x + 13.0),
        None => (theme::rgba(theme::WHITE, 20), x + 22.0),
    };
    if on == Some(true) {
        c.shadow(track, 13.0, 0.0, 14.0, theme::accent_a(90));
    }
    c.fill(track, 13.0, fill);
    // Keeps the switch apart from a focused row, which is accent too.
    c.outline(track, 13.0, 1.5, theme::rgba(theme::WHITE, 90));
    c.circle(knob_x, y + 13.0, 10.0, theme::rgb(theme::WHITE));
}

/// A row in a vertical list (settings, accounts).
pub struct ListRow<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub value: &'a str,
    pub kind: Option<RowKind>,
    pub icon: Option<&'a str>,
    pub disabled: bool,
}

/// Corner radius of list rows (and of their focus).
pub const ROW_RADIUS: f32 = 20.0;

pub fn list_row(c: &Canvas, rect: Rect, row: &ListRow, t: f32) {
    list_row_focus(c, rect, row, t, true);
}

fn list_row_focus(c: &Canvas, rect: Rect, row: &ListRow, t: f32, own_focus: bool) {
    if row.kind == Some(RowKind::Primary) {
        return primary_row(c, rect, row, t);
    }
    let radius = ROW_RADIUS;
    // Resting glass: a faint pane and hairline. A focused row does not lift,
    // so the list stays still.
    c.fill(rect, radius, theme::rgba(theme::WHITE, 12));
    c.outline(rect, radius, 1.0, theme::rgba(theme::WHITE, 14));
    if own_focus {
        focus_pill(c, rect, radius, t);
    }
    let (x, y) = c.to_design(rect.min);
    let (w, h) = c.dsize(rect);
    // The focused row's text is full white, and its small text one step
    // brighter, to read well on the accent.
    let focused = t > 0.5;
    let ink = match (row.disabled, focused) {
        (false, true) => theme::text(),
        (true, false) => theme::text3(),
        _ => theme::text2(),
    };
    let small = if focused {
        theme::text2()
    } else {
        theme::text3()
    };
    let mut tx = x + 22.0;
    if let Some(icon) = row.icon {
        let r = (h * 0.32).min(20.0);
        icon_badge(
            c,
            x + 20.0 + r,
            y + h / 2.0,
            r,
            icon,
            false,
            if row.disabled { 0.0 } else { t },
        );
        tx = x + 36.0 + 2.0 * r;
    }
    let value_w = if row.value.is_empty() {
        0.0
    } else {
        c.text_width(row.value, 15.0, Weight::Medium) + 24.0
    };
    let right_w = match row.kind {
        Some(RowKind::Toggle(_)) => 64.0,
        Some(RowKind::Choice) => value_w + 40.0,
        Some(RowKind::Action) => 30.0 + value_w,
        _ => value_w,
    };
    let text_w = (w - (tx - x) - right_w - 16.0).max(60.0);
    let title_y = if row.subtitle.is_empty() {
        y + h / 2.0
    } else {
        y + h / 2.0 - 9.0
    };
    c.text(
        tx,
        title_y,
        Align2::LEFT_CENTER,
        &c.fit(row.title, text_w, 16.5, Weight::Medium),
        16.5,
        ink,
        Weight::Medium,
    );
    if !row.subtitle.is_empty() {
        c.text(
            tx,
            y + h / 2.0 + 11.0,
            Align2::LEFT_CENTER,
            &c.fit(row.subtitle, text_w, 13.0, Weight::Regular),
            13.0,
            small,
            Weight::Regular,
        );
    }
    let rx = x + w - 18.0;
    let cy = y + h / 2.0;
    let value_text = |c: &Canvas, right: f32, col: Color32| {
        c.text(
            right,
            cy,
            Align2::RIGHT_CENTER,
            row.value,
            15.0,
            col,
            Weight::Medium,
        );
    };
    match row.kind {
        Some(RowKind::Toggle(on)) => toggle(c, rx - 44.0, cy - 13.0, on),
        Some(RowKind::Choice) => {
            let col = if t > 0.5 {
                theme::text()
            } else {
                theme::text2()
            };
            icons::draw(c, "chevron", rx - 6.0, cy, 13.0, col);
            value_text(c, rx - 22.0, col);
            let vw = c.text_width(row.value, 15.0, Weight::Medium);
            icons::draw(c, "back", rx - 36.0 - vw, cy, 13.0, col);
        }
        Some(RowKind::Action) => {
            icons::draw(c, "chevron", rx - 6.0, cy, 14.0, small);
            if !row.value.is_empty() {
                value_text(c, rx - 24.0, theme::text2());
            }
        }
        _ => {
            if !row.value.is_empty() {
                value_text(c, rx, theme::text2());
            }
        }
    }
}

/// A page's main action ("Pair a controller or remote"): an accent glass
/// button with a + badge, so it stands apart from the list below it.
fn primary_row(c: &Canvas, rect: Rect, row: &ListRow, t: f32) {
    let radius = ROW_RADIUS;
    let accent = theme::accent_rgb();
    c.fill(rect, radius, theme::rgba(theme::BG_TOP, 120));
    c.fill(rect, radius, theme::rgba(accent, lerp(46, 92, t)));
    c.frost_edge(rect, radius, 1.0 + t);
    c.outline(
        rect,
        radius,
        1.0 + 0.5 * t,
        theme::rgba(lighten(accent, 0.45 * t), lerp(90, 210, t)),
    );
    focus_ring(c, rect, radius, t);
    let (x, y) = c.to_design(rect.min);
    let (w, h) = c.dsize(rect);
    let r = (h * 0.32).min(20.0);
    let (cx, cy) = (x + 20.0 + r, y + h / 2.0);
    c.circle(cx, cy, r, theme::accent());
    icons::draw(
        c,
        row.icon.unwrap_or("plus"),
        cx,
        cy,
        r * 0.95,
        theme::on_accent(),
    );
    c.text(
        x + 36.0 + 2.0 * r,
        cy,
        Align2::LEFT_CENTER,
        &c.fit(row.title, w - 120.0, 16.5, Weight::Semibold),
        16.5,
        theme::text(),
        Weight::Semibold,
    );
    icons::draw(c, "chevron", x + w - 24.0, cy, 14.0, theme::text2());
}

/// Centred modal sheet over a scrim. Returns its rect (screen space).
pub fn modal(c: &Canvas, w: f32, h: f32) -> Rect {
    c.scrim();
    let rect = c.r((1280.0 - w) / 2.0, (720.0 - h) / 2.0, w, h);
    c.sheet(rect, 30.0);
    rect
}

/// How much of a video was watched, as a line over the foot of its picture.
/// Keep it clear of the picture's round corners.
pub fn progress_line(c: &Canvas, x: f32, y: f32, w: f32, p: f32) {
    c.fill(c.r(x, y, w, 5.0), 2.5, theme::rgba(theme::WHITE, 50));
    c.fill(c.r(x, y, (w * p).max(5.0), 5.0), 2.5, theme::accent());
}

/// Bottom-centre toast.
pub fn toast(c: &Canvas, text: &str, alpha: f32) {
    if alpha <= 0.01 {
        return;
    }
    let w = (c.text_width(text, 15.0, Weight::Medium) + 64.0).min(1000.0);
    let rect = c.r(640.0 - w / 2.0, 632.0, w, 48.0);
    let a = |v: f32| (alpha * v) as u8;
    c.shadow(rect, 24.0, 10.0, 30.0, theme::rgba(theme::BLACK, a(120.0)));
    c.fill(rect, 24.0, theme::rgba((28, 30, 42), a(240.0)));
    c.outline(rect, 24.0, 1.0, theme::rgba(theme::WHITE, a(36.0)));
    c.circle(
        640.0 - w / 2.0 + 26.0,
        656.0,
        4.0,
        theme::accent_a(a(255.0)),
    );
    c.text(
        640.0 - w / 2.0 + 40.0,
        656.0,
        Align2::LEFT_CENTER,
        &c.fit(text, w - 56.0, 15.0, Weight::Medium),
        15.0,
        theme::rgba(theme::INK, a(255.0)),
        Weight::Medium,
    );
}

/// Text field showing the on-screen keyboard's text with a caret.
fn text_field(c: &Canvas, rect: Rect, osk: &Osk, placeholder: &str, focused: bool) {
    const RADIUS: f32 = 16.0;
    const SIZE: f32 = 19.0;
    let (x, y) = c.to_design(rect.min);
    let (w, h) = c.dsize(rect);
    if focused {
        c.shadow(rect, RADIUS, 0.0, 30.0, theme::accent_a(55));
    }
    let (light, line, edge) = if focused {
        (16, 1.5, theme::accent_a(190))
    } else {
        (10, 1.0, theme::border())
    };
    c.fill(rect, RADIUS, theme::rgba(theme::BLACK, 70));
    c.fill(rect, RADIUS, theme::rgba(theme::WHITE, light));
    c.outline(rect, RADIUS, line, edge);
    if focused && osk.in_field() {
        c.outline(rect, RADIUS, 2.0, theme::accent());
    }
    let (left, cy, room) = (x + 20.0, y + h / 2.0, w - 60.0);
    let (before, after) = osk.display_split();
    // The caret stays in sight: a long text moves out on the left.
    let mut before = before.as_str();
    while c.text_width(before, SIZE, Weight::Medium) > room {
        let mut chars = before.chars();
        chars.next();
        before = chars.as_str();
    }
    let text = format!("{before}{after}");
    let (shown, color, weight) = if text.is_empty() {
        (placeholder, theme::text3(), Weight::Regular)
    } else {
        (text.as_str(), theme::text(), Weight::Medium)
    };
    let shown = c.fit(shown, room, SIZE, weight);
    c.text(left, cy, Align2::LEFT_CENTER, &shown, SIZE, color, weight);
    if focused {
        let gap = if text.is_empty() { -2.0 } else { 2.0 };
        let cx = left + c.text_width(before, SIZE, Weight::Medium) + gap;
        let half = SIZE * 0.62;
        c.segment((cx, cy - half), (cx, cy + half), 2.0, theme::accent());
    }
}

/// The on-screen keyboard's keys. Pill keys; the focused key is a solid
/// accent pill.
#[allow(clippy::too_many_arguments)]
pub fn keys(c: &Canvas, osk: &Osk, x: f32, y: f32, w: f32, focused: bool, id: &str) {
    let rows = osk.rows();
    let (fr, fc) = osk.focus();
    let gap = 7.0;
    let unit = (w - gap * (ROW_UNITS as f32 - 1.0)) / ROW_UNITS as f32;
    let key_h = 44.0;
    let mut held = None;
    let mut ky = y;
    for (ri, row) in rows.iter().enumerate() {
        let mut kx = x;
        for (ci, key) in row.iter().enumerate() {
            let kw = unit * key.width as f32 + gap * (key.width as f32 - 1.0);
            let is_focus = focused && ri == fr && ci == fc;
            let t = c.anim((id, ri, ci), if is_focus { 1.0 } else { 0.0 });
            let base = c.r(kx, ky, kw, key_h);
            let rect = base;
            let r = key_h / 2.0;
            let special = !matches!(key.kind, KeyKind::Char(_));
            let done = key.kind == KeyKind::Done;
            let fill = if done {
                theme::accent_a(70)
            } else if special {
                theme::rgba(theme::WHITE, 12)
            } else {
                theme::rgba(theme::WHITE, 24)
            };
            c.fill(rect, r, fill);
            focus_pill(c, rect, r, t);
            let ink = if t > 0.5 {
                theme::text()
            } else {
                theme::text2()
            };
            let (cx, cy) = c.to_design(rect.center());
            if is_focus {
                held = Some((cx, ky));
            }
            // Holding OK here gives more letters.
            if matches!(key.kind, KeyKind::Char(l) if !accents_of(l).is_empty()) {
                c.circle(cx + kw / 2.0 - 15.0, cy - 9.0, 2.0, ink);
            }
            if key.kind == KeyKind::Erase {
                c.closed(
                    &[
                        (cx + 11.0, cy - 8.0),
                        (cx - 4.0, cy - 8.0),
                        (cx - 12.0, cy),
                        (cx - 4.0, cy + 8.0),
                        (cx + 11.0, cy + 8.0),
                    ],
                    1.8,
                    ink,
                );
            } else {
                let size = if special { 14.0 } else { 18.0 };
                c.text(
                    cx,
                    cy,
                    Align2::CENTER_CENTER,
                    &key.label,
                    size,
                    ink,
                    if special {
                        Weight::Semibold
                    } else {
                        Weight::Medium
                    },
                );
            }
            kx += kw + gap;
        }
        ky += key_h + gap;
    }
    if let (Some((letters, chosen)), Some((cx, ky))) = (osk.accents(), held) {
        accents(c, letters, chosen, cx, ky - 66.0, (x, x + w));
    }
}

/// The accented letters over the key that is held, centred on `cx` and inside
/// of `edges`.
fn accents(c: &Canvas, letters: &str, chosen: usize, cx: f32, y: f32, edges: (f32, f32)) {
    let (cell, pad) = (56.0, 8.0);
    let w = cell * letters.chars().count() as f32 + 2.0 * pad;
    let x = (cx - w / 2.0).min(edges.1 - w).max(edges.0);
    c.sheet(c.r(x, y, w, 60.0), 30.0);
    for (i, letter) in letters.chars().enumerate() {
        let left = x + pad + cell * i as f32;
        let t = if i == chosen { 1.0 } else { 0.0 };
        focus_pill(c, c.r(left + 3.0, y + 8.0, cell - 6.0, 44.0), 22.0, t);
        c.text(
            left + cell / 2.0,
            y + 30.0,
            Align2::CENTER_CENTER,
            &letter.to_string(),
            20.0,
            if i == chosen {
                theme::text()
            } else {
                theme::text2()
            },
            Weight::Semibold,
        );
    }
}

/// On-screen keyboard with its text field (server address, user
/// name, password). `focused` = keyboard has focus.
#[allow(clippy::too_many_arguments)]
pub fn keyboard(
    c: &Canvas,
    osk: &Osk,
    x: f32,
    y: f32,
    w: f32,
    placeholder: &str,
    focused: bool,
    id: &str,
) {
    text_field(c, c.r(x, y, w, 54.0), osk, placeholder, focused);
    keys(c, osk, x, y + 68.0, w, focused, id);
}

/// Material 3 Expressive–style indeterminate indicator centred on (x, y):
/// a "snake" arc whose head races ahead and tail catches up while the
/// whole thing rotates, drawn as a gentle wave around the circle.
pub fn spinner(c: &Canvas, x: f32, y: f32, r: f32, now: f64) {
    use std::f32::consts::TAU;
    let period = 1.6_f64;
    let cycle = (now / period).floor() as f32;
    let p = ((now % period) / period) as f32;
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let span = 0.72 * TAU; // how far the head runs ahead per cycle
    let base = cycle * span + now as f32 * TAU * 0.22;
    let head = base + ease(p * 2.0) * span;
    let tail = base + ease(p * 2.0 - 1.0) * span;
    let (a0, a1) = (tail, head + 0.12 * TAU);
    let stroke = (r * 0.2).max(2.5);
    let amp = r * 0.07;
    let waves = 9.0;
    let steps = 48;
    let pts: Vec<(f32, f32)> = (0..=steps)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            let rr = r + amp * (a * waves - now as f32 * 6.0).sin();
            (x + rr * a.cos(), y + rr * a.sin())
        })
        .collect();
    c.ring(x, y, r, stroke * 0.55, theme::rgba(theme::WHITE, 16));
    c.polyline(&pts, stroke, theme::accent());
    for &(px, py) in [pts[0], pts[pts.len() - 1]].iter() {
        c.circle(px, py, stroke / 2.0, theme::accent());
    }
}

/// A status line with a small spinner in front while `busy`.
pub fn busy_line(c: &Canvas, x: f32, y: f32, text: &str, busy: bool, now: f64) {
    let mut tx = x;
    if busy {
        spinner(c, x + 8.0, y, 8.0, now);
        tx += 26.0;
    }
    if !text.is_empty() {
        c.text(
            tx,
            y,
            Align2::LEFT_CENTER,
            text,
            14.0,
            if busy { theme::text2() } else { theme::text3() },
            Weight::Regular,
        );
    }
}

/// A sign-in code in the middle of the screen, in its parts ("QZY-PCK-NJB":
/// three pills), each letter well apart. It shrinks to fit `max_w`. `k` (0..1)
/// is how far it has appeared.
pub fn code(c: &Canvas, code: &str, y: f32, max_w: f32, k: f32) {
    let (size, step, pad, gap) = code_layout(code, max_w);
    let parts: Vec<&str> = code.split('-').filter(|p| !p.is_empty()).collect();
    let widths: Vec<f32> = parts
        .iter()
        .map(|p| p.chars().count() as f32 * step + 2.0 * pad)
        .collect();
    let total = widths.iter().sum::<f32>() + gap * (parts.len().saturating_sub(1)) as f32;
    let mut x = 640.0 - total / 2.0;
    let h = size * 2.0;
    for (pi, (part, w)) in parts.iter().zip(&widths).enumerate() {
        let ki = (k * 1.6 - pi as f32 * 0.12).clamp(0.0, 1.0);
        let r = c.r(x, y - 12.0 * (1.0 - ki), *w, h);
        c.fill(r, 18.0, theme::rgba(theme::WHITE, (18.0 * ki) as u8));
        c.top_highlight(r, 18.0, theme::rgba(theme::WHITE, (140.0 * ki) as u8));
        c.outline(r, 18.0, 1.0, theme::rgba(theme::WHITE, (40.0 * ki) as u8));
        let (_, cy) = c.to_design(r.center());
        for (ci, ch) in part.chars().enumerate() {
            c.text(
                x + pad + step * (ci as f32 + 0.5),
                cy,
                Align2::CENTER_CENTER,
                &ch.to_string(),
                size,
                theme::rgba(theme::INK, (255.0 * ki) as u8),
                Weight::Semibold,
            );
        }
        if pi + 1 < parts.len() {
            // The dash between parts, as on the code people read.
            c.fill(
                c.r(x + w + gap / 2.0 - 7.0, cy - 1.5, 14.0, 3.0),
                1.5,
                theme::rgba(theme::WHITE, (90.0 * ki) as u8),
            );
        }
        x += w + gap;
    }
}

/// How big to draw a sign-in code so it fits `max_w`: (letter size,
/// space per letter, padding inside a part, gap between parts).
fn code_layout(code: &str, max_w: f32) -> (f32, f32, f32, f32) {
    let parts = code.split('-').filter(|p| !p.is_empty()).count().max(1) as f32;
    let letters = code.chars().filter(|c| *c != '-').count().max(1) as f32;
    // At full size: letters 40, 44 apart, 18 padding, 36 between parts.
    let full = letters * 44.0 + parts * 36.0 + (parts - 1.0) * 36.0;
    let k = (max_w / full).min(1.0);
    (40.0 * k, 44.0 * k, 18.0 * k, 36.0 * k)
}

/// A small light that says "something new here". Its colour is never the
/// accent, so it stands out beside any selection.
pub fn notice_dot(c: &Canvas, x: f32, y: f32) {
    const AMBER: theme::Rgb = (251, 191, 36);
    c.glow(x, y, 15.0, AMBER, 120);
    c.circle(x, y, 4.5, theme::rgb(AMBER));
}

/// Page title.
pub fn title(c: &Canvas, x: f32, y: f32, text: &str, size: f32) {
    c.text(
        x,
        y,
        Align2::LEFT_TOP,
        text,
        size,
        theme::text(),
        Weight::Semibold,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_codes_fit() {
        // Google's usual code: full size, inside the 680 wide area.
        let (size, step, pad, gap) = code_layout("QZY-PCK-NJB", 680.0);
        assert_eq!(size, 40.0);
        assert!(9.0 * step + 3.0 * 2.0 * pad + 2.0 * gap <= 680.0);
        // A longer one shrinks to fit.
        let code = "ABCD-EFGH-IJKL-MNOP";
        let (size, step, pad, gap) = code_layout(code, 680.0);
        assert!(size < 40.0);
        assert!(16.0 * step + 4.0 * 2.0 * pad + 3.0 * gap <= 680.0 + 0.01);
    }

    #[test]
    fn focus_colors_preserve_translucent_endpoints() {
        let quiet = Color32::from_rgba_unmultiplied(255, 255, 255, 160);
        let focused = Color32::WHITE;
        assert_eq!(mix(quiet, focused, 0.0), quiet);
        assert_eq!(mix(quiet, focused, 1.0), focused);
        assert_eq!(mix(quiet, quiet, 0.5), quiet);
    }
}
