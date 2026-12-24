//! The settings: the groups on the left, their rows on the right.

use super::{C, View, backdrop, ease, focus_t, mark};
use crate::skip::Mode;
use crate::youtube::tools::Step;
use cattube_core::scan::Scan;
use cattube_core::settings::{SettingRow, setting_groups, setting_rows};
use cattube_core::{community, player};
use eframe::egui::Align2;
use tv_ui::icons;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ListRow, RowKind};

/// Rows that fit in the panel.
const ROWS: usize = 7;

pub(super) fn draw_settings(c: &C, v: &View, index: usize, on_groups: bool, asks: bool) {
    backdrop(c, v, None);
    let k = ease(c, "tube-settings-in", 0.35);
    mark(c, 50.0, 52.0, 32.0, (255.0 * k) as u8);
    c.text(
        92.0,
        52.0,
        Align2::LEFT_CENTER,
        "YouTube",
        19.0,
        theme::rgba(theme::INK, 200),
        Weight::Semibold,
    );
    widgets::title(c, 50.0, 92.0, "Settings", 30.0);
    let rows = setting_rows(v.accounts.list.len(), v.prefs.sponsorblock);
    let groups = setting_groups(&rows);
    let shown = groups
        .iter()
        .position(|(_, r)| r.contains(&index))
        .unwrap_or(0);

    // The groups, a list on the left. The shown one is lit; with focus on
    // the list it also gets the focus pill.
    for (gi, (g, _)) in groups.iter().enumerate() {
        let y = 150.0 + gi as f32 * 54.0;
        let rect = c.r(40.0, y, 260.0, 46.0);
        let here = gi == shown;
        let t = focus_t(c, ("tube-set-group", gi), on_groups && here);
        if t > 0.01 {
            widgets::focus_pill(c, rect, 16.0, t);
        } else if here {
            c.fill(rect, 16.0, theme::rgba(theme::WHITE, 16));
        }
        let ink = if here || t > 0.5 {
            theme::text()
        } else {
            theme::text2()
        };
        icons::draw(c, g.icon(), 66.0, y + 23.0, 17.0, ink);
        c.text(
            90.0,
            y + 23.0,
            Align2::LEFT_CENTER,
            g.label(),
            17.0,
            ink,
            if here {
                Weight::Semibold
            } else {
                Weight::Medium
            },
        );
    }

    // The shown group's settings, in a panel on the right.
    let Some((group, range)) = groups.get(shown).cloned() else {
        return;
    };
    let at = index.saturating_sub(range.start);
    let panel = c.r(330.0, 140.0, 898.0, 552.0);
    c.glass(panel, 28.0);
    c.text(
        362.0,
        176.0,
        Align2::LEFT_CENTER,
        group.label(),
        22.0,
        theme::text(),
        Weight::Semibold,
    );
    if range.len() > ROWS {
        c.text(
            1196.0,
            176.0,
            Align2::RIGHT_CENTER,
            &format!("{} of {}", at + 1, range.len()),
            15.0,
            theme::text3(),
            Weight::Medium,
        );
    }
    let (x, w, h, step) = (354.0, 850.0, 60.0, 68.0);
    // Whole rows scroll away, so no half row shows under the title.
    let target = at.saturating_sub(5).min(range.len().saturating_sub(ROWS)) as f32 * step;
    let scroll = c.anim(("tube-settings-scroll", shown), target);
    let list = c.clipped(330.0, 204.0, 898.0, 480.0);
    let p = v.prefs;
    let mut y = 212.0 - scroll;
    for (i, row) in rows.iter().enumerate() {
        if !range.contains(&i) {
            continue;
        }
        let speed = format!("{}×", p.speed);
        let quality = player::resolution_label(p.max_height);
        let tools = match v.tools {
            Scan::Done(ready) => ready.first().map_or_else(String::new, |r| {
                let trouble = r.trouble.iter().map(|t| format!(" · {t}"));
                r.version.clone() + &trouble.collect::<String>()
            }),
            Scan::Failed(e) => e.clone(),
            _ => v
                .step
                .as_ref()
                .map_or_else(|| "Looking for a newer version…".into(), Step::to_string),
        };
        let (title, sub, value, kind, icon): (String, String, String, RowKind, &str) = match row {
            SettingRow::Account(i) => {
                let a = &v.accounts.list[*i];
                (
                    if a.name.is_empty() {
                        "YouTube account".into()
                    } else {
                        a.name.clone()
                    },
                    if asks && *i == index {
                        "Sign out? OK signs out, Back keeps the account".into()
                    } else {
                        "OK uses it · hold OK to sign out".into()
                    },
                    if *i == v.accounts.active {
                        "In use".into()
                    } else {
                        String::new()
                    },
                    RowKind::Action,
                    "youtube",
                )
            }
            SettingRow::AddAccount => (
                "Add an account".into(),
                "Sign in with a code".into(),
                String::new(),
                RowKind::Action,
                "plus",
            ),
            SettingRow::Quality => (
                "Highest quality".into(),
                "Lower plays smoother on slow connections".into(),
                quality,
                RowKind::Choice,
                "display",
            ),
            SettingRow::Codec => (
                "Preferred codec".into(),
                "VP9 suits most PCs, AV1 needs a newer graphics card".into(),
                p.codec.label().into(),
                RowKind::Choice,
                "media",
            ),
            SettingRow::Hdr => (
                "HDR".into(),
                "When the video and the TV have it".into(),
                String::new(),
                RowKind::Toggle(Some(p.hdr)),
                "spark",
            ),
            SettingRow::Buffer => (
                "Buffer".into(),
                "Bigger rides out a shaky connection, smaller uses less memory".into(),
                match p.buffer {
                    64 => "Small".into(),
                    768 => "Large".into(),
                    _ => "Medium".into(),
                },
                RowKind::Choice,
                "download",
            ),
            SettingRow::Region => (
                "Country".into(),
                "For recommendations, trending and news".into(),
                p.region.clone(),
                RowKind::Choice,
                "home",
            ),
            SettingRow::Speed => (
                "Speed".into(),
                "Also changed in the player, and kept".into(),
                speed,
                RowKind::Choice,
                "play",
            ),
            SettingRow::SubtitleLanguage => (
                "Subtitle language".into(),
                String::new(),
                match p.sub_lang.as_str() {
                    "en" => "English".into(),
                    "hu" => "Magyar".into(),
                    other => other.into(),
                },
                RowKind::Choice,
                "keyboard",
            ),
            SettingRow::Subtitles => (
                "Subtitles".into(),
                String::new(),
                String::new(),
                RowKind::Toggle(Some(p.subs_on)),
                "keyboard",
            ),
            SettingRow::Autoplay => (
                "When a video ends".into(),
                String::new(),
                p.autoplay.label().into(),
                RowKind::Choice,
                "refresh",
            ),
            SettingRow::SyncHistory => (
                "Sync watch history".into(),
                "Videos watched here count in your YouTube account".into(),
                String::new(),
                RowKind::Toggle(Some(p.sync_history)),
                "sync",
            ),
            SettingRow::SponsorBlock => (
                "Skip sponsors and more".into(),
                "Segments marked by SponsorBlock viewers".into(),
                String::new(),
                RowKind::Toggle(Some(p.sponsorblock)),
                "check",
            ),
            SettingRow::SkipMode => (
                "How to skip".into(),
                match p.skip {
                    Mode::Auto => "Jumps over them by itself".into(),
                    Mode::Manual => "Shows a button at the bottom right, OK skips".into(),
                },
                p.skip.label().into(),
                RowKind::Choice,
                "play",
            ),
            SettingRow::Category(ci) => {
                let (key, label, _) = community::CATEGORIES[*ci];
                (
                    label.into(),
                    String::new(),
                    String::new(),
                    RowKind::Toggle(Some(p.skips(key))),
                    "",
                )
            }
            SettingRow::LinkPhone => (
                "Link a phone".into(),
                "Pick and control videos from the YouTube app".into(),
                String::new(),
                RowKind::Action,
                "phone",
            ),
            SettingRow::UpdateYtDlp => (
                "Update the player".into(),
                tools,
                String::new(),
                RowKind::Action,
                "download",
            ),
        };
        let t = focus_t(&list, ("tube-set", i), index == i && !on_groups);
        let rect = list.r(x, y, w, h);
        widgets::list_row(
            &list,
            rect,
            &ListRow {
                title: &title,
                subtitle: &sub,
                value: &value,
                kind: Some(kind),
                icon: (!icon.is_empty()).then_some(icon),
                disabled: false,
            },
            t,
        );
        y += step;
    }
}
