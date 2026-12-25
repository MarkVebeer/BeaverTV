//! Drawing for the Jellyfin screens: the state in `catfyn_core::fin::Fin`,
//! nothing else. From Catfyn (MIT, see `crates/catfyn-core/LICENSE`).
//!
//! The look: a softly blurred backdrop of whatever has focus, cross-faded
//! when it changes and darkened with gradients so that the text reads; a
//! frosted pill tab bar whose accent pill slides with focus; rows of rounded
//! cards that lift and glow under focus, fading up one after another.

mod details;
mod settings;
mod sign_in;

use super::settings::Settings;
use catfyn_core::fin::{self, DetailAction, Fin, LibraryPage, Screen, SeriesArea, SignInStep, Tab};
use catfyn_core::jellyfin::{self as jf, Accounts, Item, Kind};
use catfyn_core::scan::Scan;
use eframe::egui::{Align2, Color32, Rect, TextureId};
use std::cell::RefCell;
use std::collections::HashMap;
use tv_ui::canvas::Canvas;
use tv_ui::icons;
use tv_ui::images::Images;
use tv_ui::motion;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ButtonStyle};

type C = Canvas;

/// Server pictures: URL → cached file (`None` = failed), and the URLs the
/// frame wanted but did not have (the app downloads them).
pub struct FinPics<'a> {
    pub images: &'a Images,
    pub cache: &'a HashMap<String, Option<String>>,
    pub wanted: &'a RefCell<Vec<String>>,
}

impl FinPics<'_> {
    pub fn get(&self, c: &C, url: &str) -> Option<TextureId> {
        self.get_sized(c, url, 1600)
    }

    pub fn get_full(&self, c: &C, url: &str) -> Option<TextureId> {
        self.get_sized(c, url, 3840)
    }

    /// Only if it has been downloaded for something else already.
    fn get_if_here(&self, c: &C, url: &str) -> Option<TextureId> {
        self.cache.contains_key(url).then(|| self.get(c, url))?
    }

    fn get_sized(&self, c: &C, url: &str, max_side: u32) -> Option<TextureId> {
        match self.cache.get(url) {
            Some(Some(path)) => self.images.get_art(&c.ctx, path, max_side),
            Some(None) => None,
            None => {
                let mut w = self.wanted.borrow_mut();
                if !w.iter().any(|u| u == url) {
                    w.push(url.to_string());
                }
                None
            }
        }
    }
}

/// The item as loaded, or with `server` filled in when it was made by hand.
fn sourced<'a>(server: &str, it: &'a Item) -> std::borrow::Cow<'a, Item> {
    if it.server.is_empty() {
        std::borrow::Cow::Owned(Item {
            server: server.to_string(),
            ..it.clone()
        })
    } else {
        std::borrow::Cow::Borrowed(it)
    }
}

/// Landscape picture of an item for a card (episode still, else backdrop).
fn wide_url(server: &str, it: &Item) -> String {
    jf::wide_url(&sourced(server, it), jf::CARD_WIDE)
}

/// The poster of an item for a card.
fn poster_url(server: &str, it: &Item) -> String {
    jf::poster_url(&sourced(server, it), jf::CARD_POSTER)
}

fn backdrop_url(server: &str, it: &Item) -> Option<String> {
    jf::backdrop_url(&sourced(server, it), BACKDROP_BLUR)
}

/// Soft blur of the backdrop art (server-side): enough that the
/// text floats on it, not so much that the picture is lost.
const BACKDROP_BLUR: u32 = 2;

/// Corner radius of the cards.
const RADIUS: f32 = 24.0;

/// Space between a row's title and its cards: the focused card lifts and
/// grows, and must not touch the title.
const ROW_GAP: f32 = 40.0;

fn focus_t(c: &C, id: impl std::hash::Hash + std::fmt::Debug, focused: bool) -> f32 {
    c.anim(id, if focused { 1.0 } else { 0.0 })
}

/// Full-screen backdrop: the (blurred) art of what has focus, cross-faded
/// from the previous one, darkened with smooth left and bottom gradients.
fn backdrop(c: &C, pics: &FinPics, server: &str, it: Option<&Item>) {
    let dark = theme::BG_BOTTOM;
    let url = it.and_then(|i| backdrop_url(server, i));
    // A slow, barely-there drift so the picture breathes.
    let drift = ((c.ctx.input(|i| i.time) * 0.08).sin() * 6.0) as f32;
    let place = c.r(-8.0 + drift, -6.0, 1296.0, 732.0);
    // Without art for this one the last picture fades out, rather than stay
    // behind another film.
    c.backdrop("fin", place, 255, url.as_deref(), |u| pics.get_full(c, u));
    // Reading light: dark on the left, dark at the bottom, a veil over all.
    c.hgradient(
        c.r(0.0, 0.0, 880.0, 720.0),
        theme::rgba(dark, 225),
        theme::rgba(dark, 0),
    );
    c.vgradient(
        c.r(0.0, 260.0, 1280.0, 460.0),
        theme::rgba(dark, 0),
        theme::rgba(dark, 235),
    );
    c.vgradient(
        c.r(0.0, 0.0, 1280.0, 120.0),
        theme::rgba(dark, 150),
        theme::rgba(dark, 0),
    );
    c.fill(c.screen, 0.0, theme::rgba(dark, 60));
}

