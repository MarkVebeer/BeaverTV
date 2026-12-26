//! The home screen's state and the way between it and the sections.

use crate::menu::Menu;
use crate::remote::{Ask, Remote, Screen, Typing};
use crate::section::{Flow, Section};
use eframe::egui;
use tv_input::{Action, osk::Osk};
use tv_ui::theme::Rgb;

/// A section and its tile on the home screen.
pub struct App {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub icon: &'static str,
    /// The tile's colour, and the accent while the section is open.
    pub tint: Rgb,
    pub section: Box<dyn Section>,
}

pub struct Shell {
    apps: Vec<App>,
    /// The selected home tile. It is also the section that is open.
    focus: usize,
    open: bool,
    /// The "Menu" button at the top of the home screen is selected.
    on_menu: bool,
    menu: Menu,
    /// Phones, and their page over the home screen.
    remote: Remote,
}

impl Shell {
    /// There must be at least one app.
    pub fn new(ctx: &egui::Context, apps: Vec<App>, remote: Remote) -> Self {
        assert!(!apps.is_empty(), "the home screen needs a tile");
        let names = apps.iter().map(|a| a.name).collect();
        Self {
            apps,
            focus: 0,
            open: false,
            on_menu: false,
            menu: Menu::new(ctx, names),
            remote,
        }
    }

    /// Open the section that the user wants to see first.
    pub fn start(&mut self, ctx: &egui::Context) {
        self.menu.watch_updates();
        self.remote.start();
        if let Some(i) = self.menu.open_at() {
            self.show(ctx, i);
        }
    }

    fn show(&mut self, ctx: &egui::Context, i: usize) {
        self.menu.close();
        self.remote.close();
        self.on_menu = false;
        self.focus = i;
        self.open = true;
        self.apps[i].section.open(ctx);
    }

    pub fn menu(&self) -> &Menu {
        &self.menu
    }

    pub fn remote(&mut self) -> &mut Remote {
        &mut self.remote
    }

    /// The page of the phone remote is there instead of the home screen.
    pub fn on_remote(&self) -> bool {
        !self.open && self.remote.is_open()
    }

    /// The settings are there instead of the home screen.
    pub fn on_settings(&self) -> bool {
        !self.open && self.menu.on_settings()
    }

    pub fn on_menu(&self) -> bool {
        self.on_menu
    }

    pub fn apps(&self) -> &[App] {
        &self.apps
    }

    pub fn focus(&self) -> usize {
        self.focus
    }

    pub fn current(&self) -> &App {
        &self.apps[self.focus]
    }

