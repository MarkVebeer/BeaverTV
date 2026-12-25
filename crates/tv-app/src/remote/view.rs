//! The page of the phone remote on the TV: how to connect a phone, and the
//! picture that its camera reads.

use super::{Button, Page, Remote, Work};
use eframe::egui::{Align2, Color32, ColorImage, TextureOptions};
use qrcode::QrCode;
use tv_ui::canvas::Canvas;
use tv_ui::theme::{self, Weight};
use tv_ui::{icons, widgets};
use widgets::ButtonStyle;

const LEFT: f32 = 84.0;
const WIDTH: f32 = 590.0;
/// The middle of the card on the right.
const MIDDLE: f32 = 978.0;
const GREEN: theme::Rgb = (126, 226, 168);
const AMBER: theme::Rgb = (251, 191, 36);

const STEPS: [&str; 3] = [
    "Connect the phone to the same network as this PC",
    "Scan the picture with the camera of the phone",
    "Tap the link. The remote opens in the browser",
];

pub fn draw(c: &Canvas, remote: &mut Remote, now: f64) {
    widgets::title(c, LEFT, 78.0, "Phone remote", 46.0);
    let on = remote.server.is_some() && remote.work == Work::Nothing;
    if on {
        steps(c);
        guests(c, &remote.guests());
        scan(c, remote);
    } else {
        about(c);
        phone(c, now);
    }
    local(c, if on { 470.0 } else { 440.0 });
    foot(c, remote, now);
}

fn text(c: &Canvas, x: f32, y: f32, text: &str, size: f32, ink: Color32, weight: Weight) {
    c.text(x, y, Align2::LEFT_CENTER, text, size, ink, weight);
}

fn about(c: &Canvas) {
    let what = "Your phone becomes the remote of the TV: buttons, typing with the phone's \
                keyboard, the volume of this PC, and YouTube links that play here.";
    let high = c.paragraph(
        LEFT,
        164.0,
        WIDTH,
        what,
        21.0,
        theme::text2(),
        Weight::Medium,
    );
    let how = "There is no app to install. The remote is a page that opens in the browser of \
               the phone, and it can go on the Home Screen.";
    let y = 164.0 + high + 20.0;
    c.paragraph(LEFT, y, WIDTH, how, 21.0, theme::text2(), Weight::Medium);
}

fn steps(c: &Canvas) {
    for (i, step) in STEPS.iter().enumerate() {
        let y = 192.0 + i as f32 * 62.0;
        c.circle(LEFT + 20.0, y, 20.0, theme::accent());
        let number = (i + 1).to_string();
        c.text(
            LEFT + 20.0,
            y,
            Align2::CENTER_CENTER,
            &number,
            18.0,
            theme::on_accent(),
            Weight::Semibold,
        );
        text(c, LEFT + 58.0, y, step, 21.0, theme::text(), Weight::Medium);
    }
}

/// The phones that are here.
fn guests(c: &Canvas, names: &[String]) {
    let k = c.anim("phones-here", if names.is_empty() { 0.0 } else { 1.0 });
    let what = match names {
        [] => return,
        [name] => format!("{name} is connected"),
        all => format!("{} are connected", all.join(", ")),
    };
    let ink = theme::rgba(GREEN, (255.0 * k) as u8);
    c.glow(LEFT + 20.0, 400.0, 20.0, GREEN, (90.0 * k) as u8);
    c.circle(LEFT + 20.0, 400.0, 6.0, ink);
    let what = c.fit(&what, WIDTH - 58.0, 19.0, Weight::Semibold);
    text(c, LEFT + 58.0, 400.0, &what, 19.0, ink, Weight::Semibold);
}

/// It cannot work from anywhere else, so this is always there.
fn local(c: &Canvas, y: f32) {
    let pane = c.r(LEFT, y, WIDTH, 78.0);
    c.fill(pane, 22.0, theme::rgba(theme::WHITE, 16));
    c.outline(pane, 22.0, 1.0, theme::rgba(theme::WHITE, 30));
    icons::draw(c, "wifi", LEFT + 40.0, y + 39.0, 32.0, theme::text());
    let x = LEFT + 76.0;
    let title = "Works only on your local network";
    text(c, x, y + 27.0, title, 18.0, theme::text(), Weight::Semibold);
    let why = "The phone has to be on the same network as this PC, without a VPN";
    let why = c.fit(why, WIDTH - 92.0, 15.0, Weight::Medium);
    text(c, x, y + 52.0, &why, 15.0, theme::text2(), Weight::Medium);
}

