//! Looks for a newer version among the releases on GitHub, and gets its
//! installer. Requests say nothing about the user or the PC.

use cattube_core::mpv::{Json, parse_json};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;
use tv_platform::dirs;
use tv_platform::system::Sha256;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// `FILE_SHARE_READ`: others may read the file meanwhile, and nothing else.
const FILE_SHARE_READ: u32 = 1;

/// The second is the name from before BeaverTV. GitHub sends an old name on
/// to the new one, but not the other way round.
const REPOS: [&str; 2] = ["MarkVebeer/beavertv", "MarkVebeer/tv-kliens"];
const AGENT: &str = "BeaverTV";
const CHECK: Duration = Duration::from_secs(25);
const DOWNLOAD: Duration = Duration::from_secs(30 * 60);
/// A connection that brings nothing for this long is dead.
const STALLED: Duration = Duration::from_secs(30);
/// Bytes to read at a time.
const PIECE: usize = 256 * 1024;
const MAX_REPLY: u64 = 4 * 1024 * 1024;
/// No installer comes near this many bytes.
const MAX_SETUP: u64 = 512 * 1024 * 1024;

const NO_ANSWER: &str = "Could not reach GitHub. Check the network";
const NO_CHECK: &str = "Could not look for updates. Try again later";
const NO_DOWNLOAD: &str = "The download failed. Try again";
const DAMAGED: &str = "The download was damaged. Try again";
const NOT_SAVED: &str = "Could not save the installer. Is the disk full?";
const NOT_OPENED: &str = "The installer did not open. Try again";

/// What did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The sentence for the TV.
    pub text: &'static str,
    /// The details, for the log.
    why: String,
}

impl Failure {
    pub fn log(&self) {
        tv_platform::log!("update: {}", self.why);
    }
}

fn failed(text: &'static str, why: &dyn std::fmt::Display) -> Failure {
    let why = why.to_string();
    Failure { text, why }
}

/// A newer version and its installer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    url: String,
    size: u64,
    /// SHA-256 of the installer, in lowercase hexadecimal.
    sum: String,
}

#[cfg(test)]
impl Update {
    pub fn sample(version: &str) -> Self {
        Self {
            version: version.into(),
            url: String::new(),
            size: 1,
            sum: String::new(),
        }
    }
}

#[cfg(test)]
impl Failure {
    pub fn sample(text: &'static str) -> Self {
        failed(text, &"a test")
    }
}

/// The newest release, if it is newer than this program. Blocks: run it on a
/// job thread, like [`download`].
pub fn check() -> Result<Option<Update>, Failure> {
    for repo in REPOS {
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let mut reply = get(&url, CHECK).map_err(|e| failed(NO_ANSWER, &e))?;
        match reply.status().as_u16() {
            200 => {
                let text = reply
                    .body_mut()
                    .with_config()
                    .limit(MAX_REPLY)
                    .read_to_string()
                    .map_err(|e| failed(NO_ANSWER, &e))?;
                return newer(&text, env!("CARGO_PKG_VERSION"));
            }
            404 => {}
            status => return Err(failed(NO_CHECK, &format!("GitHub answered {status}"))),
        }
    }
    Err(failed(NO_CHECK, &"no release found"))
}

/// Get the installer. Returns where it is, once it is whole and right.
/// `progress` gets every new percent.
pub fn download(update: &Update, progress: impl Fn(u8)) -> Result<PathBuf, Failure> {
    let reply = get(&update.url, DOWNLOAD).map_err(|e| failed(NO_DOWNLOAD, &e))?;
    if reply.status().as_u16() != 200 {
        let why = format!("GitHub answered {}", reply.status().as_u16());
        return Err(failed(NO_DOWNLOAD, &why));
    }
    let body = reply.into_body().into_with_config().limit(update.size + 1);
    receive(body.reader(), update, &folder(), STALLED, progress)
}

