//! yt-dlp finds a video's streams and Deno runs YouTube's scripts for it.
//! Both are downloaded on the first start into the app's own data folder.
//! YouTube changes often, so yt-dlp updates itself once a day.

use super::http::run;
use super::now;
use cattube_core::player;
use cattube_core::process::{Cmd, Runner, SystemRunner, find_executable};
use std::path::Path;

/// Make sure both tools are there and current. Returns a line for Settings.
/// Takes as long as the downloads do: run it on a job thread.
pub fn ensure(data: &Path) -> Result<String, String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let yt_dlp = player::yt_dlp_path(data);
    let checked = data.join("yt-dlp.checked");
    if !yt_dlp.is_file() {
        // Under another name until it is whole.
        let part = yt_dlp.with_extension("part");
        run(&player::download_cmd(player::YT_DLP_URL, &part))
            .map_err(|_| "Could not download yt-dlp".to_string())?;
        std::fs::rename(&part, &yt_dlp).map_err(|e| e.to_string())?;
        touch(&checked);
    } else if stale(&checked) {
        let _ = run(&player::update_cmd(&yt_dlp));
        touch(&checked);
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

/// The JavaScript runtime for yt-dlp (`deno:C:\\…`), if there is one yet.
pub fn js_runtime(data: &Path) -> Option<String> {
    player::js_runtime(data, &|n| find_executable(n))
}

/// Update yt-dlp now (Settings).
pub fn update(data: &Path) -> Result<String, String> {
    let _ = std::fs::remove_file(data.join("yt-dlp.checked"));
    ensure(data)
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
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .is_none_or(|t| now().saturating_sub(t) > player::UPDATE_EVERY.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yt_dlp_is_checked_once_a_day() {
        let file = std::env::temp_dir().join(format!("tv-checked-{}", std::process::id()));
        assert!(stale(&file));
        touch(&file);
        assert!(!stale(&file));
        std::fs::write(&file, "1000").unwrap();
        assert!(stale(&file));
        std::fs::remove_file(file).unwrap();
    }
}
