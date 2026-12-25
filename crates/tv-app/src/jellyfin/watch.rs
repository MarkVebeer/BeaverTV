//! Watching something: opens it in mpv, reports the position to the server,
//! and runs the "Next episode" card. At the credits the card counts down and
//! the next episode plays in the same window; after three episodes without a
//! button press it asks "Are you still watching?". The rules are in
//! `catfyn_core::upnext`, the card is drawn by `assets/catfyn-osd.lua`.
//! Intros and recaps that the server or the file has marked can be skipped
//! ([`crate::skip`]).
//! From Catfyn (MIT, see `crates/catfyn-core/LICENSE`).

use super::relay::Relay;
use super::reports::{self, Reporter, Unsent};
use super::server::{self, Stream, Wish};
use super::settings::{Settings, Subtitles, language, quality_words};
use super::stall::{self, Stall};
use crate::passthrough;
use crate::playback::{Exit, mpv_is_gone, wait_for};
use crate::skip::{Part, Skipper, Step};
use catfyn_core::jellyfin::{self as jf, Account, Item, Kind, Report};
use catfyn_core::quality::{Quality, Source, same_language};
use catfyn_core::upnext::{self, UpNext};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tv_player::{Client, EndReason, Event, Media, PlayOptions, Player, Subtitle};

/// How often the server hears the position.
const REPORT_EVERY: Duration = Duration::from_secs(10);
/// How often the card's countdown is looked at.
const TICK: Duration = Duration::from_millis(250);
/// The script's name inside mpv, from its file name.
const OSD: &str = "catfyn_osd";
/// More subtitle files than this do not fit the list.
const MAX_SUBS: usize = 12;
/// How often the player may crash in one visit.
const CRASHES: u32 = 3;
/// How long to wait for a server that went away in the middle.
const COMES_BACK: Duration = Duration::from_secs(60);
/// A video that breaks twice this close together does not get further.
const SAME_PLACE: f64 = 5.0;
const LOST: &str = "Lost the connection to the server. Your place is saved";

pub struct Watch {
    pub device: String,
    pub account: Account,
    pub item: Item,
    pub from_start: bool,
    /// Where to go on, when it is not the server's position.
    pub place: Option<f64>,
    /// Since when the server should have known that place (Unix seconds).
    pub kept_at: Option<i64>,
    /// How often mpv has gone away by itself in this visit.
    pub crashes: u32,
    /// Kept from episode to episode, and through a crash. Every visit starts
    /// with 1.
    pub speed: f64,
    pub settings: Settings,
    /// What the server converts for us now.
    pub converting: Converting,
    /// Called when a track or a quality is picked, to keep the choice.
    pub picked: Box<dyn Fn(Track) + Send>,
    /// Where pictures are kept.
    pub cache: PathBuf,
    /// What the server has not heard yet.
    pub unsent: Unsent,
    /// Where the connection was lost.
    pub broke: Option<Break>,
}

pub struct Break {
    place: f64,
    /// The server has to be back before the video can go on.
    wait: bool,
}

#[derive(Default)]
pub struct Converting {
    /// The server's name for it. Empty: the file plays as it is.
    session: String,
    /// The sound that was picked, and for which item. A converted video has
    /// only one, so another one is another conversion.
    sound: Option<(String, i64)>,
    /// It was paused when it was opened again.
    paused: bool,
    /// Where mpv gets a video that starts in the middle.
    relay: Option<Relay>,
}

/// What was picked in the player: a subtitle or audio track, or the quality.
#[derive(Debug, Clone, PartialEq)]
pub enum Track {
    Subtitles(Subtitles),
    Audio(String),
    Quality(Quality),
}

impl Track {
    pub fn keep(self, settings: &mut Settings) {
        match self {
            Self::Subtitles(s) => settings.subtitles = Some(s),
            Self::Audio(lang) => settings.audio = Some(lang),
            Self::Quality(quality) => settings.quality = quality,
        }
    }

    /// From the control bar: `sub|audio`, `yes|no`, language. A track
    /// without a language says nothing about the next video.
    fn picked(args: &[&str]) -> Option<Self> {
        Some(match args {
            ["sub", "no", ..] => Self::Subtitles(Subtitles::Off),
            ["sub", _, lang] => Self::Subtitles(Subtitles::On(language(lang)?)),
            ["audio", _, lang, ..] => Self::Audio(language(lang)?),
            _ => return None,
        })
    }
}

/// Why an episode is over.
enum After {
    Leave(Exit),
    /// mpv went away at this place.
    Crashed(f64),
    Play {
        item: Box<Item>,
        from_start: bool,
        streak: u32,
    },
}

