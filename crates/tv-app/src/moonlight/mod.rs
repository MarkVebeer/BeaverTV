//! The Moonlight part: pair with PCs, see their games as tiles, watch a game
//! and close it. Moonlight is a separate program; everything it needs from the
//! user is on the screens here.
//!
//! - [`state`] decides what the buttons do and which screen shows.
//! - [`hosts`] knows the PCs and their games.
//! - [`tasks`] pairs, and closes games.
//! - [`stream`] runs a game and ends it with Home.
//! - [`settings`] are the picture settings.
//! - [`view`] draws.
//!
//! This file connects them: it carries out what the screens ask for
//! ([`Effect`]) and hands the answers back ([`Msg`]).

mod hosts;
mod settings;
mod state;
mod stream;
#[cfg(test)]
mod stream_test;
mod tasks;
mod view;

use crate::playback::Exit;
use crate::section::{Flow, Section};
use eframe::egui;
use hosts::{Fetched, Game, Info};
use settings::Settings;
use state::{Effect, Screen, State, Status};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use stream::Stream;
use tv_input::{Action, osk::Osk};
use tv_platform::windows;
use tv_ui::canvas::Canvas;
use tv_ui::images::Images;
use tv_ui::jobs::Jobs;
use tv_ui::widgets;

const TOAST: Duration = Duration::from_secs(4);
/// How often to ask the PCs what runs on them.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How often to ask for new games.
const FETCH_EVERY: Duration = Duration::from_secs(60);

/// Answers from background threads.
enum Msg {
    Look(String, Option<Info>),
    Games(String, Fetched),
    Found(String, Option<Info>),
    /// With the number of the pairing: the user may have started another.
    Paired(u32, Result<(), String>),
    Closed {
        uuid: String,
        ok: bool,
        then: Option<Game>,
    },
    /// A sentence for the user.
    Say(String),
}

pub struct Moonlight {
    state: State,
    /// The app's window, to bring back to the front.
    window: isize,
    program: Option<PathBuf>,
    jobs: Jobs<Msg>,
    images: Images,
    /// Stays until Moonlight is gone, also after Home.
    stream: Option<Stream>,
    /// Home has already closed this section for the running stream.
    left: bool,
    /// The game on screen, and the PC it runs on.
    title: String,
    pc: String,
    /// The number of the last pairing, and how to end it.
    pairing: (u32, Arc<AtomicBool>),
    looked: Instant,
    fetched: Instant,
    /// The PCs that are being asked, about themselves and for their games. A
    /// slow one is not asked again before its answer.
    looking: HashSet<String>,
    fetching: HashSet<String>,
    /// The last frame that showed this section.
    drawn: Option<u64>,
    toast: Option<(String, Instant)>,
}

