//! Requests to YouTube through `curl.exe`, which Windows 10 and 11 bring.
//!
//! Headers and bodies go in through short-lived files in the user's own temp
//! folder, never on a command line: tokens stay out of the process list, and
//! `curl.exe` cannot misread accented letters in a search.

use cattube_core::account;
use cattube_core::process::{Cmd, Output, Runner, SystemRunner};
use cattube_core::youtube as yt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(25);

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
    let t = t.to_ascii_lowercase();
    if t.contains("could not resolve")
        || t.contains("failed to connect")
        || t.contains("network is unreachable")
    {
        "No internet connection".into()
    } else if t.contains("timed out") || t.contains("timeout") {
        "YouTube took too long to answer".into()
    } else if t.contains("401") || t.contains("403") {
        "YouTube said no (sign in again?)".into()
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
pub fn curl(url: &str, body: Option<&str>, token: Option<&str>) -> Result<String, String> {
    curl_as(url, body, token, As::Tv)
}

pub fn curl_as(
    url: &str,
    body: Option<&str>,
    token: Option<&str>,
    client: As,
) -> Result<String, String> {
    let h = TempFile::new("headers", &headers(client, token))?;
    let b = body.map(|b| TempFile::new("body", b)).transpose()?;
    // No `--compressed`: Windows's own curl is built without it and refuses
    // to run when asked.
    let mut args: Vec<String> = vec![
        "-sS".into(),
        "--fail-with-body".into(),
        "-m".into(),
        TIMEOUT.as_secs().to_string(),
        "-H".into(),
        h.at(),
    ];
    if let Some(b) = &b {
        args.extend(["--data-binary".into(), b.at()]);
    }
    args.extend(["--".into(), url.into()]);
    run(&Cmd::new("curl")
        .args(args)
        .timeout(TIMEOUT + Duration::from_secs(5)))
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

/// Saves `url` to `out`. False when any part of it failed.
pub fn download(url: &str, out: &Path) -> bool {
    let args = [
        "-sS".to_string(),
        "--fail".to_string(),
        "-m".to_string(),
        "20".to_string(),
        "-o".to_string(),
        out.display().to_string(),
        "--".to_string(),
        url.to_string(),
    ];
    SystemRunner
        .run(&Cmd::new("curl").args(args).timeout(TIMEOUT))
        .is_ok_and(|o| o.success())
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
        assert_eq!(
            friendly("curl: (6) Could not resolve host"),
            "No internet connection"
        );
        assert_eq!(friendly("error: 401"), "YouTube said no (sign in again?)");
    }
}