fn foot(c: &Canvas, remote: &Remote, now: f64) {
    let y = 588.0;
    let waits = match &remote.work {
        Work::Asking => "Windows asks whether phones may connect. Choose Yes",
        Work::Starting => "Starting…",
        Work::Nothing | Work::Failed(_) => "",
    };
    if !waits.is_empty() {
        widgets::spinner(c, LEFT + 20.0, y + 25.0, 14.0, now);
        text(
            c,
            LEFT + 52.0,
            y + 25.0,
            waits,
            18.0,
            theme::text(),
            Weight::Medium,
        );
        return;
    }
    let buttons = remote.buttons();
    let selected = remote.page.as_ref().map_or(0, |page| page.button);
    let selected = selected.min(buttons.len().saturating_sub(1));
    let mut x = LEFT;
    for (i, button) in buttons.iter().enumerate() {
        let label = match button {
            Button::Done => "Done",
            Button::TurnOn if matches!(remote.work, Work::Failed(_)) => "Try again",
            Button::TurnOn => "Turn on",
            Button::TurnOff => "Turn off",
            Button::Allow => "Allow phones",
            Button::Forget => "Forget all phones",
        };
        let w = c.text_width(label, 16.0, Weight::Semibold) + 64.0;
        let t = c.anim(
            ("phone-button", label),
            if i == selected { 1.0 } else { 0.0 },
        );
        let style = if i == 0 && *button != Button::TurnOff {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Secondary
        };
        widgets::button(c, c.r(x, y, w, 50.0), label, style, t);
        x += w + 16.0;
    }
    let (hint, ink) = match &remote.work {
        Work::Failed(why) => (why.as_str(), theme::rgb(theme::DANGER)),
        _ if buttons.contains(&Button::Allow) => (
            "Windows Firewall may keep phones out. Allow phones asks Windows once",
            theme::rgb(AMBER),
        ),
        _ if buttons.contains(&Button::TurnOn) => (
            "Windows then asks once whether phones may connect. Choose Yes",
            theme::text2(),
        ),
        _ if buttons.contains(&Button::Done) => {
            ("The phone is the remote now. Try OK on it", theme::text2())
        }
        _ => ("Back closes this page", theme::text3()),
    };
    text(c, LEFT + 4.0, y + 74.0, hint, 15.0, ink, Weight::Medium);
}

/// The picture with the link, and the same to type.
fn scan(c: &Canvas, remote: &mut Remote) {
    let (code, port) = {
        let phones = remote.shared.phones();
        (phones.code().unwrap_or_default().to_string(), phones.port)
    };
    let port = port.unwrap_or_default();
    let card = c.r(MIDDLE - 170.0, 96.0, 340.0, 340.0);
    c.soft_shadow(card, 34.0, 40.0, 18.0, theme::rgba(theme::BLACK, 130));
    c.fill(card, 34.0, theme::rgb(theme::WHITE));
    let here = remote.addresses.first();
    if let (Some(ip), Some(page)) = (here, &mut remote.page) {
        // The number of the PC works in every phone. Its page then moves to the
        // name, which stays the same when the router gives out another number.
        let link = format!("http://{ip}:{port}/#pair={code}");
        if let Some(picture) = picture(c, page, &link) {
            c.image(
                c.r(MIDDLE - 138.0, 128.0, 276.0, 276.0),
                picture,
                Color32::WHITE,
            );
        }
    } else {
        let ink = theme::rgb((60, 64, 80));
        icons::draw(c, "wifi", MIDDLE, 240.0, 64.0, ink);
        let what = if remote.looked_up {
            "This PC is on no network"
        } else {
            "Looking for the network…"
        };
        let (align, weight) = (Align2::CENTER_CENTER, Weight::Semibold);
        c.text(MIDDLE, 306.0, align, what, 18.0, ink, weight);
    }
    let name = remote.shared.name.clone();
    let place = name.or_else(|| here_text(remote)).unwrap_or_default();
    if place.is_empty() || remote.addresses.is_empty() {
        return;
    }
    let line = |y, what: &str, size, ink, weight| {
        c.text(MIDDLE, y, Align2::CENTER_CENTER, what, size, ink, weight);
    };
    let small = theme::text3();
    line(
        474.0,
        "Or open this in the browser",
        15.0,
        small,
        Weight::Medium,
    );
    let address = c.fit(&format!("{place}:{port}"), 420.0, 23.0, Weight::Semibold);
    line(503.0, &address, 23.0, theme::text(), Weight::Semibold);
    line(548.0, "and type", 15.0, small, Weight::Medium);
    let code = format!("{} {}", &code[..code.len() / 2], &code[code.len() / 2..]);
    line(585.0, &code, 40.0, theme::text(), Weight::Semibold);
}

