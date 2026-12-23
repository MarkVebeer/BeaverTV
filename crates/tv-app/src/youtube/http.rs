//! Requests to YouTube.
//!
//! Lists, actions and pictures share one client inside the app, which keeps
//! its connections open. The rare ones (sign-in, many feeds at once) go through
//! `curl.exe`, which Windows 10 and 11 bring. Its headers and bodies come from
//! short-lived files in the user's own temp folder, never from a command line:
//! tokens stay out of the process list, and accented letters stay whole.

use cattube_core::account;
use cattube_core::process::{Cmd, Output, Runner, SystemRunner};
use cattube_core::youtube as yt;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const TIMEOUT: Duration = Duration::from_secs(25);
/// YouTube ends a listen before this.
const LISTEN: Duration = Duration::from_secs(330);
/// No list or picture comes near this many bytes.
const MAX_REPLY: u64 = 32 * 1024 * 1024;

pub const NO_INTERNET: &str = "No internet connection. Check the network";

pub const TOO_SLOW: &str = "YouTube took too long to answer";

type Reply = ureq::http::Response<ureq::Body>;

/// Which of YouTube's own apps a request speaks as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum As {
    Tv,
    /// Live chat comes only through the web client.
    Web,
}

/// A temp file that is gone when dropped, also after an early return.
pub struct TempFile(PathBuf);

impl TempFile {
    pub fn new(kind: &str, text: &str) -> Result<Self, String> {
        let file = Self(unique(kind));
        tv_platform::fs::create_private(&file.0)
            .and_then(|mut f| f.write_all(text.as_bytes()))
            .map_err(|e| format!("Could not prepare the request ({e})"))?;
        Ok(file)
    }

    /// `@path`: how curl is told to read a value from a file.
    fn at(&self) -> String {
        format!("@{}", self.0.display())
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A new path in the temp folder.
fn unique(kind: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    cattube_core::env::runtime_dir().join(format!("tv-youtube-{kind}-{}-{n}", std::process::id()))
}

pub fn run(cmd: &Cmd) -> Result<String, String> {
    match SystemRunner.run(cmd) {
        Ok(o) if o.success() => Ok(o.stdout),
        Ok(o) => Err(friendly(&format!("{} {}", o.stderr, o.stdout))),
        Err(e) => Err(friendly(&e.to_string())),
    }
}

/// A request's failure in a sentence for the TV.
pub fn friendly(t: &str) -> String {
    tv_platform::log!("YouTube request failed: {t}");
    let t = t.to_ascii_lowercase();
    if t.contains("could not resolve")
        || t.contains("host not found")
        || t.contains("connection failed")
        || t.contains("io:")
        || t.contains("failed to connect")
        || t.contains("network is unreachable")
    {
        NO_INTERNET.into()
    } else if t.contains("timed out") || t.contains("timeout") {
        TOO_SLOW.into()
    } else if t.contains("401") || t.contains("403") {
        "YouTube said no (sign in again?)".into()
    } else if t.contains("429") {
        "YouTube wants a break. Try again in a few minutes".into()
    } else if t.contains("error: 5") {
        "YouTube has a problem right now. Try again later".into()
    } else {
        "YouTube didn't answer properly".into()
    }
}

fn headers(client: As, token: Option<&str>) -> String {
    let (agent, number, version) = match client {
        As::Tv => (yt::USER_AGENT, yt::CLIENT_NUMBER, yt::CLIENT_VERSION),
        As::Web => (yt::WEB_USER_AGENT, "1", yt::WEB_CLIENT_VERSION),
    };
    let mut h = format!(
        "Content-Type: application/json\nUser-Agent: {agent}\nX-YouTube-Client-Name: {number}\nX-YouTube-Client-Version: {version}\nOrigin: https://www.youtube.com\n"
    );
    if client == As::Tv {
        h.push_str("Referer: https://www.youtube.com/tv\n");
    }
    if let Some(t) = token {
        h.push_str(&format!("Authorization: Bearer {t}\n"));
    }
    h
}

/// One request: a POST with a body, else a GET.
pub fn request(url: &str, body: Option<&str>, token: Option<&str>) -> Result<String, String> {
    request_as(url, body, token, As::Tv)
}

pub fn request_as(
    url: &str,
    body: Option<&str>,
    token: Option<&str>,
    client: As,
) -> Result<String, String> {
    let headers = headers(client, token);
    let send = || {
        let headers = headers.lines().filter_map(|h| h.split_once(": "));
        match body {
            Some(b) => headers
                .fold(agent().post(url), |r, (k, v)| r.header(k, v))
                .send(b),
            None => headers
                .fold(agent().get(url), |r, (k, v)| r.header(k, v))
                .call(),
        }
    };
    let mut reply = send()
        .or_else(|e| match e {
            // YouTube may have closed a kept connection in the meantime.
            ureq::Error::Io(_) => send(),
            e => Err(e),
        })
        .map_err(|e| friendly(&e.to_string()))?;
    if reply.status().as_u16() >= 400 {
        return Err(friendly(&format!("error: {}", reply.status().as_u16())));
    }
    reply
        .body_mut()
        .with_config()
        .limit(MAX_REPLY)
        .read_to_string()
        .map_err(|e| friendly(&e.to_string()))
}

/// One client for all requests. It keeps connections open, so most requests
/// skip the slow part: a new program and a new encrypted connection.
fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .tls_config(tls())
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .max_idle_connections(24)
            .max_idle_connections_per_host(12)
            .build()
            .into()
    })
}

/// Windows' own encryption and certificates.
pub fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

/// A form, with its answer whatever the status is (0: no answer).
pub fn form(url: &str, body: &str) -> (u16, String) {
    answer(
        agent()
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send(body),
    )
}

