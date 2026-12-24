//! The app's log: what went wrong, for looking it up afterwards.
//!
//! One text file in `%LOCALAPPDATA%\BeaverTV\logs`. The one before it is
//! kept as `beavertv.old.log`. Use it through [`crate::log!`].
//!
//! Everything goes through [`redact`] first, so sign-ins do not end up in
//! the file, also when they are part of an address or of another program's
//! message.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// A new file is started when the last one is larger than this. The app can
/// run for months.
const FULL: u64 = 1024 * 1024;
/// A longer line has nothing more to say.
const LONGEST: usize = 2000;
/// A word of this many letters and digits may be a key.
const KEY: usize = 24;

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Write a line to the log, with the arguments of `format!`.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::line(&format!($($arg)*)) };
}

pub fn folder() -> PathBuf {
    let logs = crate::dirs::cache_dir(crate::dirs::APP);
    logs.with_file_name("logs")
}

/// Start writing to the file. Until then lines go to the console only, so
/// tests leave the user's log alone. Panics are written down as well.
pub fn start() {
    let folder = folder();
    let _ = std::fs::create_dir_all(&folder);
    let _ = FILE.set(folder.join("beavertv.log"));
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        crate::log!("panic: {panic}");
        usual(panic);
    }));
}

/// Keep the full file under another name.
fn turn_over(file: &Path) {
    if std::fs::metadata(file).is_ok_and(|m| m.len() > FULL) {
        let _ = std::fs::rename(file, file.with_extension("old.log"));
    }
}

pub fn line(text: &str) {
    let text = redact(text);
    eprintln!("beavertv: {text}");
    let Some(file) = FILE.get() else { return };
    // One write per line: the program that answers mpv writes here too.
    let line = format!("{} {text}\r\n", now());
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    turn_over(file);
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

fn now() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: `t` is ours to write, and the function does nothing else.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

/// `text` on one line, without what could be a sign-in: the part of an
/// address after `?`, and every long word with a digit in it.
pub fn redact(text: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || "-_.~+/=%".contains(c);
    let mut out = String::with_capacity(text.len().min(LONGEST));
    let mut rest = text.trim();
    while let Some(c) = rest.chars().next() {
        if out.len() >= LONGEST {
            out.push('…');
            break;
        }
        if c == '?' && out.ends_with(|c: char| !c.is_whitespace()) {
            let end = rest
                .find(|c: char| c.is_whitespace() || "\"'<>".contains(c))
                .unwrap_or(rest.len());
            out.push_str(if end > 1 { "?***" } else { "?" });
            rest = &rest[end..];
        } else if part(c) {
            let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
            hide_keys(&rest[..end], &mut out);
            rest = &rest[end..];
        } else {
            out.push(if c.is_control() { ' ' } else { c });
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// Paths and version numbers stay readable: only a long piece between
/// slashes and dots is hidden.
fn hide_keys(word: &str, out: &mut String) {
    for piece in word.split_inclusive(['/', '.', '=']) {
        let bare = piece.trim_end_matches(['/', '.', '=']);
        if bare.len() >= KEY && bare.bytes().any(|b| b.is_ascii_digit()) {
            out.push_str("***");
            out.push_str(&piece[bare.len()..]);
        } else {
            out.push_str(piece);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_ins_stay_out() {
        for (text, safe) in [
            (
                "GET https://rr3.googlevideo.com/videoplayback?expire=17&sig=AB failed",
                "GET https://rr3.googlevideo.com/videoplayback?*** failed",
            ),
            (
                "Authorization: MediaBrowser Token=\"0123456789abcdef0123456789abcdef\"",
                "Authorization: MediaBrowser Token=\"***\"",
            ),
            ("Bearer ya29.a0AfB_byC1234567890abcdefgh", "Bearer ya29.***"),
            (
                "refresh 1//09abcdefghijklmnopqrstuvwxyz-12",
                "refresh 1//***",
            ),
            ("token=0123456789abcdef0123456789abcdef", "token=***"),
        ] {
            assert_eq!(redact(text), safe);
        }
    }

    #[test]
    fn the_rest_stays_readable() {
        for text in [
            "video aqz-KE-bpKQ stalled at 12.3 s",
            "curl: (7) Failed to connect to 192.168.1.20 port 8096",
            r"no such file: C:\Users\new\beavertv\mpv.exe",
            "is it on? yes",
        ] {
            assert_eq!(redact(text), text);
        }
        assert_eq!(redact("two\nlines\n"), "two lines");
        assert!(redact(&"word ".repeat(1000)).len() < LONGEST + 10);
    }

    #[test]
    fn a_full_log_is_kept_once() {
        let dir = std::env::temp_dir().join(format!("tv-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.log");
        std::fs::write(&file, "small").unwrap();
        turn_over(&file);
        assert!(file.exists());
        for _ in 0..2 {
            std::fs::write(&file, vec![b'x'; FULL as usize + 1]).unwrap();
            turn_over(&file);
        }
        assert!(!file.exists() && dir.join("a.old.log").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
