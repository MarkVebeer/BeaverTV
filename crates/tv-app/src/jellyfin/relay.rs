//! Opens a converted video in the middle, without making the server start
//! twice.
//!
//! The server needs seconds to start converting, and starts over for every
//! other place that is asked for. mpv always asks for the first two pieces of a
//! list before it goes to its place. So the app asks for the right piece
//! itself, and mpv gets its list from here: a small web server that only this
//! computer reaches, under a name that only mpv knows, since the list holds the
//! sign-in. In place of the first two pieces it gives out the right
//! one with its clock turned back, because mpv only looks at what kind of video
//! that is. Everything else mpv gets from the Jellyfin server.

use super::http::{self, Headers};
use crate::farewell;
use catfyn_core::jellyfin as jf;
use catfyn_core::util::random_hex;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// mpv looks at this many pieces at the start of the list.
const PEEKED: usize = 2;
/// A place this close behind the start of a piece also needs the one before.
const EDGE: f64 = 0.5;
/// No request of mpv has this many bytes.
const LONGEST: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    start: f64,
    length: f64,
    url: String,
}

struct Shared {
    list: Vec<Piece>,
    /// For the server. They hold the sign-in.
    headers: Vec<(&'static str, String)>,
    /// The piece where the video goes on, and its number.
    place: usize,
    piece: Vec<u8>,
    /// The folder of everything here. Nobody else on this computer knows it.
    secret: String,
    /// mpv is there, so the first pieces are the real ones from now on.
    opened: AtomicBool,
    stop: AtomicBool,
}

pub struct Relay {
    shared: Arc<Shared>,
    here: SocketAddr,
    pub url: String,
}

impl Relay {
    /// Get the list behind `from` and the piece at `place`. Takes as long as the
    /// server needs. `None`: the place is at the start, and mpv does it right.
    pub fn start(from: &str, headers: &Headers, place: f64) -> Result<Option<Self>, String> {
        let get = |url: &str| {
            // The headers hold the sign-in.
            if jf::origin(url) != jf::origin(from) {
                return Err("a list that leads to another server".to_string());
            }
            http::patient(url, headers).map_err(|e| e.text)
        };
        let text = |url: &str| get(url).map(|b| String::from_utf8_lossy(&b).into_owned());
        let mut address = from.to_string();
        let mut list = text(&address)?;
        if list.contains("#EXT-X-STREAM-INF") {
            let lines = list.lines().map(str::trim).filter(|l| !l.is_empty());
            let inner = lines.into_iter().find(|l| !l.starts_with('#'));
            address = beside(&address, inner.ok_or("an empty list")?);
            list = text(&address)?;
        }
        let list = parse(&list, &address);
        // mpv sends the sign-in to all of them.
        if list.iter().any(|p| jf::origin(&p.url) != jf::origin(from)) {
            return Err("a list that leads to another server".into());
        }
        let after = list.partition_point(|p| p.start <= place - EDGE);
        let place = after.saturating_sub(1);
        if place < PEEKED {
            return Ok(None);
        }
        let began = Instant::now();
        let piece = get(&list[place].url)?;
        let took = began.elapsed().as_secs_f64();
        tv_platform::log!("the server needed {took:.1} s to start converting");
        Self::serve(list, headers, place, piece)
            .map(Some)
            .map_err(|e| e.to_string())
    }

    fn serve(
        list: Vec<Piece>,
        headers: &Headers,
        place: usize,
        piece: Vec<u8>,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let here = listener.local_addr()?;
        let secret = random_hex(16)?;
        let url = format!("http://{here}/{secret}/video.m3u8");
        let shared = Arc::new(Shared {
            list,
            headers: headers.to_vec(),
            place,
            piece,
            secret,
            opened: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let for_server = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if for_server.stop.load(Ordering::SeqCst) {
                    return;
                }
                let shared = for_server.clone();
                std::thread::spawn(move || {
                    let _ = answer(stream, &shared);
                });
            }
        });
        Ok(Self { shared, here, url })
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Wakes the thread that waits for connections.
        let _ = TcpStream::connect(self.here);
    }
}

