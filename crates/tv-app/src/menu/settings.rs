//! The settings page: every setting that belongs to no section, in groups. The
//! groups are on the left, the rows of the selected one on the right.

use super::{Menu, Place, Row, Task, VERSION};
use crate::home;
use eframe::egui::Align2;
use std::time::Duration;
use tv_input::Action;
use tv_ui::canvas::Canvas;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ListRow, RowKind};

pub(super) struct Group {
    title: &'static str,
    icon: &'static str,
    pub(super) rows: &'static [Row],
}

pub(super) const GROUPS: [Group; 4] = [
    Group {
        title: "Picture and sound",
        icon: "hdr",
        rows: &[Row::Upscaling, Row::MatchRate, Row::Passthrough],
    },
    Group {
        title: "Start and screen",
        icon: "tv",
        rows: &[Row::Autostart, Row::OpenAt, Row::Dim],
    },
    Group {
        title: "Phone remote",
        icon: "phone",
        rows: &[Row::Remote],
    },
    Group {
        title: "Updates and about",
        icon: "download",
        rows: &[Row::Update],
    },
];
pub(super) const UPDATES: usize = 3;

const LEFT: f32 = 64.0;
const GROUP_W: f32 = 320.0;
const ROWS_X: f32 = 424.0;
const ROWS_W: f32 = 1216.0 - ROWS_X;
const ROW_H: f32 = 72.0;

impl Menu {
    pub(super) fn press_settings(&mut self, action: Action) -> Option<Task> {
        if matches!(action, Action::Home | Action::Options) {
            self.close();
            return None;
        }
        let rows = GROUPS[self.group].rows;
        let Some(at) = self.row else {
            match action {
                Action::Up => self.group = self.group.saturating_sub(1),
                Action::Down => self.group = (self.group + 1).min(GROUPS.len() - 1),
                Action::Right | Action::Ok => self.row = Some(0),
                // To the tile that led here.
                Action::Back => self.place = Place::Quick,
                _ => {}
            }
            return None;
        };
        match action {
            Action::Up => self.row = Some(at.saturating_sub(1)),
            Action::Down => self.row = Some((at + 1).min(rows.len() - 1)),
            Action::Back => self.row = None,
            Action::Ok => return self.choose(rows[at]),
            Action::Left | Action::Right => {
                let turned = self.turn_row(rows[at], action == Action::Right);
                if turned.is_none() && action == Action::Left {
                    self.row = None;
                }
                return turned;
            }
            _ => {}
        }
        None
    }

    /// The whole page, instead of the home screen.
    pub fn draw_settings(&self, c: &Canvas) {
        widgets::title(c, LEFT, 32.0, "Settings", 34.0);
        home::clock(c);
        for (i, group) in GROUPS.iter().enumerate() {
            let here = i == self.group;
            let focused = here && self.row.is_none();
            let t = c.anim(("settings-group", i), if focused { 1.0 } else { 0.0 });
            let rect = c.r(LEFT, 122.0 + i as f32 * 66.0, GROUP_W, 56.0);
            if here {
                // Where the rows belong to, also while one of them is selected.
                c.fill(rect, widgets::ROW_RADIUS, theme::accent_a(60));
            }
            let row = ListRow {
                title: group.title,
                subtitle: "",
                value: "",
                kind: None,
                icon: Some(group.icon),
                disabled: false,
            };
            widgets::list_row(c, rect, &row, t);
            if i == UPDATES && self.has_update() {
                widgets::notice_dot(c, LEFT + GROUP_W - 24.0, 150.0 + i as f32 * 66.0);
            }
        }
        let shown = c.appear(("settings-rows", self.group), 0.2);
        self.draw_group(&c.opacity(shown));
        let (text, color) = match &self.error {
            Some(error) => (error.as_str(), theme::rgb(theme::DANGER)),
            None => ("Back leads to the menu", theme::text3()),
        };
        line(c, LEFT + 4.0, 672.0, text, color);
        // The light behind the page drifts slowly, as on the home screen.
        c.ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn draw_group(&self, c: &Canvas) {
        let group = &GROUPS[self.group];
        widgets::section(c, ROWS_X + 4.0, 130.0, group.title);
        for (i, row) in group.rows.iter().enumerate() {
            let focused = self.row == Some(i);
            let id = ("settings-row", self.group, i);
            let t = c.anim(id, if focused { 1.0 } else { 0.0 });
            let face = self.face(*row);
            let update = self.update_text();
            let (title, about) = match row {
                Row::Update if update.1.is_empty() => {
                    (update.0.as_str(), "Looks for a new version of the app")
                }
                Row::Update => (update.0.as_str(), update.1.as_str()),
                _ => (face.title, about(*row)),
            };
            let toggle = matches!(face.kind, Some(RowKind::Toggle(_)));
            let row = ListRow {
                title,
                subtitle: about,
                value: if toggle { "" } else { &face.value },
                kind: face.kind,
                icon: Some(face.icon),
                disabled: false,
            };
            let y = 150.0 + i as f32 * (ROW_H + 12.0);
            widgets::list_row(c, c.r(ROWS_X, y, ROWS_W, ROW_H), &row, t);
        }
        if self.group == UPDATES {
            let version = format!("BeaverTV {VERSION}");
            line(c, ROWS_X + 4.0, 254.0, &version, theme::text2());
            let log = r"Log: %LOCALAPPDATA%\BeaverTV\logs";
            line(c, ROWS_X + 4.0, 278.0, log, theme::text3());
        }
    }
}

fn line(c: &Canvas, x: f32, y: f32, text: &str, color: eframe::egui::Color32) {
    c.text(x, y, Align2::LEFT_CENTER, text, 14.0, color, Weight::Medium);
}

/// What a setting does, in one sentence.
fn about(row: Row) -> &'static str {
    match row {
        Row::Upscaling => "Draws videos that are smaller than the screen with more detail",
        Row::MatchRate => "The screen takes the frame rate of the video, so films move evenly",
        Row::Passthrough => "Jellyfin sends Dolby and DTS to the amplifier as they are",
        Row::Autostart => "The app opens when the PC starts",
        Row::OpenAt => "What the app shows first",
        Row::Dim => "The home screen goes dark when no button is pressed",
        Row::Remote => "Your phone as a remote, in the browser",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::quick::SPOTS;

    #[test]
    fn every_setting_has_one_place_and_a_sentence() {
        let rows: Vec<Row> = GROUPS.iter().flat_map(|g| g.rows).copied().collect();
        for (i, row) in rows.iter().enumerate() {
            assert!(!rows[..i].contains(row), "{row:?} is there twice");
            assert!(*row == Row::Update || !about(*row).is_empty(), "{row:?}");
        }
        // The tiles are only a shorter way to the same settings.
        for tile in &SPOTS[..5] {
            assert!(rows.contains(tile), "{tile:?}");
        }
        assert_eq!(GROUPS[UPDATES].rows, [Row::Update]);
    }
}