impl Watch {
    /// Runs until the user leaves. `reported` is called once the server knows
    /// the last position, which can be a little after this returns.
    /// After [`Exit::Again`] it can be called again, with a new mpv.
    pub fn run(&mut self, player: &mut Player, reported: impl FnOnce() + Send + 'static) -> Exit {
        let (device, account) = (self.device.clone(), self.account.clone());
        let reports = Reporter::start(device, account, self.unsent.clone(), reported);
        let (device, account) = (self.device.clone(), self.account.clone());
        let prefs = match wait_for(player, move || server::play_prefs(&device, &account)) {
            Ok(Ok(prefs)) => prefs,
            // The next requests would only wait as long.
            Ok(Err(e)) => return Exit::Failed(e.text),
            Err(exit) => return exit,
        };
        if let Ok(client) = player.client() {
            // A graphics driver is what most likely ends mpv.
            let decoder = if self.crashes > 1 { "no" } else { "auto-safe" };
            let _ = client.set_property("hwdec", decoder);
            let _ = client.set_property("speed", self.speed);
        }
        let mut item = self.item.clone();
        let mut from_start = self.from_start;
        let mut streak = 0;
        loop {
            let after = self.episode(player, &reports, &prefs, &item, from_start, streak);
            if !matches!(after, After::Play { .. }) {
                let _ = player.stop();
                reports.converted(&std::mem::take(&mut self.converting.session));
            }
            match after {
                After::Leave(exit) => return exit,
                After::Crashed(place) => {
                    self.crashes += 1;
                    tv_platform::log!("mpv went away in {} at {place:.0} s", item.id);
                    if self.crashes >= CRASHES {
                        return Exit::Failed("The player closed by itself".into());
                    }
                    (self.item, self.place) = (item, Some(place));
                    return Exit::Again;
                }
                After::Play {
                    item: next,
                    from_start: f,
                    streak: s,
                } => (item, from_start, streak) = (*next, f, s),
            }
        }
    }

