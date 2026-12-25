//! `server.rs` against a small Jellyfin of our own on this computer.

use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// One request, as the server got it.
#[derive(Debug, Clone, Default)]
struct Got {
    /// Which connection it came on, from 0.
    connection: usize,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Got {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn home(device: &str, a: &Account) -> Reply<HomeData> {
    home_from(a, &|url| own_page(device, a, url))
}

type Answer = fn(&Got) -> (u16, Vec<u8>);

struct Fake {
    address: String,
    got: Arc<Mutex<Vec<Got>>>,
}

impl Fake {
    fn new(answer: Answer) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let log = got.clone();
        std::thread::spawn(move || {
            for (connection, stream) in listener.incoming().flatten().enumerate() {
                let log = log.clone();
                std::thread::spawn(move || {
                    let _ = stream.set_nodelay(true);
                    let _ = serve(stream, connection, answer, &log);
                });
            }
        });
        Self { address, got }
    }

    fn account(&self) -> Account {
        Account {
            server: self.address.clone(),
            user_id: "u1".into(),
            token: "tok123".into(),
            ..Account::default()
        }
    }

    fn server(&self) -> Server {
        Server {
            id: "s".into(),
            name: "Den".into(),
            address: self.address.clone(),
        }
    }

    fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

/// Answer the requests of one connection until the other side closes it.
fn serve(
    stream: TcpStream,
    connection: usize,
    answer: Answer,
    log: &Mutex<Vec<Got>>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut words = line.split_whitespace().map(String::from);
        let mut got = Got {
            connection,
            method: words.next().unwrap_or_default(),
            path: words.next().unwrap_or_default(),
            ..Got::default()
        };
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let Some((name, value)) = line.trim_end().split_once(": ") else {
                break;
            };
            got.headers.push((name.into(), value.into()));
        }
        let length = got.header("content-length").and_then(|n| n.parse().ok());
        let mut body = vec![0; length.unwrap_or(0)];
        reader.read_exact(&mut body)?;
        got.body = String::from_utf8(body).unwrap();
        let (status, body) = answer(&got);
        log.lock().unwrap().push(got);
        if status == 0 {
            return Ok(());
        }
        let head = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        writer.write_all(&[head.as_bytes(), &body].concat())?;
    }
}

/// A folder for pictures that is gone at the end.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("tv-jellyfin-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn library(got: &Got) -> (u16, Vec<u8>) {
    if got.path.contains("/Images/") {
        return (200, [&b"\xff\xd8\xff"[..], &[7; 60_000]].concat());
    }
    if got.path.ends_with("/Views") {
        let view = |id: &str| {
            format!(
                r#"{{"Id":"{id}","Name":"{id}","Type":"CollectionFolder","CollectionType":"movies"}}"#
            )
        };
        let views = ["films", "series", "family"].map(view).join(",");
        return (200, format!(r#"{{"Items":[{views}]}}"#).into_bytes());
    }
    let overview = "Árvíztűrő tükörfúrógép. ".repeat(20);
    let items: Vec<_> = (0..16)
        .map(|i| {
            format!(r#"{{"Id":"m{i}","Name":"Film {i}","Type":"Movie","Overview":"{overview}"}}"#)
        })
        .collect();
    (
        200,
        format!(r#"{{"Items":[{}]}}"#, items.join(",")).into_bytes(),
    )
}

#[test]
fn requests_say_who_is_asking() {
    let fake = Fake::new(library);
    let a = fake.account();
    assert_eq!(collection("dev", &a, "c1").unwrap().len(), 16);
    mark("dev", &a, "m1", Flag::Watched, true).unwrap();
    mark("dev", &a, "m1", Flag::Watched, false).unwrap();
    report("dev", &a, "m1", Report::Progress, 5.0, false, "").unwrap();
    let got = fake.got();
    let methods: Vec<_> = got.iter().map(|g| g.method.as_str()).collect();
    assert_eq!(methods, ["GET", "POST", "DELETE", "POST"]);
    for request in &got {
        let auth = request.header("authorization").unwrap();
        assert!(auth.contains("DeviceId=\"dev\"") && auth.ends_with("Token=\"tok123\""));
        assert_eq!(request.header("accept"), Some("application/json"));
    }
    assert_eq!(got[1].header("content-length"), Some("0"));
    assert_eq!(got[3].header("content-type"), Some("application/json"));
    assert!(got[3].body.contains("\"PositionTicks\":50000000"));
    // One connection carried them all.
    assert!(got.iter().all(|g| g.connection == 0), "{got:?}");
}

#[test]
fn only_a_file_larger_than_wished_is_converted() {
    let fake = Fake::new(|got| {
        let reply = if got.body.contains("DeviceProfile") {
            r#"{"PlaySessionId":"p1","MediaSources":[{"TranscodingUrl":"/videos/m1/master.m3u8",
            "MediaStreams":[{"Type":"Subtitle","Index":3,"Language":"hun","DeliveryMethod":"External",
            "DeliveryUrl":"/Videos/m1/m1/Subtitles/3/0/Stream.srt"}]}]}"#
        } else if got.path.contains("PlaybackInfo") {
            r#"{"MediaSources":[{"Id":"m1","Bitrate":20000000,"DefaultAudioStreamIndex":1,
            "DefaultSubtitleStreamIndex":3,"MediaStreams":[
            {"Type":"Video","Width":1920,"Height":1080},
            {"Type":"Audio","Index":1,"Language":"eng"},{"Type":"Audio","Index":2,"Language":"hun"},
            {"Type":"Subtitle","Index":3,"Language":"hun"}]}]}"#
        } else {
            return (404, Vec::new());
        };
        (200, reply.into())
    });
    let a = fake.account();
    let item = Item {
        id: "m1".into(),
        ..Item::default()
    };
    let mut wish = Wish {
        quality: Quality::parse("1080", ""),
        language: Some("hu".into()),
        ..Wish::default()
    };
    let as_it_is = stream("dev", &a, &item, &wish);
    assert!(as_it_is.url.contains("static=true") && as_it_is.conversion.is_none());
    wish.quality = Quality::parse("720", "");
    let smaller = stream("dev", &a, &item, &wish);
    assert!(smaller.url.ends_with("/videos/m1/master.m3u8"));
    // The server's choice for this user is still known.
    assert!(smaller.subs[0].chosen);
    let conversion = smaller.conversion.unwrap();
    assert_eq!((&*conversion.session, conversion.sound), ("p1", Some(2)));
    // A sound that was picked goes first, and no such language means default.
    let source = smaller.source.unwrap();
    wish.sound = Some(1);
    assert_eq!(sound(&source, &wish), Some(1));
    (wish.sound, wish.language) = (None, Some("jpn".into()));
    assert_eq!(sound(&source, &wish), Some(1));
}