/// A card with a picture (or a monogram while it loads). Focus lifts it with a
/// soft shadow and a sheen, unfocused it is flat.
#[allow(clippy::too_many_arguments)]
fn card(c: &C, pics: &FinPics, url: &str, x: f32, y: f32, w: f32, h: f32, t: f32, label: &str) {
    let rect = widgets::lifted(c, c.r(x, y, w, h), t);
    let radius = RADIUS.min(h / 4.0);
    widgets::focus_lift(c, rect, radius, t);
    picture(c, pics, url, None, rect, radius, label);
    widgets::focus_sheen(c, rect, radius, t);
}

/// The picture of a card. `before` is a smaller one of the same thing: it
/// shows until `url` is here.
fn picture(
    c: &C,
    pics: &FinPics,
    url: &str,
    before: Option<&str>,
    rect: Rect,
    radius: f32,
    label: &str,
) {
    c.fill(rect, radius, theme::rgba(theme::BG_TOP, 210));
    let before = before.and_then(|u| pics.get_if_here(c, u));
    if let Some(tex) = before {
        c.image_rounded(rect, radius, tex, Color32::WHITE);
    }
    if let Some(tex) = pics.get(c, url) {
        let k = c.appear(("fin-pic", url), 0.35);
        c.image_rounded(
            rect,
            radius,
            tex,
            Color32::from_white_alpha((255.0 * k) as u8),
        );
    } else if before.is_none() {
        c.fill(rect, radius, theme::glass());
        let (rx, ry) = c.to_design(rect.min);
        let (rw, rh) = c.dsize(rect);
        let mono: String = label.chars().take(1).collect::<String>().to_uppercase();
        c.text(
            rx + rw / 2.0,
            ry + rh / 2.0,
            Align2::CENTER_CENTER,
            &mono,
            rh * 0.3,
            theme::text3(),
            Weight::Semibold,
        );
    }
    c.frost_edge(rect, radius, 0.5);
}

/// Accent disc with a check in a card's corner: watched to the end
/// (Jellyfin's own badge).
fn watched_badge(c: &C, cx: f32, cy: f32, r: f32) {
    c.circle(cx, cy, r + 2.0, theme::rgba(theme::BLACK, 90));
    c.circle(cx, cy, r, theme::accent());
    icons::draw(c, "check", cx, cy, r, theme::on_accent());
}

/// A card's watched state: the progress line along the bottom while part
/// way through, the badge once finished.
fn card_state(c: &C, it: &Item, x: f32, y: f32, w: f32, h: f32) {
    if it.played {
        watched_badge(c, x + w - 16.0, y + 16.0, 11.0);
    } else if let Some(p) = it.progress() {
        widgets::progress_line(c, x + 12.0, y + h - 14.0, w - 24.0, p);
    }
}

/// How far a list `total` long moves, so that what is `long` at `at` shows in
/// the middle of the `room` there is.
fn scroll_to(at: f32, long: f32, total: f32, room: f32) -> f32 {
    (at + (long - room) / 2.0).clamp(0.0, (total - room).max(0.0))
}

