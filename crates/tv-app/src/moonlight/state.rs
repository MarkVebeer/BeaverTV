//! The screens of the Moonlight part and what the buttons do on them. No
//! drawing and no waiting here: what takes time is an [`Effect`], and its
//! result comes back through one of the `on_` functions.

use super::hosts::{Fetched, Game, Host, Info};
use super::settings::{LINES, Line, Settings};
use crate::browse::{Browse, Row};
use std::collections::HashMap;
use tv_input::Action;
use tv_input::osk::{Osk, OskEvent};

/// The last row, and its tiles.
pub const MENU: &str = "menu";
pub const ADD: &str = "add";
pub const SETTINGS: &str = "settings";
/// The only tile of a PC without known games.
pub const PC: &str = "pc";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Asking,
    Online,
    NotPaired,
    Offline,
}

/// What a PC said last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Live {
    pub status: Status,
    /// The game that runs on it, 0 for none.
    pub running: u32,
}

const ASKING: Live = Live {
    status: Status::Asking,
    running: 0,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Ask every PC again.
    Refresh,
    /// Ask the PC at a typed address.
    Find(String),
    /// Pair with [`Pairing::pc`].
    Pair,
    StopPairing,
    /// Watch a game.
    Play {
        uuid: String,
        game: Game,
    },
    /// Close the running game, then maybe start another.
    CloseGame {
        uuid: String,
        then: Option<Game>,
    },
    SaveSettings,
    Leave,
    Say(String),
}

/// A pairing that runs or has failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    /// For Moonlight: the PC's id, or its address when it is new.
    pub pc: String,
    pub uuid: String,
    pub name: String,
    /// The code to enter on the PC.
    pub pin: String,
    /// Where Sunshine takes it.
    pub page: String,
    pub error: Option<String>,
    /// The selected button.
    pub index: usize,
}

impl Pairing {
    pub fn buttons(&self) -> &'static [&'static str] {
        match self.error {
            Some(_) => &["Try again", "Cancel"],
            None => &["Cancel"],
        }
    }
}

pub enum Screen {
    Tiles,
    Address {
        osk: Osk,
        busy: bool,
        error: Option<String>,
    },
    Pair(Pairing),
    Settings {
        index: usize,
    },
}

/// What an entry of a menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Do(Effect),
    Pair(String),
    Nothing,
}

/// A menu over the tiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub title: String,
    pub entries: Vec<(String, Choice)>,
    pub index: usize,
}

pub struct State {
    /// Moonlight itself is there.
    pub installed: bool,
    pub hosts: Vec<Host>,
    pub live: HashMap<String, Live>,
    pub browse: Browse,
    pub screen: Screen,
    pub menu: Option<Menu>,
    pub settings: Settings,
    /// The PC whose game is being closed.
    pub closing: Option<String>,
    /// What an address starts with on this network.
    pub network: String,
}

impl State {
    pub fn new(settings: Settings) -> Self {
        Self {
            installed: true,
            hosts: Vec::new(),
            live: HashMap::new(),
            browse: Browse::new(rows(&[])),
            screen: Screen::Tiles,
            menu: None,
            settings,
            closing: None,
            network: String::new(),
        }
    }

    pub fn host(&self, uuid: &str) -> Option<&Host> {
        self.hosts.iter().find(|h| h.uuid == uuid)
    }

    pub fn game(&self, uuid: &str, tile: &str) -> Option<&Game> {
        let mut games = self.host(uuid)?.games.iter();
        games.find(|g| g.id.to_string() == tile)
    }

    pub fn live(&self, uuid: &str) -> Live {
        self.live.get(uuid).copied().unwrap_or(ASKING)
    }

    /// The name of the game that runs on a PC.
    pub fn running(&self, uuid: &str) -> Option<String> {
        let id = self.live(uuid).running;
        let name = || self.game(uuid, &id.to_string()).map(|g| g.name.clone());
        (id != 0).then(|| name().unwrap_or_else(|| "A game".into()))
    }

