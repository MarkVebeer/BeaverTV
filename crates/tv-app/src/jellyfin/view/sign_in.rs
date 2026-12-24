//! Adding a server and signing in to it.

use super::{C, focus_t};
use catfyn_core::fin::{self, Fin};
use catfyn_core::jellyfin as jf;
use catfyn_core::osk::Osk;
use catfyn_core::scan::Scan;
use eframe::egui::{Align2, Color32};
use tv_ui::icons;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ButtonStyle, ListRow, RowKind};

/// Rows that fit in the "Add a server" panel.
const CONNECT_ROWS: usize = 4;

pub(super) fn draw_connect(c: &C, f: &Fin, servers: &Scan<jf::Server>, index: usize, now: f64) {
    let panel = c.r(300.0, 90.0, 680.0, 540.0);
    c.glass(panel, 32.0);
    icons::draw(c, "jellyfin", 640.0, 140.0, 56.0, theme::text());
    c.text(
        640.0,
        192.0,
        Align2::CENTER_CENTER,
        "Add a server",
        26.0,
        theme::text(),
        Weight::Semibold,
    );
    let mut rows: Vec<(&str, &str, &str)> = servers
        .items()
        .iter()
        .map(|s| (s.name.as_str(), s.address.as_str(), "tv"))
        .collect();
    rows.push(("Enter address", "", "plus"));
    let mut y = 236.0;
    if matches!(servers, Scan::Busy) {
        widgets::busy_line(c, 340.0, y + 6.0, "Looking for servers…", true, now);
        y += 44.0;
    } else if servers.items().is_empty() {
        let text = "No server found on this network";
        widgets::busy_line(c, 340.0, y + 6.0, text, false, now);
        y += 44.0;
    }
    // Row 0 of the state is the switch between server kinds, which only
    // exists with Plex.
    let focused = index.saturating_sub(1);
    let first = (focused + 1).saturating_sub(CONNECT_ROWS);
    for (k, (name, sub, icon)) in rows.iter().enumerate().skip(first).take(CONNECT_ROWS) {
        let t = focus_t(c, ("fin-srv", k), focused == k);
        widgets::list_row(
            c,
            c.r(340.0, y, 600.0, 62.0),
            &ListRow {
                title: name,
                subtitle: sub,
                value: "",
                kind: Some(if *icon == "tv" {
                    RowKind::Action
                } else {
                    RowKind::Primary
                }),
                icon: Some(icon),
                disabled: false,
            },
            t,
        );
        y += 72.0;
    }
    error_line(c, f, 604.0);
}

/// Same page as the YouTube sign-in: a code to enter on another device.
pub(super) fn draw_quick_connect(
    c: &C,
    server: &jf::Server,
    code: &Scan<String>,
    index: usize,
    now: f64,
) {
    let line = |y: f32, text: &str, size: f32, color: Color32, weight: Weight| {
        c.text(640.0, y, Align2::CENTER_CENTER, text, size, color, weight);
    };
    c.glass(c.r(250.0, 90.0, 780.0, 540.0), 32.0);
    icons::draw(c, "jellyfin", 640.0, 146.0, 56.0, theme::text());
    let title = c.fit(
        &format!("Sign in to {}", server.name),
        700.0,
        28.0,
        Weight::Semibold,
    );
    line(204.0, &title, 28.0, theme::text(), Weight::Semibold);
    match code {
        Scan::Done(v) if !v.is_empty() => {
            line(
                250.0,
                "On your phone or computer, open Jellyfin and go to",
                18.0,
                theme::text2(),
                Weight::Regular,
            );
            line(
                288.0,
                "Settings › Quick Connect",
                30.0,
                theme::accent(),
                Weight::Semibold,
            );
            line(
                326.0,
                "and enter this code",
                18.0,
                theme::text2(),
                Weight::Regular,
            );
            let k = 1.0 - (1.0 - c.appear("fin-quick", 0.4)).powi(3);
            widgets::code(c, &code_parts(&v[0]), 366.0, 680.0, k);
            let msg = "Waiting for you to enter it…";
            let w = c.text_width(msg, 16.0, Weight::Medium) + 30.0;
            widgets::busy_line(c, 640.0 - w / 2.0, 482.0, msg, true, now);
        }
        Scan::Failed(e) => {
            icons::draw(c, "refresh", 640.0, 340.0, 30.0, theme::text3());
            line(390.0, e, 19.0, theme::text2(), Weight::Medium);
        }
        _ => widgets::busy_line(c, 545.0, 380.0, "Getting a code…", true, now),
    }
    let actions = fin::quick_actions(code);
    let width = |label: &str| c.text_width(label, 18.0, Weight::Semibold) + 56.0;
    let total: f32 =
        actions.iter().map(|a| width(a)).sum::<f32>() + 16.0 * (actions.len() - 1) as f32;
    let mut x = 640.0 - total / 2.0;
    for (i, label) in actions.iter().enumerate() {
        let style = if i == index {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Secondary
        };
        let t = focus_t(c, ("fin-quick-act", label), i == index);
        widgets::button(c, c.r(x, 536.0, width(label), 54.0), label, style, t);
        x += width(label) + 16.0;
    }
}

/// "123456" as "123-456": easier to read across the room.
fn code_parts(code: &str) -> String {
    match code.split_at_checked(code.len() / 2) {
        Some((a, b)) if code.len() == 6 => format!("{a}-{b}"),
        _ => code.to_string(),
    }
}

fn error_line(c: &C, f: &Fin, y: f32) {
    if let Some(e) = &f.error {
        c.text(
            640.0,
            y,
            Align2::CENTER_CENTER,
            e,
            17.0,
            theme::rgb(theme::DANGER),
            Weight::Medium,
        );
    }
}

pub(super) fn draw_entry(
    c: &C,
    f: &Fin,
    title: &str,
    placeholder: &str,
    osk: &Osk,
    busy: bool,
    now: f64,
) {
    let panel = c.r(240.0, 110.0, 800.0, 480.0);
    c.glass(panel, 32.0);
    c.text(
        640.0,
        156.0,
        Align2::CENTER_CENTER,
        &c.fit(title, 700.0, 24.0, Weight::Semibold),
        24.0,
        theme::text(),
        Weight::Semibold,
    );
    widgets::keyboard(c, osk, 280.0, 196.0, 720.0, placeholder, !busy, "fin-osk");
    if busy {
        widgets::busy_line(c, 280.0, 554.0, "Signing in…", true, now);
    } else {
        error_line(c, f, 554.0);
    }
}
