//! A server that points to another one, with a real mpv.
//! `cargo test -p tv-app stress -- --ignored`

use super::NETWORK;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;
use tv_player::{Config, Media, PlayOptions, Player};

/// A server that gives `answer` to everything, and the requests it gets.
fn server(answer: String) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, got) = channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request: Vec<String> = lines
                .map_while(Result::ok)
                .take_while(|line| !line.is_empty())
                .collect();
            let _ = stream.write_all(answer.as_bytes());
            if tx.send(request.join("\n")).is_err() {
                break;
            }
        }
    });
    (address, got)
}

#[test]
#[ignore = "needs mpv"]
fn stress_the_sign_in_does_not_follow_to_another_server() {
    let nothing = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (other, other_got) = server(nothing.into());
    let (own, own_got) = server(format!(
        "HTTP/1.1 302 Found\r\nLocation: http://{other}/film.mkv\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    ));
    let mut player = Player::new(Config {
        mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
        extra_args: vec![
            "--vo=null".into(),
            "--ao=null".into(),
            "--ytdl=no".into(),
            format!("--stream-lavf-o={NETWORK}"),
        ],
        ..Config::default()
    });
    player.start().unwrap();
    let options = PlayOptions {
        options: vec![(
            "http-header-fields-append".into(),
            "Authorization: secret".into(),
        )],
        ..PlayOptions::default()
    };
    player
        .play(Media::Url(&format!("http://{own}/film.mkv")), &options)
        .unwrap();

    let request = own_got.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(request.contains("secret"), "{request}");
    assert_eq!(
        other_got.recv_timeout(Duration::from_secs(4)),
        Err(RecvTimeoutError::Timeout)
    );
}