    pub fn text_mode(&self) -> bool {
        matches!(self.screen, Screen::Address { .. })
    }

    /// The keyboard on the screen.
    pub fn keyboard(&mut self) -> Option<&mut Osk> {
        match &mut self.screen {
            Screen::Address { osk, .. } if self.menu.is_none() => Some(osk),
            _ => None,
        }
    }

    // ---------------------------------------------------------- buttons

    pub fn handle(&mut self, action: Action) -> Vec<Effect> {
        // A long press means something else only on a tile.
        let ok = matches!(action, Action::Ok | Action::OkLong);
        if let Some(menu) = &mut self.menu {
            match action {
                Action::Up => menu.index = menu.index.saturating_sub(1),
                Action::Down => menu.index = (menu.index + 1).min(menu.entries.len() - 1),
                Action::Back => self.menu = None,
                _ if ok => {
                    let choice = menu.entries.swap_remove(menu.index).1;
                    self.menu = None;
                    return self.choose(choice);
                }
                _ => {}
            }
            return vec![];
        }
        match &mut self.screen {
            Screen::Tiles => self.tiles(action),
            Screen::Address { osk, busy, error } => {
                let event = if *busy {
                    OskEvent::Unhandled
                } else {
                    osk.handle(action)
                };
                match event {
                    OskEvent::Submitted => {
                        let address = osk.text().trim().to_string();
                        if address.is_empty() || address.ends_with('.') {
                            *error = Some("Enter the whole address".into());
                            return vec![];
                        }
                        (*busy, *error) = (true, None);
                        return vec![Effect::Find(address)];
                    }
                    OskEvent::Edited => *error = None,
                    _ if action == Action::Back => self.screen = Screen::Tiles,
                    _ => {}
                }
                vec![]
            }
            Screen::Pair(pairing) => {
                let buttons = pairing.buttons();
                match action {
                    Action::Left => pairing.index = pairing.index.saturating_sub(1),
                    Action::Right => pairing.index = (pairing.index + 1).min(buttons.len() - 1),
                    _ if ok && buttons[pairing.index] == "Try again" => {
                        (pairing.error, pairing.index) = (None, 0);
                        return vec![Effect::Pair];
                    }
                    _ if ok || action == Action::Back => {
                        self.screen = Screen::Tiles;
                        return vec![Effect::StopPairing];
                    }
                    _ => {}
                }
                vec![]
            }
            Screen::Settings { index } => {
                let line = LINES[*index];
                match action {
                    Action::Up => *index = index.saturating_sub(1),
                    Action::Down => *index = (*index + 1).min(LINES.len() - 1),
                    Action::Back => self.screen = Screen::Tiles,
                    Action::Left => return self.change(line, -1),
                    Action::Right => return self.change(line, 1),
                    _ if ok && line == Line::Hdr => return self.change(line, 1),
                    _ => {}
                }
                vec![]
            }
        }
    }

    fn change(&mut self, line: Line, by: isize) -> Vec<Effect> {
        let old = self.settings;
        self.settings.change(line, by);
        if self.settings == old {
            return vec![];
        }
        vec![Effect::SaveSettings]
    }

    fn tiles(&mut self, action: Action) -> Vec<Effect> {
        match action {
            Action::Back => vec![Effect::Leave],
            // Without Moonlight there is only "Try again".
            Action::Ok | Action::OkLong if !self.installed => vec![Effect::Refresh],
            Action::Ok => self.ok(),
            Action::OkLong | Action::Options => {
                self.open_menu();
                vec![]
            }
            _ => {
                self.browse.handle(action);
                vec![]
            }
        }
    }

