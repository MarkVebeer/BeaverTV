//! Tells the server where the viewer is. What it does not hear, because it is
//! off or the network is, stays in [`Unsent`] until it is back.

use super::server::{self, Reply};
use catfyn_core::jellyfin::{Account, Flag, Item, Report};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

/// The clocks of the server and of this PC may differ by this much (s).
const CLOCKS: i64 = 120;

/// What the server should know about an item.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fact {
    /// The viewer stopped here, in seconds.
    Place(f64),
    Watched,
}

/// The facts that no server has yet. Until it does, a video also goes on from
/// the place in here.
#[derive(Clone, Default)]
pub struct Unsent(Arc<Mutex<Facts>>);

#[derive(Default)]
struct Facts {
    /// By the server's address, the user and the item, with the time (Unix
    /// seconds).
    known: HashMap<[String; 3], (Fact, i64)>,
    /// Where they stay when the app closes. `None`: they do not.
    file: Option<PathBuf>,
}

impl Facts {
    fn parse(text: &str) -> HashMap<[String; 3], (Fact, i64)> {
        let line = |line: &str| {
            let mut parts = line.split('\t');
            let mut next = || parts.next();
            let key = [next()?, next()?, next()?].map(String::from);
            let at = next()?.parse().ok()?;
            let fact = match next()? {
                "watched" => Fact::Watched,
                place => Fact::Place(place.parse().ok().filter(|p: &f64| p.is_finite())?),
            };
            Some((key, (fact, at)))
        };
        text.lines().filter_map(line).collect()
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let line = |([server, user, item], (fact, at)): (&[String; 3], &(Fact, i64))| {
            let fact = match fact {
                Fact::Place(place) => format!("{place:.1}"),
                Fact::Watched => "watched".into(),
            };
            format!("{server}\t{user}\t{item}\t{at}\t{fact}\n")
        };
        let text: String = self.known.iter().map(line).collect();
        if let Err(e) = tv_platform::secret::write(file, &file.with_extension("conf.tmp"), &text) {
            tv_platform::log!("could not keep the place in a video: {e}");
        }
    }

    fn remove(&mut self, key: &[String; 3]) {
        if self.known.remove(key).is_some() {
            self.save();
        }
    }
}

impl Unsent {
    /// What is left from the last time.
    pub fn load(config: &Path) -> Self {
        let file = config.join("unsent.conf");
        let facts = match tv_platform::secret::load(&file, &file.with_extension("conf.tmp")) {
            Ok(text) => Facts {
                known: Facts::parse(&text.unwrap_or_default()),
                file: Some(file),
            },
            // It is not lost, but this run cannot add to it.
            Err(_) => Facts::default(),
        };
        Self(Arc::new(Mutex::new(facts)))
    }

    fn facts(&self) -> MutexGuard<'_, Facts> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn key(a: &Account, item: &str) -> [String; 3] {
        [&a.server, &a.user_id, item].map(Into::into)
    }

    /// Keep the fact when it did not arrive, and forget older ones otherwise.
    fn note(&self, a: &Account, item: &str, fact: Fact, sent: &Reply<()>) {
        let key = Self::key(a, item);
        let mut facts = self.facts();
        if sent.is_err() {
            facts.known.insert(key, (fact, now()));
            facts.save();
        } else {
            facts.remove(&key);
        }
    }

    pub fn forget(&self, a: &Account, item: &str) {
        self.facts().remove(&Self::key(a, item));
    }

    /// Everything of an account that signs out.
    pub fn forget_all(&self, a: &Account) {
        for (item, _) in self.of(a) {
            self.forget(a, &item);
        }
    }

    /// Where the user stopped and when, if the server does not know.
    pub fn place(&self, a: &Account, item: &str) -> Option<(f64, i64)> {
        match self.facts().known.get(&Self::key(a, item)) {
            Some((Fact::Place(place), at)) => Some((*place, *at)),
            _ => None,
        }
    }

    fn of(&self, a: &Account) -> Vec<(String, (Fact, i64))> {
        let facts = self.facts();
        let own = facts
            .known
            .iter()
            .filter(|([server, user, _], _)| *server == a.server && *user == a.user_id);
        own.map(|([_, _, item], fact)| (item.clone(), *fact))
            .collect()
    }

    pub fn any(&self, a: &Account) -> bool {
        !self.of(a).is_empty()
    }

    /// Send everything of this account. True when the server took some of it.
    pub fn send(&self, device: &str, a: &Account) -> bool {
        let mut some = false;
        for (item, known) in self.of(a) {
            let (fact, at) = known;
            // Another device may have gone on with it since.
            let newer = match server::item(device, a, &item) {
                Ok((item, _)) => is_newer(item.last_played, at),
                Err(e) if e.status.is_none() => break,
                Err(_) => false,
            };
            let sent = match fact {
                _ if newer => Ok(()),
                Fact::Place(place) => {
                    server::report(device, a, &item, Report::Stopped, place, false, "")
                }
                Fact::Watched => server::mark(device, a, &item, Flag::Watched, true),
            };
            match sent {
                Ok(()) => some = true,
                // It is not there. The rest would only wait as long.
                Err(e) if e.status.is_none() => break,
                // An item that is gone from the server.
                Err(e) if e.status == Some(404) => {}
                Err(_) => continue,
            }
            // Unless the user watched on in the meantime.
            let key = Self::key(a, &item);
            let mut facts = self.facts();
            if facts.known.get(&key) == Some(&known) {
                facts.remove(&key);
            }
        }
        some
    }
}