    fn episode(
        &mut self,
        player: &mut Player,
        reports: &Reporter,
        prefs: &jf::PlayPrefs,
        item: &Item,
        from_start: bool,
        streak: u32,
    ) -> After {
        // An episode before this one is still on screen while this loads, and
        // the server may still convert it.
        let before = std::mem::take(&mut self.converting.session);
        if self.place.is_none() && !from_start {
            let kept = self.unsent.place(&self.account, &item.id);
            (self.place, self.kept_at) = kept.unzip();
        }
        let back = self.wait_for_server(player);
        let opened = back.and_then(|()| self.open(player, prefs, item, from_start));
        reports.converted(&before);
        let stream = match opened {
            Ok(stream) => stream,
            Err(Exit::Again) => {
                let start = if from_start { 0.0 } else { item.position };
                return After::Crashed(self.place.unwrap_or(start));
            }
            Err(exit) => return After::Leave(exit),
        };
        let session = self.converting.session.clone();
        let item = &stream.item;
        let Ok(client) = player.client().cloned() else {
            return After::Leave(Exit::Failed("The player stopped".into()));
        };
        // Until mpv knows the position, it is where the video was opened. A
        // zero here would make the server forget where the user was.
        let opened_at = self
            .place
            .take()
            .unwrap_or(if from_start { 0.0 } else { item.position });
        let mut last = player.state().position.unwrap_or(opened_at);
        reports.send(item, Report::Start, last, false, &session);
        osd(&client, &["catfyn-episodes", "no", "no"]);
        self.tell_quality(&client, &stream);
        let _ = client.send(&["script-message".into(), "tv-hold".into(), "no".into()]);
        if std::mem::take(&mut self.converting.paused) {
            let _ = player.set_paused(true);
        }

        let mut plan = Plan::look_up(self, item);
        let mut card: Option<UpNext> = None;
        let mut skipper = Skipper::default();
        let mut credits_offered = false;
        let mut codecs = passthrough::codecs(self.speed);
        let mut sound_logged = codecs.is_empty();
        let mut stall = Stall::default();
        // The countdown's clock, which stands still in a pause.
        let (mut clock, mut looked) = (Duration::ZERO, Instant::now());
        let mut last_report = Instant::now();
        let leave = |last: f64, exit: Exit| {
            reports.send(item, Report::Stopped, last, false, &session);
            After::Leave(exit)
        };
        loop {
            let mut moves = Vec::new();
            let mut skip_now = false;
            let mut lost = false;
            let mut happened = player.wait_event(TICK);
            while let Some(event) = happened {
                match event {
                    Event::Back => return leave(last, Exit::Back),
                    Event::Home => return leave(last, Exit::Home),
                    Event::Exited => {
                        reports.send(item, Report::Stopped, last, false, &session);
                        return After::Crashed(last);
                    }
                    Event::Ended {
                        reason, position, ..
                    } => {
                        last = position.unwrap_or(last);
                        match reason {
                            EndReason::Failed(_) if self.new_place(last) => lost = true,
                            EndReason::Failed(_) => {
                                return leave(last, Exit::Failed(self.lost_text().into()));
                            }
                            _ => return leave(last, Exit::Back),
                        }
                    }
                    Event::Message(args) => {
                        let args: Vec<&str> = args.iter().map(String::as_str).collect();
                        if let ["catfyn-track", rest @ ..] = args.as_slice()
                            && let Some(track) = Track::picked(rest)
                        {
                            track.clone().keep(&mut self.settings);
                            (self.picked)(track);
                        }
                        if self.other_video(&args, &stream) {
                            // The server is free for the new video.
                            self.hold(&client, player, last);
                            reports.converted(&session);
                            return After::Play {
                                item: item.clone().into(),
                                from_start: false,
                                streak,
                            };
                        }
                        if let ["catfyn-subtitle-size", size] = args[..] {
                            crate::subtitles::keep(size);
                        }
                        if let ["catfyn-upscaling", mode] = args[..] {
                            crate::upscaling::pick(&client, mode);
                        }
                        if args.first() == Some(&"catfyn-skip-now") {
                            skip_now = true;
                        }
                        let jump = match args[..] {
                            ["catfyn-episode", "prev"] => plan.previous.clone().map(|p| (p, true)),
                            ["catfyn-episode", "next"] => plan.next.clone().map(|n| (n, false)),
                            _ => None,
                        };
                        if let Some((item_to_play, from_start)) = jump {
                            reports.send(item, Report::Stopped, last, false, &session);
                            osd(&client, &["catfyn-card", "hide"]);
                            return After::Play {
                                item: item_to_play.into(),
                                from_start,
                                streak: 0,
                            };
                        }
                        if let (Some(card), Some(event)) = (&mut card, card_event(&args)) {
                            moves.extend(card.handle(event));
                        }
                    }
                    Event::Loaded { .. } | Event::Paused(_) => {}
                }
                happened = player.poll_event();
            }

            let state = player.state();
            last = state.position.unwrap_or(last);
            let on = |name| client.get_property(name).ok().and_then(|v| v.as_bool()) == Some(true);
            let ended = on("eof-reached");
            let waiting = !ended && !state.paused && on("paused-for-cache");
            let stalled = stall.look(waiting, Instant::now(), || {
                let (device, account) = (self.device.clone(), self.account.clone());
                background(move || server::signed_in(&device, &account).is_ok())
            });
            if stalled && !self.new_place(last) {
                return leave(last, Exit::Failed(self.lost_text().into()));
            }
            lost |= stalled;
            lost |= ended && stall::cut_off(last, state.duration) && self.new_place(last);
            if lost {
                tv_platform::log!("lost the connection in {} at {last:.0} s", item.id);
                reports.send(item, Report::Stopped, last, state.paused, &session);
                self.hold(&client, player, last);
                osd(
                    &client,
                    &["catfyn-toast", "Lost the connection. Trying again…"],
                );
                self.broke = Some(Break {
                    place: last,
                    wait: true,
                });
                reports.converted(&session);
                return After::Play {
                    item: item.clone().into(),
                    from_start: false,
                    streak,
                };
            }
            if let Ok(speed) = client.get_property("speed") {
                self.speed = speed.as_f64().unwrap_or(self.speed);
            }
            let wanted = passthrough::codecs(self.speed);
            if wanted != codecs {
                codecs = wanted;
                let option = format!("file-local-options/{}", passthrough::OPTION);
                let _ = client.set_property(&option, codecs);
            }
            sound_logged = sound_logged || passthrough::log(&client);
            if last_report.elapsed() >= REPORT_EVERY {
                reports.send(item, Report::Progress, last, state.paused, &session);
                last_report = Instant::now();
            }
            if plan.marked()
                && let Some(mode) = self.settings.skip
            {
                let mut parts = plan.parts();
                if item.kind() == Kind::Episode && !parts.iter().any(|p| p.name == "Intro") {
                    parts.extend(from_chapters(&client));
                }
                skipper = Skipper::new(mode, parts);
            }
            // The card for the next episode takes care of the credits.
            let has_card = self.settings.autoplay && (plan.lookup.is_some() || plan.next.is_some());
            if !credits_offered
                && !has_card
                && self.settings.skip.is_some()
                && let Some(credits) = plan.credits()
            {
                credits_offered = true;
                skipper.add(credits);
            }
            let step = if skip_now {
                skipper.accept(state.duration)
            } else if client
                .get_property("seeking")
                .is_ok_and(|v| v.as_bool() == Some(false))
            {
                skipper.look(last, state.duration)
            } else {
                None
            };
            match step {
                Some(Step::Jump { to, name }) => {
                    let _ = player.seek_to(to);
                    osd(&client, &["catfyn-skip", "hide"]);
                    osd(&client, &["catfyn-toast", &format!("Skipped: {name}")]);
                }
                Some(Step::Offer(label)) => osd(&client, &["catfyn-skip", "offer", &label]),
                Some(Step::Withdraw) => osd(&client, &["catfyn-skip", "hide"]),
                None => {}
            }
            if plan.arrived(self, &client) {
                let yes_no = |e: &Option<Item>| if e.is_some() { "yes" } else { "no" };
                osd(
                    &client,
                    &[
                        "catfyn-episodes",
                        yes_no(&plan.previous),
                        yes_no(&plan.next),
                    ],
                );
            }
            if card.is_none()
                && self.settings.autoplay
                && plan.next.is_some()
                && let Some(segments) = &plan.segments
                && let Some(runtime) = state.duration.filter(|d| *d > 0.0).or(item.runtime)
            {
                let credits = upnext::credits_start(segments.as_deref(), Some(runtime));
                card = Some(UpNext::new(credits, self.settings.countdown, streak));
            }
            if !state.paused || ended {
                clock += looked.elapsed();
            }
            looked = Instant::now();
            if let Some(card) = &mut card {
                let now = clock.as_secs_f64();
                moves.extend(card.handle(upnext::Event::Tick { pos: last, now }));
            }
            if ended {
                match &mut card {
                    Some(card) => moves.extend(card.handle(upnext::Event::Ended)),
                    None => return leave(last, Exit::Back),
                }
            }

            for step in moves {
                let label = plan
                    .next
                    .as_ref()
                    .map(upnext::card_label)
                    .unwrap_or_default();
                match step {
                    upnext::Action::ShowCard { left } => {
                        let left = left.to_string();
                        let mut args = vec!["catfyn-card", "next", &label, &left];
                        let thumb = plan.thumbnail();
                        args.extend(thumb.iter().map(String::as_str));
                        osd(&client, &args);
                    }
                    upnext::Action::AskStillWatching => {
                        let mut args = vec!["catfyn-card", "still", &label];
                        let thumb = plan.thumbnail();
                        args.extend(thumb.iter().map(String::as_str));
                        osd(&client, &args);
                    }
                    upnext::Action::Count { left } => {
                        osd(&client, &["catfyn-card", "count", &left.to_string()]);
                    }
                    upnext::Action::Hide => osd(&client, &["catfyn-card", "hide"]),
                    upnext::Action::Quit => return leave(last, Exit::Back),
                    upnext::Action::PlayNext { .. } => {
                        let Some(next) = plan.next.clone() else {
                            continue;
                        };
                        // Watched, as at any end.
                        reports.send(item, Report::Stopped, last, false, &session);
                        reports.watched(item);
                        osd(&client, &["catfyn-card", "hide"]);
                        return After::Play {
                            item: next.into(),
                            from_start: false,
                            streak: card.as_ref().map_or(0, |c| c.streak),
                        };
                    }
                }
            }
        }
    }