/// Brand, the pill tab bar (Home · each library · Search; the accent pill slides
/// with focus) and the account button.
fn header(c: &C, f: &Fin, accounts: &Accounts) {
    let libs = f.header_libraries();
    let tabs = f.tabs();
    let place = |tab: &Tab| tabs.iter().position(|t| t == tab);
    let focus = f.header.then(|| place(&f.header_tab)).flatten();
    let k = 1.0 - (1.0 - c.appear("fin-header", 0.4)).powi(3);
    let y = 26.0 - 14.0 * (1.0 - k);
    icons::draw(c, "jellyfin", 76.0, y + 26.0, 32.0, theme::text());
    c.text(
        100.0,
        y + 26.0,
        Align2::LEFT_CENTER,
        "Jellyfin",
        22.0,
        theme::text(),
        Weight::Semibold,
    );
    let labels: Vec<&str> = std::iter::once("Home")
        .chain(libs.iter().map(|l| l.name.as_str()))
        .chain(std::iter::once("Search"))
        .collect();
    // The account button first, so the tabs can keep clear of it: they sit in
    // the middle of the screen when there is room, else further left.
    let acct = accounts.active();
    let name = acct.map_or("Account", |a| {
        if a.user_name.is_empty() {
            "Account"
        } else {
            a.user_name.as_str()
        }
    });
    let incognito = acct.is_some_and(|a| a.incognito);
    let acct_w = c.text_width(name, 16.0, Weight::Semibold) + if incognito { 118.0 } else { 96.0 };
    let right_edge = 1216.0 - acct_w;
    let tabs_w: f32 = labels.iter().map(|l| widgets::tab_width(c, l)).sum::<f32>()
        + 6.0 * (labels.len() as f32 + 1.0);
    // Clear of the "Jellyfin" mark on the left and of the right side.
    let (left, right) = (200.0, right_edge - 20.0);
    let cx = 640.0_f32.min(right - tabs_w / 2.0).max(left + tabs_w / 2.0);
    // Many libraries do not fit. The bar moves with the focus then.
    let at = focus.filter(|i| *i < labels.len()).or(place(&f.tab));
    let at = at.unwrap_or(0).min(labels.len() - 1);
    let width = |label: &&str| widgets::tab_width(c, label) + 6.0;
    let before: f32 = labels[..at].iter().map(width).sum();
    let scroll = scroll_to(before, width(&labels[at]) + 6.0, tabs_w, right - left);
    let scroll = c.anim("fin-tabs-scroll", scroll);
    let bar = if tabs_w > right - left {
        &c.clipped(left - 4.0, 0.0, right - left + 8.0, 100.0)
            .translated(-scroll, 0.0)
    } else {
        c
    };
    widgets::tab_bar(
        bar,
        "fin-tabs",
        cx,
        y,
        52.0,
        &labels,
        place(&f.tab),
        focus.filter(|i| *i < labels.len()),
        focus.is_some_and(|i| i >= labels.len()),
    );
    // Cut off softly where the bar goes on.
    let edge = |x: f32, from: u8, to: u8| {
        let shade = |a| theme::rgba(theme::BG_BOTTOM, a);
        c.hgradient(c.r(x, y, 44.0, 52.0), shade(from), shade(to));
    };
    if scroll > 1.0 {
        edge(left - 4.0, 255, 0);
    }
    if scroll < tabs_w - (right - left) - 1.0 {
        edge(right - 40.0, 0, 255);
    }
    // Account button, top right.
    let Some(a) = acct else { return };
    let w = acct_w;
    // The button opens the settings: a gear says so.
    let rect = c.r(1216.0 - w, y + 2.0, w, 48.0);
    let t = focus_t(c, "fin-acct", f.header && f.header_tab == Tab::Account);
    c.glass(rect, 24.0);
    widgets::focus_pill(c, rect, 24.0, t);
    let x = 1216.0 - w;
    let cy = y + 26.0;
    // The initial's disc swaps colours on the accent pill.
    let (disc, ink) = (theme::accent(), theme::on_accent());
    c.circle(x + 26.0, cy, 15.0, widgets::mix(disc, ink, t));
    c.text(
        x + 26.0,
        cy,
        Align2::CENTER_CENTER,
        &name.chars().take(1).collect::<String>().to_uppercase(),
        15.0,
        widgets::mix(ink, disc, t),
        Weight::Semibold,
    );
    c.text(
        x + 50.0,
        cy,
        Align2::LEFT_CENTER,
        name,
        16.0,
        theme::text(),
        Weight::Semibold,
    );
    if a.incognito {
        icons::draw(c, "lock", x + w - 52.0, cy, 15.0, theme::text2());
    }
    icons::draw(c, "gear", x + w - 26.0, cy, 16.0, theme::text2());
}

/// Spotlight text: title, fact pills, overview, progress and the action
/// OK takes (Resume / Play / Open), at (x, y). `now_k` fades/slides it in.
fn hero_text(c: &C, it: &Item, x: f32, y: f32, w: f32, now_k: f32) {
    let a = |v: f32| (v * now_k) as u8;
    let slide = 16.0 * (1.0 - now_k);
    let title = c.fit(it.title(), w, 44.0, Weight::Semibold);
    c.text(
        x - slide,
        y,
        Align2::LEFT_TOP,
        &title,
        44.0,
        theme::rgba(theme::INK, a(255.0)),
        Weight::Semibold,
    );
    fact_pills(c, it, x - slide * 0.6, y + 62.0, w, now_k);
    if !it.overview.is_empty() {
        let text: String = it.overview.chars().take(230).collect();
        c.paragraph(
            x - slide * 0.3,
            y + 106.0,
            w,
            &text,
            15.5,
            theme::rgba(theme::INK, a(150.0)),
            Weight::Regular,
        );
    }
    // What OK does: an accent chip, with the progress line beside it.
    let action = match (it.progress(), it.kind()) {
        (Some(_), _) => "Resume",
        (None, Kind::Series | Kind::Collection | Kind::Library | Kind::Season | Kind::Other) => {
            "Open"
        }
        _ => "Play",
    };
    let aw = c.text_width(action, 14.0, Weight::Semibold) + 50.0;
    let ay = y + 172.0;
    let chip = c.r(x, ay, aw, 34.0);
    c.fill(chip, 17.0, theme::rgba(theme::accent_rgb(), a(235.0)));
    c.rounded_gradient(chip, 17.0, theme::WHITE, a(40.0), 0);
    let on = theme::on_accent();
    let on = Color32::from_rgba_unmultiplied(on.r(), on.g(), on.b(), a(255.0));
    icons::draw(c, "play", x + 20.0, ay + 17.0, 9.0, on);
    c.text(
        x + 32.0,
        ay + 17.0,
        Align2::LEFT_CENTER,
        action,
        14.0,
        on,
        Weight::Semibold,
    );
    if let Some(p) = it.progress() {
        widgets::progress_line(c, x + aw + 18.0, ay + 14.5, 200.0, p);
        if let Some(r) = it.runtime {
            let left = ((r - it.position) / 60.0).round().max(0.0) as u32;
            c.text(
                x + aw + 230.0,
                ay + 17.0,
                Align2::LEFT_CENTER,
                &format!("{left} min left"),
                13.0,
                theme::rgba(theme::INK, a(150.0)),
                Weight::Medium,
            );
        }
    }
}

