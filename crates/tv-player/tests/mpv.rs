//! Tests with a real mpv, without a window or sound. They need mpv beside the
//! test program, on the PATH, or named in `TV_PLAYER_MPV`:
//! `cargo test -p tv-player -- --ignored`

use std::io::{Read, Write};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use tv_player::json::Json;
use tv_player::{Config, DOLBY_DTS, EndReason, Event, Media, PlayOptions, Player, Subtitle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, EnumWindows, FindWindowExW, GetClientRect, GetMessageW,
    GetWindowThreadProcessId, IsWindowVisible, MSG, WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_POPUP,
    WS_VISIBLE,
};

const VIDEO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/test.mp4");

fn player() -> Player {
    let mut player = Player::new(Config {
        mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
        fullscreen: false,
        extra_args: vec!["--vo=null".into(), "--ao=null".into()],
        ..Config::default()
    });
    player.start().unwrap();
    player
}

/// Six silent seconds with Dolby Digital 5.1.
const DOLBY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dolby.mkv");

fn wait_for(player: &Player, what: &str, matches: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(10);
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match player.wait_event(left) {
            Some(event) if matches(&event) => return event,
            _ => {}
        }
    }
    panic!("no event: {what}");
}

fn play(player: &mut Player, options: &PlayOptions) -> u64 {
    let id = player.play(Media::File(Path::new(VIDEO)), options).unwrap();
    wait_for(player, "loaded", |e| *e == Event::Loaded { id });
    id
}