    /// Keep the last picture until the video is open again at `place`.
    fn hold(&mut self, client: &Client, player: &Player, place: f64) {
        self.place = Some(place);
        self.converting.paused = player.state().paused;
        let _ = client.send(&["script-message".into(), "tv-hold".into(), "yes".into()]);
        let _ = player.set_paused(true);
        osd(client, &["catfyn-loading", "yes"]);
    }

    /// The connection was not lost here before.
    fn new_place(&self, place: f64) -> bool {
        let same = |b: &Break| (b.place - place).abs() < SAME_PLACE;
        !self.broke.as_ref().is_some_and(same)
    }

    fn lost_text(&self) -> &'static str {
        if self.account.incognito {
            "Lost the connection to the server"
        } else {
            LOST
        }
    }

    /// After the connection was lost: returns when the server answers again.
    fn wait_for_server(&mut self, player: &Player) -> Result<(), Exit> {
        if !self
            .broke
            .as_mut()
            .is_some_and(|b| std::mem::take(&mut b.wait))
        {
            return Ok(());
        }
        let (device, account) = (self.device.clone(), self.account.clone());
        let answer = wait_for(player, move || {
            let since = Instant::now();
            loop {
                match server::signed_in(&device, &account) {
                    Err(e) if e.status != Some(401) && since.elapsed() < COMES_BACK => {}
                    answer => return answer,
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })?;
        answer.map_err(|e| {
            Exit::Failed(match e.status {
                Some(401) => e.text,
                _ => self.lost_text().into(),
            })
        })
    }

    /// The viewer picked a quality or a sound that this stream does not have,
    /// so the video has to be opened again. The choice is kept in any case.
    fn other_video(&mut self, args: &[&str], stream: &Stream) -> bool {
        let converted = stream.conversion.as_ref();
        match args {
            ["catfyn-quality", height, mbps] => {
                let quality = Quality::parse(height, mbps);
                if quality == self.settings.quality {
                    return false;
                }
                self.settings.quality = quality;
                (self.picked)(Track::Quality(quality));
                let fits = stream.source.as_ref().is_none_or(|s| quality.fits(s));
                converted.is_some() || !fits
            }
            ["catfyn-track", "audio", _, _, index] => {
                let Some(now) = converted else { return false };
                let Ok(index) = index.parse() else {
                    return false;
                };
                self.converting.sound = Some((stream.item.id.clone(), index));
                now.sound != Some(index)
            }
            _ => false,
        }
    }

    /// Tell the control bar what is picked, and which sounds a converted
    /// video could have.
    fn tell_quality(&self, client: &Client, stream: &Stream) {
        let [height, mbps] = quality_words(self.settings.quality);
        osd(client, &["catfyn-quality", &height, &mbps]);
        let mut args = vec!["catfyn-sounds".to_string()];
        if let (Some(now), Some(source)) = (&stream.conversion, &stream.source) {
            for s in &source.sounds {
                let on = if now.sound == Some(s.index) {
                    "yes"
                } else {
                    "no"
                };
                let texts = [&s.index.to_string(), &s.title, &s.language, on];
                args.extend(texts.map(String::from));
            }
        }
        osd(client, &args.iter().map(String::as_str).collect::<Vec<_>>());
        if stream.refused {
            let text = "The server cannot change the quality. This is the original";
            osd(client, &["catfyn-toast", text]);
        }
    }

    /// Look the item up and open it. Returns once it plays. When the server
    /// fails to convert it, the file itself is played.
    fn open(
        &mut self,
        player: &mut Player,
        prefs: &jf::PlayPrefs,
        item: &Item,
        from_start: bool,
    ) -> Result<Stream, Exit> {
        let picked = self.converting.sound.as_ref();
        let mut wish = Wish {
            quality: self.settings.quality,
            language: self.settings.audio.clone(),
            sound: picked.filter(|(id, _)| *id == item.id).map(|(_, i)| *i),
            amplifier: !passthrough::codecs(self.speed).is_empty(),
        };
        loop {
            let (device, account) = (self.device.clone(), self.account.clone());
            let (wanted, how) = (item.clone(), wish.clone());
            let mut stream = wait_for(player, move || {
                server::stream(&device, &account, &wanted, &how)
            })?;
            if let Some(at) = self.kept_at.take()
                && reports::is_newer(stream.item.last_played, at)
            {
                // Another device went on with it since.
                self.place = None;
            }
            stream.refused |= wish.quality != self.settings.quality;
            let session = stream.conversion.as_ref().map(|c| c.session.clone());
            self.converting.session = session.unwrap_or_default();
            let opened = match self.relay(player, &mut stream, from_start) {
                Ok(()) => self.load(player, prefs, &mut stream, from_start),
                Err(exit) => Err(exit),
            };
            match opened {
                Err(Exit::Failed(why)) if stream.conversion.is_some() => {
                    tv_platform::log!("the converted video did not open: {why}");
                    let name = std::mem::take(&mut self.converting.session);
                    let (device, account) = (self.device.clone(), self.account.clone());
                    background(move || server::stop_converting(&device, &account, &name));
                    wish.quality = Quality::default();
                }
                result => return result.map(|()| stream),
            }
        }
    }

    /// A converted video that starts in the middle goes through a [`Relay`].
    /// Returns when the server has the first piece.
    fn relay(
        &mut self,
        player: &Player,
        stream: &mut Stream,
        from_start: bool,
    ) -> Result<(), Exit> {
        if stream.conversion.is_none() {
            return Ok(());
        }
        let (device, account) = (self.device.clone(), self.account.clone());
        let session = self.converting.session.clone();
        let (url, start) = (stream.url.clone(), self.start(stream, from_start));
        let left = Arc::new(AtomicBool::new(false));
        let gone = left.clone();
        let relay = wait_for(player, move || {
            let headers = jf::headers(&device, Some(&account.token));
            let relay = Relay::start(&url, &headers, start);
            if gone.load(Ordering::SeqCst) {
                // This started the conversion after it was ended.
                server::stop_converting(&device, &account, &session);
            }
            relay
        })
        .inspect_err(|_| left.store(true, Ordering::SeqCst))?;
        self.converting.relay = relay.map_err(Exit::Failed)?;
        if let Some(relay) = &self.converting.relay {
            stream.url.clone_from(&relay.url);
        }
        Ok(())
    }

    fn start(&self, stream: &Stream, from_start: bool) -> f64 {
        self.place.unwrap_or(if from_start {
            0.0
        } else {
            stream.item.position
        })
    }

    fn load(
        &mut self,
        player: &mut Player,
        prefs: &jf::PlayPrefs,
        stream: &mut Stream,
        from_start: bool,
    ) -> Result<(), Exit> {
        let source = stream.source.as_ref();
        let mut prefs = prefs.clone();
        remembered(&mut prefs, &self.settings, source);
        // A converted video has its subtitles beside it.
        let inside = source.filter(|_| stream.conversion.is_none());
        let subs = subtitles(&stream.subs, self.settings.subtitles.as_ref(), inside);
        let start = self.start(stream, from_start);
        let mut mpv_options = options(&self.device, &self.account.token, &prefs);
        let codecs = passthrough::codecs(self.speed);
        mpv_options.push((passthrough::OPTION.into(), codecs.into()));
        let options = PlayOptions {
            start: if start > 1.0 { start } else { 0.0 },
            title: Some(title(&stream.item)),
            options: mpv_options,
            subtitles: subs,
        };
        let id = player
            .play(Media::Url(&stream.url), &options)
            .map_err(|e| {
                if mpv_is_gone(&e) {
                    Exit::Again
                } else {
                    Exit::Failed("The player could not open this".into())
                }
            })?;
        loop {
            match player.wait_event(Duration::from_secs(1)) {
                Some(Event::Loaded { id: loaded }) if loaded == id => {
                    crate::playback::opened(player);
                    return Ok(());
                }
                Some(Event::Ended { id: ended, .. }) if ended == id => {
                    let why = stream.trouble.take();
                    return Err(Exit::Failed(
                        why.unwrap_or_else(|| "The server could not play this".into()),
                    ));
                }
                Some(Event::Exited) => return Err(Exit::Again),
                Some(Event::Back) => return Err(Exit::Back),
                Some(Event::Home) => return Err(Exit::Home),
                _ => {}
            }
        }
    }
}

/// mpv options for one video. The token travels over the pipe to mpv, never
/// on a command line.
fn options(device: &str, token: &str, prefs: &jf::PlayPrefs) -> Vec<(String, String)> {
    let mut v = vec![
        (
            "http-header-fields-append".to_string(),
            format!("Authorization: {}", jf::auth_value(device, Some(token))),
        ),
        // The last picture stays at the end. It may be no end at all, and the
        // card for the next episode can still show.
        ("keep-open".into(), "yes".into()),
        ("keep-open-pause".into(), "no".into()),
    ];
    // Which subtitles inside the video start on follows the user's setting
    // on the server.
    v.extend(jf::sub_args(prefs).iter().filter_map(|arg| {
        let (name, value) = arg.strip_prefix("--")?.split_once('=')?;
        Some((name.to_string(), value.to_string()))
    }));
    v
}

/// A subtitle file on the server. It starts on when the server chose it for
/// this user.
fn subtitle(sub: &jf::ExternalSub) -> Subtitle {
    Subtitle {
        url: sub.url.clone(),
        title: sub.title.clone(),
        lang: sub.language.clone(),
        select: sub.chosen,
    }
}

/// The files for the player. The language picked last counts more than what
/// the server chose, unless there are none in it, here or `inside` the video.
fn subtitles(
    files: &[jf::ExternalSub],
    picked: Option<&Subtitles>,
    inside: Option<&Source>,
) -> Vec<Subtitle> {
    let chosen = || files.iter().position(|s| s.chosen);
    let wanted = match picked {
        None => chosen(),
        Some(Subtitles::Off) => None,
        Some(Subtitles::On(lang)) => files
            .iter()
            .position(|s| same_language(&s.language, lang))
            .or_else(|| match inside {
                Some(video) if video.has_subtitles_in(lang) => None,
                _ => chosen(),
            }),
    };
    let mut list: Vec<Subtitle> = files.iter().map(subtitle).collect();
    for (i, s) in list.iter_mut().enumerate() {
        s.select = Some(i) == wanted;
    }
    // The wanted one is on the list, however many there are.
    if let Some(i) = wanted.filter(|i| *i >= MAX_SUBS) {
        list.swap(i, MAX_SUBS - 1);
    }
    list.truncate(MAX_SUBS);
    list
}

/// The languages picked last go before the user's settings on the server,
/// which hold where the video has no such track. Without a `source` nobody
/// knows which it has.
fn remembered(prefs: &mut jf::PlayPrefs, settings: &Settings, source: Option<&Source>) {
    match &settings.subtitles {
        Some(Subtitles::Off) => prefs.sub_mode = jf::SubMode::None,
        Some(Subtitles::On(lang)) if source.is_none_or(|s| s.has_subtitles_in(lang)) => {
            prefs.sub_mode = jf::SubMode::Always;
            prefs.sub_lang.clone_from(lang);
        }
        _ => {}
    }
    if let Some(lang) = &settings.audio
        && source.is_none_or(|s| s.sound_in(lang).is_some())
    {
        prefs.audio_lang.clone_from(lang);
    }
}

/// Intros by the names of the chapters, for a server that marks none.
fn from_chapters(client: &Client) -> Vec<Part> {
    let list = client.get_property("chapter-list").ok();
    let chapters: Vec<(String, f64)> = list
        .as_ref()
        .and_then(|l| l.as_arr())
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            let title = c.get("title").and_then(|t| t.as_str()).unwrap_or("");
            Some((title.trim().to_lowercase(), c.get("time")?.as_f64()?))
        })
        .collect();
    named_chapters(&chapters)
}

