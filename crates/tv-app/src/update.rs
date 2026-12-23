//! Looks for a newer version among the releases on GitHub, and gets its
//! installer. Requests say nothing about the user or the PC.

use cattube_core::mpv::{Json, parse_json};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tv_platform::system::sha256;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// The second is the name from before BeaverTV. GitHub sends an old name on
/// to the new one, but not the other way round.
const REPOS: [&str; 2] = ["MarkVebeer/beavertv", "MarkVebeer/tv-kliens"];
const AGENT: &str = "BeaverTV";
const CHECK: Duration = Duration::from_secs(25);
const DOWNLOAD: Duration = Duration::from_secs(30 * 60);
const MAX_REPLY: u64 = 4 * 1024 * 1024;
/// No installer comes near this many bytes.
const MAX_SETUP: u64 = 512 * 1024 * 1024;

const NO_ANSWER: &str = "Could not reach GitHub. Check the network";
const NO_CHECK: &str = "Could not look for updates. Try again later";
const NO_DOWNLOAD: &str = "The download failed. Try again";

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

/// The newest release, if it is newer than this program. Blocks: run it on a
/// job thread, like [`download`].
pub fn check() -> Result<Option<Update>, String> {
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
pub fn download(update: &Update) -> Result<PathBuf, String> {
    let mut reply = get(&update.url, DOWNLOAD).map_err(|e| failed(NO_DOWNLOAD, &e))?;
    if reply.status().as_u16() != 200 {
        let why = format!("GitHub answered {}", reply.status().as_u16());
        return Err(failed(NO_DOWNLOAD, &why));
    }
    let data = reply
        .body_mut()
        .with_config()
        .limit(update.size + 1)
        .read_to_vec()
        .map_err(|e| failed(NO_DOWNLOAD, &e))?;
    save(update, &data, &tv_platform::dirs::runtime_dir())
}

/// Open the installer. The app has to close then, because its files cannot
/// be replaced while it runs.
pub fn launch(setup: &Path) -> Result<(), String> {
    std::process::Command::new(setup)
        .spawn()
        .map(drop)
        .map_err(|e| failed("The installer did not open", &e))
}

/// Check the installer, then put it into `folder`.
fn save(update: &Update, data: &[u8], folder: &Path) -> Result<PathBuf, String> {
    let sum = sha256(data).map_err(|e| failed(NO_DOWNLOAD, &e))?;
    if data.len() as u64 != update.size || sum != update.sum {
        let why = format!("{} bytes with the checksum {sum}", data.len());
        return Err(failed("The download was damaged. Try again", &why));
    }
    let path = folder.join(format!("BeaverTV-{}-setup.exe", update.version));
    // Under another name until it is whole.
    let part = path.with_extension("part");
    std::fs::write(&part, data)
        .and_then(|()| std::fs::rename(&part, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            failed("Could not save the installer", &e)
        })?;
    Ok(path)
}

/// Read GitHub's answer about the newest release.
fn newer(reply: &str, current: &str) -> Result<Option<Update>, String> {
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

/// The sentence for the TV. The details go to the log.
fn failed(sentence: &str, why: &dyn std::fmt::Display) -> String {
    tv_platform::log!("update: {why}");
    sentence.into()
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

    #[test]
    fn a_damaged_download_is_not_kept() {
        let folder = std::env::temp_dir().join(format!("beavertv-update-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let update = newer(&good("v1.0.0"), "0.3.0").unwrap().unwrap();
        assert!(save(&update, b"abd", &folder).is_err());
        assert!(save(&update, b"ab", &folder).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        let path = save(&update, b"abc", &folder).unwrap();
        assert_eq!(path, folder.join("BeaverTV-1.0.0-setup.exe"));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Needs the internet.
    #[test]
    #[ignore]
    fn github_answers() {
        let found = check();
        println!("{found:?}");
        assert!(found.is_ok());
    }
}
