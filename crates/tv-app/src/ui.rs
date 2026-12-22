//! Drawing. Sizes are in units of a 1920 x 1080 screen, scaled to the window.

use crate::motion::{FOCUS, Spring};
use crate::nav::{Nav, Screen, Section};
use crate::theme;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, Vec2, pos2, vec2,
};

const MARGIN: f32 = 96.0;
const HOME_TILE: Vec2 = vec2(528.0, 396.0);
const HOME_GAP: f32 = 72.0;
const TILE: Vec2 = vec2(384.0, 216.0);
const TILE_GAP: f32 = 40.0;
const ROW_PITCH: f32 = 420.0;
/// Top of the tiles in the first row.
const ROW_TOP: f32 = 290.0;

/// The highlight glides between tiles. It is always drawn at full strength,
/// so the selection stays visible while it moves.
struct Highlight {
    row: Spring,
    cols: Vec<Spring>,
}

impl Highlight {
    fn new(row: usize, cols: impl Iterator<Item = usize>, now: f64) -> Self {
        Self {
            row: Spring::new(row as f32, now),
            cols: cols.map(|c| Spring::new(c as f32, now)).collect(),
        }
    }
}

pub struct View {
    home: Spring,
    browse: Highlight,
    /// The section that `browse` belongs to.
    section: Section,
}

impl View {
    pub fn new(nav: &Nav, now: f64) -> Self {
        Self {
            home: Spring::new(nav.section_index() as f32, now),
            browse: Self::settled(nav, now),
            section: nav.section(),
        }
    }

    fn settled(nav: &Nav, now: f64) -> Highlight {
        let b = nav.browse();
        Highlight::new(b.row(), (0..b.rows().len()).map(|r| b.col(r)), now)
    }

    /// Draw the current screen. Returns true while something still moves.
    pub fn draw(&mut self, ui: &egui::Ui, nav: &Nav, now: f64) -> bool {
        let canvas = Canvas::new(ui);
        canvas.background(nav.section());
        if self.section != nav.section() {
            self.section = nav.section();
            self.browse = Self::settled(nav, now);
        }
        match nav.screen() {
            Screen::Home => self.home(&canvas, nav, now),
            Screen::Section => self.section(&canvas, nav, now),
            Screen::Item => {
                item(&canvas, nav);
                false
            }
        }
    }

    fn home(&mut self, c: &Canvas, nav: &Nav, now: f64) -> bool {
        let (at, _, moving) = self
            .home
            .sample(nav.section_index() as f32, now, FOCUS, 1.0);
        let count = Section::ALL.len() as f32;
        let width = count * HOME_TILE.x + (count - 1.0) * HOME_GAP;
        let origin = pos2((c.size.x - width) / 2.0, (c.size.y - HOME_TILE.y) / 2.0);
        let place = |i: f32| {
            Rect::from_min_size(origin + vec2(i * (HOME_TILE.x + HOME_GAP), 0.0), HOME_TILE)
        };
        for (i, section) in Section::ALL.into_iter().enumerate() {
            let focus = closeness(at, i);
            let rect = place(i as f32).expand(14.0 * focus);
            c.tile(rect, 32.0, accent(section), 0.35 + 0.65 * focus);
            emblem(c, section, rect.center() - vec2(0.0, 36.0));
            c.text(
                pos2(rect.center().x, rect.bottom() - 64.0),
                Align2::CENTER_CENTER,
                section.label(),
                theme::semibold(44.0),
                theme::TEXT,
                HOME_TILE.x - 40.0,
            );
        }
        c.ring(place(at).expand(14.0), 32.0);
        moving
    }

