//! The settings page.

use super::{C, brand, focus_t, scroll_to};
use crate::jellyfin::settings::Settings;
use crate::skip::Mode;
use catfyn_core::fin;
use catfyn_core::jellyfin::Accounts;
use eframe::egui::Align2;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ListRow, RowKind};

/// The settings: the accounts (each opens Use / Incognito / Sign out),
/// "Add an account", and playback. Only what someone changes in a media app.
pub(super) fn draw_settings(
    c: &C,
    accounts: &Accounts,
    settings: &Settings,
    index: usize,
    menu: Option<(usize, usize)>,
    asks: bool,
) {
    let k = 1.0 - (1.0 - c.appear("fin-settings-in", 0.35)).powi(3);
    brand(c, k);
    widgets::title(c, 64.0, 100.0, "Settings", 30.0);
    let accs = accounts.list.len();
    let (x, w, h, step) = (64.0, 760.0, 62.0, 72.0);
    // More accounts than fit move the list. The playback rows come after a
    // heading.
    let row = index as f32 * step + if index > accs { 46.0 } else { 0.0 };
    let rows = (accs + fin::SETTINGS_EXTRA) as f32 * step + 46.0;
    let scroll = c.anim("fin-settings-scroll", scroll_to(row, h, rows, 506.0));
    let page = c;
    let c = &page
        .clipped(0.0, 140.0, 1280.0, 580.0)
        .translated(0.0, -scroll);
    let section = |y: f32, label: &str| widgets::section(c, x, y, label);
    let mut y = 166.0;
    section(y, "Accounts");
    y += 28.0;
    let item = |y: f32, i: usize, row: &ListRow| {
        let t = focus_t(c, ("fin-set", i), menu.is_none() && index == i);
        let rect = c.r(x, y, w, h);
        widgets::list_row(c, rect, row, t);
    };
    for (i, a) in accounts.list.iter().enumerate() {
        let title = if a.user_name.is_empty() {
            "Account".to_string()
        } else {
            a.user_name.clone()
        };
        let sub = if a.server_name.is_empty() {
            a.server.clone()
        } else {
            a.server_name.clone()
        };
        let value = match (i == accounts.active, a.incognito) {
            (true, true) => "In use · Incognito",
            (true, false) => "In use",
            (false, true) => "Incognito",
            (false, false) => "",
        };
        item(
            y,
            i,
            &ListRow {
                title: &title,
                subtitle: &sub,
                value,
                kind: Some(RowKind::Action),
                icon: Some(if a.incognito { "lock" } else { "jellyfin" }),
                disabled: false,
            },
        );
        y += step;
    }
    item(
        y,
        accs + fin::SETTINGS_ADD,
        &ListRow {
            title: "Add an account",
            subtitle: "",
            value: "",
            kind: Some(RowKind::Action),
            icon: Some("plus"),
            disabled: false,
        },
    );
    y += step + 18.0;
    section(y, "Playback");
    y += 28.0;
    item(
        y,
        accs + fin::SETTINGS_AUTOPLAY,
        &ListRow {
            title: "Play next episode automatically",
            subtitle: "When the end credits start",
            value: if settings.autoplay { "On" } else { "Off" },
            kind: Some(RowKind::Toggle(Some(settings.autoplay))),
            icon: Some("play"),
            disabled: false,
        },
    );
    y += step;
    let secs = format!("{} s", settings.countdown);
    item(
        y,
        accs + fin::SETTINGS_COUNTDOWN,
        &ListRow {
            title: "Countdown",
            subtitle: "Before the next episode starts",
            value: &secs,
            kind: Some(RowKind::Choice),
            icon: Some("refresh"),
            disabled: !settings.autoplay,
        },
    );
    y += step;
    item(
        y,
        accs + fin::SETTINGS_SKIP,
        &ListRow {
            title: "Skip intros and recaps",
            subtitle: match settings.skip {
                Some(Mode::Auto) => "Jumps over them by itself",
                Some(Mode::Manual) => "Shows a button at the bottom right, OK skips",
                None => "Intros play in full",
            },
            value: settings.skip.map_or("Off", Mode::label),
            kind: Some(RowKind::Choice),
            icon: Some("play"),
            disabled: false,
        },
    );
    if let Some((i, opt)) = menu {
        let c = page;
        let m = widgets::modal(c, 480.0, 300.0);
        let (mx, my) = c.to_design(m.min);
        let name = accounts
            .list
            .get(i)
            .map(|a| a.user_name.as_str())
            .unwrap_or("");
        c.text(
            mx + 36.0,
            my + 46.0,
            Align2::LEFT_CENTER,
            &c.fit(name, 400.0, 22.0, Weight::Semibold),
            22.0,
            theme::text(),
            Weight::Semibold,
        );
        let incognito = accounts.list.get(i).is_some_and(|a| a.incognito);
        for (k, label) in fin::ACCOUNT_OPTIONS.iter().enumerate() {
            let t = focus_t(c, ("fin-accm", k), k == opt);
            let rect = c.r(mx + 32.0, my + 84.0 + k as f32 * 64.0, 416.0, 54.0);
            widgets::list_row(
                c,
                rect,
                &ListRow {
                    title: if k == 2 && asks { "Sign out?" } else { label },
                    subtitle: match k {
                        1 => "The server is not told what you watch",
                        2 if asks => "OK signs out, Back keeps the account",
                        _ => "",
                    },
                    value: "",
                    kind: Some(if k == 1 {
                        RowKind::Toggle(Some(incognito))
                    } else {
                        RowKind::Action
                    }),
                    icon: None,
                    disabled: false,
                },
                t,
            );
        }
    }
}