fn until(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !check() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn pid(player: &Player) -> Option<f64> {
    player
        .client()
        .ok()?
        .get_property("pid")
        .ok()
        .as_ref()
        .and_then(Json::as_f64)
}

#[test]
#[ignore = "needs mpv"]
fn one_mpv_plays_video_after_video() {
    let mut player = player();
    let first_pid = pid(&player);
    assert!(first_pid.is_some());

    let first = play(&mut player, &PlayOptions::default());
    until("position", || player.state().position.is_some());
    until("duration", || {
        player
            .state()
            .duration
            .is_some_and(|d| (d - 12.0).abs() < 0.5)
    });

    // Replaced without a stop in between.
    let second = play(&mut player, &PlayOptions::default());
    assert_ne!(first, second);
    assert_eq!(player.state().id, Some(second));

    player.stop().unwrap();
    wait_for(
        &player,
        "stopped",
        |e| matches!(e, Event::Ended { id, reason: EndReason::Stopped, .. } if *id == second),
    );
    assert_eq!(player.state().id, None);

    play(&mut player, &PlayOptions::default());
    assert_eq!(pid(&player), first_pid);
}

#[test]
#[ignore = "needs mpv"]
fn dolby_goes_on_undecoded_only_where_it_is_asked_for() {
    let mut player = player();
    let client = player.client().unwrap().clone();
    let format = || {
        let format = client.get_property("audio-out-params/format").ok();
        format.and_then(|f| f.as_str().map(str::to_string))
    };
    let undecoded = || format().map(|f| f == "spdif-ac3");
    let mut open = |codecs: &str| {
        let options = PlayOptions {
            options: vec![("audio-spdif".into(), codecs.into())],
            ..PlayOptions::default()
        };
        let file = Media::File(Path::new(DOLBY));
        let id = player.play(file, &options).unwrap();
        wait_for(&player, "loaded", |e| *e == Event::Loaded { id });
    };
    open(DOLBY_DTS);
    until("passthrough", || undecoded() == Some(true));

    // Another speed needs decoded sound. The video goes on.
    let set = |codecs: &str| {
        let option = "file-local-options/audio-spdif";
        client.set_property(option, codecs).unwrap();
    };
    set("");
    client.set_property("speed", 2.0).unwrap();
    until("decoded", || undecoded() == Some(false));
    client.set_property("speed", 1.0).unwrap();
    set(DOLBY_DTS);
    until("passthrough again", || undecoded() == Some(true));
    let place = || client.get_property("time-pos").ok()?.as_f64();
    let before = place().unwrap();
    until("the video goes on", || place().is_some_and(|p| p > before));

    open("");
    until("decoded in the next video", || undecoded() == Some(false));
}

#[test]
#[ignore = "needs mpv"]
fn starts_pauses_and_seeks() {
    let mut player = player();
    play(
        &mut player,
        &PlayOptions {
            start: 5.0,
            title: Some("Cím, \"idézőjel\" = 100%".into()),
            ..PlayOptions::default()
        },
    );
    player.set_paused(true).unwrap();
    until("paused", || player.state().paused);
    until("start position", || {
        player
            .state()
            .position
            .is_some_and(|p| (4.9..7.0).contains(&p))
    });
    assert_eq!(
        player
            .client()
            .unwrap()
            .get_property("media-title")
            .unwrap(),
        Json::Str("Cím, \"idézőjel\" = 100%".into())
    );

    player.seek_to(2.0).unwrap();
    until("seek", || {
        player
            .state()
            .position
            .is_some_and(|p| (p - 2.0).abs() < 0.1)
    });

    // The title and start of one video do not stay for the next, nor does
    // the pause.
    play(&mut player, &PlayOptions::default());
    assert_eq!(
        player
            .client()
            .unwrap()
            .get_property("media-title")
            .unwrap(),
        Json::Str("test.mp4".into())
    );
    until("plays", || {
        let state = player.state();
        !state.paused && state.position.is_some_and(|p| p < 3.0)
    });
}

#[test]
#[ignore = "needs mpv"]
fn reports_the_end_and_a_bad_file() {
    let mut player = player();
    let id = play(
        &mut player,
        &PlayOptions {
            start: 11.0,
            ..PlayOptions::default()
        },
    );
    let event = wait_for(&player, "end", |e| matches!(e, Event::Ended { .. }));
    let Event::Ended {
        id: ended,
        reason,
        position,
    } = event
    else {
        unreachable!()
    };
    assert_eq!((ended, reason), (id, EndReason::Finished));
    assert!(position.unwrap() > 11.0);

    let bad = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let id = player
        .play(Media::File(Path::new(bad)), &PlayOptions::default())
        .unwrap();
    wait_for(
        &player,
        "failed",
        |e| matches!(e, Event::Ended { id: i, reason: EndReason::Failed(_), .. } if *i == id),
    );
    play(&mut player, &PlayOptions::default());
}

#[test]
#[ignore = "needs mpv"]
fn remote_keys_reach_the_player_and_the_app() {
    let mut player = player();
    play(&mut player, &PlayOptions::default());
    let press = |key: &str| {
        player
            .client()
            .unwrap()
            .command(&["keypress".into(), key.into()])
            .unwrap();
    };
    press("ENTER");
    wait_for(&player, "paused", |e| *e == Event::Paused(true));

    // Held down, OK still counts once, and Right keeps seeking.
    let hold = |key: &str, time: u64| {
        let client = player.client().unwrap();
        client.command(&["keydown".into(), key.into()]).unwrap();
        std::thread::sleep(Duration::from_millis(time));
        client.command(&["keyup".into(), key.into()]).unwrap();
    };
    hold("ENTER", 1000);
    wait_for(&player, "playing", |e| *e == Event::Paused(false));
    assert_eq!(player.poll_event(), None);
    player.set_paused(true).unwrap();
    player.seek_to(0.0).unwrap();
    until("back at the start", || {
        player.state().position.is_some_and(|p| p < 0.1)
    });
    // One step is 10 s, the video 12 s: only a second step reaches the end.
    hold("RIGHT", 1000);
    wait_for(&player, "end", |e| {
        matches!(
            e,
            Event::Ended {
                reason: EndReason::Finished,
                ..
            }
        )
    });

    play(&mut player, &PlayOptions::default());
    let press = |key: &str| {
        player
            .client()
            .unwrap()
            .command(&["keypress".into(), key.into()])
            .unwrap();
    };
    for key in ["ESC", "BS", "STOP"] {
        press(key);
        wait_for(&player, key, |e| *e == Event::Back);
    }
    for key in ["HOME", "HOMEPAGE"] {
        press(key);
        wait_for(&player, key, |e| *e == Event::Home);
    }
    // mpv's own keys are off: "q" would quit.
    press("q");
    assert!(pid(&player).is_some());
}

#[test]
#[ignore = "needs mpv"]
fn options_and_messages_belong_to_one_video() {
    let mut player = player();
    let header = |player: &Player| {
        player
            .client()
            .unwrap()
            .get_property("http-header-fields")
            .unwrap()
    };
    play(
        &mut player,
        &PlayOptions {
            options: vec![
                // One header: the commas are part of it.
                (
                    "http-header-fields-append".into(),
                    "Authorization: MediaBrowser Client=\"a\", Token=\"b\"".into(),
                ),
                ("http-header-fields-append".into(), "X-Second: 2".into()),
            ],
            ..PlayOptions::default()
        },
    );
    assert_eq!(
        header(&player),
        Json::Arr(vec![
            Json::Str("Authorization: MediaBrowser Client=\"a\", Token=\"b\"".into()),
            Json::Str("X-Second: 2".into()),
        ])
    );

    let client = player.client().unwrap().clone();
    std::thread::spawn(move || {
        client.send(&["script-message".into(), "hello".into(), "a b".into()])
    });
    wait_for(&player, "message", |e| {
        *e == Event::Message(vec!["hello".into(), "a b".into()])
    });

    play(&mut player, &PlayOptions::default());
    assert_eq!(header(&player), Json::Arr(vec![]));
}

/// A server with one subtitle. It never answers for any other address.
fn subtitle_server() -> std::net::SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut silent = Vec::new();
        for mut stream in listener.incoming().map_while(Result::ok) {
            let mut request = [0; 4096];
            let count = stream.read(&mut request).unwrap_or(0);
            if request[..count].starts_with(b"GET /good.srt ") {
                let body = "1\n00:00:00,000 --> 00:00:12,000\nSzia\n";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            } else {
                silent.push(stream);
            }
        }
    });
    address
}

