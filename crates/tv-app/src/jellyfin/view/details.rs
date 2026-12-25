//! The page of one title: what it is, its buttons, who made it, and more like
//! it.

use super::*;
use catfyn_core::fin::Details;
use catfyn_core::jellyfin::Person;
use eframe::egui::pos2;
use eframe::egui::text::LayoutJob;

/// Where the overview ends at the latest, and the buttons start.
const BUTTONS_Y: f32 = 330.0;
/// Posters in the rows that have names.
const POSTER: (f32, f32) = (150.0, 225.0);

/// A title's page: what it is and the buttons at once, then who made it and
/// more like it (or what is in the collection) when the server has answered.
/// The page scrolls up for the posters at the bottom.
pub(super) fn draw_details(c: &C, pics: &FinPics, server: &str, page: &Details, now: f64) {
    let item = &page.item;
    backdrop(c, pics, server, Some(item));
    let k = 1.0 - (1.0 - c.appear(("fin-details-in", &item.id), 0.4)).powi(3);
    // From top to bottom, as far as there is something to show.
    let about_y = BUTTONS_Y + 74.0;
    let lines = about_lines(&page.about);
    let cast_y = about_y + 28.0 * lines.len() as f32 + 10.0;
    let titles_y = if page.about.cast.is_empty() {
        cast_y
    } else {
        cast_y + 148.0
    };
    let posters_y = titles_y + 48.0;
    let low = posters_y + POSTER.1 + 44.0 - 720.0;
    let scroll = c.anim(
        ("fin-details-scroll", &item.id),
        if page.in_titles { low.max(0.0) } else { 0.0 },
    );
    brand(c, k * (1.0 - scroll / 40.0).clamp(0.0, 1.0));
    let c = &c.translated(0.0, -scroll);
    let text_w = draw_details_art(c, pics, server, item, 24.0 * (1.0 - k));
    // It scrolls out through the edge of the screen.
    let fade = (1.0 - scroll / 120.0).clamp(0.0, 1.0);
    draw_details_text(&c.opacity(fade), item, text_w, k);

    let mut x = 64.0;
    for action in page.actions() {
        let label = page.label(action);
        let w = button_width(c, label);
        let focused = !page.in_titles && action == page.focused();
        let t = focus_t(c, ("fin-act", action as u8), focused);
        let rect = c.r(x, BUTTONS_Y + 16.0 * (1.0 - k), w, 54.0);
        page_button(c, rect, label, focused, t);
        x += w + 14.0;
    }
    // These come in later: they fade in where nothing was.
    if !lines.is_empty() {
        let c = &c.opacity(c.appear(("fin-about", &item.id), 0.4));
        for (i, (label, value)) in lines.iter().enumerate() {
            let y = about_y + 28.0 * i as f32;
            let color = theme::text3();
            c.text(
                64.0,
                y,
                Align2::LEFT_TOP,
                label,
                15.0,
                color,
                Weight::Medium,
            );
            let value = c.fit(value, text_w - 90.0, 15.0, Weight::Medium);
            let color = theme::text();
            c.text(
                154.0,
                y,
                Align2::LEFT_TOP,
                &value,
                15.0,
                color,
                Weight::Medium,
            );
        }
    }
    if !page.about.cast.is_empty() {
        let c = &c.opacity(c.appear(("fin-cast", &item.id), 0.4));
        row_title(c, cast_y, "Cast", 0.0);
        draw_cast(c, pics, server, &page.about.cast, cast_y + 32.0);
    }
    let collection = page.is_collection();
    let title = match collection {
        true => "In this collection",
        false => "More like this",
    };
    match &page.titles {
        Scan::Done(list) if !list.is_empty() => {
            let c = &c.opacity(c.appear(("fin-titles", &item.id), 0.4));
            let t = focus_t(c, "fin-titles-t", page.in_titles);
            row_title(c, titles_y, title, t);
            draw_titles(c, pics, server, page, posters_y);
        }
        Scan::Busy => widgets::spinner(c, 640.0, posters_y + 60.0, 20.0, now),
        Scan::Done(_) if collection => note(c, titles_y, "Nothing in this collection yet"),
        Scan::Failed(e) => note(c, titles_y, e),
        _ => {}
    }
}

/// A line where a row of posters would start.
fn note(c: &C, y: f32, text: &str) {
    c.text(
        64.0,
        y,
        Align2::LEFT_TOP,
        text,
        17.0,
        theme::text2(),
        Weight::Medium,
    );
}

/// The poster at the right (an episode's still), and the room it leaves for
/// the text.
fn draw_details_art(c: &C, pics: &FinPics, server: &str, item: &Item, dy: f32) -> f32 {
    let full = sourced(server, item);
    let (url, card, w, h) = if item.kind() == Kind::Episode {
        let url = jf::wide_url(&full, jf::PAGE_WIDE);
        (url, wide_url(server, item), 400.0, 225.0)
    } else {
        let url = jf::poster_url(&full, jf::PAGE_POSTER);
        (url, poster_url(server, item), 240.0, 360.0)
    };
    let (x, y) = (1216.0 - w, 96.0);
    // Not a card: it cannot have the focus.
    let rect = c.r(x, y + dy, w, h);
    c.soft_shadow(rect, RADIUS, 16.0, 12.0, theme::rgba(theme::BLACK, 130));
    picture(c, pics, &url, Some(&card), rect, RADIUS, &item.name);
    card_state(c, item, x, y + dy, w, h);
    1216.0 - w - 48.0 - 64.0
}