    fn ok(&mut self) -> Vec<Effect> {
        let (uuid, tile) = self.browse.selected();
        let (uuid, tile) = (uuid.to_string(), tile.to_string());
        if uuid == MENU {
            self.screen = match tile.as_str() {
                SETTINGS => Screen::Settings { index: 0 },
                _ => {
                    let mut osk = Osk::new(false, "Next");
                    osk.set_text(&self.network);
                    osk.set_focus(0, 0);
                    Screen::Address {
                        osk,
                        busy: false,
                        error: None,
                    }
                }
            };
            return vec![];
        }
        let live = self.live(&uuid);
        if live.status == Status::NotPaired {
            return self.pair(&uuid);
        }
        let Some(game) = self.game(&uuid, &tile).cloned() else {
            return vec![Effect::Refresh];
        };
        if live.running == 0 {
            return vec![Effect::Play { uuid, game }];
        }
        // Something runs already: go on with it, or close it.
        self.open_menu();
        vec![]
    }

    /// Everything that can be done with the selected tile.
    fn open_menu(&mut self) {
        let (uuid, tile) = self.browse.selected();
        let Some(host) = self.host(uuid) else { return };
        let uuid = uuid.to_string();
        let live = self.live(&uuid);
        let play = |game: &Game| {
            Choice::Do(Effect::Play {
                uuid: uuid.clone(),
                game: game.clone(),
            })
        };
        let close = |then: Option<&Game>| {
            Choice::Do(Effect::CloseGame {
                uuid: uuid.clone(),
                then: then.cloned(),
            })
        };
        let mut title = host.name.clone();
        let mut entries = Vec::new();
        if live.status == Status::NotPaired {
            entries.push(("Pair".into(), Choice::Pair(uuid.clone())));
        } else {
            let selected = self.game(&uuid, tile);
            let running = self.game(&uuid, &live.running.to_string());
            if let Some(name) = self.running(&uuid) {
                title = format!("{name} is running on {}", host.name);
                if let Some(game) = running {
                    entries.push((format!("Resume {name}"), play(game)));
                }
                entries.push((format!("Close {name}"), close(None)));
                if let Some(game) = selected.filter(|g| g.id != live.running) {
                    let label = format!("Close it and start {}", game.name);
                    entries.push((label, close(Some(game))));
                }
            } else if let Some(game) = selected {
                entries.push((format!("Start {}", game.name), play(game)));
            }
        }
        entries.push(("Refresh".into(), Choice::Do(Effect::Refresh)));
        entries.push(("Cancel".into(), Choice::Nothing));
        self.menu = Some(Menu {
            title,
            entries,
            index: 0,
        });
    }

    fn choose(&mut self, choice: Choice) -> Vec<Effect> {
        match choice {
            Choice::Nothing => vec![],
            Choice::Pair(uuid) => self.pair(&uuid),
            Choice::Do(effect) => {
                if let Effect::CloseGame { uuid, .. } = &effect {
                    if self.closing.is_some() {
                        return vec![];
                    }
                    self.closing = Some(uuid.clone());
                }
                vec![effect]
            }
        }
    }

    // ---------------------------------------------------------- pairing

    fn pair(&mut self, uuid: &str) -> Vec<Effect> {
        let Some(host) = self.host(uuid) else {
            return vec![Effect::Refresh];
        };
        let address = host.addresses.first().cloned().unwrap_or_default();
        self.screen = Screen::Pair(Pairing {
            pc: uuid.into(),
            uuid: uuid.into(),
            name: host.name.clone(),
            pin: String::new(),
            page: page(&address),
            error: None,
            index: 0,
        });
        vec![Effect::Pair]
    }

