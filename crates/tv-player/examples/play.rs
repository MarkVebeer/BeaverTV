//! Plays local videos one after another with the same mpv.
//!
//! `cargo run -p tv-player --example play -- a.mkv b.mp4`
//!
//! Left and Right seek, OK pauses, Back goes to the next video, Home quits.

use std::path::Path;
use std::time::{Duration, Instant};
use tv_player::{Config, Event, Media, PlayOptions, Player};

fn main() -> std::io::Result<()> {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: play <video> [<video> ...]");
        std::process::exit(2);
    }
    let mut player = Player::new(Config {
        mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
        ..Config::default()
    });
    let started = Instant::now();
    player.start()?;
    println!("mpv ready in {:?}", started.elapsed());

    for file in &files {
        let started = Instant::now();
        let id = player.play(Media::File(Path::new(file)), &PlayOptions::default())?;
        loop {
            let Some(event) = player.wait_event(Duration::from_secs(1)) else {
                continue;
            };
            println!("{event:?}");
            match event {
                Event::Loaded { id: i } if i == id => {
                    println!("{file} open in {:?}", started.elapsed());
                }
                Event::Back => player.stop()?,
                Event::Home => return Ok(()),
                Event::Ended { id: i, .. } if i == id => break,
                Event::Exited => break,
                _ => {}
            }
        }
    }
    Ok(())
}