/// Facts as small frosted pills (episode / year, runtime, age rating,
/// score).
fn fact_pills(c: &C, it: &Item, x: f32, y: f32, w: f32, k: f32) {
    let a = |v: f32| (v * k) as u8;
    let mut px = x;
    let mut pills = it.pills();
    if it.kind() == Kind::Episode && !it.name.is_empty() {
        let name = c.fit(&it.name, w * 0.6, 14.0, Weight::Semibold);
        pills.insert(1.min(pills.len()), name);
    }
    for p in pills {
        let pw = c.text_width(&p, 14.0, Weight::Semibold) + 26.0;
        if px + pw > x + w {
            break;
        }
        let rect = c.r(px, y, pw, 30.0);
        c.fill(rect, 15.0, theme::rgba(theme::BG_TOP, a(140.0)));
        c.fill(rect, 15.0, theme::rgba(theme::WHITE, a(22.0)));
        c.outline(rect, 15.0, 1.0, theme::rgba(theme::WHITE, a(30.0)));
        c.text(
            px + pw / 2.0,
            y + 15.0,
            Align2::CENTER_CENTER,
            &p,
            14.0,
            theme::rgba(theme::INK, a(225.0)),
            Weight::Semibold,
        );
        px += pw + 8.0;
    }
}

pub fn draw(c: &C, f: &Fin, accounts: &Accounts, settings: &Settings, pics: &FinPics, now: f64) {
    let server = accounts.active().map(|a| a.server.as_str()).unwrap_or("");
    match f.screen() {
        Some(Screen::Browse) | None if f.tab == Tab::Search => {
            draw_search(c, f, accounts, pics, server, now);
        }
        Some(Screen::Browse) | None => match f.library() {
            Some(page) => draw_library(c, f, page, accounts, pics, server, now),
            None => draw_browse(c, f, accounts, pics, server, now),
        },
        Some(Screen::Connect { servers, index, .. }) => {
            sign_in::draw_connect(c, f, servers, *index, now)
        }
        Some(Screen::Address { osk, .. }) => sign_in::draw_entry(
            c,
            f,
            "Server address",
            "For example 192.168.1.20 or jellyfin.lan:8096",
            osk,
            false,
            now,
        ),
        Some(Screen::QuickConnect {
            server: s,
            code,
            index,
        }) => sign_in::draw_quick_connect(c, s, code, *index, now),
        Some(Screen::SignIn {
            server: s,
            step,
            osk,
            busy,
            ..
        }) => {
            let (title, ph) = match step {
                SignInStep::User => (format!("Sign in to {}", s.name), "User name"),
                SignInStep::Password => (format!("Sign in to {}", s.name), "Password"),
            };
            sign_in::draw_entry(c, f, &title, ph, osk, *busy, now)
        }
        Some(Screen::Series {
            series,
            seasons,
            season,
            episodes,
            area,
            index,
        }) => draw_series(
            c,
            pics,
            server,
            series,
            seasons,
            *season,
            episodes,
            fin::series_area(*area, seasons),
            *index,
            now,
        ),
        Some(Screen::Details(page)) => details::draw_details(c, pics, server, page, now),
        Some(Screen::Settings { index, menu, asks }) => {
            settings::draw_settings(c, accounts, settings, *index, *menu, *asks)
        }
    }
}

/// Something that failed to load: what went wrong, and how to try again. `ok`:
/// the focus is where OK does that.
fn failed(c: &C, e: &str, ok: bool) {
    let hint = if e == fin::EXPIRED {
        "Press OK to sign in again"
    } else {
        "Press OK to try again"
    };
    icons::draw(c, "refresh", 640.0, 320.0, 30.0, theme::text3());
    c.text(
        640.0,
        370.0,
        Align2::CENTER_CENTER,
        e,
        20.0,
        theme::text2(),
        Weight::Medium,
    );
    if !ok {
        return;
    }
    c.text(
        640.0,
        404.0,
        Align2::CENTER_CENTER,
        hint,
        16.0,
        theme::text3(),
        Weight::Regular,
    );
}

