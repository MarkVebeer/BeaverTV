//! Requests to YouTube.
//!
//! They share one client inside the app, which keeps its connections open. Only
//! the feeds of all channels, hundreds at once, go through `curl.exe`, which
//! Windows 10 and 11 bring.

use super::auth;
use cattube_core::process::{Cmd, Runner, SystemRunner};
use cattube_core::youtube as yt;
use std::io::{BufRead, BufReader};
use std::path::Path;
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

pub const TROUBLE: &str = "YouTube has a problem right now. Try again later";

pub const TOO_MANY: &str = "YouTube wants a break. Try again in a few minutes";

pub const STRANGE: &str = "YouTube didn't answer properly";

/// Whether this will most likely pass: the network's or YouTube's trouble,
/// not its "no".
pub fn passes(error: &str) -> bool {
    [NO_INTERNET, TOO_SLOW, TROUBLE, TOO_MANY].contains(&error)
}

type Reply = ureq::http::Response<ureq::Body>;

/// Which of YouTube's own apps a request speaks as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum As {
    Tv,
    /// Live chat comes only through the web client.
    Web,
}

pub fn run(cmd: &Cmd) -> Result<String, String> {
    match SystemRunner.run(cmd) {
        Ok(o) if o.success() => Ok(o.stdout),
        Ok(o) => {
            tv_platform::log!("{} failed: {}", cmd.program, o.failure_reason());
            Err(STRANGE.into())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// A request that got no answer, in a sentence for the TV.
pub fn unanswered(e: &ureq::Error) -> String {
    tv_platform::log!("YouTube request failed: {e}");
    match e {
        ureq::Error::Timeout(_) => TOO_SLOW,
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => TOO_SLOW,
        ureq::Error::Io(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
            NO_INTERNET
        }
        _ => STRANGE,
    }
    .into()
}

/// An answer with an error status, in a sentence for the TV.
fn refused(status: u16) -> String {
    tv_platform::log!("YouTube request failed: status {status}");
    match status {
        401 => "YouTube said no (sign in again?)",
        403 => "YouTube does not allow that",
        429 => TOO_MANY,
        500.. => TROUBLE,
        _ => STRANGE,
    }
    .into()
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
    let (mut status, mut text) = send(url, body, token, client)?;
    // The token may have ended early, or the clock was wrong.
    if status == 401
        && let Some(fresh) = token.and_then(auth::renewed)
    {
        (status, text) = send(url, body, Some(&fresh?), client)?;
    }
    if status >= 300 {
        return Err(refused(status));
    }
    Ok(text)
}

/// One request and its answer, whatever the status is.
pub fn send(
    url: &str,
    body: Option<&str>,
    token: Option<&str>,
    client: As,
) -> Result<(u16, String), String> {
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
        .map_err(|e| unanswered(&e))?;
    let status = reply.status().as_u16();
    let text = reply.body_mut().with_config().limit(MAX_REPLY);
    let text = text.read_to_string().map_err(|e| unanswered(&e))?;
    Ok((status, text))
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
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = cattube_core::env::runtime_dir()
        .join(format!("tv-youtube-many-{}-{n}", std::process::id()));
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
        assert_eq!(unanswered(&ureq::Error::HostNotFound), NO_INTERNET);
        let reset = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
        assert_eq!(unanswered(&reset.into()), NO_INTERNET);
        assert!(passes(&refused(503)) && passes(&refused(429)));
        assert!(!passes(&refused(401)) && !passes(&refused(404)));
    }
}
