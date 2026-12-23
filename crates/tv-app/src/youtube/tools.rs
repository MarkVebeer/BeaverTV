//! yt-dlp finds a video's streams and Deno runs YouTube's scripts for it.
//! Both are downloaded on the first start into the app's own data folder.
//! YouTube changes often, so a newer yt-dlp is looked for once a day, and a
//! newer Deno once a week. A download is only used when it has the checksum
//! that its makers published.

use super::http::run;
use super::now;
use cattube_core::player::{self, Tool};
use cattube_core::process::{Cmd, Runner, SystemRunner, find_executable};
use std::path::Path;

/// Make sure both tools are there and current. Returns a line for Settings.
/// Takes as long as the downloads do: run it on a job thread.
pub fn ensure(data: &Path) -> Result<String, String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let checked = data.join("yt-dlp.checked");
    if !player::yt_dlp_dir(data).is_dir() || stale(&checked) {
        match update_yt_dlp(data) {
            Err(e) if !player::yt_dlp_path(data).is_file() => return Err(e),
            // The one that is there goes on working.
            Err(e) => tv_platform::log!("yt-dlp stays as it is: {e}"),
            Ok(()) => {}
        }
        touch(&checked);
    }
    let own = player::own_deno_path(data).is_file();
    let checked = data.join("deno.checked");
    let old = !checked_within(&checked, player::UPDATE_DENO_EVERY.as_secs());
    if js_runtime(data).is_none() || (own && old) {
        match update_deno(data) {
            Err(e) if !own => return Err(e),
            Err(e) => tv_platform::log!("Deno stays as it is: {e}"),
            Ok(()) => {}
        }
        touch(&checked);
    }
    Ok(version(data))
}

/// The tag of the newest release, empty when GitHub does not say.
fn newest(tool: &Tool) -> String {
    let page = run(&player::latest_cmd(tool)).unwrap_or_default();
    player::release_tag(&page).to_string()
}

/// Download a release, check it, and unpack it into the empty folder `to`.
fn fetch(tool: &Tool, tag: &str, data: &Path, to: &Path) -> Result<(), String> {
    let failed = |_| format!("Could not download {}", tool.file);
    let sums = run(&player::text_cmd(&tool.address(tag, tool.sums))).map_err(failed)?;
    let zip = data.join(tool.file);
    let unpacked = run(&player::download_cmd(&tool.address(tag, tool.file), &zip))
        .map_err(failed)
        .and_then(|_| check(tool, &zip, &sums))
        .and_then(|()| {
            let _ = std::fs::remove_dir_all(to);
            std::fs::create_dir_all(to).map_err(|e| e.to_string())
        })
        .and_then(|()| run(&player::unzip_cmd(&zip, to)));
    let _ = std::fs::remove_file(&zip);
    unpacked.map(drop)
}

/// Whether the zip is the one that its makers published.
fn check(tool: &Tool, zip: &Path, sums: &str) -> Result<(), String> {
    let wanted = tool
        .sum(sums)
        .ok_or_else(|| format!("There is no checksum for {}", tool.file))?;
    let found = std::fs::read(zip)
        .and_then(|bytes| tv_platform::system::sha256(&bytes))
        .map_err(|e| e.to_string())?;
    if found != wanted {
        return Err(format!("{} does not have the right checksum", tool.file));
    }
    Ok(())
}

/// Get the newest yt-dlp, unless it is here.
fn update_yt_dlp(data: &Path) -> Result<(), String> {
    let dir = player::yt_dlp_dir(data);
    let kept = data.join("yt-dlp.version");
    let newest = newest(&player::YT_DLP);
    let have = std::fs::read_to_string(&kept).unwrap_or_default();
    if dir.is_dir() && (newest.is_empty() || newest == have) {
        return Ok(());
    }
    // Under other names until it is whole.
    let (new, old) = (data.join("yt-dlp.new"), data.join("yt-dlp.old"));
    let _ = std::fs::remove_dir_all(&old);
    fetch(&player::YT_DLP, &newest, data, &new)?;
    if !new.join("yt-dlp.exe").is_file() {
        return Err("Could not unpack yt-dlp".into());
    }
    // This fails while yt-dlp runs. The next check tries again.
    replace(&new, &dir, &old)?;
    let _ = std::fs::write(&kept, newest);
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_file(data.join("yt-dlp.exe"));
    Ok(())
}