/// Title, facts, overview, and how much is left.
fn draw_details_text(c: &C, item: &Item, w: f32, k: f32) {
    let ink = |a: f32| theme::rgba(theme::INK, (a * k) as u8);
    let x = 64.0 - 16.0 * (1.0 - k);
    // A long title gets smaller before it is cut.
    let fits = |size: &f32| c.text_width(item.title(), *size, Weight::Semibold) <= w;
    let size = [44.0, 38.0, 32.0].into_iter().find(fits).unwrap_or(32.0);
    let title = c.fit(item.title(), w, size, Weight::Semibold);
    c.text(
        x,
        122.0,
        Align2::LEFT_CENTER,
        &title,
        size,
        ink(255.0),
        Weight::Semibold,
    );
    fact_pills(c, item, x, 158.0, w, k);
    // As many lines as there is room for.
    let font = c.font(15.5, Weight::Regular);
    let mut job = LayoutJob::simple(item.overview.clone(), font, ink(165.0), c.len(w));
    job.wrap.max_rows = 4;
    let text = c.painter.layout_job(job);
    c.painter.galley(c.p(x, 204.0), text, ink(165.0));
    if let Some(p) = item.progress() {
        let y = BUTTONS_Y - 28.0;
        widgets::progress_line(c, 64.0, y, 240.0, p);
        if let Some(left) = item.time_left() {
            let color = ink(150.0);
            c.text(
                320.0,
                y + 2.5,
                Align2::LEFT_CENTER,
                &left,
                13.0,
                color,
                Weight::Medium,
            );
        }
    }
}

/// "Genres" and "Director", as far as they are known.
fn about_lines(about: &jf::About) -> Vec<(&'static str, String)> {
    let director = match about.directors.len() {
        1 => "Director",
        _ => "Directors",
    };
    [("Genres", &about.genres), (director, &about.directors)]
        .into_iter()
        .filter(|(_, list)| !list.is_empty())
        .map(|(label, list)| (label, list.join(", ")))
        .collect()
}

/// The title of a row, brighter while the row has focus.
fn row_title(c: &C, y: f32, title: &str, t: f32) {
    c.text(
        64.0,
        y,
        Align2::LEFT_TOP,
        title,
        17.0 + 1.5 * t,
        widgets::mix(theme::text2(), theme::text(), t),
        Weight::Semibold,
    );
}

/// Who plays in it: round portraits with the name and the character, as many
/// as fit.
fn draw_cast(c: &C, pics: &FinPics, server: &str, cast: &[Person], y: f32) {
    const FIT: usize = 9;
    const R: f32 = 32.0;
    let step = 1152.0 / FIT as f32;
    for (i, person) in cast.iter().take(FIT).enumerate() {
        let x = 64.0 + step * i as f32;
        let rect = c.r(x, y, 2.0 * R, 2.0 * R);
        c.fill(rect, R, theme::rgba(theme::BG_TOP, 210));
        c.fill(rect, R, theme::glass());
        let url = person
            .has_picture
            .then(|| jf::image_url(server, &person.id, "Primary", 240));
        if let Some(face) = url.as_ref().and_then(|u| pics.get(c, u)) {
            // Portraits are 2:3 with the face in the upper part.
            let crop = Rect::from_min_max(pos2(0.0, 0.04), pos2(1.0, 0.04 + 2.0 / 3.0));
            let k = c.appear(("fin-face", &person.id), 0.35);
            let tint = Color32::from_white_alpha((255.0 * k) as u8);
            c.image_rounded_uv(rect, R, face, crop, tint);
        } else {
            let initial: String = person.name.chars().take(1).collect();
            c.text(
                x + R,
                y + R,
                Align2::CENTER_CENTER,
                &initial.to_uppercase(),
                22.0,
                theme::text3(),
                Weight::Semibold,
            );
        }
        c.frost_edge(rect, R, 0.5);
        let line = |dy: f32, text: &str, size: f32, color: Color32| {
            let text = c.fit(text, step - 14.0, size, Weight::Medium);
            c.text(
                x,
                y + dy,
                Align2::LEFT_TOP,
                &text,
                size,
                color,
                Weight::Medium,
            );
        };
        line(2.0 * R + 8.0, &person.name, 13.5, theme::text());
        line(2.0 * R + 26.0, &person.role, 12.5, theme::text3());
    }
}

/// The posters at the bottom of a page, with their names.
fn draw_titles(c: &C, pics: &FinPics, server: &str, page: &Details, y: f32) {
    let (w, h) = POSTER;
    let step = w + 20.0;
    let visible = (1152.0 / step) as usize;
    let first = page.col.saturating_sub(visible.saturating_sub(1));
    let sx = c.anim(("fin-titles-x", &page.item.id), first as f32 * step);
    for (i, it) in page.titles.items().iter().enumerate() {
        let x = 64.0 + i as f32 * step - sx;
        if x > 1280.0 || x + w < 0.0 {
            continue;
        }
        let focused = page.in_titles && i == page.col;
        let t = focus_t(c, ("fin-title", &page.item.id, i), focused);
        card(c, pics, &poster_url(server, it), x, y, w, h, t, &it.name);
        card_state(c, it, x, y, w, h);
        card_name(c, it, x + w / 2.0, y + h, w, t);
    }
}