/// Titles of the separate subtitle files, and which one is on.
fn external_subtitles(player: &Player) -> Vec<(String, bool)> {
    let tracks = player.client().unwrap().get_property("track-list").unwrap();
    let is = |t: &Json, key: &str| t.get(key).and_then(Json::as_bool) == Some(true);
    tracks
        .as_arr()
        .unwrap()
        .iter()
        .filter(|t| is(t, "external"))
        .map(|t| {
            let title = t.get("title").and_then(Json::as_str).unwrap_or_default();
            (title.to_string(), is(t, "selected"))
        })
        .collect()
}

#[test]
#[ignore = "needs mpv"]
fn dead_subtitles_do_not_hold_up_a_video() {
    // The silent server would take mpv a minute. A busy PC can take seconds to
    // start the first video.
    const SOON: Duration = Duration::from_secs(6);
    let server = subtitle_server();
    let subtitle = |url: String, title: &str, select| Subtitle {
        url,
        title: title.into(),
        lang: "hun".into(),
        select,
    };
    let options = PlayOptions {
        subtitles: vec![
            subtitle("http://127.0.0.1:9/refused.srt".into(), "Refused", true),
            subtitle(format!("http://{server}/silent.srt"), "Silent", false),
            subtitle(format!("http://{server}/good.srt"), "Jó", true),
        ],
        ..PlayOptions::default()
    };
    let mut player = player();
    // Twice: the second video must not wait for the subtitles of the first.
    for _ in 0..2 {
        let started = Instant::now();
        play(&mut player, &options);
        assert!(started.elapsed() < SOON);
        until("the good subtitle", || {
            external_subtitles(&player) == [("Jó".to_string(), true)]
        });
    }
    let started = Instant::now();
    play(&mut player, &PlayOptions::default());
    assert!(started.elapsed() < SOON);
    assert_eq!(external_subtitles(&player), []);

    // Leaving at once, before the subtitles are even asked for.
    player
        .play(Media::File(Path::new(VIDEO)), &options)
        .unwrap();
    player.stop().unwrap();
    play(&mut player, &options);
    let started = Instant::now();
    drop(player);
    assert!(started.elapsed() < Duration::from_secs(3));
}