/// Get the newest Deno, unless it is here.
fn update_deno(data: &Path) -> Result<(), String> {
    let own = player::own_deno_path(data);
    let kept = data.join("deno.version");
    let newest = newest(&player::DENO);
    let have = std::fs::read_to_string(&kept).unwrap_or_default();
    if own.is_file() && (newest.is_empty() || newest == have) {
        return Ok(());
    }
    let (new, old) = (data.join("deno.new"), data.join("deno.old.exe"));
    let _ = std::fs::remove_file(&old);
    fetch(&player::DENO, &newest, data, &new)?;
    let program = new.join("deno.exe");
    if !program.is_file() {
        return Err("Could not unpack Deno".into());
    }
    replace(&program, &own, &old)?;
    let _ = std::fs::write(&kept, newest);
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_file(&old);
    Ok(())
}

/// Put `new` in the place of `now`, which goes to `old`. When that does not
/// work, everything stays.
fn replace(new: &Path, now: &Path, old: &Path) -> Result<(), String> {
    if now.exists() {
        std::fs::rename(now, old).map_err(|e| e.to_string())?;
    }
    std::fs::rename(new, now).map_err(|e| {
        let _ = std::fs::rename(old, now);
        e.to_string()
    })
}

/// The JavaScript runtime for yt-dlp (`deno:C:\\…`), if there is one yet.
pub fn js_runtime(data: &Path) -> Option<String> {
    player::js_runtime(data, &|n| find_executable(n))
}

/// Update yt-dlp now (Settings).
pub fn update(data: &Path) -> Result<String, String> {
    let _ = std::fs::remove_file(data.join("yt-dlp.checked"));
    ensure(data)
}

/// A video did not open: get a newer yt-dlp, unless the last look for one was
/// just now. True when there is a new one.
pub fn update_after_failure(data: &Path) -> bool {
    if checked_within(&data.join("yt-dlp.checked"), 3600) {
        return false;
    }
    let version = || std::fs::read_to_string(data.join("yt-dlp.version")).unwrap_or_default();
    let before = version();
    if let Err(e) = update(data) {
        tv_platform::log!("yt-dlp update failed: {e}");
    }
    version() != before
}

fn version(data: &Path) -> String {
    SystemRunner
        .run(
            &Cmd::new(player::yt_dlp_path(data).display().to_string())
                .arg("--version")
                // The first start unpacks itself, and Defender reads it all.
                .timeout(std::time::Duration::from_secs(60)),
        )
        .ok()
        .filter(|o| o.success())
        .map(|o| format!("yt-dlp {}", o.stdout.trim()))
        .unwrap_or_else(|| "yt-dlp is not there yet".into())
}

fn touch(p: &Path) {
    let _ = std::fs::write(p, now().to_string());
}

fn stale(p: &Path) -> bool {
    !checked_within(p, player::UPDATE_EVERY.as_secs())
}

fn checked_within(p: &Path, seconds: u64) -> bool {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .is_some_and(|t| now().saturating_sub(t) <= seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_published_file_is_used() {
        let zip = std::env::temp_dir().join(format!("tv-sum-{}", std::process::id()));
        std::fs::write(&zip, "abc").unwrap();
        let abc = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        let sums = |sum: &str| format!("{sum}  yt-dlp_win.zip\n");
        assert_eq!(check(&player::YT_DLP, &zip, &sums(abc)), Ok(()));
        assert!(check(&player::YT_DLP, &zip, &sums(&"0".repeat(64))).is_err());
        assert!(check(&player::YT_DLP, &zip, "").is_err());
        std::fs::remove_file(zip).unwrap();
    }

    #[test]
    fn yt_dlp_is_checked_once_a_day() {
        let file = std::env::temp_dir().join(format!("tv-checked-{}", std::process::id()));
        assert!(stale(&file));
        touch(&file);
        assert!(!stale(&file) && checked_within(&file, 3600));
        std::fs::write(&file, "1000").unwrap();
        assert!(stale(&file));
        std::fs::remove_file(file).unwrap();
    }
}
