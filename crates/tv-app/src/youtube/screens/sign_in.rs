//! The codes: signing in, and linking a phone.

use super::{C, View, backdrop, ease, mark};
use cattube_core::scan::Scan;
use eframe::egui::Align2;
use tv_ui::icons;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets;

/// "https://www.google.com/device" → "google.com/device".
fn short_url(url: &str) -> String {
    let u = url.trim();
    let u = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
        .unwrap_or(u);
    let u = u.strip_prefix("www.").unwrap_or(u);
    u.trim_end_matches('/').to_string()
}

pub(super) fn draw_sign_in(c: &C, v: &View, code: &Scan<(String, String)>) {
    backdrop(c, v, None);
    let panel = c.r(250.0, 90.0, 780.0, 540.0);
    c.glass(panel, 32.0);
    let k = ease(c, "tube-sign-in", 0.4);
    mark(c, 608.0, 148.0, 64.0, 255);
    c.text(
        640.0,
        204.0,
        Align2::CENTER_CENTER,
        "Sign in to YouTube",
        28.0,
        theme::text(),
        Weight::Semibold,
    );
    match code {
        Scan::Done(v2) if !v2.is_empty() => {
            let (user_code, url) = &v2[0];
            c.text(
                640.0,
                250.0,
                Align2::CENTER_CENTER,
                "On your phone or computer, go to",
                18.0,
                theme::text2(),
                Weight::Regular,
            );
            // The address as people type it ("google.com/device").
            let shown = short_url(url);
            c.text(
                640.0,
                288.0,
                Align2::CENTER_CENTER,
                &c.fit(&shown, 700.0, 30.0, Weight::Semibold),
                30.0,
                theme::accent(),
                Weight::Semibold,
            );
            c.text(
                640.0,
                326.0,
                Align2::CENTER_CENTER,
                "and enter this code",
                18.0,
                theme::text2(),
                Weight::Regular,
            );
            widgets::code(c, user_code, 366.0, 680.0, k);
            let msg = "Waiting for you to enter it…";
            let w = c.text_width(msg, 16.0, Weight::Medium) + 30.0;
            widgets::busy_line(c, 640.0 - w / 2.0, 490.0, msg, true, v.now);
        }
        Scan::Failed(e) => {
            icons::draw(c, "refresh", 640.0, 380.0, 30.0, theme::text3());
            c.text(
                640.0,
                430.0,
                Align2::CENTER_CENTER,
                e,
                19.0,
                theme::text2(),
                Weight::Medium,
            );
            c.text(
                640.0,
                462.0,
                Align2::CENTER_CENTER,
                "Press OK for a new code",
                16.0,
                theme::text3(),
                Weight::Regular,
            );
        }
        _ => widgets::busy_line(c, 545.0, 380.0, "Getting a code…", true, v.now),
    }
    c.text(
        640.0,
        590.0,
        Align2::CENTER_CENTER,
        "Back to cancel",
        15.0,
        theme::text3(),
        Weight::Regular,
    );
}

/// "Link with TV code": where to type the code on the phone, and the code.
pub(super) fn draw_tv_code(c: &C, v: &View, code: &Scan<String>) {
    backdrop(c, v, None);
    c.glass(c.r(220.0, 90.0, 840.0, 540.0), 32.0);
    let k = ease(c, "tube-tv-code", 0.4);
    icons::draw(c, "phone", 640.0, 150.0, 40.0, theme::accent());
    let line = |y: f32, text: &str, size: f32, color, weight| {
        c.text(640.0, y, Align2::CENTER_CENTER, text, size, color, weight);
    };
    line(
        204.0,
        "Link your phone",
        28.0,
        theme::text(),
        Weight::Semibold,
    );
    match code {
        Scan::Done(codes) if !codes.is_empty() => {
            for (y, text) in [
                (
                    252.0,
                    "In the YouTube app on your phone, open Settings → Watch on TV",
                ),
                (280.0, "→ Link with TV code, and enter"),
                (460.0, "Then pick a video on the phone. It plays here."),
            ] {
                line(y, text, 18.0, theme::text2(), Weight::Regular);
            }
            widgets::code(c, &codes[0].replace(' ', "-"), 330.0, 760.0, k);
        }
        Scan::Failed(e) => {
            icons::draw(c, "refresh", 640.0, 380.0, 30.0, theme::text3());
            line(430.0, e, 19.0, theme::text2(), Weight::Medium);
            line(
                462.0,
                "Press OK for a new code",
                16.0,
                theme::text3(),
                Weight::Regular,
            );
        }
        _ => widgets::busy_line(c, 545.0, 380.0, "Getting a code…", true, v.now),
    }
    line(
        590.0,
        "Back to close",
        15.0,
        theme::text3(),
        Weight::Regular,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_address_is_shown_as_people_type_it() {
        assert_eq!(
            short_url("https://www.google.com/device"),
            "google.com/device"
        );
        assert_eq!(
            short_url("http://youtube.com/activate/"),
            "youtube.com/activate"
        );
    }
}