/// Open the installer. The app has to close then, because its files cannot
/// be replaced while it runs. Takes a moment.
pub fn launch(update: &Update, setup: &Path) -> Result<(), Failure> {
    // Nobody can change the file between the check and the start: for as long
    // as it is open here, Windows only lets others read it.
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(setup)
        .map_err(|e| failed(NOT_OPENED, &e))?;
    let sum = sum_of(&mut file).map_err(|e| failed(NOT_OPENED, &e))?;
    if sum != update.sum {
        return Err(failed(DAMAGED, &format!("the installer is now {sum}")));
    }
    // How this start draws is no matter for the one after the update.
    std::process::Command::new(setup)
        .env_remove(crate::restart::RENDERER)
        .spawn()
        .map(drop)
        .map_err(|e| failed(NOT_OPENED, &e))
}

/// Delete what earlier updates left behind.
pub fn clean_up() {
    let _ = std::fs::remove_dir_all(folder());
    // Up to version 0.9.0 the installers went into the folder for all
    // temporary files.
    let Ok(files) = std::fs::read_dir(dirs::runtime_dir()) else {
        return;
    };
    for file in files.flatten() {
        if is_ours(&file.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

fn is_ours(name: &str) -> bool {
    let version = name.strip_prefix("BeaverTV-").and_then(|n| {
        n.strip_suffix("-setup.exe")
            .or(n.strip_suffix("-setup.part"))
    });
    version.is_some_and(|v| numbers(v).is_some())
}

fn folder() -> PathBuf {
    dirs::cache_dir(dirs::APP).join("update")
}

fn sum_of(data: &mut impl Read) -> io::Result<String> {
    let mut sum = Sha256::new()?;
    let mut piece = vec![0; PIECE];
    loop {
        match data.read(&mut piece)? {
            0 => return sum.finish(),
            n => sum.add(&piece[..n])?,
        }
    }
}

/// Put the installer into `folder`, under another name until it is whole.
fn receive(
    body: impl Read + Send + 'static,
    update: &Update,
    folder: &Path,
    patience: Duration,
    progress: impl Fn(u8),
) -> Result<PathBuf, Failure> {
    // An older one is of no use any more.
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).map_err(|e| failed(NOT_SAVED, &e))?;
    let path = folder.join(format!("BeaverTV-{}-setup.exe", update.version));
    let part = path.with_extension("part");
    let result = write(body, update, &part, patience, progress)
        .and_then(|()| std::fs::rename(&part, &path).map_err(|e| failed(NOT_SAVED, &e)));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|()| path)
}

/// Write `body` into `file` and check it on the way.
fn write(
    mut body: impl Read + Send + 'static,
    update: &Update,
    file: &Path,
    patience: Duration,
    progress: impl Fn(u8),
) -> Result<(), Failure> {
    // Read on another thread: a read from a dead connection can wait for as
    // long as the whole download may take.
    let (send, pieces) = sync_channel(4);
    std::thread::spawn(move || {
        loop {
            let mut piece = vec![0; PIECE];
            let read = body.read(&mut piece).map(|n| {
                piece.truncate(n);
                piece
            });
            let last = !matches!(&read, Ok(piece) if !piece.is_empty());
            if send.send(read).is_err() || last {
                return;
            }
        }
    });
    let mut out = File::create(file).map_err(|e| failed(NOT_SAVED, &e))?;
    let mut sum = Sha256::new().map_err(|e| failed(NO_DOWNLOAD, &e))?;
    let (mut size, mut percent) = (0, 0);
    loop {
        let piece = match pieces.recv_timeout(patience) {
            Ok(Ok(piece)) => piece,
            Ok(Err(e)) => return Err(failed(NO_DOWNLOAD, &e)),
            Err(RecvTimeoutError::Timeout) => {
                return Err(failed(NO_DOWNLOAD, &"nothing comes any more"));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(failed(NO_DOWNLOAD, &"the reader stopped"));
            }
        };
        if piece.is_empty() {
            break;
        }
        size += piece.len() as u64;
        if size > update.size {
            return Err(failed(DAMAGED, &"it is longer than it should be"));
        }
        sum.add(&piece).map_err(|e| failed(NO_DOWNLOAD, &e))?;
        out.write_all(&piece).map_err(|e| failed(NOT_SAVED, &e))?;
        let now = (size * 100 / update.size) as u8;
        if now != percent {
            percent = now;
            progress(percent);
        }
    }
    if size < update.size {
        let why = format!("it ended after {size} of {} bytes", update.size);
        return Err(failed(NO_DOWNLOAD, &why));
    }
    let sum = sum.finish().map_err(|e| failed(NO_DOWNLOAD, &e))?;
    if sum != update.sum {
        return Err(failed(DAMAGED, &format!("its checksum is {sum}")));
    }
    out.sync_all().map_err(|e| failed(NOT_SAVED, &e))
}

/// Read GitHub's answer about the newest release.
fn newer(reply: &str, current: &str) -> Result<Option<Update>, Failure> {
    let bad = |why: &str| failed(NO_CHECK, &why);
    let release = parse_json(reply).ok_or_else(|| bad("the answer is not JSON"))?;
    let tag = text(&release, "tag_name").ok_or_else(|| bad("the release has no tag"))?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let found = numbers(version).ok_or_else(|| bad("the tag is not a version"))?;
    if numbers(current).is_some_and(|current| found <= current) {
        return Ok(None);
    }
    release
        .get("assets")
        .and_then(Json::as_arr)
        .unwrap_or_default()
        .iter()
        .find_map(|asset| setup(asset, version))
        .map(Some)
        .ok_or_else(|| failed("The new version is not ready yet. Try again later", &tag))
}

/// The installer of `version`, if `asset` is it and has all that is needed to
/// check the download.
fn setup(asset: &Json, version: &str) -> Option<Update> {
    if text(asset, "name")? != format!("BeaverTV-{version}-setup.exe") {
        return None;
    }
    let url = text(asset, "browser_download_url")?;
    let size = asset.get("size")?.as_f64()? as u64;
    let sum = text(asset, "digest")?
        .strip_prefix("sha256:")?
        .to_ascii_lowercase();
    let good = url.starts_with("https://github.com/MarkVebeer/")
        && (1..=MAX_SETUP).contains(&size)
        && sum.len() == 64;
    good.then(|| Update {
        version: version.into(),
        url: url.into(),
        size,
        sum,
    })
}

fn text<'a>(json: &'a Json, key: &str) -> Option<&'a str> {
    json.get(key)?.as_str()
}