fn draw_browse(c: &C, f: &Fin, accounts: &Accounts, pics: &FinPics, server: &str, now: f64) {
    let rows = f.rows();
    let shown = f.home_item();
    backdrop(c, pics, server, shown.as_ref());
    header(c, f, accounts);
    match &f.home {
        Scan::Busy | Scan::Idle => {
            widgets::spinner(c, 640.0, 380.0, 22.0, now);
            return;
        }
        Scan::Failed(e) => {
            failed(c, e, f.header_tab == f.tab);
            return;
        }
        Scan::Done(_) => {}
    }
    if rows.is_empty() {
        c.text(
            640.0,
            360.0,
            Align2::CENTER_CENTER,
            "This account has nothing to watch yet",
            20.0,
            theme::text2(),
            Weight::Medium,
        );
        return;
    }
    if let Some(it) = &shown {
        let k = 1.0 - (1.0 - c.appear(("fin-hero", &it.id), 0.3)).powi(3);
        hero_text(c, it, 64.0, 104.0, 640.0, k);
    }
    // The focused row's top sits at y = 352; others scroll.
    let focus = (!f.header).then_some(f.row);
    let col = |row: usize| f.cols.get(row).copied().unwrap_or(0);
    let list = c.clipped(0.0, 342.0, 1280.0, 378.0);
    draw_rows(
        &list,
        pics,
        server,
        "home",
        &rows,
        (f.row, focus),
        col,
        352.0,
    );
}

/// Rows of cards from `top` down, scrolled to the row `at`. `focus`: the row
/// with the selected card. Search results have their names below, since
/// nothing else on the page says them.
#[allow(clippy::too_many_arguments)]
fn draw_rows(
    list: &C,
    pics: &FinPics,
    server: &str,
    id: &str,
    rows: &[fin::Row],
    (at, focus): (usize, Option<usize>),
    col: impl Fn(usize) -> usize,
    top: f32,
) {
    let names = id == "search";
    // Episodes have a still, not a poster.
    let is_wide = |r: &fin::Row| {
        let stills = r.items.first().is_some_and(|i| i.kind() == Kind::Episode);
        r.libraries || r.continues() || (names && stills)
    };
    let row_h = |r: &fin::Row| match (is_wide(r), names) {
        (true, false) => 208.0,
        (true, true) => 222.0,
        (_, false) => 282.0,
        (_, true) => 312.0,
    };
    let mut offsets = Vec::with_capacity(rows.len());
    let mut acc = 0.0;
    for r in rows {
        offsets.push(acc);
        acc += row_h(r);
    }
    let target = offsets.get(at).copied().unwrap_or(0.0);
    let scroll = list.anim(("fin-rows", id), target);
    for (ri, r) in rows.iter().enumerate() {
        let y = top + offsets[ri] - scroll;
        if y > 720.0 || y + row_h(r) < top - 52.0 {
            continue;
        }
        let row_focus = focus == Some(ri);
        // Rows fade up one after another when the page opens.
        let rise =
            1.0 - (1.0 - list.appear(("fin-row-in", id, ri), 0.35 + 0.1 * ri as f32)).powi(3);
        let y = y + 24.0 * (1.0 - rise);
        let tr = list.anim(("fin-row-t", id, ri), if row_focus { 1.0 } else { 0.0 });
        // Clear of the ring around a selected card.
        list.text(
            64.0,
            y - 6.0,
            Align2::LEFT_TOP,
            &r.title,
            17.0 + 1.5 * tr,
            Color32::from_rgba_unmultiplied(
                theme::INK.0,
                theme::INK.1,
                theme::INK.2,
                ((150.0 + 105.0 * tr) * rise) as u8,
            ),
            Weight::Semibold,
        );
        let wide = is_wide(r);
        let (w, h, gap) = if wide {
            (240.0, 135.0, 22.0)
        } else {
            (150.0, 225.0, 20.0)
        };
        let col = col(ri);
        let visible = ((1216.0 - 64.0) / (w + gap)) as usize;
        let first = col.saturating_sub(visible.saturating_sub(1));
        let sx = list.anim(("fin-row-x", id, ri), first as f32 * (w + gap));
        for (ci, it) in r.items.iter().enumerate() {
            let x = 64.0 + ci as f32 * (w + gap) - sx;
            if x > 1280.0 || x + w < 0.0 {
                continue;
            }
            let t = focus_t(list, ("fin-card", id, ri, ci), row_focus && col == ci);
            let url = if wide {
                wide_url(server, it)
            } else {
                poster_url(server, it)
            };
            card(list, pics, &url, x, y + ROW_GAP, w, h, t, &it.name);
            if r.libraries {
                list.text(
                    x + 16.0,
                    y + ROW_GAP + h - 22.0,
                    Align2::LEFT_CENTER,
                    &list.fit(&it.name, w - 32.0, 17.0, Weight::Semibold),
                    17.0,
                    theme::text(),
                    Weight::Semibold,
                );
            } else {
                card_state(list, it, x, y + ROW_GAP, w, h);
            }
            if names {
                card_name(list, it, x + w / 2.0, y + ROW_GAP + h, w, t);
            }
        }
    }
}