fn named_chapters(chapters: &[(String, f64)]) -> Vec<Part> {
    // Longer than this, the name means something else.
    const LONGEST: f64 = 240.0;
    chapters
        .windows(2)
        .filter_map(|pair| {
            let name = match pair[0].0.as_str() {
                "intro" | "opening" | "op" | "opening credits" | "opening titles" => "Intro",
                "recap" | "previously" | "previously on" => "Recap",
                _ => return None,
            };
            let (start, end) = (pair[0].1, pair[1].1);
            (end - start < LONGEST).then(|| Part {
                start,
                end,
                name: name.into(),
                ask: false,
            })
        })
        .collect()
}

/// "Series · S1 · E3 · Episode name", or the movie's name.
fn title(item: &Item) -> String {
    match item.episode_label() {
        Some(l) if !item.series_name.is_empty() => {
            format!("{} · {l} · {}", item.series_name, item.name)
        }
        _ => item.name.clone(),
    }
}

/// Tell the control bar something.
fn osd(client: &Client, args: &[&str]) {
    let mut command = vec!["script-message-to".into(), OSD.into()];
    command.extend(args.iter().map(|a| (*a).into()));
    let _ = client.send(&command);
}

/// What the control bar says about the card.
fn card_event(args: &[&str]) -> Option<upnext::Event> {
    Some(match args {
        ["catfyn-input", ..] => upnext::Event::Input,
        ["catfyn-card-result", "play", ..] => upnext::Event::PlayNow,
        ["catfyn-card-result", "cancel", ..] => upnext::Event::Cancel,
        ["catfyn-card-result", "continue", ..] => upnext::Event::Continue,
        ["catfyn-card-result", "stop", ..] => upnext::Event::Stop,
        _ => return None,
    })
}