/// "1.2.3" as numbers, so that 0.10.0 comes after 0.9.0.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

fn get(url: &str, timeout: Duration) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .timeout_global(Some(timeout))
        .timeout_connect(Some(CHECK))
        .http_status_as_error(false)
        .user_agent(AGENT)
        .build()
        .into();
    agent.get(url).call()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn release(tag: &str, asset: &str, url: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","assets":[
                {{"name":"mpv-0.42.0-source.tar","size":9,"digest":"sha256:{ABC}",
                  "browser_download_url":"https://github.com/MarkVebeer/beavertv/a"}},
                {{"name":"{asset}","size":3,"digest":{digest},
                  "browser_download_url":"{url}"}}]}}"#
        )
    }

    fn good(tag: &str) -> String {
        let name = format!("BeaverTV-{}-setup.exe", &tag[1..]);
        let url = format!("https://github.com/MarkVebeer/beavertv/releases/download/{tag}/{name}");
        release(tag, &name, &url, &format!("\"sha256:{ABC}\""))
    }

    #[test]
    fn only_a_higher_version_is_an_update() {
        let found = |tag, current| newer(&good(tag), current).unwrap().map(|u| u.version);
        assert_eq!(found("v0.3.0", "0.3.0"), None);
        assert_eq!(found("v0.2.0", "0.3.0"), None);
        assert_eq!(found("v0.3.1", "0.3.0").as_deref(), Some("0.3.1"));
        assert_eq!(found("v0.10.0", "0.9.0").as_deref(), Some("0.10.0"));
    }

    #[test]
    fn takes_only_an_installer_that_can_be_checked() {
        let name = "BeaverTV-1.0.0-setup.exe";
        let url = "https://github.com/MarkVebeer/beavertv/x.exe";
        let sum = format!("\"sha256:{ABC}\"");
        let ok = |name, url, sum: &str| newer(&release("v1.0.0", name, url, sum), "0.3.0").is_ok();
        assert!(ok(name, url, &sum));
        assert!(!ok("TV-kliens-1.0.0-setup.exe", url, &sum));
        assert!(!ok(name, "https://example.com/x.exe", &sum));
        assert!(!ok(name, "http://github.com/MarkVebeer/x.exe", &sum));
        assert!(!ok(name, url, "null"));
        assert!(!ok(name, url, "\"sha256:12\""));
    }

    #[test]
    fn a_strange_answer_is_an_error() {
        for reply in ["", "<html>", "{}", r#"{"tag_name":"nightly"}"#] {
            assert!(newer(reply, "0.3.0").is_err(), "{reply}");
        }
    }

    /// Gives one byte at a time, then what `end` says.
    struct Slow(Vec<u8>, fn() -> io::Result<usize>);

    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return (self.1)();
            }
            buf[0] = self.0.remove(0);
            Ok(1)
        }
    }

    #[test]
    fn a_download_is_checked_on_the_way() {
        let folder = std::env::temp_dir().join(format!("beavertv-update-{}", std::process::id()));
        let update = newer(&good("v1.0.0"), "0.3.0").unwrap().unwrap();
        let patience = Duration::from_millis(200);
        let get = |data: &str, end| {
            let seen = std::cell::RefCell::new(Vec::new());
            let body = Slow(data.into(), end);
            let result = receive(body, &update, &folder, patience, |p| {
                seen.borrow_mut().push(p);
            });
            (result, seen.into_inner())
        };
        let left = || std::fs::read_dir(&folder).unwrap().count();

        let hangs = || {
            std::thread::sleep(Duration::from_secs(5));
            Ok(0)
        };
        let breaks = || Err(io::ErrorKind::ConnectionReset.into());
        for (data, end, text) in [
            ("abd", (|| Ok(0)) as fn() -> _, DAMAGED),
            ("abcd", || Ok(0), DAMAGED),
            ("ab", || Ok(0), NO_DOWNLOAD),
            ("ab", breaks, NO_DOWNLOAD),
            ("ab", hangs, NO_DOWNLOAD),
        ] {
            assert_eq!(get(data, end).0.unwrap_err().text, text, "{data}");
            assert_eq!(left(), 0, "{data}");
        }

        let (path, seen) = get("abc", || Ok(0));
        let path = path.unwrap();
        assert_eq!(seen, [33, 66, 100]);
        assert_eq!(path, folder.join("BeaverTV-1.0.0-setup.exe"));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");

        // It is no program, so it does not open. That is an answer, too.
        assert_eq!(launch(&update, &path).unwrap_err().text, NOT_OPENED);
        std::fs::write(&path, "abd").unwrap();
        assert_eq!(launch(&update, &path).unwrap_err().text, DAMAGED);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(launch(&update, &path).unwrap_err().text, NOT_OPENED);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_checked_program_starts() {
        let folder = std::env::temp_dir().join(format!("beavertv-launch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("setup.exe");
        std::fs::copy(r"C:\Windows\System32\whoami.exe", &path).unwrap();
        let sum = sum_of(&mut File::open(&path).unwrap()).unwrap();
        let update = Update {
            sum,
            ..Update::sample("1.0.0")
        };
        assert_eq!(launch(&update, &path), Ok(()));
        // It has to end before Windows lets it go.
        std::thread::sleep(Duration::from_millis(500));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_old_installers_are_deleted() {
        for name in ["BeaverTV-0.9.0-setup.exe", "BeaverTV-0.10.1-setup.part"] {
            assert!(is_ours(name), "{name}");
        }
        for name in ["BeaverTV-setup.exe", "BeaverTV-my-setup.exe", "setup.exe"] {
            assert!(!is_ours(name), "{name}");
        }
    }

    #[test]
    #[ignore = "needs the internet"]
    fn github_answers() {
        let found = check();
        println!("{found:?}");
        assert!(found.is_ok());
    }
}
