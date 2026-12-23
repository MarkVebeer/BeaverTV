//! The checks and quoting for anything handed to mpv. Controlling mpv is the
//! `tv-player` crate's job.

pub use crate::json::{Json, json_string, parse_json};

/// Longest URL accepted for playback.
pub const MAX_URL_LEN: usize = 4096;

/// Only absolute `http://` / `https://` URLs with a host, no whitespace or
/// control characters, at most [`MAX_URL_LEN`] bytes.
pub fn is_playable_url(url: &str) -> bool {
    if url.is_empty() || url.len() > MAX_URL_LEN {
        return false;
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let rest = if lower.starts_with("http://") {
        &url[7..]
    } else if lower.starts_with("https://") {
        &url[8..]
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.starts_with(':') && !host.starts_with('@')
}

/// A value for mpv's `key=value,…` option lists (`loadfile` per-file
/// options) that may contain commas, quotes or `=`: mpv's length-prefixed
/// quoting, `%N%text` with N in bytes.
pub fn option_value(s: &str) -> String {
    format!("%{}%{s}", s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert!(is_playable_url("http://192.168.1.5:8200/MediaItems/22.mp4"));
        assert!(is_playable_url("HTTPS://example.com/a.m3u8?x=1&y=2"));
        assert!(!is_playable_url("file:///etc/passwd"));
        assert!(!is_playable_url("/etc/passwd"));
        assert!(!is_playable_url("--script=/tmp/x.lua"));
        assert!(!is_playable_url("http://"));
        assert!(!is_playable_url("http:///path"));
        assert!(!is_playable_url("http://a b/"));
        assert!(!is_playable_url("http://a/\n--x"));
        assert!(!is_playable_url("ytdl://x"));
        assert!(!is_playable_url(""));
        assert!(!is_playable_url(&format!(
            "http://a/{}",
            "x".repeat(MAX_URL_LEN)
        )));
    }

    #[test]
    fn option_values_are_length_quoted() {
        assert_eq!(option_value("a,b=c"), "%5%a,b=c");
        assert_eq!(
            option_value("S1 · E2"),
            format!("%{}%S1 · E2", "S1 · E2".len())
        );
    }
}
