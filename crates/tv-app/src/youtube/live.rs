//! Against the real YouTube: `cargo test -p tv-app live -- --ignored`.
//! Nothing is signed in and the user's own files are not touched.

use super::*;

fn data() -> PathBuf {
    std::env::temp_dir().join("tv-youtube-live")
}

#[test]
#[ignore = "needs the internet"]
fn sign_in_gives_a_code() {
    let code = auth::sign_in_code("0123456789abcdef0123456789abcdef").unwrap();
    assert!(!code.user_code.is_empty() && code.url.contains("google.com"));
}

#[test]
#[ignore = "needs the internet, downloads yt-dlp"]
fn yt_dlp_is_unpacked_and_kept() {
    let first = Instant::now();
    println!(
        "{:?} in {:?}",
        tools::ensure(&data(), false).unwrap(),
        first.elapsed()
    );
    assert!(player::yt_dlp_dir(&data()).join("yt-dlp.exe").is_file());
    let kept = std::fs::read_to_string(data().join("yt-dlp.version")).unwrap();
    assert!(!kept.is_empty(), "the newest version is not known");
    let again = Instant::now();
    println!(
        "{:?} in {:?}",
        tools::ensure(&data(), true).unwrap(),
        again.elapsed()
    );
    assert!(
        again.elapsed() < Duration::from_secs(10),
        "downloaded twice"
    );
}

#[test]
#[ignore = "needs the internet"]
fn a_phone_gets_a_code() {
    let config = data().join("phone");
    let code = phone::code(&config).unwrap();
    assert_eq!(code.replace(' ', "").len(), 12);
    // The kept screen gets a new code.
    assert!(phone::is_set_up(&config));
    assert_ne!(phone::code(&config).unwrap(), code);
    let (tx, asks) = std::sync::mpsc::channel();
    let _phone = phone::start(config, Box::new(|| None), move |ask| {
        let _ = tx.send(ask);
    });
    // Online and nobody there: nothing is asked for.
    assert!(asks.recv_timeout(Duration::from_secs(5)).is_err());
}

#[test]
#[ignore = "needs the internet"]
fn lists_search_and_pictures() {
    let ctx = ytc::context("en", "HU");
    let home = api::page(&ctx, ytc::feeds::HOME, None).unwrap();
    assert!(home.tiles().iter().any(Tile::playable));
    let found = api::search(&ctx, "árvíztűrő tükörfúrógép", None).unwrap();
    let tile = found.tiles().into_iter().find(Tile::playable).unwrap();
    api::details(&ctx, &tile.id, None).unwrap();
    assert!(!api::suggestions("cica").is_empty());
    let blurred = format!("{}#blur", tile.thumb);
    let picture = pictures::fetch_image(&data().join("cache"), &blurred).unwrap();
    assert!(tv_ui::images::decode_png(&picture).is_some());
}

/// Opens a small window with sound.
#[test]
#[ignore = "needs the internet and mpv"]
fn a_video_plays_and_back_leaves_it() {
    println!("{:?}", tools::ensure(&data(), false).unwrap());
    let mut config = player_config(&data(), (239, 68, 68));
    config.fullscreen = false;
    config
        .extra_args
        .extend(["--geometry=640x360".into(), "--volume=10".into()]);
    let mut player = tv_player::Player::new(config);
    player.start().unwrap();
    let client = player.client().unwrap().clone();
    let prefs = prefs::Prefs::default();
    let mut session = watch::Session {
        first: Tile {
            id: "aqz-KE-bpKQ".into(),
            title: "Big Buck Bunny".into(),
            ..Tile::default()
        },
        start: 30.0,
        queue: Vec::new(),
        ctx: ytc::context("en", "HU"),
        refresh: None,
        history_of: None,
        cache: data().join("cache"),
        data: data(),
        autoplay: prefs.autoplay,
        sponsorblock: Some(prefs.sb_categories),
        skip: prefs.skip,
        crashes: 0,
        max_height: 720,
        codec: prefs.codec,
        hdr: false,
        speed: 1.0,
        subs_on: false,
        sub_lang: prefs.sub_lang,
        buffer_mib: prefs.buffer,
        region: prefs.region,
    };
    let started = Instant::now();
    let viewer = std::thread::spawn(move || {
        let place = || {
            client
                .get_property("time-pos")
                .ok()
                .and_then(|p| p.as_f64())
        };
        while place().is_none_or(|p| p < 33.0) && started.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("3 s played after {:?}", started.elapsed());
        // Back, as the remote sends it.
        let key = |k: &str| client.command(&["keypress".into(), k.into()]).unwrap();
        key("ESC");
    });
    let (exit, ended) = watch::watch(&mut player, &mut session);
    viewer.join().unwrap();
    assert_eq!(exit, Exit::Back);
    assert!(ended.positions[0].1 >= 33.0, "{ended:?}");
    assert!(player::checkpoint(&data(), "aqz-KE-bpKQ").is_some());
}