    fn section(&mut self, c: &Canvas, nav: &Nav, now: f64) -> bool {
        let b = nav.browse();
        let (row_at, _, mut moving) = self.browse.row.sample(b.row() as f32, now, FOCUS, 1.0);
        let cols: Vec<f32> = (0..b.rows().len())
            .map(|r| {
                let (at, _, m) = self.browse.cols[r].sample(b.col(r) as f32, now, FOCUS, 1.0);
                moving |= m;
                at
            })
            .collect();

        let max_scroll_y =
            (ROW_TOP + (cols.len() - 1) as f32 * ROW_PITCH + TILE.y + 130.0 - c.size.y).max(0.0);
        let scroll_y = (row_at * ROW_PITCH).min(max_scroll_y);
        let place = |r: usize, i: f32| {
            let count = b.rows()[r].tiles.len() as f32;
            let pitch = TILE.x + TILE_GAP;
            let max_scroll = (count * pitch - TILE_GAP + 2.0 * MARGIN - c.size.x).max(0.0);
            // One tile stays visible before the selected one.
            let scroll = ((cols[r] - 1.0) * pitch).clamp(0.0, max_scroll);
            Rect::from_min_size(
                pos2(
                    MARGIN + i * pitch - scroll,
                    ROW_TOP + r as f32 * ROW_PITCH - scroll_y,
                ),
                TILE,
            )
        };
        // Rows scroll away under the page title.
        let list = c.below(190.0);
        for (r, row) in b.rows().iter().enumerate() {
            let head = place(r, 0.0).top() - 54.0;
            list.text(
                pos2(MARGIN, head),
                Align2::LEFT_CENTER,
                &row.title,
                theme::semibold(34.0),
                theme::TEXT,
                c.size.x - 2.0 * MARGIN,
            );
            for (i, tile) in row.tiles.iter().enumerate() {
                let base = place(r, i as f32);
                if base.right() < -20.0 || base.left() > c.size.x + 20.0 {
                    continue;
                }
                let focus = closeness(cols[r], i) * closeness(row_at, r);
                list.tile(
                    base.expand(8.0 * focus),
                    18.0,
                    accent(self.section),
                    0.12 + 0.5 * focus,
                );
                list.text(
                    pos2(base.left(), base.bottom() + 40.0),
                    Align2::LEFT_CENTER,
                    &tile.title,
                    theme::regular(28.0),
                    theme::mix(theme::TEXT_DIM, theme::TEXT, focus),
                    TILE.x,
                );
            }
        }
        let (above, below) = (row_at.floor() as usize, row_at.ceil() as usize);
        let ring = place(above, cols[above])
            .lerp_towards(&place(below, cols[below]), row_at - above as f32);
        list.ring(ring.expand(8.0), 18.0);

        c.text(
            pos2(MARGIN, 110.0),
            Align2::LEFT_CENTER,
            self.section.label(),
            theme::semibold(56.0),
            theme::TEXT,
            1000.0,
        );
        c.sample_note();
        moving
    }
}

fn item(c: &Canvas, nav: &Nav) {
    let tile = nav.browse().selected();
    let preview = Rect::from_min_size(pos2(MARGIN, 290.0), vec2(800.0, 450.0));
    c.tile(preview, 24.0, accent(nav.section()), 0.5);
    let left = preview.right() + 72.0;
    let width = c.size.x - left - MARGIN;
    c.text(
        pos2(left, 340.0),
        Align2::LEFT_CENTER,
        &tile.title,
        theme::semibold(56.0),
        theme::TEXT,
        width,
    );
    c.text(
        pos2(left, 410.0),
        Align2::LEFT_CENTER,
        &format!("{}  ·  {}", nav.section().label(), tile.subtitle),
        theme::regular(30.0),
        theme::TEXT_DIM,
        width,
    );
    let button = Rect::from_min_size(pos2(left, 660.0), vec2(220.0, 80.0));
    c.tile(button, 40.0, accent(nav.section()), 0.6);
    c.text(
        button.center(),
        Align2::CENTER_CENTER,
        "Back",
        theme::semibold(32.0),
        theme::TEXT,
        button.width(),
    );
    c.ring(button.expand(6.0), 46.0);
    c.sample_note();
}

/// 1 on the selected tile, 0 one tile away.
fn closeness(at: f32, index: usize) -> f32 {
    (1.0 - (at - index as f32).abs()).max(0.0)
}

fn accent(section: Section) -> Color32 {
    match section {
        Section::YouTube => Color32::from_rgb(214, 58, 66),
        Section::Jellyfin => Color32::from_rgb(112, 92, 214),
        Section::Moonlight => Color32::from_rgb(38, 134, 176),
    }
}

/// Simple drawings of our own, not the logos of the three projects.
fn emblem(c: &Canvas, section: Section, center: Pos2) {
    let fill = theme::TEXT;
    match section {
        Section::YouTube => c.polygon(
            vec![
                center + vec2(-46.0, -62.0),
                center + vec2(64.0, 0.0),
                center + vec2(-46.0, 62.0),
            ],
            fill,
        ),
        Section::Jellyfin => {
            for (i, h) in [70.0, 124.0, 96.0].into_iter().enumerate() {
                let x = center.x - 74.0 + i as f32 * 54.0;
                c.fill(
                    Rect::from_min_max(
                        pos2(x, center.y + 62.0 - h),
                        pos2(x + 40.0, center.y + 62.0),
                    ),
                    8.0,
                    fill,
                );
            }
        }
        Section::Moonlight => {
            // A crescent: the outer edge, then the inner edge back.
            const STEPS: i32 = 40;
            let arc = |radius: f32, middle: Pos2, from: f32, to: f32| {
                (0..=STEPS).map(move |i| {
                    let a = from + (to - from) * i as f32 / STEPS as f32;
                    middle + radius * vec2(a.cos(), a.sin())
                })
            };
            let tip = 1.0_f32;
            let outer: Vec<Pos2> = arc(66.0, center, tip, std::f32::consts::TAU - tip).collect();
            let shift = 40.0;
            let (tx, ty) = (66.0 * tip.cos() - shift, 66.0 * tip.sin());
            let inner_tip = ty.atan2(tx);
            let inner: Vec<Pos2> = arc(
                tx.hypot(ty),
                center + vec2(shift, 0.0),
                inner_tip,
                std::f32::consts::TAU - inner_tip,
            )
            .collect();
            c.band(&outer, &inner, fill);
        }
    }
}