#[test]
fn a_server_that_does_not_convert_gives_the_file() {
    let fake = Fake::new(|_| {
        let info =
            r#"{"MediaSources":[{"Id":"m1","MediaStreams":[{"Type":"Video","Height":1080}]}]}"#;
        (200, info.into())
    });
    let wish = Wish {
        quality: Quality::parse("480", "2"),
        ..Wish::default()
    };
    let got = stream("dev", &fake.account(), &Item::default(), &wish);
    assert!(got.refused && got.conversion.is_none() && got.url.contains("static=true"));
}

#[test]
fn signing_in() {
    let fake = Fake::new(|got| {
        let reply = match got.path.split('?').next().unwrap() {
            "/QuickConnect/Enabled" => "true",
            "/QuickConnect/Initiate" => {
                r#"{"Authenticated":false,"Secret":"AB12","Code":"123456"}"#
            }
            "/QuickConnect/Connect" if got.path.ends_with("?secret=AB12") => {
                r#"{"Authenticated":true,"Secret":"AB12","Code":"123456"}"#
            }
            "/Users/AuthenticateWithQuickConnect" | "/Users/AuthenticateByName" => {
                r#"{"User":{"Name":"ok","Id":"a1"},"AccessToken":"f00d"}"#
            }
            _ => return (404, Vec::new()),
        };
        (200, reply.into())
    });
    let server = fake.server();
    let a = login("dev", &server, "Árpi", "tű\"r").unwrap();
    assert_eq!((&*a.user_id, &*a.token), ("a1", "f00d"));
    let quick = quick_start("dev", &server).unwrap().unwrap();
    assert!(quick_approved("dev", &server, &quick.secret).unwrap());
    assert_eq!(quick_login("dev", &server, &quick.secret).unwrap(), a);
    let got = fake.got();
    assert_eq!(got[0].body, r#"{"Username":"Árpi","Pw":"tű\"r"}"#);
    assert_eq!(got.last().unwrap().body, r#"{"Secret":"AB12"}"#);
    assert!(
        got.iter()
            .all(|g| !g.header("authorization").unwrap().contains("Token"))
    );
}

#[test]
fn failures_say_what_is_wrong() {
    let status = |answer: Answer| {
        let fake = Fake::new(answer);
        let typed = login("dev", &fake.server(), "me", "x").unwrap_err();
        (typed.text, home("dev", &fake.account()).unwrap_err())
    };
    let (typed, saved) = status(|_| (401, Vec::new()));
    assert_eq!(typed, "Wrong user name or password");
    assert_eq!((saved.status, &*saved.text), (Some(401), fin::EXPIRED));
    // A program of another kind answers at the address.
    let (typed, saved) = status(|_| (200, b"<html>".to_vec()));
    assert_eq!(typed, NOT_JELLYFIN);
    assert!(saved.text.contains("not from a Jellyfin"), "{saved:?}");
    let (_, broken) = status(|_| (503, Vec::new()));
    let broken = broken.text;
    assert!(broken.contains("starting or has a problem"), "{broken}");
    // Nothing listens there any more.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let at = |server: String| {
        let a = Account {
            server,
            ..Account::default()
        };
        let failure = collection("dev", &a, "c").unwrap_err();
        assert_eq!(failure.status, None);
        failure.text
    };
    let off = at(format!("http://127.0.0.1:{port}"));
    assert!(off.starts_with("Can't reach"), "{off}");
    let unknown = at("http://no-such-server.invalid:8096".into());
    assert!(unknown.starts_with("Can't find"), "{unknown}");
}

#[test]
fn the_sign_in_does_not_follow_a_redirect() {
    let elsewhere = Fake::new(library);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let there = elsewhere.address.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(
                stream,
                "HTTP/1.1 302 X\r\nLocation: {there}/web/\r\nContent-Length: 0\r\n\r\n"
            );
        }
    });
    let a = Account {
        server: address,
        token: "tok123".into(),
        ..Account::default()
    };
    let failure = home("dev", &a).unwrap_err();
    let moved = format!("The server has moved to {}. ", elsewhere.address);
    assert!(failure.text.starts_with(&moved), "{}", failure.text);
    assert!(elsewhere.got().is_empty());
}