    pub fn open_section(&mut self) -> Option<&mut dyn Section> {
        self.open
            .then(|| self.apps[self.focus].section.as_mut() as &mut dyn Section)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn text_mode(&self) -> bool {
        self.open && self.current().section.text_mode()
    }

    pub fn playing(&self) -> bool {
        self.open && self.current().section.playing()
    }

    pub fn handle(&mut self, ctx: &egui::Context, action: Action) {
        if self.open {
            let home = action == Action::Home && !self.playing();
            if home || self.apps[self.focus].section.handle(ctx, action) == Flow::Leave {
                self.open = false;
            }
            return;
        }
        if self.remote.is_open() {
            self.remote.handle(action);
            if !self.remote.is_open() && action != Action::Home {
                self.menu.show_again();
            }
            return;
        }
        if self.menu.is_open() {
            self.menu.handle(ctx, action);
            if self.menu.wants_remote() {
                self.menu.close();
                self.remote.open();
            }
            return;
        }
        if self.on_menu {
            match action {
                Action::Ok | Action::Options => self.menu.show(),
                Action::Down | Action::Back | Action::Home => self.on_menu = false,
                _ => {}
            }
            return;
        }
        match action {
            Action::Options => self.menu.show(),
            Action::Up => self.on_menu = true,
            Action::Left => self.focus = self.focus.saturating_sub(1),
            Action::Right => self.focus = (self.focus + 1).min(self.apps.len() - 1),
            Action::Ok | Action::OkLong => self.show(ctx, self.focus),
            _ => {}
        }
    }

    /// Let every section take its finished jobs, also the hidden ones.
    pub fn update(&mut self, ctx: &egui::Context) {
        self.menu.update(ctx);
        for i in 0..self.apps.len() {
            match self.apps[i].section.update(ctx) {
                Flow::Stay => {}
                Flow::Leave if i == self.focus => self.open = false,
                Flow::Leave => {}
                Flow::Show if i != self.focus && self.playing() => {
                    self.apps[i].section.refuse();
                }
                Flow::Show => self.show(ctx, i),
            }
        }
        self.remote.update(ctx);
        self.menu.set_remote(self.remote.label());
    }

    /// Do what the phones want, also while the window is minimized.
    pub fn hear_phones(&mut self, ctx: &egui::Context) {
        for ask in self.remote.asks() {
            self.phone(ctx, ask);
        }
    }

    /// Do what a phone asks for, besides buttons.
    fn phone(&mut self, ctx: &egui::Context, ask: Ask) {
        match ask {
            // In a game this ends the game's picture, like on any remote.
            Ask::Home if self.playing() => self.handle(ctx, Action::Home),
            Ask::Home => self.remote.bring_to_front(),
            Ask::Text { text, done } => {
                if let Some(action) = self.keyboard().and_then(|k| k.retype(&text)) {
                    self.handle(ctx, action);
                }
                let secret = self.keyboard().is_none_or(|k| k.masked);
                if done
                    && !secret
                    && let Some(action) = self.keyboard().map(Osk::finish)
                {
                    self.handle(ctx, action);
                }
            }
            Ask::Video { id, start } => {
                self.remote.bring_to_front();
                let mut apps = self.apps.iter_mut();
                apps.any(|app| app.section.play_video(&id, start));
            }
            Ask::Look => {}
        }
    }

    fn keyboard(&mut self) -> Option<&mut Osk> {
        self.open_section().and_then(Section::keyboard)
    }

    /// Tell the phones what is on the screen now.
    pub fn tell_phones(&mut self) {
        let place = if self.open {
            self.current().name
        } else {
            "Home"
        };
        let busy = self.playing();
        let typing = match self.keyboard() {
            None => Typing::No,
            Some(keyboard) if keyboard.masked => Typing::Secret,
            Some(keyboard) => Typing::Text(keyboard.text().into()),
        };
        self.remote.tell(Screen {
            place: place.into(),
            busy,
            typing,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    /// Two screens: a list, and the page of a tile.
    #[derive(Default)]
    struct Pages {
        page: bool,
    }

    impl Section for Pages {
        fn handle(&mut self, _: &egui::Context, action: Action) -> Flow {
            match action {
                Back if !self.page => return Flow::Leave,
                Back => self.page = false,
                Ok => self.page = true,
                _ => {}
            }
            Flow::Stay
        }
        fn draw(&mut self, _: &tv_ui::canvas::Canvas, _: f64) {}
    }

    fn shell() -> Shell {
        let ctx = egui::Context::default();
        Shell::new(
            &ctx,
            ["a", "b", "c"]
                .map(|name| App {
                    name,
                    subtitle: "",
                    icon: "play",
                    tint: (0, 0, 0),
                    section: Box::<Pages>::default(),
                })
                .into(),
            Remote::nobody(&ctx),
        )
    }

    fn run(shell: &mut Shell, actions: &[Action]) -> (usize, bool) {
        for a in actions {
            shell.handle(&egui::Context::default(), *a);
        }
        (shell.focus(), shell.is_open())
    }

    #[test]
    fn home_moves_one_tile_per_step_and_stops_at_the_edges() {
        let mut s = shell();
        let places =
            [Left, Right, Right, Right, Left, Down, Back, Home].map(|a| run(&mut s, &[a]).0);
        assert_eq!(places, [0, 1, 2, 2, 1, 1, 1, 1]);
        assert!(!s.is_open());
    }

    #[test]
    fn the_menu_opens_from_both_places_and_keeps_the_tile() {
        let mut s = shell();
        run(&mut s, &[Right, Options]);
        assert!(s.menu().is_open());
        run(&mut s, &[Down, Back]);
        assert!(!s.menu().is_open() && !s.on_menu());
        run(&mut s, &[Up, Left]);
        assert!(s.on_menu());
        run(&mut s, &[Ok]);
        assert!(s.menu().is_open());
        assert_eq!(run(&mut s, &[Back, Down]), (1, false));
        assert!(!s.on_menu());
        // In a section the button belongs to the section.
        run(&mut s, &[Ok, Options]);
        assert!(!s.menu().is_open());
    }

    #[test]
    fn the_phone_remote_opens_from_the_settings_and_leads_back_to_them() {
        let mut s = shell();
        // All settings, then the third group and its only row.
        run(&mut s, &[Options, Down, Down, Right, Ok]);
        assert!(s.on_settings());
        run(&mut s, &[Down, Down, Ok, Ok]);
        assert!(s.on_remote() && !s.on_settings());
        run(&mut s, &[Back]);
        assert!(s.on_settings() && !s.on_remote());
        run(&mut s, &[Ok, Home]);
        assert!(!s.on_settings() && !s.on_remote() && !s.menu().is_open());
    }

    #[test]
    fn back_goes_one_screen_up_to_the_same_tile() {
        let mut s = shell();
        // Open a section, move in it and open a tile's page.
        assert_eq!(run(&mut s, &[Right, Ok, Down, Right, Ok]), (1, true));
        assert_eq!(run(&mut s, &[Back]), (1, true));
        assert_eq!(run(&mut s, &[Back]), (1, false));
    }

    #[test]
    fn home_leaves_from_any_depth() {
        for path in [&[Ok][..], &[Ok, Ok], &[Ok, Down, Right, Ok]] {
            let mut s = shell();
            run(&mut s, &[Right, Right]);
            run(&mut s, path);
            assert_eq!(run(&mut s, &[Home]), (2, false));
        }
    }

    struct Player(Vec<Action>);
    impl Section for Player {
        fn handle(&mut self, _: &egui::Context, action: Action) -> Flow {
            self.0.push(action);
            if action == Home {
                Flow::Leave
            } else {
                Flow::Stay
            }
        }
        fn draw(&mut self, _: &tv_ui::canvas::Canvas, _: f64) {}
        fn playing(&self) -> bool {
            self.0.is_empty()
        }
    }

    #[test]
    fn home_goes_through_the_section_while_a_video_plays() {
        let mut s = shell();
        s.apps[0].section = Box::new(Player(Vec::new()));
        run(&mut s, &[Ok]);
        assert!(s.playing());
        assert_eq!(run(&mut s, &[Home]), (0, false));
        assert!(!s.apps[0].section.playing(), "the section saw Home");
    }
}
