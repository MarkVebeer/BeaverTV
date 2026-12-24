//! Stands in for yt-dlp in the player tests (`youtube/stress.rs`). It answers
//! with addresses on the test's own server, whose port is in `fake-port.txt`
//! beside it. There is no 1440p. With a file `offline` beside it, it finds
//! nothing.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        return println!("1.0");
    }
    let format = args
        .iter()
        .position(|a| a == "--format")
        .and_then(|i| args.get(i + 1))
        .map_or("", String::as_str);
    let height: String = format
        .split("height<=")
        .nth(1)
        .unwrap_or("2160")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if height == "1440" {
        eprintln!("ERROR: Requested format is not available");
        std::process::exit(1);
    }
    let exe = std::env::current_exe().expect("own path");
    if exe.with_file_name("offline").exists() {
        eprintln!("ERROR: getaddrinfo failed");
        std::process::exit(1);
    }
    let port = std::fs::read_to_string(exe.with_file_name("fake-port.txt")).expect("port");
    let id = args.last().and_then(|a| a.rsplit('=').next()).unwrap_or("");
    let stream = |name: &str, picture: &str, sound: &str| {
        format!(
            r#"{{"format_id": "{name}", "protocol": "https", "ext": "mp4", "vcodec": "{picture}", "acodec": "{sound}", "url": "http://127.0.0.1:{}/{height}/{name}"}}"#,
            port.trim()
        )
    };
    println!(
        r#"{{"id": "{id}", "title": "Test", "duration": 60, "extractor": "youtube", "protocol": "https+https", "requested_formats": [{}, {}]}}"#,
        stream("picture", "avc1", "none"),
        stream("sound", "none", "mp4a")
    );
}