fn here_text(remote: &Remote) -> Option<String> {
    remote.addresses.first().map(ToString::to_string)
}

/// The link as a picture. It stays until there is another link.
fn picture(c: &Canvas, page: &mut Page, link: &str) -> Option<eframe::egui::TextureId> {
    if let Some((old, picture)) = &page.picture
        && old == link
    {
        return Some(picture.id());
    }
    let qr = QrCode::new(link).ok()?;
    let dots = qr.to_colors().into_iter();
    let dots = dots.map(|dot| dot.select(Color32::from_rgb(11, 14, 22), Color32::WHITE));
    let image = ColorImage::new([qr.width(); 2], dots.collect());
    let picture = c
        .ctx
        .load_texture("phone-link", image, TextureOptions::NEAREST);
    let id = picture.id();
    page.picture = Some((link.into(), picture));
    Some(id)
}

/// A small phone with the remote on it.
fn phone(c: &Canvas, now: f64) {
    let (x, y, w, h) = (MIDDLE - 122.0, 92.0, 244.0, 500.0);
    let sway = 5.0 * (now * 0.9).sin() as f32;
    let c = &c.translated(0.0, sway);
    let body = c.r(x, y, w, h);
    c.soft_shadow(body, 44.0, 46.0, 26.0, theme::rgba(theme::BLACK, 150));
    c.fill(body, 44.0, theme::rgb((8, 9, 14)));
    c.outline(body, 44.0, 1.5, theme::rgba(theme::WHITE, 60));
    let screen = c.r(x + 9.0, y + 9.0, w - 18.0, h - 18.0);
    c.fill(screen, 36.0, theme::rgb((17, 20, 31)));
    c.rounded_gradient(screen, 36.0, theme::accent_rgb(), 90, 0);
    c.fill(
        c.r(MIDDLE - 34.0, y + 20.0, 68.0, 17.0),
        8.5,
        theme::rgb((8, 9, 14)),
    );
    // What plays, the pad, three buttons and the volume.
    let pane = |x, y, w, h, radius| {
        c.fill(c.r(x, y, w, h), radius, theme::rgba(theme::WHITE, 26));
    };
    pane(x + 25.0, y + 58.0, w - 50.0, 62.0, 18.0);
    c.fill(
        c.r(x + 41.0, y + 74.0, 96.0, 8.0),
        4.0,
        theme::rgba(theme::WHITE, 150),
    );
    widgets::progress_line(c, x + 41.0, y + 99.0, w - 82.0, 0.42);
    let middle = y + 230.0;
    c.circle(MIDDLE, middle, 88.0, theme::rgb((38, 43, 60)));
    c.ring(MIDDLE, middle, 88.0, 1.0, theme::rgba(theme::WHITE, 40));
    c.circle(MIDDLE, middle, 36.0, theme::accent());
    let (align, ink) = (Align2::CENTER_CENTER, theme::on_accent());
    c.text(MIDDLE, middle, align, "OK", 19.0, ink, Weight::Semibold);
    for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0f32)] {
        let tip = (MIDDLE + dx * 68.0, middle + dy * 68.0);
        let side = |s: f32| {
            (
                tip.0 - dx * 8.0 + dy * 8.0 * s,
                tip.1 - dy * 8.0 + dx * 8.0 * s,
            )
        };
        c.polyline(&[side(1.0), tip, side(-1.0)], 2.6, theme::text());
    }
    let third = (w - 50.0 - 20.0) / 3.0;
    for (i, icon) in ["back", "home", "menu"].into_iter().enumerate() {
        let left = x + 25.0 + i as f32 * (third + 10.0);
        pane(left, y + 342.0, third, 44.0, 15.0);
        let (cx, cy) = (left + third / 2.0, y + 364.0);
        if icon == "menu" {
            for dy in [-6.0, 0.0, 6.0] {
                c.polyline(
                    &[(cx - 8.0, cy + dy), (cx + 8.0, cy + dy)],
                    2.0,
                    theme::text(),
                );
            }
        } else {
            icons::draw(c, icon, cx, cy, 18.0, theme::text());
        }
    }
    pane(x + 25.0, y + 402.0, w - 50.0, 56.0, 18.0);
    icons::draw(c, "speaker", x + 50.0, y + 430.0, 20.0, theme::text());
    widgets::progress_line(c, x + 74.0, y + 427.5, w - 118.0, 0.6);
    c.ctx
        .request_repaint_after(std::time::Duration::from_millis(33));
}