// ------------------------------------------------------- what comes after

/// What the server says about the episodes around this one. It arrives while
/// the video already plays.
struct Plan {
    previous: Option<Item>,
    next: Option<Item>,
    /// `None` until the server answered.
    segments: Option<Option<String>>,
    marks: Option<Receiver<Option<String>>>,
    lookup: Option<Receiver<Neighbours>>,
    picture: Option<Receiver<Option<Thumbnail>>>,
    thumbnail: Option<Thumbnail>,
}

struct Neighbours {
    previous: Option<Item>,
    next: Option<Item>,
}

/// Raw BGRA pixels in a file, for mpv's `overlay-add`.
struct Thumbnail {
    path: String,
    width: u32,
    height: u32,
}

impl Plan {
    fn look_up(watch: &Watch, item: &Item) -> Self {
        let mut plan = Self {
            previous: None,
            next: None,
            segments: None,
            marks: None,
            lookup: None,
            picture: None,
            thumbnail: None,
        };
        let (device, account, id) = (watch.device.clone(), watch.account.clone(), item.id.clone());
        plan.marks = Some(background(move || server::segments(&device, &account, &id)));
        if item.kind() != Kind::Episode || item.series_id.is_empty() {
            return plan;
        }
        let (device, account, item) = (watch.device.clone(), watch.account.clone(), item.clone());
        plan.lookup = Some(background(move || {
            // The order of the series, not the server's "Next up", which can
            // jump back to an older unwatched one.
            let list =
                server::series_episodes(&device, &account, &item.series_id).unwrap_or_default();
            Neighbours {
                previous: upnext::prev_in_order(&list, &item.id),
                next: upnext::next_in_order(&list, &item.id),
            }
        }));
        plan
    }

