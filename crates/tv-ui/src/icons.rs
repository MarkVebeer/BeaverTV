//! Vector icons drawn with the painter.
//!
//! Every icon fits a square of `size` design units centred on (cx, cy). A name
//! without an icon is drawn as its first two letters.
//!
//! youtube, jellyfin and moonlight are the real logos (`logos`). They keep
//! their own colours and take only the opacity of `color`.

use crate::canvas::Canvas;
use crate::logos;
use crate::theme::Weight;
use egui::{Align2, Color32};
use std::f32::consts::PI;

fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32, steps: usize) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let t = from + (to - from) * i as f32 / steps as f32;
            (cx + r * t.cos(), cy + r * t.sin())
        })
        .collect()
}

/// The refresh arrow, turned by `turn` (radians).
pub fn refresh(c: &Canvas, cx: f32, cy: f32, size: f32, turn: f32, color: Color32) {
    let u = size / 2.0;
    let w = (size * 0.09).max(1.5);
    c.polyline(
        &arc(cx, cy, 0.7 * u, turn - PI * 0.1, turn + PI * 1.5, 20),
        w,
        color,
    );
    let (sin, cos) = turn.sin_cos();
    let at = |x: f32, y: f32| (cx + (x * cos - y * sin) * u, cy + (x * sin + y * cos) * u);
    c.polygon(&[at(-0.05, -1.0), at(0.35, -0.7), at(-0.05, -0.4)], color);
}

/// Is this icon a service's real logo?
pub fn is_logo(name: &str) -> bool {
    matches!(name, "youtube" | "jellyfin" | "moonlight")
}