/// Windows of a process: all its top-level ones that show, and its child of
/// `parent`, with its size.
fn windows_of(pid: u32, parent: HWND) -> (usize, Option<(i32, i32)>) {
    unsafe extern "system" fn count(window: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the tuple below, which outlives the call.
        unsafe {
            let (pid, found) = &mut *(data as *mut (u32, usize));
            let mut owner = 0;
            GetWindowThreadProcessId(window, &mut owner);
            if owner == *pid && IsWindowVisible(window) != 0 {
                *found += 1;
            }
        }
        1
    }
    let mut data = (pid, 0usize);
    // SAFETY: the pointers are to live values of the types Windows expects.
    unsafe {
        EnumWindows(Some(count), (&raw mut data) as LPARAM);
        let class: Vec<u16> = "mpv\0".encode_utf16().collect();
        let child = FindWindowExW(parent, null_mut(), class.as_ptr(), null());
        let size = (!child.is_null()).then(|| {
            let mut r = RECT::default();
            GetClientRect(child, &mut r);
            (r.right, r.bottom)
        });
        (data.1, size)
    }
}

#[test]
#[ignore = "needs mpv and a desktop"]
fn a_video_stays_inside_the_window_it_is_given() {
    // Like the app: sizes in real pixels at any display scaling.
    // SAFETY: no pointers involved.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (send, window) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: a plain window of a class Windows has. This thread made it
        // and handles its messages until the test ends.
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class.as_ptr(),
                null(),
                WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                0,
                320,
                180,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            send.send(window as isize).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    });
    let window = window.recv().unwrap();
    assert_ne!(window, 0);
    let mut player = Player::new(Config {
        mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
        window: Some(window),
        extra_args: vec!["--ao=null".into()],
        ..Config::default()
    });
    player.start().unwrap();
    let pid = pid(&player).unwrap() as u32;
    let parent = window as HWND;
    assert_eq!(windows_of(pid, parent), (0, None), "idle");

    for _ in 0..2 {
        play(&mut player, &PlayOptions::default());
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(1) {
            assert_eq!(windows_of(pid, parent).0, 0, "a window outside");
        }
        assert_eq!(windows_of(pid, parent).1, Some((320, 180)));
    }
    player.stop().unwrap();
    until("the video is gone", || windows_of(pid, parent).1.is_none());
}

#[test]
#[ignore = "needs mpv"]
fn a_lost_mpv_comes_back() {
    let mut player = player();
    let first = play(&mut player, &PlayOptions::default());
    let first_pid = pid(&player);
    let _ = player.client().unwrap().command(&["quit".into()]);
    wait_for(&player, "exited", |e| *e == Event::Exited);
    assert!(player.set_paused(true).is_err());
    let video = Media::File(Path::new(VIDEO));
    assert!(player.play(video, &PlayOptions::default()).is_err());

    player.start().unwrap();
    let second = play(&mut player, &PlayOptions::default());
    assert!(second > first);
    assert_ne!(pid(&player), first_pid);
}

#[test]
fn a_program_that_is_not_mpv_is_an_error() {
    let program = r"C:\Windows\System32\whoami.exe";
    let mut player = Player::new(Config {
        mpv: Some(program.into()),
        ..Config::default()
    });
    let started = Instant::now();
    assert!(player.start().is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
}