    /// True once, when the server's markers are in.
    fn marked(&mut self) -> bool {
        let Some(found) = self.marks.as_ref().and_then(|m| m.try_recv().ok()) else {
            return false;
        };
        self.marks = None;
        self.segments = Some(found);
        true
    }

    fn segments(&self) -> Vec<jf::MediaSegment> {
        let body = self.segments.as_ref().and_then(|s| s.as_deref());
        body.map(jf::parse_media_segments).unwrap_or_default()
    }

    /// What can be skipped, without the credits.
    fn parts(&self) -> Vec<Part> {
        let part = |s: jf::MediaSegment| {
            let name = match s.kind.as_str() {
                "Intro" => "Intro",
                "Recap" => "Recap",
                "Commercial" => "Ad break",
                _ => return None,
            };
            Some(Part {
                start: s.start,
                end: s.end,
                name: name.into(),
                ask: false,
            })
        };
        self.segments().into_iter().filter_map(part).collect()
    }

    /// The end credits. There can be a scene after them, so they are never
    /// skipped without asking.
    fn credits(&self) -> Option<Part> {
        let outro = self.segments().into_iter().find(|s| s.kind == "Outro")?;
        Some(Part {
            start: outro.start,
            end: outro.end,
            name: "Credits".into(),
            ask: true,
        })
    }

    /// True once, when the answer is in.
    fn arrived(&mut self, watch: &Watch, client: &Client) -> bool {
        let Some(found) = self.lookup.as_ref().and_then(|l| l.try_recv().ok()) else {
            return false;
        };
        self.lookup = None;
        self.previous = found.previous;
        self.next = found.next;
        if let Some(next) = self.next.clone() {
            let width = client
                .get_property("osd-width")
                .ok()
                .and_then(|w| w.as_f64())
                .filter(|w| *w > 0.0)
                .unwrap_or(1920.0);
            let cache = watch.cache.clone();
            self.picture = Some(background(move || thumbnail(&cache, &next, width)));
        }
        true
    }