/// A plain GET, answered like [`form`].
pub fn text(url: &str) -> (u16, String) {
    answer(agent().get(url).call())
}

fn answer(reply: Result<Reply, ureq::Error>) -> (u16, String) {
    let Ok(mut reply) = reply else {
        return (0, String::new());
    };
    let status = reply.status().as_u16();
    let text = reply.body_mut().with_config().limit(MAX_REPLY);
    (status, text.read_to_string().unwrap_or_default())
}

/// Whether a video address hands out the whole file, as mpv asks for it.
/// Looks at the status only.
pub fn opens(url: &str) -> bool {
    agent()
        .get(url)
        .header("Range", "bytes=0-")
        .config()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .call()
        .is_ok_and(|r| r.status().is_success())
}

/// An answer that comes line by line, for up to `LISTEN`.
pub fn lines(url: &str) -> (u16, Option<impl BufRead + use<>>) {
    let reply = agent()
        .get(url)
        .config()
        .timeout_global(Some(LISTEN))
        .build()
        // Compressed lines would wait for each other.
        .header("Accept-Encoding", "identity")
        .call();
    match reply {
        Ok(r) => (
            r.status().as_u16(),
            Some(BufReader::new(r.into_body().into_reader())),
        ),
        Err(_) => (0, None),
    }
}

/// A sign-in token request. "Not yet" comes as an HTTP error with an answer
/// in it, so errors are read like any other answer.
pub fn token_request(body: &str) -> Result<Output, String> {
    let h = TempFile::new("headers", &headers(As::Tv, None))?;
    let b = TempFile::new("body", body)?;
    let args = [
        "-sS".to_string(),
        "-m".to_string(),
        "20".to_string(),
        "-H".to_string(),
        h.at(),
        "--data-binary".to_string(),
        b.at(),
        "--".to_string(),
        account::TOKEN_URL.to_string(),
    ];
    SystemRunner
        .run(&Cmd::new("curl").args(args).timeout(TIMEOUT))
        .map_err(|e| e.to_string())
}

/// Posts a form and gives the HTTP status.
pub fn post_form(url: &str, form: &str) -> Option<String> {
    let b = TempFile::new("form", form).ok()?;
    let args = [
        "-sS".to_string(),
        "-m".to_string(),
        "20".to_string(),
        "-o".to_string(),
        "NUL".to_string(),
        "-w".to_string(),
        "%{http_code}".to_string(),
        "-H".to_string(),
        "Content-Type: application/x-www-form-urlencoded".to_string(),
        "--data-binary".to_string(),
        b.at(),
        "--".to_string(),
        url.to_string(),
    ];
    SystemRunner
        .run(&Cmd::new("curl").args(args).timeout(TIMEOUT))
        .ok()
        .map(|o| o.stdout.trim().to_string())
}

/// A small file (a picture) into `out`.
pub fn download(url: &str, out: &Path) -> bool {
    let Ok(mut reply) = agent().get(url).call() else {
        return false;
    };
    reply.status().is_success()
        && reply
            .body_mut()
            .with_config()
            .limit(MAX_REPLY)
            .read_to_vec()
            .is_ok_and(|bytes| std::fs::write(out, bytes).is_ok())
}

/// Many plain GETs side by side in one `curl`. Each answer in order, empty
/// when that one failed.
pub fn fetch_many(urls: &[String]) -> Vec<String> {
    let dir = unique("many");
    if std::fs::create_dir(&dir).is_err() {
        return vec![String::new(); urls.len()];
    }
    let list = dir.join("list");
    if std::fs::write(&list, many_config(urls, &dir)).is_ok() {
        let args = [
            "-sS".to_string(),
            "--fail".to_string(),
            "--parallel".to_string(),
            "--parallel-max".to_string(),
            "40".to_string(),
            "-m".to_string(),
            "20".to_string(),
            "-K".to_string(),
            list.display().to_string(),
        ];
        let _ = SystemRunner.run(&Cmd::new("curl").args(args).timeout(Duration::from_secs(30)));
    }
    let out = (0..urls.len())
        .map(|i| std::fs::read_to_string(dir.join(i.to_string())).unwrap_or_default())
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// A curl config file. In its quoted values a backslash starts an escape, so
/// the ones in Windows paths are doubled.
fn many_config(urls: &[String], dir: &Path) -> String {
    let dir = dir.display().to_string().replace('\\', "\\\\");
    urls.iter()
        .enumerate()
        .map(|(i, u)| format!("url = \"{u}\"\noutput = \"{dir}/{i}\"\n"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temp_file_goes_away() {
        let f = TempFile::new("test", "árvíztűrő").unwrap();
        let path = f.0.clone();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "árvíztűrő");
        drop(f);
        assert!(!path.exists());
    }

    #[test]
    fn windows_paths_survive_a_curl_config() {
        let text = many_config(&["https://a/b".into()], Path::new(r"C:\Users\new\temp"));
        assert_eq!(
            text,
            "url = \"https://a/b\"\noutput = \"C:\\\\Users\\\\new\\\\temp/0\"\n"
        );
    }

    #[test]
    fn only_a_signed_in_request_has_a_token() {
        assert!(!headers(As::Tv, None).contains("Authorization"));
        assert!(headers(As::Tv, Some("t")).ends_with("Authorization: Bearer t\n"));
        assert!(headers(As::Web, None).contains("X-YouTube-Client-Name: 1\n"));
    }

    #[test]
    fn failures_read_as_sentences() {
        assert_eq!(friendly("curl: (6) Could not resolve host"), NO_INTERNET);
        assert!(friendly("error: 503").contains("has a problem"));
        assert_eq!(friendly("error: 401"), "YouTube said no (sign in again?)");
    }
}
