//! The web server that phones at home reach. It gives them the page, and does
//! what the page asks for.
//!
//! | Request         | What it carries, besides `key`       | What it does             |
//! |-----------------|--------------------------------------|--------------------------|
//! | `GET /`         |                                      | the page and its files   |
//! | `GET /hello`    |                                      | says that this is the TV |
//! | `POST /pair`    | `code`, `name`, `old`, and no `key`  | gives the phone its key  |
//! | `POST /state`   | `seen`                               | waits for news           |
//! | `POST /keys`    | `e`: `[["up", 1], ["up", 0]]`        | buttons go down and up   |
//! | `POST /text`    | `text`, `done`                       | types                    |
//! | `POST /volume`  | `level` or `muted`                   | the volume of Windows    |
//! | `POST /player`  | `do` or `to`                         | pauses, stops, or jumps  |
//! | `POST /open`    | `link`                               | plays a YouTube video    |
//! | `POST /forget`  |                                      | the phone signs off      |
//!
//! The network at home is not encrypted, so no password goes through here.
//! Only addresses of a home network get in, only with a key, and only from our
//! own page: another web page on the phone cannot press anything.

use super::Ask;
use super::http::{self, Answer, Request};
use super::phones::{Phones, Refused};
use super::tv::{Tv, Typing};
use crate::{farewell, playback};
use cattube_core::youtube;
use eframe::egui;
use std::io::BufReader;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tv_input::{InputEvent, PadButton, Source};
use tv_platform::remote_keys::RemoteKey;
use tv_platform::volume;
use tv_player::json::{Json, json_string, parse_json};

/// The first one to try.
const PORT: u16 = 8765;
const PORTS: u16 = 10;
/// The page from here is allowed to ask, too: Android installs only pages with
/// a certificate, and GitHub's have one.
pub const INSTALLED: &str = "https://markvebeer.github.io";
/// How long a phone waits for news. Then it asks again.
const PATIENCE: Duration = Duration::from_secs(20);
/// A connection that says nothing for this long ends.
const IDLE: Duration = Duration::from_secs(60);
const CONNECTIONS: usize = 64;
/// A phone that holds a button says so more often than this. Else it is gone.
const HOLDS: Duration = Duration::from_millis(900);
/// A wrong code takes this long, so nobody can try them all.
const WRONG_CODE: Duration = Duration::from_millis(400);
/// Controllers have small numbers. Phones start here.
const FIRST_PAD: usize = 1000;

const PAGE: &str = include_str!("../../../../docs/remote/index.html");
const MANIFEST: &str = include_str!("../../../../docs/remote/manifest.webmanifest");
const SCRIPT: &str = include_str!("../../../../docs/remote/remote.js");
const STYLE: &str = include_str!("../../../../docs/remote/remote.css");
const FONT: &[u8] = include_bytes!("../../../../docs/remote/inter-500.woff2");
const FONT_BOLD: &[u8] = include_bytes!("../../../../docs/remote/inter-600.woff2");
const ICON_180: &[u8] = include_bytes!("../../../../docs/remote/icon-180.png");
const ICON_192: &[u8] = include_bytes!("../../../../docs/remote/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../../../../docs/remote/icon-512.png");

/// What the server and the window share.
pub struct Shared {
    pub phones: Mutex<Phones>,
    pub tv: Tv,
    /// For buttons, the same as from a controller.
    pub input: Sender<InputEvent>,
    pub asks: Sender<Ask>,
    pub ctx: egui::Context,
    /// Whether no other program covers the app.
    pub in_front: Box<dyn Fn() -> bool + Send + Sync>,
    /// The name of this PC in the network ([`tv_platform::network::local_name`]).
    pub name: Option<String>,
}

impl Shared {
    pub fn phones(&self) -> MutexGuard<'_, Phones> {
        self.phones.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
        self.ctx.request_repaint();
    }

    fn send(&self, event: InputEvent) {
        let _ = self.input.send(event);
        self.ctx.request_repaint();
    }
}

/// A phone that was here lately.
struct Guest {
    phone: usize,
    /// How many of its requests wait for news.
    waiting: usize,
    seen: Instant,
    held: Vec<PadButton>,
}