    /// The picture's arguments for the card, if it is ready.
    fn thumbnail(&mut self) -> Vec<String> {
        if let Some(ready) = self.picture.as_ref().and_then(|p| p.try_recv().ok()) {
            self.thumbnail = ready;
        }
        self.thumbnail.as_ref().map_or_else(Vec::new, |t| {
            vec![t.path.clone(), t.width.to_string(), t.height.to_string()]
        })
    }
}

fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (send, result) = channel();
    std::thread::spawn(move || {
        let _ = send.send(work());
    });
    result
}

/// The next episode's picture at the player's real resolution. The card is
/// laid out on a 1920x1080 canvas.
fn thumbnail(cache: &Path, next: &Item, osd_width: f64) -> Option<Thumbnail> {
    let scale = (osd_width / 1920.0).clamp(0.5, 4.0);
    let (width, height) = ((256.0 * scale) as u32, (144.0 * scale) as u32);
    let server::Picture::Here(file) = server::fetch_image(cache, &jf::still_url(next)) else {
        return None;
    };
    let mut pixels = tv_ui::images::decode(&file)?
        .resize_to_fill(width, height, image::imageops::FilterType::Triangle)
        .to_rgba8()
        .into_raw();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let path = cache.join("next-episode.bgra");
    std::fs::write(&path, pixels).ok()?;
    Some(Thumbnail {
        path: path.to_string_lossy().into_owned(),
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_hold_the_sign_in_and_languages() {
        let prefs = jf::PlayPrefs {
            sub_mode: jf::SubMode::Always,
            sub_lang: "hun".into(),
            audio_lang: "eng".into(),
        };
        let v = options("dev", "secret", &prefs);
        let get = |name: &str| {
            v.iter()
                .find(|(n, _)| n == name)
                .map(|(_, value)| value.as_str())
        };
        assert!(
            get("http-header-fields-append")
                .unwrap()
                .ends_with("Token=\"secret\"")
        );
        assert_eq!((get("slang"), get("alang")), (Some("hun"), Some("eng")));
    }

    #[test]
    fn picked_tracks_go_before_the_servers_choice() {
        let mut settings = Settings::default();
        let mut prefs = jf::PlayPrefs {
            audio_lang: "eng".into(),
            ..jf::PlayPrefs::default()
        };
        remembered(&mut prefs, &settings, None);
        assert_eq!(prefs.audio_lang, "eng");
        for args in [["sub", "yes", "hun"], ["audio", "yes", "jpn"]] {
            Track::picked(&args).unwrap().keep(&mut settings);
        }
        // A video without them plays as the server says.
        let server_says = prefs.clone();
        remembered(&mut prefs, &settings, Some(&Source::default()));
        assert_eq!(prefs, server_says);
        remembered(&mut prefs, &settings, None);
        assert_eq!((&*prefs.sub_lang, &*prefs.audio_lang), ("hun", "jpn"));
        assert_eq!(prefs.sub_mode, jf::SubMode::Always);
        assert_eq!(Track::picked(&["sub", "yes", ""]), None);

        let file = |language: &str, chosen| jf::ExternalSub {
            language: language.into(),
            chosen,
            ..jf::ExternalSub::default()
        };
        let files = [file("eng", true), file("hu", false)];
        let on = |picked: Option<&Subtitles>| {
            let list = subtitles(&files, picked, None);
            list.iter().position(|s| s.select)
        };
        let german = Subtitles::On("deu".into());
        assert_eq!(on(Some(&german)), Some(0));
        let inside = Source {
            subtitles: vec!["ger".into()],
            ..Source::default()
        };
        let list = subtitles(&files, Some(&german), Some(&inside));
        assert!(list.iter().all(|s| !s.select));
        let many = vec![file("eng", false); 30];
        let many = [many, vec![file("hun", false)]].concat();
        let list = subtitles(&many, settings.subtitles.as_ref(), None);
        assert_eq!(
            (list.len(), list.iter().position(|s| s.select)),
            (12, Some(11))
        );
        assert_eq!(on(None), Some(0));
        assert_eq!(on(settings.subtitles.as_ref()), Some(1));
        assert_eq!(on(Some(&Subtitles::Off)), None);
    }

    #[test]
    fn chapters_can_name_an_intro() {
        let chapters = [
            ("cold open", 0.0),
            ("op", 60.0),
            ("part a", 150.0),
            ("intro", 900.0),
        ];
        let chapters = chapters.map(|(name, at)| (name.to_string(), at));
        let found = named_chapters(&chapters);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].start, found[0].end), (60.0, 150.0));
    }

    #[test]
    fn card_buttons_are_understood() {
        assert_eq!(
            card_event(&["catfyn-card-result", "play"]),
            Some(upnext::Event::PlayNow)
        );
        assert_eq!(card_event(&["catfyn-input"]), Some(upnext::Event::Input));
        assert_eq!(card_event(&["something-else"]), None);
    }
}

#[cfg(test)]
#[path = "demo_test.rs"]
mod demo_test;