/// The name under a card `w` wide: (x, y) is the middle of its lower edge.
fn card_name(c: &C, it: &Item, x: f32, y: f32, w: f32, t: f32) {
    let name = match it.episode_label() {
        Some(number) => format!("{} · {number}", it.title()),
        None => it.name.clone(),
    };
    c.text(
        x,
        y + 12.0,
        Align2::CENTER_TOP,
        &c.fit(&name, w + 8.0, 14.0, Weight::Medium),
        14.0,
        widgets::mix(theme::text2(), theme::text(), t),
        Weight::Medium,
    );
}

/// The keyboard with the first results below it, or the results alone while
/// they have the focus. Like YouTube's search.
fn draw_search(c: &C, f: &Fin, accounts: &Accounts, pics: &FinPics, server: &str, now: f64) {
    let search = &f.search;
    let focused = search.focused_item().filter(|_| !f.header);
    backdrop(c, pics, server, focused);
    header(c, f, accounts);
    let enter = c.entrance("fin-search", search.in_results, motion::PAGE);
    let c = &c.translated(0.0, 14.0 * (1.0 - enter)).opacity(enter);
    let rows = search.results.items();
    let col = |row: usize| search.col(row);
    if search.in_results {
        // What was searched. Up from the first row goes back to it.
        let field = c.r(380.0, 92.0, 520.0, 46.0);
        c.fill(field, 23.0, theme::rgba(theme::WHITE, 16));
        c.outline(field, 23.0, 1.0, theme::rgba(theme::WHITE, 22));
        let text = c.fit(search.osk.text(), 440.0, 18.0, Weight::Medium);
        let x = 640.0 - (c.text_width(&text, 18.0, Weight::Medium) + 26.0) / 2.0;
        icons::draw(c, "search", x + 8.0, 115.0, 15.0, theme::text3());
        c.text(
            x + 26.0,
            115.0,
            Align2::LEFT_CENTER,
            &text,
            18.0,
            theme::text(),
            Weight::Medium,
        );
        let focus = (!f.header).then_some(search.row);
        let list = c.clipped(0.0, 154.0, 1280.0, 566.0);
        draw_rows(
            &list,
            pics,
            server,
            "search",
            rows,
            (search.row, focus),
            col,
            172.0,
        );
        return;
    }
    let on_keys = !f.header;
    widgets::keyboard(
        c,
        &search.osk,
        320.0,
        104.0,
        640.0,
        "Search Jellyfin",
        on_keys,
        "fin-search-osk",
    );
    let note = |text: &str| {
        c.text(
            640.0,
            530.0,
            Align2::CENTER_CENTER,
            text,
            18.0,
            theme::text2(),
            Weight::Medium,
        );
    };
    match &search.results {
        Scan::Idle => {}
        Scan::Busy => widgets::spinner(c, 640.0, 540.0, 18.0, now),
        Scan::Failed(e) => note(e),
        Scan::Done(_) if rows.is_empty() => note("Nothing found"),
        Scan::Done(_) => {
            draw_rows(c, pics, server, "search", rows, (0, None), col, 486.0);
            c.text(
                1216.0,
                480.0,
                Align2::RIGHT_TOP,
                "Down for results",
                14.0,
                theme::text3(),
                Weight::Regular,
            );
        }
    }
}