/// The server heard about the item after `at`, from another device.
pub fn is_newer(last_played: Option<i64>, at: i64) -> bool {
    last_played.is_some_and(|last| last > at + CLOCKS)
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs() as i64)
}

enum Note {
    Position(String, Report, f64, bool, String),
    Watched(String),
    /// A conversion that nobody watches any more.
    Converted(String),
}

impl Note {
    /// `later` makes this one useless.
    fn replaced_by(&self, later: &Note) -> bool {
        matches!(
            (self, later),
            (Self::Position(old, Report::Progress, ..), Self::Position(new, ..)) if old == new
        )
    }
}

/// Sends positions to the server in order, away from the player: a slow
/// server must not hold up the buttons.
pub struct Reporter {
    notes: Sender<Note>,
    /// An incognito account: the server hears nothing about what is watched.
    pub silent: bool,
}

impl Reporter {
    /// `done` is called after the last one. Not for an incognito account,
    /// since nothing changes on its server.
    pub fn start(
        device: String,
        account: Account,
        unsent: Unsent,
        done: impl FnOnce() + Send + 'static,
    ) -> Self {
        let silent = account.incognito;
        let (notes, queue) = channel::<Note>();
        std::thread::spawn(move || {
            let mut next = queue.recv().ok();
            while let Some(note) = next {
                // Several can wait when the server is slow. Only the newest
                // position counts.
                let later = queue.try_recv().ok();
                if !later.as_ref().is_some_and(|l| note.replaced_by(l)) {
                    send(&device, &account, &unsent, note);
                }
                next = later.or_else(|| queue.recv().ok());
            }
            if !silent {
                done();
            }
        });
        Self { notes, silent }
    }

    /// `session` is that of the conversion, or empty.
    pub fn send(&self, item: &Item, kind: Report, pos: f64, paused: bool, session: &str) {
        self.note(Note::Position(
            item.id.clone(),
            kind,
            pos,
            paused,
            session.into(),
        ));
    }

    /// The server can end this conversion, if there is one.
    pub fn converted(&self, session: &str) {
        if !session.is_empty() {
            let _ = self.notes.send(Note::Converted(session.into()));
        }
    }

    pub fn watched(&self, item: &Item) {
        self.note(Note::Watched(item.id.clone()));
    }

    fn note(&self, note: Note) {
        if !self.silent {
            let _ = self.notes.send(note);
        }
    }
}

fn send(device: &str, a: &Account, unsent: &Unsent, note: Note) {
    match note {
        Note::Position(item, kind, pos, paused, session) => {
            let sent = server::report(device, a, &item, kind, pos, paused, &session);
            unsent.note(a, &item, Fact::Place(pos), &sent);
        }
        Note::Watched(item) => {
            let sent = server::mark(device, a, &item, Flag::Watched, true);
            unsent.note(a, &item, Fact::Watched, &sent);
        }
        Note::Converted(session) => server::stop_converting(device, a, &session),
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::Failure;
    use super::*;

    fn account() -> Account {
        Account {
            server: "http://127.0.0.1:1".into(),
            user_id: "u1".into(),
            ..Account::default()
        }
    }

    #[test]
    fn only_the_newest_position_is_sent() {
        let at = |item: &str, kind| Note::Position(item.into(), kind, 1.0, false, String::new());
        let old = at("a", Report::Progress);
        assert!(old.replaced_by(&at("a", Report::Progress)));
        assert!(old.replaced_by(&at("a", Report::Stopped)));
        assert!(!old.replaced_by(&at("b", Report::Start)));
        assert!(!at("a", Report::Start).replaced_by(&old));
        assert!(!at("a", Report::Stopped).replaced_by(&at("a", Report::Start)));
    }

    #[test]
    fn a_place_stays_until_the_server_has_it() {
        let (unsent, a) = (Unsent::default(), account());
        let lost = Err(Failure {
            status: None,
            text: String::new(),
        });
        unsent.note(&a, "m1", Fact::Place(70.0), &lost);
        let place = |unsent: &Unsent| unsent.place(&a, "m1").map(|(place, _)| place);
        assert_eq!(place(&unsent), Some(70.0));
        let other = Account {
            user_id: "u2".into(),
            ..a.clone()
        };
        assert!(unsent.any(&a) && !unsent.any(&other));
        // Nothing listens there.
        assert!(!unsent.send("dev", &a) && unsent.any(&a));
        // A film that was watched to the end does not go on from there.
        unsent.note(&a, "m1", Fact::Watched, &lost);
        assert_eq!(unsent.place(&a, "m1"), None);
        unsent.note(&a, "m1", Fact::Place(3.0), &Ok(()));
        assert!(!unsent.any(&a));
    }

    #[test]
    fn a_place_outlives_the_app() {
        let dir = std::env::temp_dir().join(format!("tv-unsent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = account();
        let lost = Err(Failure {
            status: None,
            text: String::new(),
        });
        let first = Unsent::load(&dir);
        first.note(&a, "m1", Fact::Place(70.0), &lost);
        first.note(&a, "m2", Fact::Watched, &lost);
        let second = Unsent::load(&dir);
        assert_eq!(second.place(&a, "m1").map(|(place, _)| place), Some(70.0));
        assert_eq!(second.facts().known, first.facts().known);
        assert!(!is_newer(None, 1000) && !is_newer(Some(1010), 1000));
        assert!(is_newer(Some(5000), 1000));
        second.forget_all(&a);
        assert!(!Unsent::load(&dir).any(&a));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