#[test]
fn the_last_home_is_there_without_the_server() {
    let fake = Fake::new(library);
    let folder = Folder::new("last-home");
    let mut a = fake.account();
    assert_eq!(last_home(&a, &folder.0), None);
    let now = super::home("dev", &a, &folder.0).unwrap();
    let asked = fake.got().len();
    assert_eq!(last_home(&a, &folder.0), Some(now));
    assert_eq!(fake.got().len(), asked);
    // Nothing of an account that wants to leave no trace.
    a.incognito = true;
    assert_eq!(last_home(&a, &folder.0), None);
    lists::forget(&folder.0);
    super::home("dev", &a, &folder.0).unwrap();
    a.incognito = false;
    assert_eq!(last_home(&a, &folder.0), None);
}

#[test]
fn half_a_home_screen_is_none() {
    // The server cannot make one of the rows.
    let fake = Fake::new(|got| match got.path.contains("Resume") {
        true => (500, Vec::new()),
        false => library(got),
    });
    let data = home("dev", &fake.account()).unwrap();
    assert!(data.resume.is_empty() && data.next_up.len() == 16);
    // One row does not come at all.
    let fake = Fake::new(|got| match got.path.contains("NextUp") {
        true => (0, Vec::new()),
        false => library(got),
    });
    let data = home("dev", &fake.account()).unwrap();
    assert!(data.next_up.is_empty() && data.resume.len() == 16);
    // It goes away before it has sent the rows.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        drop(listener);
        let _ = stream.read(&mut [0; 4096]);
        let body = String::from_utf8(
            library(&Got {
                path: "/Views".into(),
                ..Got::default()
            })
            .1,
        )
        .unwrap();
        let length = body.len();
        let _ = write!(
            stream,
            "HTTP/1.1 200 X\r\nContent-Length: {length}\r\n\r\n{body}"
        );
    });
    let a = Account {
        server: address,
        ..Account::default()
    };
    assert_eq!(home("dev", &a).unwrap_err().status, None);
}

#[test]
fn a_code_that_the_server_forgot_has_expired() {
    let fake = Fake::new(|_| (404, Vec::new()));
    let quick = Quick {
        code: "1".into(),
        secret: "AB12".into(),
        approved: false,
    };
    let stop = AtomicBool::new(false);
    let answer = quick_finish("dev", &fake.server(), &quick, &stop);
    assert_eq!(answer.unwrap().unwrap_err().text, CODE_EXPIRED);
}

