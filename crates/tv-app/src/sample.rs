//! A section with made-up content. It holds the place of a section that is
//! not connected yet.

use crate::browse::{Browse, Row};
use crate::section::{Flow, Section};
use eframe::egui::{self, Align2, Rect};
use tv_input::Action;
use tv_ui::canvas::Canvas;
use tv_ui::theme::{self, Weight};
use tv_ui::{icons, motion, widgets};

const MARGIN: f32 = 64.0;
const TILE_W: f32 = 272.0;
const TILE_H: f32 = 153.0;
const STEP: f32 = TILE_W + 24.0;
const ROW_STEP: f32 = 262.0;
/// Top of the tiles in the selected row.
const ROW_TOP: f32 = 196.0;
const RADIUS: f32 = 24.0;

pub struct Sample {
    name: &'static str,
    icon: &'static str,
    browse: Browse,
    /// The page of the selected tile is open.
    item: bool,
}

impl Sample {
    pub fn new(name: &'static str, icon: &'static str, rows: &[(&str, usize)]) -> Self {
        let rows = rows
            .iter()
            .map(|&(title, count)| Row {
                title: title.into(),
                tiles: (1..=count).map(|n| format!("Sample {n}")).collect(),
            })
            .collect();
        Self {
            name,
            icon,
            browse: Browse::new(rows),
            item: false,
        }
    }

    fn draw_rows(&self, c: &Canvas) {
        let b = &self.browse;
        let scroll_y = c.anim((self.name, "rows"), b.row() as f32 * ROW_STEP);
        let list = c.clipped(-c.origin.x / c.s, 112.0, c.screen.width() / c.s, 640.0);
        for (r, row) in b.rows().iter().enumerate() {
            let y = ROW_TOP + r as f32 * ROW_STEP - scroll_y;
            if !(-ROW_STEP..720.0 + ROW_STEP).contains(&y) {
                continue;
            }
            let here = r == b.row();
            // Rows that scrolled past fade out instead of being cut.
            let past = list.anim((self.name, "past", r), f32::from(u8::from(r < b.row())));
            if past > 0.99 {
                continue;
            }
            let list = list.opacity(1.0 - past);
            list.text(
                MARGIN,
                y - 34.0,
                Align2::LEFT_CENTER,
                &row.title,
                18.0,
                if here { theme::text() } else { theme::text2() },
                Weight::Semibold,
            );
            // One tile stays visible before the selected one.
            let max = (row.tiles.len() as f32 * STEP - 24.0 + 2.0 * MARGIN - 1280.0).max(0.0);
            let target = ((b.col(r) as f32 - 1.0) * STEP).clamp(0.0, max);
            let scroll = list.anim((self.name, "scroll", r), target);
            for (i, title) in row.tiles.iter().enumerate() {
                let x = MARGIN + i as f32 * STEP - scroll;
                let focused = here && i == b.col(r);
                let t = list.anim((self.name, r, i), if focused { 1.0 } else { 0.0 });
                let rect = list.r(x, y, TILE_W, TILE_H);
                if !rect.expand(list.len(40.0)).intersects(c.screen) {
                    continue;
                }
                let rect = widgets::lifted(&list, rect, t);
                self.card(&list, rect, t, 40.0);
                list.text(
                    x + 4.0,
                    y + TILE_H + 22.0,
                    Align2::LEFT_CENTER,
                    title,
                    15.0,
                    widgets::mix(theme::text2(), theme::text(), t),
                    Weight::Medium,
                );
            }
        }
    }

    fn card(&self, c: &Canvas, rect: Rect, t: f32, icon: f32) {
        widgets::focus_lift(c, rect, RADIUS, t);
        c.fill(rect, RADIUS, theme::rgba(theme::BG_TOP, 175));
        c.fill(rect, RADIUS, theme::accent_a((30.0 + 40.0 * t) as u8));
        c.frost_edge(rect, RADIUS, 1.0);
        widgets::focus_sheen(c, rect, RADIUS, t);
        let (x, y) = c.to_design(rect.center());
        icons::draw(c, self.icon, x, y, icon, theme::accent_a(150));
    }

    fn draw_item(&self, c: &Canvas) {
        self.card(c, c.r(MARGIN, 180.0, 560.0, 315.0), 0.0, 84.0);
        widgets::title(c, 680.0, 196.0, self.browse.selected(), 44.0);
        c.text(
            682.0,
            274.0,
            Align2::LEFT_CENTER,
            &self.browse.rows()[self.browse.row()].title,
            18.0,
            theme::text2(),
            Weight::Regular,
        );
        widgets::button(
            c,
            c.r(680.0, 443.0, 150.0, 52.0),
            "Back",
            widgets::ButtonStyle::Primary,
            1.0,
        );
    }
}

impl Section for Sample {
    fn handle(&mut self, _ctx: &egui::Context, action: Action) -> Flow {
        // A long press has no menu here, so it is a plain OK.
        let ok = matches!(action, Action::Ok | Action::OkLong);
        if self.item {
            // The only button on this page is Back.
            self.item = !(ok || action == Action::Back);
        } else if action == Action::Back {
            return Flow::Leave;
        } else if ok {
            self.item = true;
        } else {
            self.browse.handle(action);
        }
        Flow::Stay
    }

    fn draw(&mut self, c: &Canvas, _now: f64) {
        c.glow(1000.0, 120.0, 760.0, theme::accent_rgb(), 34);
        widgets::title(c, MARGIN, 36.0, self.name, 34.0);
        c.text(
            1280.0 - MARGIN,
            56.0,
            Align2::RIGHT_CENTER,
            "Sample data",
            15.0,
            theme::text3(),
            Weight::Regular,
        );
        let enter = c.entrance((self.name, "page"), self.item, motion::PAGE);
        let page = c.translated(0.0, 14.0 * (1.0 - enter)).opacity(enter);
        if self.item {
            self.draw_item(&page);
        } else {
            self.draw_rows(&page);
        }
    }
}