    /// The PC at the typed address, `None` when none answers.
    pub fn on_found(&mut self, address: &str, info: Option<Info>) -> Vec<Effect> {
        // The user may have gone back, or typed another one since.
        let Screen::Address { osk, busy, error } = &mut self.screen else {
            return vec![];
        };
        if !*busy || osk.text().trim() != address {
            return vec![];
        }
        *busy = false;
        let Some(info) = info else {
            *error = Some("No Sunshine answers at this address".into());
            return vec![];
        };
        if self.live(&info.uuid).status == Status::Online && self.host(&info.uuid).is_some() {
            self.screen = Screen::Tiles;
            self.browse.select_row(&info.uuid);
            return vec![Effect::Say(format!("{} is paired already", info.name))];
        }
        self.screen = Screen::Pair(Pairing {
            pc: address.into(),
            uuid: info.uuid,
            name: info.name,
            pin: String::new(),
            page: page(&super::hosts::with_port(address)),
            error: None,
            index: 0,
        });
        vec![Effect::Pair]
    }

    /// How the pairing on screen ended.
    pub fn on_paired(&mut self, result: Result<(), String>) -> Vec<Effect> {
        let Screen::Pair(pairing) = &mut self.screen else {
            return vec![];
        };
        match result {
            Ok(()) => {
                let text = format!("Paired with {}", pairing.name);
                let uuid = pairing.uuid.clone();
                self.live.insert(uuid.clone(), ASKING);
                self.screen = Screen::Tiles;
                self.browse.want_row(uuid);
                vec![Effect::Refresh, Effect::Say(text)]
            }
            Err(why) => {
                (pairing.error, pairing.index) = (Some(why), 0);
                vec![]
            }
        }
    }

    // ---------------------------------------------------------- results

    /// What Moonlight has stored.
    pub fn set_hosts(&mut self, mut hosts: Vec<Host>) {
        // The PCs without a pairing are last.
        hosts.sort_by_key(|h| (h.games.is_empty(), h.name.to_lowercase()));
        let first = self.hosts.is_empty();
        self.hosts = hosts;
        self.browse.set_rows(rows(&self.hosts));
        // Until now there was only the last row.
        if let Some(host) = self.hosts.first()
            && first
            && !self.browse.wants_row()
            && self.browse.selected().0 == MENU
        {
            self.browse.select_row(&host.uuid);
        }
    }

    /// What a PC said about itself. True when its games are worth asking for.
    pub fn on_look(&mut self, uuid: &str, info: Option<&Info>) -> bool {
        let old = self.live(uuid);
        let live = match info {
            None => Live {
                status: Status::Offline,
                running: 0,
            },
            Some(info) => Live {
                // Only the list of games tells whether it is paired.
                status: match old.status {
                    Status::Offline => Status::Asking,
                    known => known,
                },
                running: info.running,
            },
        };
        self.live.insert(uuid.into(), live);
        live.status == Status::Asking
    }

    pub fn on_games(&mut self, uuid: &str, fetched: Fetched) {
        let running = self.live(uuid).running;
        let status = match &fetched {
            Fetched::Games(_) => Status::Online,
            Fetched::NotPaired => Status::NotPaired,
            Fetched::NoAnswer => Status::Offline,
        };
        self.live.insert(uuid.into(), Live { status, running });
        let games = match fetched {
            Fetched::Games(games) => games,
            Fetched::NotPaired => Vec::new(),
            // A PC that is off keeps its games.
            Fetched::NoAnswer => return,
        };
        if let Some(host) = self.hosts.iter_mut().find(|h| h.uuid == uuid) {
            host.games = games;
            self.browse.set_rows(rows(&self.hosts));
        }
    }

    /// The running game was closed, or not. `then` was to start after it.
    pub fn on_closed(&mut self, uuid: &str, ok: bool, then: Option<Game>) -> Vec<Effect> {
        self.closing = None;
        if !ok {
            let text = "The PC did not close it. Try again";
            return vec![Effect::Refresh, Effect::Say(text.into())];
        }
        if let Some(live) = self.live.get_mut(uuid) {
            live.running = 0;
        }
        match then {
            Some(game) => vec![Effect::Play {
                uuid: uuid.into(),
                game,
            }],
            None => vec![Effect::Refresh],
        }
    }
}

