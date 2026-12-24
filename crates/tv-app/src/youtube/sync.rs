//! Watching here counts in the account: YouTube is told which parts of a
//! video were played, so they show up in the history on every device.
//!
//! A worker thread per video sends the reports, so a slow answer never holds
//! up the player. What cannot be sent without internet is kept in
//! `unsent.conf` and goes along with a later video.

use super::{api, auth, http};
use cattube_core::sync::{Follow, Part, Tracking, Unsent, parse_unsent, unsent_text};
use cattube_core::{lounge, util};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// The account that watches.
#[derive(Clone)]
pub struct Account {
    pub ctx: String,
    pub refresh: String,
    pub data: PathBuf,
    /// Called when everything about a video was sent.
    pub sent: Arc<dyn Fn() + Send + Sync>,
}

/// One video being watched. Dropping it sends the rest.
pub struct Reporter {
    follow: Follow,
    parts: Sender<Part>,
}

impl Reporter {
    pub fn start(account: &Account, id: &str, at: f64) -> Self {
        let (parts, inbox) = channel();
        let (account, id) = (account.clone(), id.to_string());
        std::thread::spawn(move || {
            report(&account, &id, at, &inbox);
            send_unsent(&account);
            (account.sent)();
        });
        Self {
            follow: Follow::new(at),
            parts,
        }
    }

    pub fn at(&mut self, place: f64, length: Option<f64>) {
        if let Some(part) = self.follow.look(place, length) {
            let _ = self.parts.send(part);
        }
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        if let Some(part) = self.follow.rest() {
            let _ = self.parts.send(part);
        }
    }
}

/// Send the parts as they come, until the video is left.
fn report(account: &Account, id: &str, at: f64, parts: &Receiver<Part>) {
    let mut viewing = Viewing::open(account, id, at);
    let mut kept = Vec::new();
    for part in parts {
        // The internet may be back since the last part.
        if matches!(&viewing, Err(e) if http::passes(e)) {
            viewing = Viewing::open(account, id, part.from);
        }
        if let Err(e) = viewing
            .as_ref()
            .map_err(String::clone)
            .and_then(|v| v.send(part))
            && http::passes(&e)
        {
            kept.push(Unsent {
                account: key(&account.refresh),
                id: id.into(),
                part,
            });
        }
    }
    if let Err(e) = &viewing {
        tv_platform::log!("the history does not get {id}: {e}");
    }
    if !kept.is_empty() {
        change_unsent(&account.data, |list| list.extend(kept));
    }
}

/// One playback of one video, as YouTube counts it.
struct Viewing<'a> {
    account: &'a Account,
    tracking: Tracking,
    cpn: String,
}

impl<'a> Viewing<'a> {
    fn open(account: &'a Account, id: &str, at: f64) -> Result<Self, String> {
        let tracking = api::tracking(&account.ctx, id, &account.refresh)?;
        let random = util::random_hex(16).map_err(|e| e.to_string())?;
        let viewing = Self {
            account,
            tracking,
            cpn: lounge::cpn(random.as_bytes()),
        };
        viewing.call(&viewing.tracking.started(&viewing.cpn, at))?;
        Ok(viewing)
    }

    fn send(&self, part: Part) -> Result<(), String> {
        self.call(&self.tracking.watched(&self.cpn, part))
    }

    fn call(&self, url: &str) -> Result<(), String> {
        let token = auth::bearer(&self.account.refresh)?;
        http::request(url, None, Some(&token)).map(|_| ())
    }
}

/// Send what an earlier video left behind.
fn send_unsent(account: &Account) {
    let me = [key(&account.refresh), old_key(&account.refresh)];
    let mut mine = Vec::new();
    change_unsent(&account.data, |list| {
        mine = list.extract_if(.., |u| me.contains(&u.account)).collect();
    });
    let mut left = mine.as_slice();
    while let Some(first) = left.first() {
        let n = left.iter().take_while(|u| u.id == first.id).count();
        let sent = Viewing::open(account, &first.id, first.part.from)
            .and_then(|v| left[..n].iter().try_for_each(|u| v.send(u.part)));
        if matches!(&sent, Err(e) if http::passes(e)) {
            break;
        }
        left = &left[n..];
    }
    if !left.is_empty() {
        let left = left.to_vec();
        change_unsent(&account.data, |list| list.extend(left));
    }
}

fn change_unsent(data: &Path, change: impl FnOnce(&mut Vec<Unsent>)) {
    static FILE: Mutex<()> = Mutex::new(());
    let _guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let path = data.join("unsent.conf");
    let before = std::fs::read_to_string(&path)
        .map(|t| parse_unsent(&t))
        .unwrap_or_default();
    let mut list = before.clone();
    change(&mut list);
    if list != before {
        let _ = std::fs::write(&path, unsent_text(&list));
    }
}

/// Tells accounts apart in a file without writing the sign-in into it (FNV-1a,
/// which stays the same from version to version).
fn key(refresh: &str) -> String {
    let hash = refresh.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// What it was up to version 0.9.0.
fn old_key(refresh: &str) -> String {
    let mut h = DefaultHasher::new();
    refresh.hash(&mut h);
    format!("{:016x}", h.finish())
}