fn answer(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::new(stream.try_clone()?.take(LONGEST));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    let path = first.split(' ').nth(1).unwrap_or("");
    let name = path
        .strip_prefix('/')
        .and_then(|p| p.strip_prefix(shared.secret.as_str()))
        .and_then(|p| p.strip_prefix('/'))
        .unwrap_or("");
    let number = name.strip_suffix(".ts").and_then(|n| n.parse().ok());
    let mut status = "200 OK".to_string();
    let mut body = Vec::new();
    match number.filter(|i: &usize| *i < shared.list.len()) {
        Some(i) if i == shared.place => {
            shared.opened.store(true, Ordering::SeqCst);
            body.clone_from(&shared.piece);
        }
        Some(i) if i < PEEKED && !shared.opened.load(Ordering::SeqCst) => {
            body.clone_from(&shared.piece);
            let back = shared.list[shared.place].start - shared.list[i].start;
            turn_back(&mut body, (back * 90_000.0).round() as u64);
        }
        // mpv does not follow to another address (`NETWORK`).
        Some(i) => match http::patient(&shared.list[i].url, &shared.headers) {
            Ok(piece) => body = piece,
            Err(_) => status = "502 Bad Gateway".into(),
        },
        None if name == "video.m3u8" => body = own_list(&shared.list, shared.place).into_bytes(),
        None => status = "404 Not Found".into(),
    }
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)?;
    farewell::finish(stream);
    Ok(())
}

/// The list with the pieces that come from here under their numbers.
fn own_list(list: &[Piece], place: usize) -> String {
    let longest = list.iter().map(|p| p.length).fold(1.0, f64::max).ceil();
    let mut text = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:{longest}\n#EXT-X-MEDIA-SEQUENCE:0\n"
    );
    for (i, piece) in list.iter().enumerate() {
        text.push_str(&format!("#EXTINF:{:.6},\n", piece.length));
        if i < PEEKED || i == place {
            text.push_str(&format!("{i}.ts\n"));
        } else {
            text.push_str(&format!("{}\n", piece.url));
        }
    }
    text.push_str("#EXT-X-ENDLIST\n");
    text
}

fn parse(text: &str, address: &str) -> Vec<Piece> {
    let mut list = Vec::new();
    let (mut start, mut length) = (0.0, None);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            length = info
                .split(',')
                .next()
                .and_then(|n| n.trim().parse().ok())
                .filter(|n: &f64| n.is_finite() && *n >= 0.0);
        } else if !line.starts_with('#')
            && let Some(length) = length.take()
        {
            list.push(Piece {
                start,
                length,
                url: beside(address, line),
            });
            start += length;
        }
    }
    list
}

/// The address of `name` in a list at `address`.
fn beside(address: &str, name: &str) -> String {
    if name.contains("://") {
        return name.into();
    }
    let path = address.split('?').next().unwrap_or(address);
    let host = path.find("://").map_or(0, |i| i + 3);
    let end = if name.starts_with('/') {
        path[host..].find('/').map_or(path.len(), |i| host + i)
    } else {
        path.rfind('/').map_or(path.len(), |i| i + 1)
    };
    format!("{}{name}", &path[..end])
}