/// Where Sunshine takes the code: its web page is one port higher.
fn page(address: &str) -> String {
    match address.rsplit_once(':') {
        Some((host, port)) => {
            let port = port.parse::<u32>().unwrap_or(0) + 1;
            format!("https://{host}:{port}/pin")
        }
        None => String::new(),
    }
}

/// A row for every PC, then adding one and the settings.
fn rows(hosts: &[Host]) -> Vec<Row> {
    let pcs = hosts.iter().map(|host| {
        let mut tiles: Vec<String> = host.games.iter().map(|g| g.id.to_string()).collect();
        if tiles.is_empty() {
            tiles.push(PC.into());
        }
        Row {
            id: host.uuid.clone(),
            tiles,
        }
    });
    let menu = Row {
        id: MENU.into(),
        tiles: vec![ADD.into(), SETTINGS.into()],
    };
    pcs.chain([menu]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn game(id: u32) -> Game {
        Game {
            id,
            name: format!("Game {id}"),
            picture: None,
        }
    }

    fn host(uuid: &str, games: &[u32]) -> Host {
        Host {
            uuid: uuid.into(),
            name: format!("PC {uuid}"),
            addresses: vec!["10.0.0.2:47989".into()],
            games: games.iter().copied().map(game).collect(),
        }
    }

    fn info(uuid: &str, running: u32) -> Info {
        Info {
            uuid: uuid.into(),
            name: format!("PC {uuid}"),
            running,
        }
    }

    /// PC "a" is paired and has games 1, 2 and 3.
    fn state(running: u32) -> State {
        let mut s = State::new(Settings::default());
        s.set_hosts(vec![host("a", &[1, 2, 3])]);
        assert!(s.on_look("a", Some(&info("a", running))));
        s.on_games("a", Fetched::Games(host("a", &[1, 2, 3]).games));
        s
    }

    fn run(s: &mut State, actions: &[Action]) -> Vec<Effect> {
        actions.iter().flat_map(|a| s.handle(*a)).collect()
    }

    fn play(id: u32) -> Effect {
        Effect::Play {
            uuid: "a".into(),
            game: game(id),
        }
    }

    fn labels(s: &State) -> Vec<&str> {
        let menu = s.menu.as_ref().expect("a menu");
        menu.entries.iter().map(|(l, _)| l.as_str()).collect()
    }

    #[test]
    fn ok_starts_a_game_when_nothing_runs() {
        assert_eq!(run(&mut state(0), &[Right, Ok]), [play(2)]);
    }

    #[test]
    fn a_running_game_is_resumed_or_closed() {
        let mut s = state(2);
        assert_eq!(run(&mut s, &[Right, Ok]), []);
        assert_eq!(
            labels(&s),
            ["Resume Game 2", "Close Game 2", "Refresh", "Cancel"]
        );
        assert_eq!(run(&mut s, &[Ok]), [play(2)]);
        let close = Effect::CloseGame {
            uuid: "a".into(),
            then: None,
        };
        assert_eq!(run(&mut s, &[Ok, Down, Ok]), [close]);
        assert_eq!(s.closing.as_deref(), Some("a"));
        assert_eq!(s.on_closed("a", true, None), [Effect::Refresh]);
        assert_eq!((s.closing.clone(), s.running("a")), (None, None));
    }

    #[test]
    fn another_game_starts_after_the_running_one_is_closed() {
        let mut s = state(2);
        assert_eq!(run(&mut s, &[Ok]), []);
        let close = Effect::CloseGame {
            uuid: "a".into(),
            then: Some(game(1)),
        };
        assert_eq!(run(&mut s, &[Down, Down, Ok]), [close]);
        assert_eq!(s.on_closed("a", true, Some(game(1))), [play(1)]);
        // Back closes the menu, not the section.
        let mut s = state(2);
        assert_eq!(run(&mut s, &[Ok, Back]), []);
        assert!(s.menu.is_none());
        assert_eq!(run(&mut s, &[Back]), [Effect::Leave]);
    }

    #[test]
    fn a_new_pc_is_found_and_paired() {
        let mut s = State::new(Settings::default());
        s.network = "10.0.0.".into();
        assert_eq!(s.browse.selected(), (MENU, ADD));
        run(&mut s, &[Ok]);
        assert!(s.text_mode());
        // The address is not whole yet.
        let done = |s: &mut State| {
            // Typing moves the selection to the Next key.
            run(s, &[Char('7'), Ok])
        };
        run(&mut s, &[Char('.')]);
        assert_eq!(run(&mut s, &[Ok]), []);
        run(&mut s, &[Erase]);
        assert_eq!(done(&mut s), [Effect::Find("10.0.0.7".into())]);
        assert_eq!(s.on_found("10.0.0.7", None), []);
        assert!(matches!(&s.screen, Screen::Address { error: Some(_), .. }));
        run(&mut s, &[Ok]);
        assert_eq!(s.on_found("10.0.0.7", Some(info("b", 0))), [Effect::Pair]);
        let Screen::Pair(p) = &s.screen else {
            panic!("no pairing")
        };
        assert_eq!((p.pc.as_str(), p.uuid.as_str()), ("10.0.0.7", "b"));
        assert_eq!(p.page, "https://10.0.0.7:47990/pin");
        // The first code was wrong.
        s.on_paired(Err("wrong".into()));
        assert_eq!(run(&mut s, &[Ok]), [Effect::Pair]);
        assert_eq!(s.on_paired(Result::Ok(()))[0], Effect::Refresh);
        // The new PC is selected when it arrives.
        s.set_hosts(vec![host("a", &[1]), host("b", &[])]);
        assert_eq!(s.browse.selected(), ("b", PC));
    }

    #[test]
    fn a_known_pc_without_pairing_offers_it() {
        let mut s = State::new(Settings::default());
        s.set_hosts(vec![host("a", &[])]);
        s.on_look("a", Some(&info("a", 0)));
        s.on_games("a", Fetched::NotPaired);
        assert_eq!(run(&mut s, &[Ok]), [Effect::Pair]);
        assert_eq!(run(&mut s, &[Back]), [Effect::StopPairing]);
        // A late result changes nothing.
        assert_eq!(s.on_paired(Result::Ok(())), []);
        assert_eq!(s.browse.selected(), ("a", PC));
    }

    #[test]
    fn a_pc_that_goes_off_keeps_its_games_and_comes_back() {
        let mut s = state(2);
        run(&mut s, &[Right]);
        assert!(!s.on_look("a", None));
        assert_eq!(s.live("a").status, Status::Offline);
        assert_eq!((s.running("a"), s.browse.selected()), (None, ("a", "2")));
        // It may have new games now.
        assert!(s.on_look("a", Some(&info("a", 0))));
        s.on_games("a", Fetched::Games(host("a", &[0, 1, 2]).games));
        assert_eq!(s.browse.selected(), ("a", "2"));
        // Nothing new: no need to ask again.
        assert!(!s.on_look("a", Some(&info("a", 0))));
    }

    #[test]
    fn settings_change_with_left_and_right() {
        let mut s = State::new(Settings::default());
        assert_eq!(run(&mut s, &[Right, Ok, Left]), []);
        assert_eq!(run(&mut s, &[Right]), [Effect::SaveSettings]);
        assert_eq!(s.settings.height, 720);
        run(&mut s, &[Down, Down, Down, Down, Ok]);
        assert!(s.settings.hdr);
        run(&mut s, &[Back]);
        assert_eq!(s.browse.selected(), (MENU, SETTINGS));
    }

    #[test]
    fn without_moonlight_ok_looks_again() {
        let mut s = State::new(Settings::default());
        s.installed = false;
        assert_eq!(run(&mut s, &[Ok]), [Effect::Refresh]);
    }
}