impl Moonlight {
    pub fn new(ctx: &egui::Context, window: isize) -> Self {
        Self {
            state: State::new(Settings::load()),
            window,
            program: None,
            jobs: Jobs::new(ctx),
            images: Images::new(),
            stream: None,
            left: false,
            title: String::new(),
            pc: String::new(),
            pairing: (0, Arc::default()),
            looked: Instant::now(),
            fetched: Instant::now(),
            looking: HashSet::new(),
            fetching: HashSet::new(),
            drawn: None,
            toast: None,
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now() + TOAST));
    }

    /// Do what the screens ask for. True when they want to leave the section.
    fn carry_out(&mut self, ctx: &egui::Context, effects: Vec<Effect>) -> bool {
        let mut leave = false;
        for effect in effects {
            match effect {
                Effect::Leave => leave = true,
                Effect::Say(text) => self.say(text),
                Effect::Refresh => self.refresh(),
                Effect::Find(address) => self.jobs.spawn(move || {
                    let info = hosts::look(&[hosts::with_port(&address)]);
                    Msg::Found(address, info)
                }),
                Effect::Pair => self.pair(),
                Effect::StopPairing => self.pairing.1.store(true, Ordering::SeqCst),
                Effect::Play { uuid, game } => self.play(ctx, &uuid, &game),
                Effect::CloseGame { uuid, then } => self.close_game(uuid, then),
                Effect::SaveSettings => {
                    if let Err(e) = self.state.settings.save() {
                        self.say(format!("Could not save the settings ({e})"));
                    }
                }
            }
        }
        leave
    }

    /// Read what Moonlight has stored, then ask every PC for everything.
    fn refresh(&mut self) {
        self.program = hosts::program();
        self.state.installed = self.program.is_some();
        self.state.network = hosts::network().unwrap_or_default();
        self.state.set_hosts(match self.program {
            Some(_) => hosts::known(),
            None => Vec::new(),
        });
        for host in &self.state.hosts {
            if let Some(live) = self.state.live.get_mut(&host.uuid) {
                live.status = Status::Asking;
            }
        }
        self.fetched = Instant::now();
        self.look();
    }

    fn look(&mut self) {
        self.looked = Instant::now();
        for host in &self.state.hosts {
            if !self.looking.insert(host.uuid.clone()) {
                continue;
            }
            let (uuid, addresses) = (host.uuid.clone(), host.addresses.clone());
            self.jobs.spawn(move || {
                // Another PC may have the address now.
                let info = hosts::look(&addresses).filter(|i| i.uuid == uuid);
                Msg::Look(uuid, info)
            });
        }
    }

    fn fetch(&mut self, uuid: String) {
        if let Some(program) = self.program.clone()
            && self.fetching.insert(uuid.clone())
        {
            self.jobs.spawn(move || {
                let games = hosts::fetch(&program, &uuid);
                Msg::Games(uuid, games)
            });
        }
    }

    /// Keep the tiles fresh while they are on screen.
    fn keep_fresh(&mut self, ctx: &egui::Context) {
        if self.looked.elapsed() < LOOK_EVERY {
            return ctx.request_repaint_after(LOOK_EVERY - self.looked.elapsed());
        }
        self.look();
        if self.fetched.elapsed() > FETCH_EVERY {
            self.fetched = Instant::now();
            let online = |uuid: &String| self.state.live(uuid).status == Status::Online;
            let hosts = self.state.hosts.iter().map(|h| h.uuid.clone());
            let hosts: Vec<_> = hosts.filter(online).collect();
            hosts.into_iter().for_each(|uuid| self.fetch(uuid));
        }
        ctx.request_repaint_after(LOOK_EVERY);
    }

    fn pair(&mut self) {
        self.pairing.1.store(true, Ordering::SeqCst);
        let number = self.pairing.0 + 1;
        let stop = Arc::new(AtomicBool::new(false));
        self.pairing = (number, stop.clone());
        let (Some(program), Screen::Pair(pairing)) = (self.program.clone(), &mut self.state.screen)
        else {
            return;
        };
        pairing.pin = tasks::pin();
        let (pc, pin, window) = (pairing.pc.clone(), pairing.pin.clone(), self.window);
        self.jobs.spawn(move || {
            let result = tasks::pair(&program, window, &pc, &pin, &stop);
            // Stopped: its number is not wanted any more either.
            Msg::Paired(number, result.unwrap_or(Ok(())))
        });
    }

    fn play(&mut self, ctx: &egui::Context, uuid: &str, game: &Game) {
        let Some(program) = &self.program else { return };
        if self.stream.is_some() {
            return self.say("The last stream is still closing");
        }
        let screen = windows::screen_size(self.window).unwrap_or((1920, 1080));
        let mut command = Command::new(program);
        command
            .args(["stream", uuid, &game.name])
            .args(self.state.settings.args(screen));
        self.toast = None;
        self.title.clone_from(&game.name);
        self.pc = uuid.into();
        self.left = false;
        self.stream = Some(Stream::start(ctx, self.window, command));
    }

    /// The stream ended before it began: say whether the PC is there at all.
    fn find_out_why(&self) {
        let (pc, game) = (self.pc.clone(), self.title.clone());
        self.jobs.spawn(move || {
            let host = hosts::known().into_iter().find(|h| h.uuid == pc);
            let on = host
                .as_ref()
                .is_some_and(|h| hosts::look(&h.addresses).is_some());
            let name = host.map_or_else(|| "The PC".into(), |h| h.name);
            tv_platform::log!("Moonlight: no picture from {name}, answers: {on}");
            Msg::Say(if on {
                format!("{name} did not start {game}. Try again")
            } else {
                format!("{name} does not answer. Is it turned on?")
            })
        });
    }

    fn close_game(&self, uuid: String, then: Option<Game>) {
        if let Some(program) = self.program.clone() {
            let window = self.window;
            self.jobs.spawn(move || {
                let ok = tasks::close_game(&program, window, &uuid);
                Msg::Closed { uuid, ok, then }
            });
        }
    }

    fn message(&mut self, ctx: &egui::Context, msg: Msg) {
        let effects = match msg {
            Msg::Look(uuid, info) => {
                self.looking.remove(&uuid);
                if self.state.on_look(&uuid, info.as_ref()) {
                    self.fetch(uuid);
                }
                return;
            }
            Msg::Say(text) => return self.say(text),
            Msg::Games(uuid, fetched) => {
                self.fetching.remove(&uuid);
                return self.state.on_games(&uuid, fetched);
            }
            Msg::Found(address, info) => self.state.on_found(&address, info),
            Msg::Paired(number, result) => {
                if number != self.pairing.0 || self.pairing.1.load(Ordering::SeqCst) {
                    return;
                }
                self.state.on_paired(result)
            }
            Msg::Closed { uuid, ok, then } => {
                // Only start the next game if the user still waits for it.
                let then = then.filter(|_| self.on_screen(ctx));
                self.state.on_closed(&uuid, ok, then)
            }
        };
        self.carry_out(ctx, effects);
    }

    /// This section was drawn just now.
    fn on_screen(&self, ctx: &egui::Context) -> bool {
        let frame = ctx.cumulative_frame_nr();
        self.drawn.is_some_and(|drawn| frame <= drawn + 1)
    }
}