/// Take `back` off every time in an MPEG transport stream, in 1/90000 s.
fn turn_back(stream: &mut [u8], back: u64) {
    const ROUND: u64 = 1 << 33;
    let less = |time: u64| (time + ROUND - back % ROUND) % ROUND;
    for packet in stream.as_chunks_mut::<188>().0 {
        if packet[0] != 0x47 {
            continue;
        }
        let starts = packet[1] & 0x40 != 0;
        let (extra, content) = (packet[3] & 0x20 != 0, packet[3] & 0x10 != 0);
        let mut at = 4;
        if extra {
            let length = usize::from(packet[4]);
            if length >= 7 && packet[5] & 0x10 != 0 {
                let clock = &mut packet[6..11];
                let time = clock[..4].iter().fold(0, |t, b| t << 8 | u64::from(*b));
                let time = less(time << 1 | u64::from(clock[4] >> 7));
                clock[..4].copy_from_slice(&((time >> 1) as u32).to_be_bytes());
                clock[4] = clock[4] & 0x7f | ((time & 1) as u8) << 7;
            }
            at += 1 + length;
        }
        // A picture or a sound with its times.
        if !starts || !content || at + 9 > 188 || packet[at..at + 3] != [0, 0, 1] {
            continue;
        }
        // Tables of other kinds have no times at this place.
        if !matches!(packet[at + 3], 0xbd | 0xc0..=0xef | 0xfd) {
            continue;
        }
        let times = usize::from(packet[at + 7] >> 6);
        for n in 0..times.saturating_sub(1) {
            let from = at + 9 + n * 5;
            let Some(t) = packet.get_mut(from..from + 5) else {
                break;
            };
            let time = u64::from(t[0] >> 1 & 7) << 30
                | u64::from(t[1]) << 22
                | u64::from(t[2] >> 1) << 15
                | u64::from(t[3]) << 7
                | u64::from(t[4] >> 1);
            let time = less(time);
            t[0] = t[0] & 0xf1 | ((time >> 30) as u8 & 7) << 1;
            t[1] = (time >> 22) as u8;
            t[2] = ((time >> 15) as u8) << 1 | 1;
            t[3] = (time >> 7) as u8;
            t[4] = (time as u8) << 1 | 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_read() {
        let text = "#EXTM3U\n#EXTINF:3.0, nodesc\nhls1/main/0.ts?a=1\n#EXTINF:2.5,\n/x/1.ts\n#EXT-X-ENDLIST";
        let list = parse(text, "https://h:1/jf/videos/v/main.m3u8?k=/2");
        assert_eq!(list[0].url, "https://h:1/jf/videos/v/hls1/main/0.ts?a=1");
        assert_eq!(
            (list[1].url.as_str(), list[1].start),
            ("https://h:1/x/1.ts", 3.0)
        );
        let own = parse(&own_list(&list, 9), "http://127.0.0.1:9/video.m3u8");
        assert_eq!(own[1].url, "http://127.0.0.1:9/1.ts");
        assert_eq!((own[1].start, own[1].length), (3.0, 2.5));
    }

    #[test]
    fn the_clock_is_turned_back() {
        let mut packet = vec![0xff; 188];
        let time = |t: u64, mark: u8| {
            [
                mark | ((t >> 30) as u8 & 7) << 1 | 1,
                (t >> 22) as u8,
                ((t >> 15) as u8) << 1 | 1,
                (t >> 7) as u8,
                (t as u8) << 1 | 1,
            ]
        };
        let write = |packet: &mut [u8], pts, dts, pcr: u64| {
            packet[..6].copy_from_slice(&[0x47, 0x41, 0, 0x30, 7, 0x10]);
            packet[6..10].copy_from_slice(&((pcr >> 1) as u32).to_be_bytes());
            packet[10] = ((pcr & 1) as u8) << 7 | 0x7e;
            packet[11] = 0;
            packet[12..21].copy_from_slice(&[0, 0, 1, 0xe0, 0, 0, 0x80, 0xc0, 10]);
            packet[21..26].copy_from_slice(&time(pts, 0x30));
            packet[26..31].copy_from_slice(&time(dts, 0x10));
        };
        let big = (1 << 32) + 4_050_123;
        write(&mut packet, big, big - 3000, big - 9001);
        let mut wanted = packet.clone();
        write(&mut wanted, 4_050_123, 4_047_123, 4_041_122);
        turn_back(&mut packet, 1 << 32);
        assert_eq!(packet, wanted);
    }

    #[test]
    fn the_sign_in_stays_with_the_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let from = format!("http://{}/a.m3u8", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let list = "#EXTM3U\n#EXTINF:3,\nhttp://127.0.0.1:1/0.ts\n".repeat(9);
                let length = list.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 X\r\nContent-Length: {length}\r\n\r\n{list}"
                );
            }
        });
        assert!(Relay::start(&from, &[], 20.0).is_err());
    }

    #[test]
    fn mpv_gets_the_place_for_the_start() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut stream = server.accept().unwrap().0;
            let mut asked = [0; 4096];
            let count = stream.read(&mut asked).unwrap();
            let asked = String::from_utf8_lossy(&asked[..count]).to_lowercase();
            assert!(asked.starts_with("get /0 ") && asked.contains("x-key: secret"));
            let answer = "HTTP/1.1 200 X\r\nContent-Length: 5\r\n\r\nfirst";
            stream.write_all(answer.as_bytes()).unwrap();
        });
        let list: Vec<Piece> = (0..40)
            .map(|i| Piece {
                start: f64::from(i) * 3.0,
                length: 3.0,
                url: format!("http://{address}/{i}"),
            })
            .collect();
        let relay =
            Relay::serve(list, &[("X-Key", "secret".into())], 20, b"twenty".to_vec()).unwrap();
        let ask = |folder: &str, name: &str| {
            let mut stream = TcpStream::connect(relay.here).unwrap();
            let path = format!("{folder}/{name}");
            write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            std::io::read_to_string(stream).unwrap()
        };
        // Another program does not know the folder.
        assert!(ask("", "video.m3u8").contains("404"));
        assert!(ask("/0123", "20.ts").contains("404"));
        let folder = format!("/{}", relay.shared.secret);
        let get = |name: &str| ask(&folder, name);
        let own = get("video.m3u8");
        assert!(own.contains("\n1.ts\n") && own.contains("\n20.ts\n"));
        assert!(own.contains(&format!("\nhttp://{address}/2\n")));
        assert!(!own.contains(&format!("{address}/20\n")));
        // Until mpv has gone to its place.
        for name in ["0.ts", "1.ts", "20.ts"] {
            assert!(get(name).ends_with("twenty"), "{name}");
        }

        let start = get("0.ts");
        assert!(start.starts_with("HTTP/1.1 200") && start.ends_with("first"));
        // The server is gone now.
        assert!(get("1.ts").contains("502"));
        assert!(get("20.ts").ends_with("twenty"));
        assert!(get("99.ts").contains("404"));
    }
}
