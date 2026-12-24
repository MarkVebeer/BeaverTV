//! The watch loop under stress, with a real mpv but without YouTube: a fake
//! yt-dlp (`examples/fake-yt-dlp.rs`) points to a server in this file, which
//! breaks in the ways YouTube does. They need mpv on the PATH or in
//! `TV_PLAYER_MPV`: `cargo test -p tv-app stress -- --ignored`

use super::links::Link;
use super::prefs::Autoplay;
use super::watch::{Ended, Session, mpv_args, watch};
use crate::playback::Exit;
use crate::skip;
use cattube_core::player::Codec;
use cattube_core::youtube::Tile;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tv_player::{Client, Config, Event, Player};

const PICTURE: &[u8] = include_bytes!("../../tests/data/picture.mp4");
const SOUND: &[u8] = include_bytes!("../../tests/data/sound.m4a");

/// How the server treats the picture of one quality.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Refused,
    /// The connection closes in the middle, every time.
    CutOff,
    /// Nothing comes after the middle.
    Hangs,
}

type Faults = Arc<Mutex<Vec<(&'static str, Fault)>>>;

fn answer(mut to: TcpStream, faults: &Faults) -> std::io::Result<()> {
    let mut lines = BufReader::new(to.try_clone()?).lines();
    let request = lines.next().unwrap_or(Ok(String::new()))?;
    let mut from = 0;
    for line in lines {
        let line = line?.to_ascii_lowercase();
        if let Some(range) = line.strip_prefix("range: bytes=") {
            from = range.split('-').next().unwrap_or("").parse().unwrap_or(0);
        }
        if line.is_empty() {
            break;
        }
    }
    let path = request.split(' ').nth(1).unwrap_or("");
    let picture = path.ends_with("/picture");
    let body = if picture { PICTURE } else { SOUND };
    let fault = faults
        .lock()
        .unwrap()
        .iter()
        .find(|(height, _)| picture && path.split('/').nth(1) == Some(*height))
        .map(|(_, fault)| *fault);
    if fault == Some(Fault::Refused) {
        return to.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
    }
    let from = body.len().min(from);
    write!(
        to,
        "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\n\
         Connection: close\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\n\r\n",
        body.len() - from,
        body.len() - 1,
        body.len()
    )?;
    let end = if fault.is_some() {
        body.len() / 2
    } else {
        body.len()
    };
    to.write_all(&body[from.min(end)..end])?;
    if fault == Some(Fault::Hangs) {
        std::thread::sleep(Duration::from_secs(120));
    }
    Ok(())
}

struct Stage {
    player: Option<Player>,
    client: Arc<Client>,
    events: Sender<Event>,
    session: Session,
    faults: Faults,
    data: PathBuf,
}

type Watching = JoinHandle<(Player, Session, Exit, Ended)>;

pub fn fake_yt_dlp() -> PathBuf {
    // How deep the test program lies in `target` depends on Cargo's version.
    std::env::current_exe()
        .unwrap()
        .ancestors()
        .map(|folder| folder.join("examples/fake-yt-dlp.exe"))
        .find(|file| file.is_file())
        .expect("Cargo builds the example with the tests")
}

/// A player with the fake yt-dlp and a server with these faults.
fn stage(name: &str, height: u32, faults: &[(&'static str, Fault)]) -> Stage {
    let data = std::env::temp_dir().join(format!("beavertv-stress-{name}"));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy(fake_yt_dlp(), data.join("yt-dlp.exe")).unwrap();
    // No download of the real one.
    std::fs::write(data.join("yt-dlp.checked"), super::now().to_string()).unwrap();

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::fs::write(data.join("fake-port.txt"), port.to_string()).unwrap();
    let faults: Faults = Arc::new(Mutex::new(faults.to_vec()));
    let for_server = faults.clone();
    std::thread::spawn(move || {
        for to in server.incoming().flatten() {
            let faults = for_server.clone();
            std::thread::spawn(move || answer(to, &faults));
        }
    });

    let osd = data.join("osd.lua");
    std::fs::write(&osd, "").unwrap();
    let mut extra_args = mpv_args(&data, &osd, (0, 0, 0));
    extra_args.extend(["--vo=null".into(), "--ao=null".into()]);
    let mut player = Player::new(Config {
        mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
        fullscreen: false,
        extra_args,
        ..Config::default()
    });
    player.start().unwrap();
    let session = Session {
        first: Tile {
            id: "aqz-KE-bpKQ".into(),
            title: "Test".into(),
            ..Tile::default()
        },
        start: 0.0,
        queue: Vec::new(),
        ctx: String::new(),
        refresh: None,
        history_of: None,
        cache: data.clone(),
        data: data.clone(),
        autoplay: Autoplay::Off,
        sponsorblock: None,
        skip: skip::Mode::Auto,
        max_height: height,
        codec: Codec::Vp9,
        hdr: false,
        speed: 1.0,
        subs_on: false,
        sub_lang: "en".into(),
        buffer_mib: 64,
        region: "US".into(),
        crashes: 0,
    };
    Stage {
        client: player.client().unwrap().clone(),
        events: player.sender(),
        player: Some(player),
        session,
        faults,
        data,
    }
}

impl Stage {
    fn watch(&mut self) -> Watching {
        let mut player = self.player.take().unwrap();
        let mut session = self.session.clone();
        std::thread::spawn(move || {
            let (exit, ended) = watch(&mut player, &mut session);
            (player, session, exit, ended)
        })
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.client.get_property(name).ok()?.as_f64()
    }

    fn place(&self) -> f64 {
        self.number("time-pos").unwrap_or(0.0)
    }

    /// The quality that plays, from the address of the open stream.
    fn quality(&self) -> Option<String> {
        let open = self.client.get_property("stream-open-filename").ok()?;
        let address = open.as_str()?.split("127.0.0.1:").nth(1)?;
        address.split('/').nth(1).map(String::from)
    }

    fn pick(&self, height: &str) {
        self.client
            .command(&[
                "script-message".into(),
                "cattube-quality".into(),
                height.into(),
            ])
            .unwrap();
    }

    fn jump(&self, to: f64) {
        self.client
            .command(&["seek".into(), to.into(), "absolute".into()])
            .unwrap();
    }

    fn until(&self, what: &str, seconds: u64, check: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while !check() {
            assert!(
                Instant::now() < deadline,
                "timed out: {what} (at {:.1} s in {:?})",
                self.place(),
                self.quality()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// It plays in `quality`, past `after`.
    fn plays(&self, quality: &str, after: f64, seconds: u64) {
        self.until(&format!("{quality}p past {after:.1} s"), seconds, || {
            self.quality().as_deref() == Some(quality) && self.place() > after
        });
    }

    fn leave(&self, watching: Watching) -> Ended {
        self.events.send(Event::Back).unwrap();
        let (_, _, exit, ended) = watching.join().unwrap();
        assert_eq!(exit, Exit::Back);
        ended
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

#[test]
#[ignore = "needs mpv"]
fn many_quality_changes_keep_the_place() {
    let mut stage = stage("changes", 1080, &[]);
    let watching = stage.watch();
    stage.plays("1080", 0.0, 20);
    stage.jump(20.0);
    stage.plays("1080", 20.0, 10);
    for quality in ["720", "480", "2160", "1080"].iter().cycle().take(16) {
        let place = stage.place();
        stage.pick(quality);
        stage.plays(quality, place, 15);
        assert!(stage.place() < place + 10.0, "it jumped ahead");
    }
    // Impatient: only the last one counts.
    for quality in ["720", "480", "720"] {
        stage.pick(quality);
    }
    stage.plays("720", 20.0, 15);
    let ended = stage.leave(watching);
    assert_eq!(ended.quality, Some(720));
    assert!(ended.positions[0].1 > 20.0);
}

#[test]
#[ignore = "needs mpv"]
fn a_quality_that_does_not_work_leaves_the_old_one() {
    let mut stage = stage("refused", 1080, &[("2160", Fault::Refused)]);
    let watching = stage.watch();
    stage.plays("1080", 1.0, 20);
    // yt-dlp finds nothing: the picture never stops.
    stage.pick("1440");
    let place = stage.place();
    stage.plays("1080", place + 3.0, 10);
    // There is an address, but YouTube refuses it.
    stage.pick("2160");
    stage.until("the try", 15, || stage.quality().as_deref() != Some("1080"));
    stage.plays("1080", place + 3.0, 45);
    assert_eq!(stage.leave(watching).quality, None);
}

#[test]
#[ignore = "needs mpv"]
fn a_stream_that_breaks_goes_on_in_a_lower_quality() {
    for (name, fault) in [("cut", Fault::CutOff), ("hangs", Fault::Hangs)] {
        let mut stage = stage(name, 1080, &[("1080", fault)]);
        let watching = stage.watch();
        stage.plays("1080", 1.0, 20);
        stage.jump(25.0);
        // The picture is 720p, whatever the address says.
        stage.plays("480", 33.0, 100);
        assert!(stage.place() < 45.0, "it lost its place");
        stage.leave(watching);
    }
}

#[test]
#[ignore = "needs mpv"]
fn a_video_waits_for_the_internet() {
    let mut stage = stage("offline", 1080, &[("1080", Fault::CutOff)]);
    let watching = stage.watch();
    stage.plays("1080", 1.0, 20);
    let marker = stage.data.join("offline");
    std::fs::write(&marker, "").unwrap();
    // The app writes this down when mpv asks it for the addresses.
    let format = cattube_core::player::format_string(1080, Codec::Vp9, false);
    let link = Link::new(&stage.data, "aqz-KE-bpKQ", &format).unwrap();
    link.save_reason("getaddrinfo failed");
    stage.jump(25.0);
    // Long enough for every other remedy to run out.
    std::thread::sleep(Duration::from_secs(40));
    assert!(!watching.is_finished(), "it gave up");
    stage.faults.lock().unwrap().clear();
    std::fs::remove_file(marker).unwrap();
    // At the same place, in the same quality.
    stage.plays("1080", 28.0, 20);
    assert!(stage.place() < 45.0, "it lost its place");
    stage.leave(watching);
}

#[test]
#[ignore = "needs mpv"]
fn a_crash_goes_on_in_a_new_mpv() {
    let mut stage = stage("crash", 1080, &[]);
    let watching = stage.watch();
    stage.plays("1080", 0.0, 20);
    stage.jump(30.0);
    stage.plays("1080", 31.0, 10);
    let pid = stage.number("pid").unwrap().to_string();
    let killed = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &pid])
        .output()
        .unwrap();
    assert!(killed.status.success());
    let (mut player, session, exit, _) = watching.join().unwrap();
    assert_eq!(exit, Exit::Again);
    assert!((30.0..40.0).contains(&session.start), "{}", session.start);

    player.start().unwrap();
    stage.client = player.client().unwrap().clone();
    let place = session.start;
    (stage.player, stage.session) = (Some(player), session);
    let watching = stage.watch();
    stage.plays("1080", place, 20);
    stage.leave(watching);
}