/// A painter that works in 1920 x 1080 units.
struct Canvas {
    painter: Painter,
    origin: Pos2,
    scale: f32,
    /// The window size in units. One side can be longer than 1920 or 1080.
    size: Vec2,
}

impl Canvas {
    fn new(ui: &egui::Ui) -> Self {
        let window = ui.ctx().content_rect();
        let scale = (window.width() / 1920.0)
            .min(window.height() / 1080.0)
            .max(0.01);
        Self {
            painter: ui.painter().with_clip_rect(window),
            origin: window.min,
            scale,
            size: window.size() / scale,
        }
    }

    fn pos(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.scale
    }

    fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.pos(r.min), self.pos(r.max))
    }

    fn radius(&self, r: f32) -> CornerRadius {
        CornerRadius::same((r * self.scale).round().min(255.0) as u8)
    }

    fn background(&self, section: Section) {
        let all = Rect::from_min_size(Pos2::ZERO, self.size);
        let top = theme::mix(theme::BG_TOP, accent(section), 0.10);
        self.gradient(all, top, theme::BG_BOTTOM);
    }

    /// The same canvas, with everything above `top` cut off.
    fn below(&self, top: f32) -> Self {
        let area = Rect::from_min_max(pos2(0.0, top), self.size.to_pos2());
        Self {
            painter: self.painter.with_clip_rect(self.rect(area)),
            ..*self
        }
    }

    fn gradient(&self, r: Rect, top: Color32, bottom: Color32) {
        let r = self.rect(r);
        let mut mesh = Mesh::default();
        mesh.colored_vertex(r.left_top(), top);
        mesh.colored_vertex(r.right_top(), top);
        mesh.colored_vertex(r.left_bottom(), bottom);
        mesh.colored_vertex(r.right_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        self.painter.add(Shape::mesh(mesh));
    }

    fn fill(&self, r: Rect, radius: f32, color: Color32) {
        self.painter
            .rect_filled(self.rect(r), self.radius(radius), color);
    }

    fn tile(&self, r: Rect, radius: f32, accent: Color32, strength: f32) {
        self.fill(r, radius, theme::mix(theme::PANEL, accent, strength));
    }

    /// The highlight around the selected thing.
    fn ring(&self, r: Rect, radius: f32) {
        let gap = 6.0;
        self.painter.rect_stroke(
            self.rect(r.expand(gap)),
            self.radius(radius + gap),
            Stroke::new((6.0 * self.scale).max(2.0), Color32::WHITE),
            StrokeKind::Outside,
        );
    }

    fn polygon(&self, points: Vec<Pos2>, color: Color32) {
        let points = points.into_iter().map(|p| self.pos(p)).collect();
        self.painter
            .add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    /// Fill the area between two lines with the same number of points.
    fn band(&self, a: &[Pos2], b: &[Pos2], color: Color32) {
        let mut mesh = Mesh::default();
        for (p, q) in a.iter().zip(b) {
            mesh.colored_vertex(self.pos(*p), color);
            mesh.colored_vertex(self.pos(*q), color);
        }
        for i in 0..a.len().min(b.len()).saturating_sub(1) as u32 {
            mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
            mesh.add_triangle(2 * i + 1, 2 * i + 3, 2 * i + 2);
        }
        self.painter.add(Shape::mesh(mesh));
    }

    /// One line of text, cut with an ellipsis when it is too long.
    fn text(&self, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, width: f32) {
        let font = FontId::new(font.size * self.scale, font.family);
        let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = TextWrapping::truncate_at_width(width * self.scale);
        let galley = self.painter.layout_job(job);
        let rect = align.anchor_size(self.pos(at), galley.size());
        self.painter.galley(rect.min, galley, color);
    }

    fn sample_note(&self) {
        self.text(
            pos2(self.size.x - MARGIN, 110.0),
            Align2::RIGHT_CENTER,
            "Sample data",
            theme::regular(28.0),
            theme::TEXT_DIM,
            400.0,
        );
    }
}