struct Desk {
    shared: Arc<Shared>,
    port: u16,
    guests: Mutex<Vec<Guest>>,
    /// A guest came, or holds a button.
    news: Condvar,
    connections: AtomicUsize,
    /// One code after the other, see [`WRONG_CODE`].
    guess: Mutex<()>,
    stop: AtomicBool,
}

pub struct Server {
    desk: Arc<Desk>,
}

impl Server {
    /// Listen at `port`, or find a free one. The app may have started again and
    /// its old self still has the port, so there are some tries.
    pub fn start(shared: Arc<Shared>, port: Option<u16>) -> std::io::Result<Self> {
        let ports = port.map_or(PORT..PORT + PORTS, |port| port..port + 1);
        let mut tries = 0;
        let listener = loop {
            let all: Vec<SocketAddr> = ports
                .clone()
                .map(|port| (Ipv4Addr::UNSPECIFIED, port).into())
                .collect();
            match TcpListener::bind(all.as_slice()) {
                Ok(listener) => break listener,
                Err(e) if tries >= 10 => return Err(e),
                Err(_) => tries += 1,
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        Self::serve(shared, listener)
    }

    fn serve(shared: Arc<Shared>, listener: TcpListener) -> std::io::Result<Self> {
        let desk = Arc::new(Desk {
            shared,
            port: listener.local_addr()?.port(),
            guests: Mutex::default(),
            news: Condvar::new(),
            connections: AtomicUsize::new(0),
            guess: Mutex::default(),
            stop: AtomicBool::new(false),
        });
        let for_all = desk.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if for_all.stopped() {
                    return;
                }
                let Ok(stream) = stream else {
                    // Whatever it is, it must not become a busy loop.
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let desk = for_all.clone();
                if desk.connections.fetch_add(1, Ordering::SeqCst) >= CONNECTIONS {
                    desk.connections.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                std::thread::spawn(move || {
                    desk.talk(stream);
                    desk.connections.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        let for_buttons = desk.clone();
        std::thread::spawn(move || for_buttons.watch_buttons());
        let for_pc = desk.clone();
        std::thread::spawn(move || for_pc.watch_pc());
        Ok(Self { desk })
    }

    pub fn port(&self) -> u16 {
        self.desk.port
    }

    /// The names of the phones that are there now.
    pub fn guests(&self) -> Vec<String> {
        let phones = self.desk.shared.phones();
        let guests = self.desk.guests();
        let here = |id| guests.iter().any(|g| g.phone == id && g.is_here());
        let list = phones.list().iter().filter(|p| here(p.id));
        list.map(|p| p.name.clone()).collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.desk.stop.store(true, Ordering::SeqCst);
        self.desk.news.notify_all();
        self.desk.shared.tv.wake();
        // Wakes the thread that waits for connections.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.desk.port));
    }
}

impl Guest {
    fn is_here(&self) -> bool {
        self.waiting > 0 || self.seen.elapsed() < Duration::from_secs(5)
    }
}

impl Desk {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn guests(&self) -> MutexGuard<'_, Vec<Guest>> {
        self.guests.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// All the requests of one connection.
    fn talk(&self, mut stream: TcpStream) {
        let peer = stream.peer_addr().map(|a| a.ip());
        if !peer.is_ok_and(at_home) {
            return;
        }
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(IDLE));
        let _ = stream.set_write_timeout(Some(IDLE));
        let Ok(copy) = stream.try_clone() else { return };
        let mut from = BufReader::new(copy);
        while let Some(request) = http::read(&mut from) {
            if self.stopped() {
                return;
            }
            let origin = request.origin.clone().filter(|o| self.is_ours(o));
            let answer = if self.is_us(&request.host) && origin == request.origin {
                self.answer(&request)
            } else {
                trouble(403, "This is not the page of the TV")
            };
            let last = request.last || self.stopped();
            if answer.write(&mut stream, origin.as_deref(), last).is_err() || last {
                break;
            }
        }
        farewell::finish(stream);
    }

    /// Whether a phone means this PC with `host`. The page of a stranger could
    /// reach us under a name of its own, but not under one of these.
    fn is_us(&self, host: &str) -> bool {
        let (name, port) = host.rsplit_once(':').unwrap_or((host, "80"));
        if port.parse() != Ok(self.port) {
            return false;
        }
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        let own = self.shared.name.as_deref().unwrap_or("localhost");
        let short = own.strip_suffix(".local").unwrap_or(own);
        [own, short, "localhost"].contains(&name.as_str())
            || name.parse().is_ok_and(|ip: Ipv4Addr| at_home(ip.into()))
    }

    fn is_ours(&self, origin: &str) -> bool {
        origin == INSTALLED
            || origin
                .strip_prefix("http://")
                .is_some_and(|h| self.is_us(h))
    }

    fn answer(&self, request: &Request) -> Answer {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", path) => self.file(path, &request.query),
            ("OPTIONS", _) => Answer {
                status: 204,
                ..Answer::json(204, String::new())
            },
            ("POST", path) => {
                let Some(all) = parse_json(&request.body) else {
                    return trouble(400, "Nothing to do");
                };
                if path == "/pair" {
                    return self.pair(&all);
                }
                let key = text(&all, "key");
                let Some(phone) = self.shared.phones().who(key).map(|p| p.id) else {
                    return trouble(401, "The TV does not know this phone");
                };
                self.work(phone, path, &all)
            }
            _ => trouble(404, "Nothing here"),
        }
    }

    fn file(&self, path: &str, query: &str) -> Answer {
        match path {
            "/" | "/index.html" => {
                // An installed page starts with its key: on an iPhone it shares
                // nothing with the browser.
                let page = PAGE.replace(
                    "manifest.webmanifest",
                    &with_key("manifest.webmanifest", query),
                );
                Answer::file("text/html; charset=utf-8", page.into_bytes())
            }
            "/manifest.webmanifest" => {
                let start = format!("\"start_url\": \"{}\"", with_key("./", query));
                let text = MANIFEST.replace("\"start_url\": \"./\"", &start);
                Answer::file("application/manifest+json", text.into_bytes())
            }
            "/remote.js" => Answer::file("text/javascript; charset=utf-8", SCRIPT.as_bytes()),
            "/remote.css" => Answer::file("text/css; charset=utf-8", STYLE.as_bytes()),
            "/inter-500.woff2" => Answer::file("font/woff2", FONT),
            "/inter-600.woff2" => Answer::file("font/woff2", FONT_BOLD),
            "/icon-180.png" => Answer::file("image/png", ICON_180),
            "/icon-192.png" => Answer::file("image/png", ICON_192),
            "/icon-512.png" => Answer::file("image/png", ICON_512),
            "/hello" => Answer::json(200, format!(r#"{{"tv":true,{}}}"#, self.ways())),
            _ => trouble(404, "Nothing here"),
        }
    }

    /// Where phones find this PC.
    fn ways(&self) -> String {
        let name = self.shared.name.as_deref();
        let here = tv_platform::network::home_addresses();
        let here = here.iter().map(|ip| json_string(&ip.to_string()));
        format!(
            r#""name":{},"port":{},"addresses":[{}]"#,
            name.map_or("null".into(), json_string),
            self.port,
            here.collect::<Vec<_>>().join(",")
        )
    }

    fn pair(&self, all: &Json) -> Answer {
        let (code, name, old) = (text(all, "code"), text(all, "name"), text(all, "old"));
        let _one = self.guess.lock().unwrap_or_else(|e| e.into_inner());
        let paired = self.shared.phones().pair(code, name, old);
        match paired {
            Ok(key) => {
                tv_platform::log!("a phone was added for the remote");
                self.shared.ask(Ask::Look);
                let text = format!(r#"{{"key":{},{}}}"#, json_string(&key), self.ways());
                Answer::json(200, text)
            }
            Err(Refused::Closed) => trouble(409, "Open Menu › Phone remote on the TV first"),
            Err(Refused::Wrong) => {
                std::thread::sleep(WRONG_CODE);
                self.shared.ask(Ask::Look);
                trouble(403, "That is not the code on the TV")
            }
        }
    }

    fn work(&self, phone: usize, path: &str, all: &Json) -> Answer {
        self.greet(phone);
        let screen = || self.shared.tv.screen();
        match path {
            "/state" => return self.news(phone, all),
            "/keys" => self.keys(phone, all),
            "/text" => {
                if screen().typing == Typing::Secret {
                    return trouble(409, "Passwords cannot come from a phone");
                }
                self.shared.ask(Ask::Text {
                    text: text(all, "text").into(),
                    done: is_true(all, "done"),
                });
            }
            "/volume" => {
                if let Some(level) = number(all, "level") {
                    volume::set(level.clamp(0.0, 100.0) as u8);
                } else {
                    volume::mute(is_true(all, "muted"));
                }
                self.shared.tv.set_volume(volume::get());
            }
            "/player" => {
                if let Some(to) = number(all, "to") {
                    playback::seek(to);
                } else {
                    playback::media_key(match text(all, "do") {
                        "back" => RemoteKey::Rewind,
                        "forward" => RemoteKey::FastForward,
                        "stop" => RemoteKey::Stop,
                        _ => RemoteKey::PlayPause,
                    });
                }
                self.shared.tv.set_playing(playback::now());
            }
            "/open" => {
                let Some((id, start)) = youtube::parse_link(text(all, "link")) else {
                    return trouble(400, "This is not a link to a YouTube video");
                };
                let screen = screen();
                if screen.busy && screen.place != "YouTube" {
                    let text = format!("{} is playing. Stop it first", screen.place);
                    return trouble(409, &text);
                }
                self.shared.ask(Ask::Video { id, start });
            }
            "/forget" => {
                self.shared.phones().forget(phone);
                self.shared.ask(Ask::Look);
            }
            _ => return trouble(404, "Nothing here"),
        }
        Answer::json(200, "{}".into())
    }

    /// The phone is there. The TV may show that.
    fn greet(&self, phone: usize) {
        let mut guests = self.guests();
        if let Some(guest) = guests.iter_mut().find(|g| g.phone == phone) {
            guest.seen = Instant::now();
            return;
        }
        guests.push(Guest {
            phone,
            waiting: 0,
            seen: Instant::now(),
            held: Vec::new(),
        });
        drop(guests);
        self.shared.phones().used(phone);
        self.news.notify_all();
        self.shared.ask(Ask::Look);
    }

    fn news(&self, phone: usize, all: &Json) -> Answer {
        let wait = |by: isize| {
            let mut guests = self.guests();
            if let Some(guest) = guests.iter_mut().find(|g| g.phone == phone) {
                guest.waiting = guest.waiting.saturating_add_signed(by);
                guest.seen = Instant::now();
            }
            drop(guests);
            self.news.notify_all();
        };
        wait(1);
        let state = self.shared.tv.wait(text(all, "seen"), PATIENCE);
        wait(-1);
        if self.stopped() {
            return trouble(503, "The remote was turned off");
        }
        if self.shared.phones().who(text(all, "key")).is_none() {
            return trouble(401, "The TV does not know this phone");
        }
        Answer::json(200, state)
    }

    fn keys(&self, phone: usize, all: &Json) {
        let events = all.get("e").and_then(Json::as_arr).unwrap_or_default();
        let in_front = (self.shared.in_front)();
        let mut guests = self.guests();
        let Some(guest) = guests.iter_mut().find(|g| g.phone == phone) else {
            return;
        };
        for event in events {
            let [name, down] = event.as_arr().unwrap_or_default() else {
                continue;
            };
            let Some(button) = name.as_str().and_then(button) else {
                continue;
            };
            let source = Source::Pad(FIRST_PAD + phone, button);
            let held = guest.held.iter().position(|b| *b == button);
            match (down.as_f64() == Some(1.0), held) {
                (true, None) if !in_front => {
                    // Something else covers the app, and only Home helps there.
                    if button == PadButton::Select {
                        self.shared.ask(Ask::Home);
                    }
                }
                (true, None) => {
                    guest.held.push(button);
                    self.shared.send(InputEvent::Press(source));
                }
                (false, Some(i)) => {
                    guest.held.remove(i);
                    self.shared.send(InputEvent::Release(source));
                }
                _ => {}
            }
        }
        drop(guests);
        self.news.notify_all();
    }

    /// Let go of the buttons of a phone that went away with one held.
    fn watch_buttons(&self) {
        let mut guests = self.guests();
        while !self.stopped() {
            for guest in guests.iter_mut() {
                if !guest.held.is_empty() && guest.seen.elapsed() > HOLDS {
                    guest.held.clear();
                    self.shared
                        .send(InputEvent::PadGone(FIRST_PAD + guest.phone));
                }
            }
            let known = guests.len();
            guests.retain(|g| g.is_here());
            if guests.len() != known {
                self.shared.ask(Ask::Look);
            }
            let next = if guests.iter().any(|g| !g.held.is_empty()) {
                Duration::from_millis(100)
            } else if guests.is_empty() {
                Duration::from_secs(3600)
            } else {
                Duration::from_secs(2)
            };
            let waited = self.news.wait_timeout(guests, next);
            guests = waited.unwrap_or_else(|e| e.into_inner()).0;
        }
        for guest in guests.iter().filter(|g| !g.held.is_empty()) {
            self.shared
                .send(InputEvent::PadGone(FIRST_PAD + guest.phone));
        }
    }

    /// Look at the volume and the video, while a phone wants to know.
    fn watch_pc(&self) {
        while !self.stopped() {
            let guests = self.guests();
            if guests.iter().all(|g| g.waiting == 0) {
                let waited = self.news.wait_timeout(guests, Duration::from_secs(3600));
                drop(waited.unwrap_or_else(|e| e.into_inner()));
                continue;
            }
            drop(guests);
            self.shared.tv.set_in_front((self.shared.in_front)());
            self.shared.tv.set_volume(volume::get());
            self.shared.tv.set_playing(playback::now());
            std::thread::sleep(Duration::from_millis(400));
        }
    }
}

/// Whether the other side is in a network at home. A port that somebody opened
/// in the router leads strangers here.
fn at_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

fn button(name: &str) -> Option<PadButton> {
    Some(match name {
        "up" => PadButton::DPadUp,
        "down" => PadButton::DPadDown,
        "left" => PadButton::DPadLeft,
        "right" => PadButton::DPadRight,
        "ok" => PadButton::South,
        "back" => PadButton::East,
        "menu" => PadButton::Start,
        "home" => PadButton::Select,
        _ => return None,
    })
}

/// `address` with the key of the page that asks, if it has one.
fn with_key(address: &str, query: &str) -> String {
    let key = http::value(query, "k").filter(|k| k.bytes().all(|b| b.is_ascii_alphanumeric()));
    key.map_or(address.into(), |key| format!("{address}?k={key}"))
}

fn trouble(status: u16, text: &str) -> Answer {
    Answer::json(status, format!(r#"{{"error":{}}}"#, json_string(text)))
}

fn text<'a>(all: &'a Json, name: &str) -> &'a str {
    all.get(name).and_then(Json::as_str).unwrap_or_default()
}

fn number(all: &Json, name: &str) -> Option<f64> {
    all.get(name).and_then(Json::as_f64)
}

fn is_true(all: &Json, name: &str) -> bool {
    all.get(name).and_then(Json::as_bool).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::tv::Screen;
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc::{Receiver, channel};

    struct Test {
        server: Server,
        input: Receiver<InputEvent>,
        asks: Receiver<Ask>,
        in_front: Arc<AtomicBool>,
    }

    impl Test {
        fn new() -> Self {
            let (input, from_phone) = channel();
            let (asks, asked) = channel();
            let in_front = Arc::new(AtomicBool::new(true));
            let is = in_front.clone();
            let shared = Arc::new(Shared {
                phones: Mutex::default(),
                tv: Tv::new(),
                input,
                asks,
                ctx: egui::Context::default(),
                in_front: Box::new(move || is.load(Ordering::SeqCst)),
                name: Some("den-pc.local".into()),
            });
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            Self {
                server: Server::serve(shared, listener).unwrap(),
                input: from_phone,
                asks: asked,
                in_front,
            }
        }

        fn shared(&self) -> &Shared {
            &self.server.desk.shared
        }

        fn show(&self, place: &str, busy: bool) {
            self.shared().tv.set_screen(Screen {
                place: place.into(),
                busy,
                typing: Typing::No,
            });
        }

        fn from(&self, host: &str, origin: &str, path: &str, body: &str) -> (u16, String, String) {
            from(self.server.port(), host, origin, path, body)
        }

        fn post(&self, path: &str, body: &str) -> (u16, Json) {
            post(self.server.port(), path, body)
        }

        /// The key of a new phone.
        fn pair(&self) -> String {
            self.shared().phones().new_code();
            let code = self.shared().phones().code().unwrap().to_string();
            let body = format!(r#"{{"code":"{code}","name":"iPhone","old":""}}"#);
            let (status, all) = self.post("/pair", &body);
            assert_eq!(status, 200);
            assert_eq!(text(&all, "name"), "den-pc.local");
            text(&all, "key").to_string()
        }

        fn asked(&self) -> Vec<Ask> {
            self.asks.try_iter().filter(|a| *a != Ask::Look).collect()
        }
    }

    /// The status, the headers and the body of the answer.
    fn from(port: u16, host: &str, origin: &str, path: &str, body: &str) -> (u16, String, String) {
        let (method, length) = (if body.is_empty() { "GET" } else { "POST" }, body.len());
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\
             Content-Length: {length}\r\n\r\n"
        );
        stream
            .write_all(&[head.as_bytes(), body.as_bytes()].concat())
            .unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let answer = String::from_utf8_lossy(&answer);
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, format!("{head}\r\n"), body.to_string())
    }

    fn post(port: u16, path: &str, body: &str) -> (u16, Json) {
        let (status, _, body) = from(port, &format!("den-pc.local:{port}"), "", path, body);
        (status, parse_json(&body).unwrap())
    }

    fn pad(phone: usize, button: PadButton) -> Source {
        Source::Pad(FIRST_PAD + phone, button)
    }

    #[test]
    fn a_phone_presses_buttons_and_lets_go_when_it_is_gone() {
        let test = Test::new();
        let key = test.pair();
        test.show("Home", false);
        let keys = |e: &str| {
            test.post("/keys", &format!(r#"{{"key":"{key}","e":{e}}}"#))
                .0
        };
        // A press and its release together, and one that does not exist.
        assert_eq!(
            keys(r#"[["up",1],["up",0],["fire",1],["ok",1],["ok",1]]"#),
            200
        );
        let up = pad(0, PadButton::DPadUp);
        let ok = pad(0, PadButton::South);
        let all: Vec<_> = test.input.try_iter().collect();
        let (press, release) = (InputEvent::Press, InputEvent::Release);
        assert_eq!(all, [press(up), release(up), press(ok)]);
        assert_eq!(test.server.guests(), ["iPhone"]);
        // It says that it still holds the button, and then nothing more.
        std::thread::sleep(HOLDS / 2);
        assert_eq!(keys("[]"), 200);
        std::thread::sleep(HOLDS / 2 + Duration::from_millis(150));
        assert_eq!(test.input.try_recv().ok(), None);
        let gone = test.input.recv_timeout(HOLDS * 2).unwrap();
        assert_eq!(gone, InputEvent::PadGone(FIRST_PAD));
        // Its late release does nothing.
        assert_eq!(keys(r#"[["ok",0]]"#), 200);
        assert_eq!(test.input.try_recv().ok(), None);
    }

    #[test]
    fn behind_another_program_only_home_counts() {
        let test = Test::new();
        let key = test.pair();
        test.show("Moonlight", true);
        test.in_front.store(false, Ordering::SeqCst);
        let e = r#"[["ok",1],["ok",0],["home",1],["home",0]]"#;
        test.post("/keys", &format!(r#"{{"key":"{key}","e":{e}}}"#));
        assert_eq!(test.input.try_recv().ok(), None);
        assert_eq!(test.asked(), [Ask::Home]);
    }

    #[test]
    fn only_our_own_page_with_a_key_gets_in() {
        let test = Test::new();
        let key = test.pair();
        let port = test.server.port();
        let hello = |host: &str, origin: &str| test.from(host, origin, "/hello", "").0;
        for host in ["den-pc.local", "DEN-PC", "192.168.1.78", "localhost"] {
            assert_eq!(hello(&format!("{host}:{port}"), ""), 200, "{host}");
        }
        // A stranger's name that leads here, and an address in the internet.
        for host in ["evil.example", "den-pc.local.evil.example", "8.8.8.8"] {
            assert_eq!(hello(&format!("{host}:{port}"), ""), 403, "{host}");
        }
        assert_eq!(hello("den-pc.local", ""), 403);
        let host = format!("den-pc.local:{port}");
        for (origin, status) in [
            (format!("http://192.168.1.78:{port}"), 200),
            (INSTALLED.into(), 200),
            ("https://evil.example".into(), 403),
            (format!("{INSTALLED}.evil.example"), 403),
            ("null".into(), 403),
        ] {
            let header = format!("Origin: {origin}\r\n");
            let (now, head, _) = test.from(&host, &header, "/hello", "");
            assert_eq!(now, status, "{origin}");
            let allowed = format!("Access-Control-Allow-Origin: {origin}\r\n");
            assert_eq!(head.contains(&allowed), status == 200);
        }
        assert_eq!(test.post("/keys", r#"{"key":"","e":[]}"#).0, 401);
        assert_eq!(test.post("/keys", r#"{"key":"0123","e":[]}"#).0, 401);
        assert_eq!(test.post("/pair", r#"{"code":"","name":"x"}"#).0, 403);
        let body = format!(r#"{{"key":"{key}"}}"#);
        assert_eq!(test.post("/forget", &body).0, 200);
        assert_eq!(test.post("/state", &body).0, 401);
    }

    #[test]
    fn text_and_links_go_to_the_window() {
        let test = Test::new();
        let key = test.pair();
        test.show("YouTube", true);
        let text = format!(r#"{{"key":"{key}","text":"főzés","done":true}}"#);
        assert_eq!(test.post("/text", &text).0, 200);
        let open =
            |link: &str| test.post("/open", &format!(r#"{{"key":"{key}","link":"{link}"}}"#));
        assert_eq!(open("https://youtu.be/aqz-KE-bpKQ?t=90").0, 200);
        assert_eq!(open("https://example.com/").0, 400);
        let video = Ask::Video {
            id: "aqz-KE-bpKQ".into(),
            start: 90.0,
        };
        let typed = Ask::Text {
            text: "főzés".into(),
            done: true,
        };
        assert_eq!(test.asked(), [typed, video]);
        // Nobody takes a film away from the others.
        test.show("Jellyfin", true);
        let (status, why) = open("https://youtu.be/aqz-KE-bpKQ");
        assert_eq!(status, 409);
        assert!(super::text(&why, "error").starts_with("Jellyfin is playing"));
        test.shared().tv.set_screen(Screen {
            typing: Typing::Secret,
            ..Screen::default()
        });
        assert_eq!(test.post("/text", &text).0, 409);
        assert_eq!(test.asked(), []);
    }

    #[test]
    fn a_phone_waits_for_news_and_hears_the_end() {
        let test = Test::new();
        let key = test.pair();
        let port = test.server.port();
        let ask = |seen: &str| {
            let body = format!(r#"{{"key":"{key}","seen":"{seen}"}}"#);
            post(port, "/state", &body)
        };
        let seen = text(&ask("").1, "v").to_string();
        std::thread::scope(|scope| {
            // The volume of this PC can be news before that.
            let phone = scope.spawn(|| {
                let mut news = ask(&seen);
                while news.0 == 200 && text(&news.1, "place").is_empty() {
                    news = ask(text(&news.1, "v"));
                }
                news
            });
            std::thread::sleep(Duration::from_millis(300));
            test.show("Jellyfin", false);
            let (status, news) = phone.join().unwrap();
            assert_eq!((status, text(&news, "place")), (200, "Jellyfin"));
        });
        drop(test);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }

    #[test]
    fn the_page_and_all_that_belongs_to_it_is_there() {
        let test = Test::new();
        let host = format!("den-pc.local:{}", test.server.port());
        let (status, _, page) = test.from(&host, "", "/?k=abc123", "");
        assert_eq!(status, 200);
        assert!(page.contains("href=\"manifest.webmanifest?k=abc123\""));
        let (_, _, manifest) = test.from(&host, "", "/manifest.webmanifest?k=abc123", "");
        assert!(manifest.contains("\"start_url\": \"./?k=abc123\""));
        // Nobody writes into the page.
        let (_, _, page) = test.from(&host, "", "/?k=\"><script>", "");
        assert!(page.contains("href=\"manifest.webmanifest\""));
        let files = [MANIFEST, STYLE, PAGE].map(|file| file.split(['"', '(', ')']));
        let names = files.into_iter().flatten().filter(|name| {
            let ends = [".png", ".woff2", ".css", ".js", ".webmanifest"];
            ends.iter().any(|end| name.ends_with(end)) && !name.contains(' ')
        });
        let mut count = 0;
        for name in names {
            let desk = &test.server.desk;
            assert_eq!(desk.file(&format!("/{name}"), "").status, 200, "{name}");
            count += 1;
        }
        assert!(count >= 9, "{count}");
        assert_eq!(test.from(&host, "", "/../Cargo.toml", "").0, 404);
    }
}