pub fn draw(c: &Canvas, name: &str, cx: f32, cy: f32, size: f32, color: Color32) {
    let u = size / 2.0; // half extent
    let w = (size * 0.09).max(1.5); // stroke width
    let at = |x: f32, y: f32| (cx + x * u, cy + y * u);
    match name {
        _ if is_logo(name) => logos::draw(c, name, cx, cy, size, color),
        "speaker" => {
            c.polygon(
                &[
                    at(-0.8, -0.3),
                    at(-0.4, -0.3),
                    at(0.05, -0.75),
                    at(0.05, 0.75),
                    at(-0.4, 0.3),
                    at(-0.8, 0.3),
                ],
                color,
            );
            c.polyline(
                &arc(cx + 0.05 * u, cy, 0.45 * u, -PI / 4.0, PI / 4.0, 8),
                w,
                color,
            );
            c.polyline(
                &arc(cx + 0.05 * u, cy, 0.8 * u, -PI / 4.0, PI / 4.0, 10),
                w,
                color,
            );
        }
        "gear" => {
            c.ring(cx, cy, 0.55 * u, w, color);
            c.ring(cx, cy, 0.2 * u, w, color);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                c.segment(
                    (cx + 0.55 * u * a.cos(), cy + 0.55 * u * a.sin()),
                    (cx + 0.9 * u * a.cos(), cy + 0.9 * u * a.sin()),
                    w * 1.4,
                    color,
                );
            }
        }
        "power" => {
            c.polyline(
                &arc(cx, cy + 0.1 * u, 0.7 * u, -PI * 0.3, PI * 1.3, 24),
                w,
                color,
            );
            c.segment(at(0.0, -0.9), at(0.0, 0.0), w, color);
        }
        "moon" => {
            // A crescent: the outer circle's arc from tip to tip round the
            // left, then back along the inner circle; both meet at the tips.
            // Two strokes, not one closed line: a join at the sharp tips
            // would stick out.
            c.polyline(
                &arc(cx, cy, 0.82 * u, PI * 0.0765, PI * 1.4813, 28),
                w,
                color,
            );
            c.polyline(
                &arc(
                    cx + 0.36 * u,
                    cy - 0.30 * u,
                    0.66 * u,
                    PI * 1.2877,
                    PI * 0.27,
                    22,
                ),
                w,
                color,
            );
        }
        "search" => {
            c.ring(cx - 0.15 * u, cy - 0.15 * u, 0.55 * u, w, color);
            c.segment(at(0.25, 0.25), at(0.85, 0.85), w * 1.3, color);
        }
        "home" => c.closed(
            &[
                at(-0.8, -0.05),
                at(0.0, -0.8),
                at(0.8, -0.05),
                at(0.6, -0.05),
                at(0.6, 0.8),
                at(-0.6, 0.8),
                at(-0.6, -0.05),
            ],
            w,
            color,
        ),
        "grid" => {
            for (x, y) in [(-0.45, -0.45), (0.45, -0.45), (-0.45, 0.45), (0.45, 0.45)] {
                let (px, py) = at(x, y);
                c.fill(
                    c.r(px - 0.3 * u, py - 0.3 * u, 0.6 * u, 0.6 * u),
                    0.15 * u,
                    color,
                );
            }
        }
        "display" | "tv" => {
            let (x0, y0) = at(-0.9, -0.7);
            c.outline(c.r(x0, y0, 1.8 * u, 1.2 * u), 0.15 * u, w, color);
            if name == "display" {
                c.segment(at(-0.35, 0.85), at(0.35, 0.85), w, color);
            } else {
                c.segment(at(-0.35, -0.95), at(0.0, -0.7), w, color);
                c.segment(at(0.35, -0.95), at(0.0, -0.7), w, color);
                c.segment(at(-0.5, 0.75), at(0.5, 0.75), w, color);
            }
        }
        "play" => c.polygon(&[at(-0.45, -0.75), at(0.75, 0.0), at(-0.45, 0.75)], color),
        "media" => {
            c.ring(cx, cy, 0.85 * u, w, color);
            c.polygon(&[at(-0.25, -0.4), at(0.45, 0.0), at(-0.25, 0.4)], color);
        }
        "game" => {
            let (x0, y0) = at(-0.95, -0.5);
            c.outline(c.r(x0, y0, 1.9 * u, 1.0 * u), 0.45 * u, w, color);
            c.segment(at(-0.6, 0.0), at(-0.2, 0.0), w, color);
            c.segment(at(-0.4, -0.2), at(-0.4, 0.2), w, color);
            c.circle(cx + 0.35 * u, cy - 0.1 * u, w * 0.9, color);
            c.circle(cx + 0.6 * u, cy + 0.12 * u, w * 0.9, color);
        }
        "lock" => {
            let (x0, y0) = at(-0.55, -0.1);
            c.fill(c.r(x0, y0, 1.1 * u, 0.9 * u), 0.15 * u, color);
            c.polyline(&arc(cx, cy - 0.1 * u, 0.35 * u, PI, PI * 2.0, 10), w, color);
        }
        "chip" => {
            let (x0, y0) = at(-0.55, -0.55);
            c.outline(c.r(x0, y0, 1.1 * u, 1.1 * u), 0.15 * u, w, color);
            let (x1, y1) = at(-0.22, -0.22);
            c.fill(c.r(x1, y1, 0.44 * u, 0.44 * u), 0.06 * u, color);
            for k in [-0.3_f32, 0.0, 0.3] {
                c.segment(at(k, -0.55), at(k, -0.9), w * 0.8, color);
                c.segment(at(k, 0.55), at(k, 0.9), w * 0.8, color);
                c.segment(at(-0.55, k), at(-0.9, k), w * 0.8, color);
                c.segment(at(0.55, k), at(0.9, k), w * 0.8, color);
            }
        }
        "hdr" => {
            let (x0, y0) = at(-0.95, -0.6);
            c.outline(c.r(x0, y0, 1.9 * u, 1.2 * u), 0.2 * u, w, color);
            c.text(
                cx,
                cy,
                Align2::CENTER_CENTER,
                "HDR",
                0.62 * u,
                color,
                Weight::Semibold,
            );
        }
        "sync" => {
            c.polyline(&arc(cx, cy, 0.75 * u, PI * 1.1, PI * 1.9, 14), w, color);
            c.polyline(&arc(cx, cy, 0.75 * u, PI * 0.1, PI * 0.9, 14), w, color);
            let (ax, ay) = (
                cx + 0.75 * u * (PI * 1.9).cos(),
                cy + 0.75 * u * (PI * 1.9).sin(),
            );
            c.polyline(
                &[
                    (ax - 0.3 * u, ay - 0.05 * u),
                    (ax, ay),
                    (ax + 0.05 * u, ay - 0.32 * u),
                ],
                w,
                color,
            );
            let (bx, by) = (
                cx + 0.75 * u * (PI * 0.9).cos(),
                cy + 0.75 * u * (PI * 0.9).sin(),
            );
            c.polyline(
                &[
                    (bx + 0.3 * u, by + 0.05 * u),
                    (bx, by),
                    (bx - 0.05 * u, by + 0.32 * u),
                ],
                w,
                color,
            );
        }
        "chevron" => c.polyline(
            &[at(-0.25, -0.55), at(0.3, 0.0), at(-0.25, 0.55)],
            w * 1.2,
            color,
        ),
        "check" => c.polyline(
            &[at(-0.6, 0.0), at(-0.15, 0.45), at(0.65, -0.45)],
            w * 1.4,
            color,
        ),
        "refresh" => refresh(c, cx, cy, size, 0.0, color),
        "spark" => {
            c.polygon(
                &[
                    at(0.0, -0.95),
                    at(0.22, -0.22),
                    at(0.95, 0.0),
                    at(0.22, 0.22),
                    at(0.0, 0.95),
                    at(-0.22, 0.22),
                    at(-0.95, 0.0),
                    at(-0.22, -0.22),
                ],
                color,
            );
        }
        "keyboard" => {
            let (x0, y0) = at(-0.95, -0.6);
            c.outline(c.r(x0, y0, 1.9 * u, 1.2 * u), 0.2 * u, w, color);
            for row in 0..2 {
                for k in 0..5 {
                    let (kx, ky) = at(-0.62 + k as f32 * 0.31, -0.28 + row as f32 * 0.3);
                    c.circle(kx, ky, w * 0.75, color);
                }
            }
            c.segment(at(-0.45, 0.33), at(0.45, 0.33), w, color);
        }
        "person" => {
            c.ring(cx, cy - 0.4 * u, 0.4 * u, w, color);
            c.polyline(&arc(cx, cy + 0.9 * u, 0.7 * u, PI, 2.0 * PI, 14), w, color);
        }
        "wifi" => {
            for r in [0.42, 0.88, 1.34] {
                let bow = arc(cx, cy + 0.62 * u, r * u, -PI * 0.75, -PI * 0.25, 14);
                c.polyline(&bow, w * 1.2, color);
            }
            c.circle(cx, cy + 0.62 * u, w * 1.1, color);
        }
        "phone" => {
            let (x0, y0) = at(-0.5, -0.95);
            c.outline(c.r(x0, y0, 1.0 * u, 1.9 * u), 0.22 * u, w, color);
            c.segment(at(-0.15, 0.7), at(0.15, 0.7), w, color);
        }
        "download" => {
            c.segment(at(0.0, -0.85), at(0.0, 0.35), w, color);
            c.polyline(&[at(-0.4, -0.05), at(0.0, 0.35), at(0.4, -0.05)], w, color);
            c.segment(at(-0.75, 0.8), at(0.75, 0.8), w, color);
        }
        "plus" => {
            c.segment(at(-0.7, 0.0), at(0.7, 0.0), w * 1.2, color);
            c.segment(at(0.0, -0.7), at(0.0, 0.7), w * 1.2, color);
        }
        "close" => {
            c.segment(at(-0.6, -0.6), at(0.6, 0.6), w * 1.2, color);
            c.segment(at(-0.6, 0.6), at(0.6, -0.6), w * 1.2, color);
        }
        "back" => c.polyline(
            &[at(0.3, -0.55), at(-0.25, 0.0), at(0.3, 0.55)],
            w * 1.2,
            color,
        ),
        other => {
            let label: String = other.chars().take(2).collect::<String>().to_uppercase();
            c.text(
                cx,
                cy,
                Align2::CENTER_CENTER,
                &label,
                size * 0.72,
                color,
                Weight::Semibold,
            );
        }
    }
}
