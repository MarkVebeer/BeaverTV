//! Changing the quality on a real server: Jellyfin's public demo. Without a
//! window or sound.
//! `cargo test -p tv-app jellyfin_demo -- --ignored --nocapture`

use super::*;
use std::sync::Arc;
use std::sync::mpsc::channel;
use tv_player::Config;

const DEMO: &str = "https://demo.jellyfin.org/stable";

struct Remote(Arc<Client>);

impl Remote {
    fn press(&self, keys: &str) {
        for key in keys.split(' ') {
            self.0.send(&["keypress".into(), key.into()]).unwrap();
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    fn number(&self, name: &str) -> f64 {
        let value = self.0.get_property(name).ok();
        value.and_then(|v| v.as_f64()).unwrap_or(-1.0)
    }

    fn converted(&self) -> bool {
        let path = self.0.get_property("path").ok();
        path.is_some_and(|p| p.as_str().is_some_and(|p| p.contains(".m3u8")))
    }

    fn path(&self) -> String {
        let path = self.0.get_property("path").ok();
        path.and_then(|p| p.as_str().map(str::to_string))
            .unwrap_or_default()
    }

    fn until(&self, what: &str, check: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !check(self) {
            assert!(start.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(100));
        }
        println!(
            "{what}: {:.1} s; at {:.1} s, {} lines, {:.3} fps, converted {}",
            start.elapsed().as_secs_f64(),
            self.number("time-pos"),
            self.number("height"),
            self.number("container-fps"),
            self.converted()
        );
    }
}

#[test]
#[ignore = "needs the internet and mpv"]
fn jellyfin_demo_changes_the_quality() {
    let server = jf::Server {
        id: String::new(),
        name: String::new(),
        address: DEMO.into(),
    };
    let device = format!("beavertv-test-{}", std::process::id());
    let account = server::login(&device, &server, "demo", "").unwrap();
    let found = server::search(&device, &account, "Llama Drama").unwrap();
    let item = found[0].items[0].clone();

    let script = std::env::temp_dir().join(format!("{device}.lua"));
    let extras = include_str!("../../../../assets/player-extras.lua");
    let bar = include_str!("../../../../assets/catfyn-osd.lua");
    std::fs::write(&script, bar.replace("--@include player-extras.lua", extras)).unwrap();
    // The script's name inside mpv comes from its file.
    let folder = std::env::temp_dir().join(&device);
    std::fs::create_dir_all(&folder).unwrap();
    let named = folder.join("catfyn-osd.lua");
    std::fs::rename(&script, &named).unwrap();
    let mut player = Player::new(Config {
        mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
        extra_args: vec![
            "--vo=null".into(),
            "--ao=null".into(),
            "--ytdl=no".into(),
            format!("--script={}", named.display()),
        ],
        ..Config::default()
    });
    player.start().unwrap();
    let remote = Remote(player.client().unwrap().clone());

    let (picks, picked) = channel();
    let mut watch = Watch {
        device,
        account,
        item,
        from_start: true,
        place: None,
        kept_at: None,
        crashes: 0,
        speed: 1.0,
        settings: Settings::default(),
        converting: Converting::default(),
        picked: Box::new(move |track| picks.send(track).unwrap()),
        cache: folder.clone(),
        unsent: Unsent::default(),
        broke: None,
    };
    let session = std::thread::spawn(move || watch.run(&mut player, || {}));

    remote.until("the original plays", |r| r.number("time-pos") > 3.0);
    assert!(!remote.converted() && remote.number("height") > 1000.0);
    // To the button, and in its menu from Original down to 720p.
    remote.press("ENTER RIGHT RIGHT RIGHT RIGHT ENTER DOWN DOWN ENTER");
    remote.until("720p plays from there", |r| {
        r.converted() && r.number("height") <= 720.0 && r.number("time-pos") > 4.0
    });
    assert!(remote.number("time-pos") < 40.0);
    assert_eq!(
        picked.try_recv(),
        Ok(Track::Quality(Quality::parse("720", "")))
    );
    remote
        .0
        .command(&["seek".into(), 60.0.into(), "absolute".into()])
        .unwrap();
    remote.until("a jump in it", |r| {
        (61.0..80.0).contains(&r.number("time-pos"))
    });
    let before = remote.path();
    // The bar closes by itself. Less bandwidth: from 720p up to the first row,
    // and Back takes it.
    std::thread::sleep(Duration::from_secs(5));
    remote.press("ENTER RIGHT RIGHT RIGHT RIGHT ENTER UP UP UP");
    remote.press("LEFT LEFT LEFT LEFT LEFT LEFT LEFT LEFT LEFT LEFT ESC");
    remote.until("2 Mbps plays", |r| {
        r.converted() && r.path() != before && (60.5..110.0).contains(&r.number("time-pos"))
    });
    assert_eq!(
        picked.recv_timeout(Duration::from_secs(5)),
        Ok(Track::Quality(Quality::parse("720", "2")))
    );
    // The demo has no film with two sounds, so the control bar hears of two.
    let sounds = ["1", "English", "eng", "yes", "2", "Magyar", "hun", "no"];
    let mut told = vec!["catfyn-sounds"];
    told.extend(sounds);
    osd(&remote.0, &told);
    std::thread::sleep(Duration::from_secs(5));
    remote.press("ENTER RIGHT RIGHT RIGHT RIGHT RIGHT ENTER DOWN ENTER");
    assert_eq!(
        picked.recv_timeout(Duration::from_secs(5)),
        Ok(Track::Audio("hun".into()))
    );
    while !session.is_finished() {
        let _ = remote.0.send(&["keypress".into(), "ESC".into()]);
        std::thread::sleep(Duration::from_millis(300));
    }
    assert_eq!(session.join().unwrap(), Exit::Back);
    let _ = std::fs::remove_dir_all(folder);
}
