//! The last Home of YouTube and Jellyfin, on the disk.
//!
//! After a start it shows at once, and changes when the server has answered.
//! What is kept are the server's own answers, by address, so there is nothing
//! to translate. One account per section: another one replaces it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Older than this, the lists say too little about today.
const GOOD_FOR: Duration = Duration::from_secs(7 * 24 * 3600);

/// Address → answer.
pub type Answers = HashMap<String, String>;

fn file(cache: &Path) -> PathBuf {
    cache.join("last-home.txt")
}

/// Keep `answers` for `owner` in the folder `cache`.
pub fn keep(cache: &Path, owner: &str, answers: &Answers) {
    // A line of text each for the owner and the addresses, and the answers
    // with their length.
    let mut text = format!("{owner}\n");
    for (address, answer) in answers {
        text += &format!("{} {address}\n{answer}\n", answer.len());
    }
    let path = file(cache);
    let kept = std::fs::create_dir_all(cache)
        .and_then(|()| tv_platform::fs::write_private(&path, &path.with_extension("part"), &text));
    if let Err(e) = kept {
        tv_platform::log!("could not keep the last lists: {e}");
    }
}

/// What was kept for `owner`, unless it is too old.
pub fn kept(cache: &Path, owner: &str) -> Option<Answers> {
    let path = file(cache);
    let age = std::fs::metadata(&path).ok()?.modified().ok()?.elapsed();
    if age.is_ok_and(|age| age > GOOD_FOR) {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let (whose, mut rest) = text.split_once('\n')?;
    if whose != owner {
        return None;
    }
    let mut answers = Answers::new();
    while !rest.is_empty() {
        let (line, after) = rest.split_once('\n')?;
        let (length, address) = line.split_once(' ')?;
        let length: usize = length.parse().ok()?;
        answers.insert(address.into(), after.get(..length)?.into());
        rest = after.get(length..)?.strip_prefix('\n')?;
    }
    Some(answers)
}

pub fn forget(cache: &Path) {
    let _ = std::fs::remove_file(file(cache));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_lists_are_only_for_their_owner() {
        let dir = std::env::temp_dir().join(format!("tv-lists-{}", std::process::id()));
        let answers: Answers = [
            ("http://tv/a?x=1 2", "{\"é\":\n\"ű\"}\n"),
            ("http://tv/b", ""),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into();
        assert_eq!(kept(&dir, "me"), None);
        keep(&dir, "me", &answers);
        assert_eq!(kept(&dir, "me"), Some(answers.clone()));
        assert_eq!(kept(&dir, "you"), None);
        // Half a file, which the disk can leave.
        let whole = std::fs::read_to_string(file(&dir)).unwrap();
        std::fs::write(file(&dir), &whole[..whole.len() - 1]).unwrap();
        assert_eq!(kept(&dir, "me"), None);
        let old = std::time::SystemTime::now() - GOOD_FOR - Duration::from_secs(60);
        keep(&dir, "me", &answers);
        let written = std::fs::File::options().write(true).open(file(&dir));
        written.unwrap().set_modified(old).unwrap();
        assert_eq!(kept(&dir, "me"), None);
        forget(&dir);
        assert!(!file(&dir).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
