//! Large files from GitHub, for `tools`.

use super::http;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;
use ureq::ResponseExt;

/// How long nothing may come before giving up.
const STALL: Duration = Duration::from_secs(30);
/// A slow connection needs a while for 50 MB.
const TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// None of the files comes near this many bytes.
const MAX: u64 = 512 * 1024 * 1024;
const PIECE: usize = 64 * 1024;

pub const DISK_FULL: &str = "The disk is full. Free some space";
const BROKE_OFF: &str = "The download broke off";
const TOO_SLOW: &str = "The download took too long";

/// Save the file at `url` as `out`. `progress` hears how many bytes there are
/// so far, and how many it will be, when the server says.
pub fn save(
    url: &str,
    out: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    save_within(STALL, url, out, progress)
}

enum Piece {
    /// It begins. How long it is, when the server says.
    Length(Option<u64>),
    Data(Vec<u8>),
    End,
}

fn save_within(
    stall: Duration,
    url: &str,
    out: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let pieces = fetch(url);
    let mut file = File::create(out).map_err(|e| not_written(&e))?;
    let (mut done, mut all) = (0, None);
    loop {
        match pieces.recv_timeout(stall).map_err(|_| TOO_SLOW)?? {
            Piece::Length(length) => all = length,
            Piece::Data(data) => {
                file.write_all(&data).map_err(|e| not_written(&e))?;
                done += data.len() as u64;
                if done > MAX {
                    return Err("The download is too large".into());
                }
            }
            Piece::End if all.is_none_or(|all| all == done) => return Ok(()),
            Piece::End => return Err(BROKE_OFF.into()),
        }
        progress(done, all);
    }
}

/// Reads on a thread of its own, because a read can hang. The thread ends when
/// nobody listens any more, or after `TIMEOUT`.
fn fetch(url: &str) -> Receiver<Result<Piece, String>> {
    let (to, pieces) = sync_channel(4);
    let url = url.to_string();
    std::thread::spawn(move || {
        let read = || -> Result<(), String> {
            let mut reply = get(&url)?;
            let body = reply.body_mut();
            let _ = to.send(Ok(Piece::Length(body.content_length())));
            let mut body = body.as_reader();
            loop {
                let mut data = vec![0; PIECE];
                let n = body.read(&mut data).map_err(|e| {
                    tv_platform::log!("the download of {url} broke off: {e}");
                    BROKE_OFF
                })?;
                data.truncate(n);
                let piece = if n == 0 {
                    Piece::End
                } else {
                    Piece::Data(data)
                };
                if to.send(Ok(piece)).is_err() || n == 0 {
                    return Ok(());
                }
            }
        };
        if let Err(e) = read() {
            let _ = to.send(Err(e));
        }
    });
    pieces
}

/// A short text.
pub fn text(url: &str) -> Result<String, String> {
    get(url)?
        .body_mut()
        .read_to_string()
        .map_err(|e| unanswered(&e))
}

/// Where `url` leads to in the end.
pub fn target(url: &str) -> Result<String, String> {
    Ok(get(url)?.get_uri().to_string())
}

/// GitHub sends downloads on to another server.
fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(http::tls())
        .https_only(!cfg!(test))
        .timeout_connect(Some(STALL))
        .timeout_recv_response(Some(STALL))
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .user_agent("BeaverTV")
        .build()
        .into();
    let reply = agent.get(url).call().map_err(|e| unanswered(&e))?;
    match reply.status().as_u16() {
        200 => Ok(reply),
        status => {
            tv_platform::log!("{url} answered {status}");
            Err("GitHub has a problem right now".into())
        }
    }
}

/// As [`http::unanswered`], which speaks of YouTube.
fn unanswered(e: &ureq::Error) -> String {
    match http::unanswered(e) {
        no_internet if no_internet == http::NO_INTERNET => no_internet,
        slow if slow == http::TOO_SLOW => TOO_SLOW.into(),
        _ => "GitHub didn't answer properly".into(),
    }
}

fn not_written(e: &std::io::Error) -> String {
    tv_platform::log!("a download was not saved: {e}");
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => DISK_FULL.into(),
        _ => "Could not save the download".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A server that sends `body` and calls it `length` bytes long.
    fn server(body: &'static str, length: usize, hang: Duration) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{body}"
            );
            std::thread::sleep(hang);
        });
        url
    }

    #[test]
    fn a_file_comes_whole_or_not_at_all() {
        let out = std::env::temp_dir().join(format!("tv-download-{}", std::process::id()));
        let now = Duration::ZERO;
        let mut seen = Vec::new();
        let url = server("abc", 3, now);
        save(&url, &out, &mut |done, all| seen.push((done, all))).unwrap();
        assert_eq!(seen, [(0, Some(3)), (3, Some(3))]);
        assert_eq!(std::fs::read(&out).unwrap(), b"abc");

        let short = save(&server("abc", 9, now), &out, &mut |_, _| ());
        assert_eq!(short, Err(BROKE_OFF.into()));

        let url = server("abc", 9, Duration::from_secs(3));
        let stall = Duration::from_millis(500);
        let hung = save_within(stall, &url, &out, &mut |_, _| ());
        assert_eq!(hung, Err(TOO_SLOW.into()));
        std::fs::remove_file(out).unwrap();
    }
}
