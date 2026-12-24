//! Writes into the watch history of the account signed in on this PC, so it
//! is not one of the `live` tests: `cargo test -p tv-app with_account
//! -- --ignored --nocapture`.

use super::*;

/// Big Buck Bunny "plays" for 45 seconds, and is left there.
#[test]
#[ignore = "needs a signed-in account, writes into its watch history"]
fn the_account_history_gets_a_video_and_its_place() {
    const ID: &str = "aqz-KE-bpKQ";
    const START: f64 = 90.0;
    let accounts = account::load(&cattube_core::env::config_dir());
    let refresh = &accounts.active().expect("signed in").refresh_token;
    let ctx = ytc::context("en", "HU");
    let place = || {
        let page = api::page(&ctx, ytc::feeds::HISTORY, Some(refresh)).unwrap();
        let tile = page.tiles().into_iter().find(|t| t.id == ID);
        println!("{:?}", tile.as_ref().map(|t| (t.left_at, t.progress)));
        tile.and_then(|t| t.left_at).unwrap_or(0.0)
    };
    let (tx, sent) = std::sync::mpsc::sync_channel(1);
    let data = std::env::temp_dir().join("tv-youtube-history");
    std::fs::create_dir_all(&data).unwrap();
    let account = sync::Account {
        ctx: ctx.clone(),
        refresh: refresh.clone(),
        data: data.clone(),
        sent: Arc::new(move || {
            let _ = tx.send(());
        }),
    };
    let began = Instant::now();
    let mut report = sync::Reporter::start(&account, ID, START);
    while began.elapsed() < Duration::from_secs(45) {
        std::thread::sleep(Duration::from_millis(250));
        report.at(START + began.elapsed().as_secs_f64(), Some(635.0));
    }
    std::thread::sleep(Duration::from_secs(5));
    // While it plays: the place of the last regular report.
    assert!((place() - (START + 40.0)).abs() < 5.0);
    drop(report);
    sent.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(!data.join("unsent.conf").exists());
    std::thread::sleep(Duration::from_secs(5));
    assert!((place() - (START + 45.0)).abs() < 2.0);
}

#[test]
#[ignore = "needs a signed-in account"]
fn home_refreshes_with_other_videos_first() {
    let accounts = account::load(&cattube_core::env::config_dir());
    let refresh = accounts.active().map(|a| a.refresh_token.as_str());
    let ctx = ytc::context("en", "HU");
    let ids = |p: &Page| -> HashSet<String> { p.tiles().into_iter().map(|t| t.id).collect() };
    let seen = ids(&api::refreshed_home(&ctx, refresh, &HashSet::new()).unwrap());
    let began = Instant::now();
    let new = api::refreshed_home(&ctx, refresh, &seen).unwrap();
    let all = ids(&new);
    println!(
        "{} videos, then {} of which {} are new, in {:?}",
        seen.len(),
        all.len(),
        all.difference(&seen).count(),
        began.elapsed()
    );
    assert!(new.shelves[0].tiles.iter().any(|t| !seen.contains(&t.id)));
}