fn draw_library(
    c: &C,
    f: &Fin,
    page: &LibraryPage,
    accounts: &Accounts,
    pics: &FinPics,
    server: &str,
    now: f64,
) {
    let (items, index) = (&page.items, page.index);
    let all = items.items();
    let focused = all.get(index).filter(|_| !f.header);
    backdrop(c, pics, server, focused);
    header(c, f, accounts);
    let libs = f.header_libraries();
    let lib = libs
        .iter()
        .find(|l| matches!(&f.tab, Tab::Library(id) if *id == l.id));
    let (y0, k) = {
        let k = 1.0 - (1.0 - c.appear(("fin-lib-in", &f.tab), 0.35)).powi(3);
        (112.0, k)
    };
    // The title of the selected poster, or of the library.
    let title = focused.map(Item::title).or(lib.map(|l| l.name.as_str()));
    if let Some(title) = title {
        let a = (255.0 * k) as u8;
        c.text(
            64.0,
            y0 - 10.0 * (1.0 - k),
            Align2::LEFT_TOP,
            &c.fit(title, 1152.0, 30.0, Weight::Semibold),
            30.0,
            theme::rgba(theme::INK, a),
            Weight::Semibold,
        );
        let mut px = 64.0;
        let pills = focused.map(Item::pills).unwrap_or_default();
        for p in pills.into_iter().take(4) {
            let pw = c.text_width(&p, 13.0, Weight::Semibold) + 22.0;
            let rect = c.r(px, y0 + 44.0, pw, 26.0);
            c.fill(rect, 13.0, theme::rgba(theme::WHITE, (26.0 * k) as u8));
            c.text(
                px + pw / 2.0,
                y0 + 57.0,
                Align2::CENTER_CENTER,
                &p,
                13.0,
                theme::rgba(theme::INK, (210.0 * k) as u8),
                Weight::Semibold,
            );
            px += pw + 8.0;
        }
    }
    match items {
        Scan::Busy | Scan::Idle => return widgets::spinner(c, 640.0, 380.0, 22.0, now),
        Scan::Failed(e) => {
            failed(c, e, f.header_tab == f.tab);
            return;
        }
        Scan::Done(v) if v.is_empty() => {
            c.text(
                640.0,
                360.0,
                Align2::CENTER_CENTER,
                "Nothing here yet",
                20.0,
                theme::text2(),
                Weight::Medium,
            );
            return;
        }
        _ => {}
    }
    let (w, h, gx, gy) = (150.0, 225.0, 50.4, 60.0);
    let cols = fin::GRID_COLS;
    let row = index / cols;
    let scroll = c.anim(("fin-lib-scroll", &f.tab), row as f32 * (h + gy));
    let list = c.clipped(0.0, 180.0, 1280.0, 540.0);
    for (i, it) in all.iter().enumerate() {
        let x = 64.0 + (i % cols) as f32 * (w + gx);
        let y = 212.0 + (i / cols) as f32 * (h + gy) - scroll;
        if y > 720.0 || y + h < 160.0 {
            continue;
        }
        let rise = 1.0
            - (1.0 - list.appear(("fin-lib-row-in", i / cols), 0.3 + 0.08 * (i / cols) as f32))
                .powi(3);
        let y = y + 20.0 * (1.0 - rise);
        let t = focus_t(
            &list,
            ("fin-lib", &f.tab, i),
            focused.is_some() && i == index,
        );
        card(
            &list,
            pics,
            &poster_url(server, it),
            x,
            y,
            w,
            h,
            t,
            &it.name,
        );
        list.text(
            x + w / 2.0,
            y + h + 14.0,
            Align2::CENTER_TOP,
            &list.fit(&it.name, w + 20.0, 14.5, Weight::Medium),
            14.5,
            widgets::mix(theme::text2(), theme::text(), t),
            Weight::Medium,
        );
        card_state(&list, it, x, y, w, h);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_series(
    c: &C,
    pics: &FinPics,
    server: &str,
    series: &Item,
    seasons: &Scan<Item>,
    season: usize,
    episodes: &Scan<Item>,
    area: SeriesArea,
    index: usize,
    now: f64,
) {
    let bd = Item {
        backdrop_item: Some(series.id.clone()),
        ..series.clone()
    };
    backdrop(c, pics, server, Some(&bd));
    let k = 1.0 - (1.0 - c.appear(("fin-series-in", &series.id), 0.35)).powi(3);
    brand(c, k);
    c.text(
        64.0 - 12.0 * (1.0 - k),
        100.0,
        Align2::LEFT_CENTER,
        &c.fit(series.title(), 880.0, 34.0, Weight::Semibold),
        34.0,
        theme::rgba(theme::INK, (255.0 * k) as u8),
        Weight::Semibold,
    );
    // The switch for all of it, at the end of the title's line.
    let label = match seasons {
        Scan::Failed(_) => "Try again",
        _ => DetailAction::Watched.label(series),
    };
    let w = button_width(c, label);
    let focused = area == SeriesArea::Button;
    let t = focus_t(c, "fin-series-act", focused);
    page_button(c, c.r(1216.0 - w, 76.0, w, 48.0), label, focused, t);
    if series.played {
        let title_w = c.text_width(series.title(), 34.0, Weight::Semibold);
        watched_badge(c, 64.0 + title_w.min(880.0) + 26.0, 101.0, 11.0);
    }
    // Seasons as chips. They move when there are more than fit.
    let names = seasons.items().iter().enumerate().map(|(k, s)| {
        if s.name.is_empty() {
            format!("Season {}", k + 1)
        } else {
            s.name.clone()
        }
    });
    let chips: Vec<(String, f32)> = names
        .map(|name| {
            let width = widgets::filter_chip_width(c, &name);
            (name, width)
        })
        .collect();
    let length = |chips: &[(String, f32)]| chips.iter().map(|(_, w)| w + 12.0).sum::<f32>();
    let long = chips.get(season).map_or(0.0, |(_, w)| *w);
    let before = length(&chips[..season.min(chips.len())]);
    let scroll = scroll_to(before, long, length(&chips) - 12.0, 1152.0);
    let mut x = 64.0 - c.anim(("fin-season-scroll", &series.id), scroll);
    for (k, (label, w)) in chips.into_iter().enumerate() {
        let t = focus_t(
            c,
            ("fin-season", k),
            area == SeriesArea::Seasons && k == season,
        );
        let rect = c.r(x, 138.0, w, 44.0);
        widgets::filter_chip(c, rect, &label, k == season, t);
        x += w + 12.0;
    }
    if matches!(seasons, Scan::Busy) || matches!(episodes, Scan::Busy) {
        widgets::spinner(c, 640.0, 420.0, 22.0, now);
        return;
    }
    if let Scan::Failed(e) = seasons {
        return failed(c, e, true);
    }
    if let Scan::Failed(e) = episodes {
        return failed(c, e, area == SeriesArea::Seasons);
    }
    let eps = episodes.items();
    let (rh, gap) = (126.0, 14.0);
    let scroll = c.anim("fin-ep-scroll", index.saturating_sub(2) as f32 * (rh + gap));
    let list = c.clipped(0.0, 200.0, 1280.0, 520.0);
    for (i, e) in eps.iter().enumerate() {
        let y = 210.0 + i as f32 * (rh + gap) - scroll;
        if y > 720.0 || y + rh < 190.0 {
            continue;
        }
        let t = focus_t(
            &list,
            ("fin-ep", i),
            area == SeriesArea::Episodes && i == index,
        );
        let rise = 1.0 - (1.0 - list.appear(("fin-ep-in", i), 0.3 + 0.06 * i as f32)).powi(3);
        let y = y + 20.0 * (1.0 - rise);
        // The shared row focus: accent fill and ring.
        let rect = list.r(64.0, y, 1152.0, rh);
        list.fill(rect, RADIUS, theme::rgba(theme::BG_TOP, 150));
        list.fill(rect, RADIUS, theme::rgba(theme::WHITE, 10));
        list.frost_edge(rect, RADIUS, 0.6);
        widgets::focus_pill(&list, rect, RADIUS, t);
        card(
            &list,
            pics,
            &wide_url(server, e),
            76.0,
            y + 12.0,
            182.0,
            102.0,
            0.0,
            &e.name,
        );
        // Watched state: how far, as a line over the still and
        // "12 min left" after the title; a check badge once finished.
        let label = match e.episode {
            Some(n) => format!("{n}. {}", e.name),
            None => e.name.clone(),
        };
        let mut title_w = 860.0;
        if e.played {
            watched_badge(&list, 76.0 + 182.0 - 16.0, y + 12.0 + 16.0, 11.0);
        } else if let Some(p) = e.progress() {
            widgets::progress_line(&list, 88.0, y + 12.0 + 102.0 - 12.0, 158.0, p);
            if let Some(left) = e.time_left() {
                let lw = list.text_width(&left, 14.0, Weight::Medium) + 24.0;
                let fitted = list.fit(&label, 860.0 - lw - 12.0, 18.0, Weight::Semibold);
                let lx = 280.0 + list.text_width(&fitted, 18.0, Weight::Semibold) + 12.0;
                list.fill(
                    list.r(lx, y + 17.0, lw, 22.0),
                    11.0,
                    theme::rgba(theme::WHITE, 28),
                );
                list.text(
                    lx + lw / 2.0,
                    y + 28.0,
                    Align2::CENTER_CENTER,
                    &left,
                    14.0,
                    theme::text2(),
                    Weight::Medium,
                );
                title_w = 860.0 - lw - 12.0;
            }
        }
        list.text(
            280.0,
            y + 28.0,
            Align2::LEFT_CENTER,
            &list.fit(&label, title_w, 18.0, Weight::Semibold),
            18.0,
            theme::text(),
            Weight::Semibold,
        );
        let ov: String = e.overview.chars().take(150).collect();
        list.text(
            280.0,
            y + 60.0,
            Align2::LEFT_CENTER,
            &list.fit(&ov, 900.0, 14.5, Weight::Regular),
            14.5,
            theme::text2(),
            Weight::Regular,
        );
    }
}

fn button_width(c: &C, label: &str) -> f32 {
    c.text_width(label, 16.0, Weight::Semibold) + 52.0
}

fn page_button(c: &C, rect: Rect, label: &str, focused: bool, t: f32) {
    let style = if focused {
        ButtonStyle::Primary
    } else {
        ButtonStyle::Secondary
    };
    widgets::button(c, rect, label, style, t);
}

/// The small brand mark, top left, on screens without the tab bar.
fn brand(c: &C, k: f32) {
    let a = (255.0 * k) as u8;
    icons::draw(c, "jellyfin", 76.0, 52.0, 28.0, theme::rgba(theme::INK, a));
    c.text(
        98.0,
        52.0,
        Align2::LEFT_CENTER,
        "Jellyfin",
        19.0,
        theme::rgba(theme::INK, (200.0 * k) as u8),
        Weight::Semibold,
    );
}