impl Section for Moonlight {
    fn open(&mut self, _ctx: &egui::Context) {
        self.refresh();
    }

    fn handle(&mut self, ctx: &egui::Context, action: Action) -> Flow {
        if self.playing() {
            if let Some(stream) = &self.stream {
                match action {
                    Action::Home => stream.home(),
                    Action::Back => stream.stop(),
                    _ => {}
                }
            }
            return Flow::Stay;
        }
        let missing = !self.state.installed;
        let effects = self.state.handle(action);
        let looked = effects.contains(&Effect::Refresh);
        let leave = self.carry_out(ctx, effects);
        if missing && looked && !self.state.installed {
            self.say("Moonlight is still not installed");
        }
        if leave { Flow::Leave } else { Flow::Stay }
    }

    fn update(&mut self, ctx: &egui::Context) -> Flow {
        for msg in self.jobs.drain() {
            self.message(ctx, msg);
        }
        let Some(stream) = &self.stream else {
            return Flow::Stay;
        };
        let home = stream.home_pressed();
        if let Some(exit) = stream.exit().cloned() {
            let never_came = stream.never_came();
            self.stream = None;
            if let Exit::Failed(why) = exit {
                tv_platform::log!("Moonlight: {why}");
                self.say(why);
            } else if never_came {
                self.find_out_why();
            }
            // A cover may have come, and the game still runs or not.
            self.refresh();
        }
        // Only once: the user may be back here while Moonlight closes.
        if home && !std::mem::replace(&mut self.left, true) {
            return Flow::Leave;
        }
        Flow::Stay
    }

    fn draw(&mut self, c: &Canvas, now: f64) {
        self.drawn = Some(c.ctx.cumulative_frame_nr());
        match &self.stream {
            Some(stream) if self.playing() => {
                return view::running(c, &self.title, stream.showing(), now);
            }
            _ => {}
        }
        view::draw(c, &self.state, &self.images, now);
        if matches!(self.state.screen, Screen::Tiles) {
            self.keep_fresh(&c.ctx);
        }
        if let Some((text, until)) = &self.toast {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.toast = None;
            } else {
                widgets::toast(c, text, (left.as_secs_f32() / 0.3).min(1.0));
                c.ctx.request_repaint();
            }
        }
    }

    fn text_mode(&self) -> bool {
        self.state.text_mode() && !self.playing()
    }

    fn keyboard(&mut self) -> Option<&mut Osk> {
        if !Section::text_mode(self) {
            return None;
        }
        self.state.keyboard()
    }

    /// Moonlight is in front. After Home it only closes.
    fn playing(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| !s.home_pressed())
    }
}
