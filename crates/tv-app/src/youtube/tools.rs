//! yt-dlp finds a video's streams and Deno runs YouTube's scripts for it.
//! Both are downloaded on the first start into the app's own data folder.
//! YouTube changes often, so a newer yt-dlp is looked for once a day.

use super::http::run;
use super::now;
use cattube_core::player;
use cattube_core::process::{Cmd, Runner, SystemRunner, find_executable};
use std::path::Path;

/// Make sure both tools are there and current. Returns a line for Settings.
/// Takes as long as the downloads do: run it on a job thread.
pub fn ensure(data: &Path) -> Result<String, String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let checked = data.join("yt-dlp.checked");
    if !player::yt_dlp_dir(data).is_dir() || stale(&checked) {
        match update_yt_dlp(data) {
            // The one that is there goes on working.
            Err(e) if !player::yt_dlp_path(data).is_file() => return Err(e),
            _ => touch(&checked),
        }
    }
    if js_runtime(data).is_none() {
        let zip = data.join("deno.zip");
        run(&player::download_cmd(player::DENO_URL, &zip))
            .map_err(|_| "Could not download Deno (needed for full quality)".to_string())?;
        let unpacked = run(&player::unzip_cmd(&zip, data));
        let _ = std::fs::remove_file(&zip);
        unpacked.map_err(|_| "Could not unpack Deno".to_string())?;
    }
    Ok(version(data))
}

/// Get the newest yt-dlp, unless it is here.
fn update_yt_dlp(data: &Path) -> Result<(), String> {
    let failed = |_| "Could not download yt-dlp".to_string();
    let dir = player::yt_dlp_dir(data);
    let kept = data.join("yt-dlp.version");
    let page = run(&player::latest_cmd()).unwrap_or_default();
    let newest = page.trim().split_once("/tag/").map_or("", |(_, tag)| tag);
    let have = std::fs::read_to_string(&kept).unwrap_or_default();
    if dir.is_dir() && (newest.is_empty() || newest == have) {
        return Ok(());
    }
    // Under other names until it is whole.
    let zip = data.join("yt-dlp.zip");
    let (new, old) = (data.join("yt-dlp.new"), data.join("yt-dlp.old"));
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&old);
    let unpacked = run(&player::download_cmd(player::YT_DLP_URL, &zip))
        .map_err(failed)
        .and_then(|_| std::fs::create_dir_all(&new).map_err(|e| e.to_string()))
        .and_then(|()| run(&player::unzip_cmd(&zip, &new)));
    let _ = std::fs::remove_file(&zip);
    unpacked?;
    if !new.join("yt-dlp.exe").is_file() {
        return Err("Could not unpack yt-dlp".into());
    }
    // This fails while yt-dlp runs. The next check tries again.
    if dir.is_dir() {
        std::fs::rename(&dir, &old).map_err(|e| e.to_string())?;
    }
    if let Err(e) = std::fs::rename(&new, &dir) {
        let _ = std::fs::rename(&old, &dir);
        return Err(e.to_string());
    }
    let _ = std::fs::write(&kept, newest);
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_file(data.join("yt-dlp.exe"));
    Ok(())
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