#[test]
fn all_kept_connections_can_be_dead() {
    // Restarted: it answered on several connections, and knows none of them.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut old = Vec::new();
        for (n, mut stream) in listener.incoming().flatten().enumerate() {
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n{\"Items\":[]}";
            if n < 4 {
                old.push(stream);
                if old.len() < 4 {
                    continue;
                }
                for stream in &mut old {
                    let _ = stream.read(&mut [0; 4096]);
                    let _ = stream.write_all(answer);
                }
                // The next request on any of them gets no answer.
                for mut stream in old.drain(..) {
                    std::thread::spawn(move || stream.read(&mut [0; 4096]));
                }
            } else {
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(answer);
            }
        }
    });
    let a = Account {
        server: address,
        ..Account::default()
    };
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| collection("dev", &a, "c").unwrap());
        }
    });
    collection("dev", &a, "c").unwrap();
}

#[test]
fn a_closed_connection_is_opened_again() {
    // Says it stays open, and then closes after every answer.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ =
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n{\"Items\":[]}");
        }
    });
    let a = Account {
        server: address,
        ..Account::default()
    };
    for _ in 0..5 {
        assert_eq!(collection("dev", &a, "c").unwrap().len(), 0);
    }
}

#[test]
fn pictures_go_to_the_cache() {
    let fake = Fake::new(|got| match got.path.as_str() {
        "/good" => (200, b"\xff\xd8\xff...".to_vec()),
        "/own" => (200, b"\x89PNG...".to_vec()),
        "/page" => (200, b"<html>".to_vec()),
        "/broken" => (503, Vec::new()),
        _ => (404, b"no".to_vec()),
    });
    let folder = Folder::new("pictures");
    let get = |name: &str| fetch_image(&folder.0, &format!("{}/{name}", fake.address));
    let Picture::Here(path) = get("good") else {
        panic!("no picture");
    };
    assert_eq!(std::fs::read(&path).unwrap(), b"\xff\xd8\xff...");
    assert!(matches!(get("own"), Picture::Here(_)));
    for name in ["bad", "page"] {
        assert_eq!(get(name), Picture::Missing);
    }
    // It may have it when it is well again.
    assert_eq!(get("broken"), Picture::Later);
    let file = fetch_image(&folder.0, "file:///C:/Windows/win.ini");
    assert_eq!(file, Picture::Missing);
    // The second time it comes from the disk, and nothing half-done is left.
    assert_eq!(get("good"), Picture::Here(path));
    assert_eq!(fake.got().len(), 5);
    assert_eq!(
        std::fs::read_dir(folder.0.join("images")).unwrap().count(),
        2
    );
}

/// How long the menu waits for its requests:
/// `cargo test --release -p tv-app jellyfin_speed -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn jellyfin_speed() {
    let fake = Fake::new(library);
    let a = fake.account();
    let time = |name: &str, times: usize, f: &mut dyn FnMut(usize)| {
        let mut all: Vec<_> = (0..times)
            .map(|i| {
                let start = Instant::now();
                f(i);
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        let first = all[0];
        all.sort_by(f64::total_cmp);
        println!(
            "{name}: first {first:.1} ms, median {:.1} ms",
            all[times / 2]
        );
    };
    time("home screen (6 requests)", 15, &mut |_| {
        assert_eq!(home("dev", &a).unwrap().latest.len(), 3);
    });
    time("one page of titles", 30, &mut |_| {
        assert_eq!(collection("dev", &a, "c").unwrap().len(), 16);
    });
    let folder = Folder::new("speed");
    time("24 pictures, 6 at a time", 7, &mut |round| {
        std::thread::scope(|s| {
            for thread in 0..6 {
                let (folder, server) = (&folder.0, &a.server);
                s.spawn(move || {
                    for i in 0..4 {
                        let url = format!("{server}/Items/{round}-{thread}-{i}/Images/Primary");
                        assert!(matches!(fetch_image(folder, &url), Picture::Here(_)));
                    }
                });
            }
        });
    });
}

#[test]
fn a_large_library_comes_in_parts() {
    // 1300 titles.
    let fake = Fake::new(|got| {
        let start = got.path.split_once("StartIndex=").unwrap().1;
        let start: usize = start.split('&').next().unwrap().parse().unwrap();
        let titles = (start..1300.min(start + jf::LIST_PART))
            .map(|i| format!(r#"{{"Id":"m{i}","Type":"Movie"}}"#));
        let titles = titles.collect::<Vec<_>>().join(",");
        (200, format!(r#"{{"Items":[{titles}]}}"#).into_bytes())
    });
    let films = Item {
        id: "films".into(),
        ..Item::default()
    };
    let list = super::library("dev", &fake.account(), &films).unwrap();
    assert_eq!((list.len(), &*list[1299].id), (1300, "m1299"));
    assert_eq!(fake.got().len(), 3);
}
