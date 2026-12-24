//! `fin.rs` with made-up titles.

use super::home::CONTINUE;
use super::*;
use Action::*;

fn item(id: &str, kind: &str) -> Item {
    Item {
        id: id.into(),
        name: id.into(),
        kind_raw: kind.into(),
        ..Item::default()
    }
}

fn signed_in() -> Accounts {
    let mut a = Accounts::default();
    a.add(Account {
        server: "http://s:8096".into(),
        user_id: "u".into(),
        token: "t".into(),
        ..Account::default()
    });
    a
}

fn type_text(f: &mut Fin, a: &Accounts, text: &str) -> Vec<FinEffect> {
    let mut out = vec![];
    for c in text.chars() {
        out.extend(f.handle(Char(c), a));
    }
    out
}

/// Press the OSK's Done key: Enter on a physical keyboard submits.
fn submit(f: &mut Fin, a: &Accounts) -> Vec<FinEffect> {
    // Move focus to the Done key by typing then pressing OK on it:
    // the OSK treats Char('\n') as nothing, so use its API directly.
    if let Some(Screen::Address { osk, .. } | Screen::SignIn { osk, .. }) = f.stack.last_mut() {
        let rows = osk.rows();
        let r = rows.len() - 1;
        let c = rows[r]
            .iter()
            .position(|k| matches!(k.kind, crate::osk::KeyKind::Done))
            .unwrap();
        osk.set_focus(r, c);
    }
    f.handle(Ok, a)
}

fn movies(ids: &[&str]) -> Vec<Item> {
    ids.iter().map(|id| item(id, "Movie")).collect()
}

/// Something half watched.
fn begun(id: &str, kind: &str) -> Item {
    Item {
        position: 600.0,
        runtime: Some(1200.0),
        ..item(id, kind)
    }
}

/// What the page of `id` asks for when it opens.
fn page_loads(id: &str, of: &str) -> Vec<FinEffect> {
    vec![
        FinEffect::LoadItem(id.into()),
        FinEffect::LoadSimilar {
            id: id.into(),
            of: of.into(),
        },
    ]
}

/// On Home, with two libraries and three rows: Next up (n1, n2),
/// Libraries (films, shows), Latest in films (m1, m2).
fn at_home() -> (Fin, Accounts) {
    let a = signed_in();
    let (mut f, _) = Fin::open(&a);
    f.on_home(Result::Ok(home_data()));
    (f, a)
}

fn home_data() -> HomeData {
    HomeData {
        next_up: movies(&["n1", "n2"]),
        libraries: vec![
            item("films", "CollectionFolder"),
            item("shows", "CollectionFolder"),
        ],
        latest: vec![("films".into(), movies(&["m1", "m2"]))],
        ..HomeData::default()
    }
}

fn lib(id: &str) -> Tab {
    Tab::Library(id.into())
}

fn press(f: &mut Fin, a: &Accounts, keys: &[Action]) -> Vec<FinEffect> {
    keys.iter().flat_map(|k| f.handle(*k, a)).collect()
}

/// Eight films, from `at_home`, with the focus on the first poster.
fn in_films() -> (Fin, Accounts) {
    let (mut f, a) = at_home();
    assert_eq!(
        press(&mut f, &a, &[Up, Right, Ok]),
        [FinEffect::LoadLibrary("films".into())]
    );
    let ids = ["f0", "f1", "f2", "f3", "f4", "f5", "f6", "f7"];
    f.on_library("films", Result::Ok(movies(&ids)));
    f.handle(Down, &a);
    (f, a)
}

#[test]
fn the_menu_button_opens_and_closes_an_items_page_in_a_library() {
    let (mut f, a) = in_films();
    f.handle(Right, &a);
    for open in [Options, OkLong] {
        assert_eq!(f.handle(open, &a), page_loads("f1", "f1"));
        assert!(matches!(f.stack.last(), Some(Screen::Details(page)) if page.item.id == "f1"));
        f.handle(Options, &a);
        assert!(matches!(f.screen(), Some(Screen::Browse)));
        assert_eq!((f.library().unwrap().index, f.header), (1, false));
    }
}

#[test]
fn the_tab_bar_holds_home_the_libraries_and_the_account() {
    let (mut f, a) = at_home();
    assert!(!f.header, "the rows take the focus when they arrive");
    // Down a row and right, then up again to the bar.
    press(&mut f, &a, &[Down, Right, Up, Right, Up]);
    assert!(f.header);
    assert_eq!(f.header_tab, Tab::Home);
    for want in [
        lib("films"),
        lib("shows"),
        Tab::Search,
        Tab::Account,
        Tab::Account,
    ] {
        f.handle(Right, &a);
        assert_eq!(f.header_tab, want);
    }
    // Moving along the bar opens nothing.
    assert_eq!(f.tab, Tab::Home);
    // Down: exactly where it was, from any tab.
    assert!(f.handle(Down, &a).is_empty());
    assert_eq!(f.focused_item().unwrap().id, "n2");
    f.handle(Down, &a);
    assert_eq!(f.focused_item().unwrap().id, "shows");
    // Back: the bar, on the open tab, then out.
    assert!(f.handle(Back, &a).is_empty());
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
    assert_eq!(f.handle(Back, &a), [FinEffect::Close]);
}

#[test]
fn a_library_is_a_tab_like_home() {
    let (mut f, a) = in_films();
    assert_eq!(f.tab, lib("films"));
    assert!(!f.header);
    press(&mut f, &a, &[Right, Down]);
    assert_eq!(f.library().unwrap().index, 7);
    // One Up is one row; the next one is the bar.
    f.handle(Up, &a);
    assert_eq!((f.library().unwrap().index, f.header), (1, false));
    f.handle(Up, &a);
    assert_eq!((f.header, &f.header_tab), (true, &lib("films")));
    f.handle(Down, &a);
    assert_eq!((f.library().unwrap().index, f.header), (1, false));
    // Back does the same, and once more leaves.
    assert!(f.handle(Back, &a).is_empty());
    assert_eq!((f.header, &f.header_tab), (true, &lib("films")));
    // OK on the open tab goes into its page again.
    assert!(f.handle(Ok, &a).is_empty());
    assert!(!f.header);
    press(&mut f, &a, &[Back]);
    assert_eq!(f.handle(Back, &a), [FinEffect::Close]);
}

#[test]
fn tabs_keep_their_place_and_do_not_pile_up() {
    let (mut f, a) = in_films();
    f.handle(Right, &a);
    // Home has its rows: straight into them, at the old card.
    assert!(press(&mut f, &a, &[Up, Left, Ok]).is_empty());
    assert_eq!((&f.tab, f.header), (&Tab::Home, false));
    assert_eq!(f.focused_item().unwrap().id, "n1");
    // The Libraries row opens the same tab, with what it had. It loads
    // again quietly.
    assert_eq!(
        press(&mut f, &a, &[Down, Ok]),
        [FinEffect::LoadLibrary("films".into())]
    );
    assert_eq!((f.library().unwrap().index, f.header), (1, false));
    assert_eq!(f.stack.len(), 1);
    // The new answer has a film before it: still on the same one.
    f.on_library("films", Result::Ok(movies(&["new", "f0", "f1"])));
    assert_eq!(f.library().unwrap().index, 2);
    // An error changes nothing.
    f.on_library("films", Err("Can't reach the server".into()));
    assert_eq!((f.library().unwrap().index, f.header), (2, false));
    // Another library, and Home again.
    press(&mut f, &a, &[Up, Right, Ok]);
    assert_eq!((&f.tab, f.stack.len()), (&lib("shows"), 1));
    press(&mut f, &a, &[Left, Left, Ok]);
    assert_eq!(f.focused_item().unwrap().id, "films");
}

#[test]
fn a_page_returns_to_the_poster_it_was_opened_from() {
    let (mut f, a) = in_films();
    press(&mut f, &a, &[Right, Right, Ok]);
    assert!(matches!(f.screen(), Some(Screen::Details(page)) if page.item.id == "f2"));
    f.handle(Back, &a);
    assert_eq!((f.library().unwrap().index, f.header), (2, false));
    // The settings return to their button.
    press(&mut f, &a, &[Up, Right, Right, Right, Ok]);
    assert!(matches!(f.screen(), Some(Screen::Settings { .. })));
    f.handle(Back, &a);
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Account));
    assert_eq!(f.tab, lib("films"));
}

#[test]
fn a_library_without_posters_keeps_the_focus_in_the_bar() {
    for empty in [
        Result::Ok(vec![]),
        Err("Can't reach the server".to_string()),
    ] {
        let (mut f, a) = at_home();
        press(&mut f, &a, &[Up, Right, Ok]);
        let on_tab = |f: &Fin| f.header && f.header_tab == lib("films");
        assert!(on_tab(&f), "it loads");
        f.handle(Down, &a);
        assert!(on_tab(&f));
        // A second press does not load twice.
        assert!(f.handle(Ok, &a).is_empty());
        f.on_library("films", empty);
        for key in [Down, Up] {
            f.handle(key, &a);
            assert!(on_tab(&f));
        }
        // OK tries again.
        assert_eq!(f.handle(Ok, &a), [FinEffect::LoadLibrary("films".into())]);
        assert!(on_tab(&f));
        // The other tabs are there all the time.
        press(&mut f, &a, &[Left, Ok]);
        assert_eq!(f.focused_item().unwrap().id, "n1");
    }
}

#[test]
fn a_library_that_empties_gives_the_focus_to_the_bar() {
    let (mut f, _) = in_films();
    f.on_library("films", Result::Ok(vec![]));
    assert_eq!((f.header, &f.header_tab), (true, &lib("films")));
    // The library itself is gone from the server.
    f.on_home(Result::Ok(HomeData {
        libraries: vec![item("shows", "CollectionFolder")],
        ..home_data()
    }));
    assert_eq!((&f.tab, &f.header_tab), (&Tab::Home, &Tab::Home));
    assert!(f.header);
}

#[test]
fn home_does_not_take_the_focus_from_who_moved_on() {
    let a = signed_in();
    let (mut f, _) = Fin::open(&a);
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
    // To the account button before the libraries are known.
    press(&mut f, &a, &[Right, Right]);
    assert_eq!(f.header_tab, Tab::Account);
    f.on_home(Result::Ok(home_data()));
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Account));
}

#[test]
fn another_account_starts_on_its_home() {
    let (mut f, mut a) = in_films();
    a.list.push(Account {
        user_id: "u2".into(),
        ..a.list[0].clone()
    });
    press(&mut f, &a, &[Up, Right, Right, Right, Ok]);
    assert_eq!(
        press(&mut f, &a, &[Down, Ok, Ok]),
        [FinEffect::SwitchAccount(1), FinEffect::LoadHome]
    );
    assert_eq!((&f.tab, f.pages.len()), (&Tab::Home, 0));
    // A late answer for the account before is not shown.
    f.on_library("films", Result::Ok(movies(&["f0"])));
    assert!(f.pages.is_empty());
    f.on_home(Result::Ok(home_data()));
    assert_eq!(f.focused_item().unwrap().id, "n1");
}

#[test]
fn first_open_connects_and_signs_in() {
    let none = Accounts::default();
    let (mut f, eff) = Fin::open(&none);
    assert_eq!(eff, vec![FinEffect::Discover]);
    f.on_discovered(vec![Server {
        id: "1".into(),
        name: "Den".into(),
        address: "http://10.0.0.5:8096".into(),
    }]);
    let eff = f.handle(Ok, &none);
    assert!(matches!(&eff[..], [FinEffect::QuickConnect(s)] if s.name == "Den"));
    f.handle(Ok, &none); // "Use a password"
    assert!(f.text_mode());
    type_text(&mut f, &none, "ok");
    assert!(submit(&mut f, &none).is_empty());
    type_text(&mut f, &none, "pw");
    let eff = submit(&mut f, &none);
    assert!(
        matches!(&eff[0], FinEffect::Login { user, password, .. } if user == "ok" && password == "pw")
    );
    let typed = |f: &Fin| match f.screen() {
        Some(Screen::SignIn { osk, busy, .. }) => (osk.text().to_string(), *busy),
        _ => panic!("not signing in"),
    };
    // Back gives up waiting. What was typed stays, also when the server is
    // off, until it is wrong.
    f.handle(Back, &none);
    assert_eq!(typed(&f), ("pw".into(), false));
    submit(&mut f, &none);
    assert!(f.on_login(Err("Can't reach".into())).is_empty());
    assert_eq!(typed(&f), ("pw".into(), false));
    submit(&mut f, &none);
    assert!(f.on_login(Err(WRONG_PASSWORD.into())).is_empty());
    assert!(f.error.is_some() && typed(&f).0.is_empty());
    assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
    assert!(matches!(f.screen(), Some(Screen::Browse)));
}

#[test]
fn manual_address() {
    let none = Accounts::default();
    let (mut f, _) = Fin::open(&none);
    f.on_discovered(vec![]);
    f.handle(Ok, &none); // "Enter address"
    type_text(&mut f, &none, "nas");
    let eff = submit(&mut f, &none);
    assert!(matches!(&eff[..], [FinEffect::QuickConnect(s)] if s.address == "http://nas:8096"));
    assert!(
        matches!(f.screen(), Some(Screen::QuickConnect { server, .. }) if server.address == "http://nas:8096")
    );
    // A mistake in it needs no typing from the start.
    f.on_quick_code(Err("Can't reach".into()));
    f.handle(Back, &none);
    assert!(matches!(f.screen(), Some(Screen::Address { osk, .. }) if osk.text() == "nas"));
}

/// The Quick Connect screen of a server found on the network.
fn at_quick_connect(none: &Accounts) -> Fin {
    let (mut f, _) = Fin::open(none);
    f.on_discovered(vec![Server {
        id: "1".into(),
        name: "Den".into(),
        address: "http://10.0.0.5:8096".into(),
    }]);
    f.handle(Ok, none);
    f
}

#[test]
fn quick_connect_signs_in_and_makes_new_codes() {
    let none = Accounts::default();
    let mut f = at_quick_connect(&none);
    f.on_quick_code(Result::Ok("123456".into()));
    assert!(
        matches!(f.screen(), Some(Screen::QuickConnect { code: Scan::Done(c), .. }) if c[0] == "123456")
    );
    // Expired: OK asks for another one, Right goes to the password.
    f.on_quick_code(Err("The code has expired".into()));
    assert!(matches!(
        &f.handle(Ok, &none)[..],
        [FinEffect::QuickConnect(_)]
    ));
    f.on_quick_code(Err("The code has expired".into()));
    f.handle(Right, &none);
    assert!(f.handle(Ok, &none).is_empty());
    assert!(matches!(f.screen(), Some(Screen::SignIn { .. })));
    // Back returns to the code, and from there to the servers.
    f.handle(Back, &none);
    assert!(matches!(f.screen(), Some(Screen::QuickConnect { .. })));
    assert_eq!(f.handle(Back, &none), vec![FinEffect::QuickConnectStop]);
    assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
    // Approved.
    f.handle(Ok, &none);
    f.on_quick_code(Result::Ok("654321".into()));
    assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
    assert!(matches!(f.screen(), Some(Screen::Browse)));
}

#[test]
fn quick_connect_off_asks_for_the_password() {
    let none = Accounts::default();
    let mut f = at_quick_connect(&none);
    f.on_quick_off();
    assert!(matches!(f.screen(), Some(Screen::SignIn { .. })));
    f.handle(Back, &none);
    assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
    // Chosen before the server answered: what was typed stays.
    f.handle(Ok, &none);
    f.handle(Ok, &none);
    type_text(&mut f, &none, "kat");
    f.on_quick_off();
    assert!(matches!(f.screen(), Some(Screen::SignIn { osk, .. }) if osk.text() == "kat"));
    f.handle(Back, &none);
    assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
}

#[cfg(feature = "plex")]
#[test]
fn plex_sign_in_with_a_code() {
    let none = Accounts::default();
    let (mut f, _) = Fin::open(&none);
    f.on_discovered(vec![]);
    // Up to the switch, over to Plex, down to "Sign in with Plex".
    f.handle(Up, &none);
    assert_eq!(f.handle(Right, &none), vec![FinEffect::DiscoverPlex]);
    assert!(matches!(
        f.screen(),
        Some(Screen::Connect {
            backend: Backend::Plex,
            ..
        })
    ));
    // A server found on the network is offered under "Sign in".
    f.on_discovered_for(
        Backend::Plex,
        vec![Server {
            id: "m1".into(),
            name: "Den".into(),
            address: "http://10.0.0.9:32400".into(),
        }],
    );
    // Jellyfin's late answer does not land on the Plex side.
    f.on_discovered(vec![]);
    f.handle(Down, &none);
    f.handle(Down, &none);
    assert_eq!(
        f.handle(Ok, &none),
        vec![FinEffect::PlexAddress("http://10.0.0.9:32400".into())]
    );
    f.handle(Up, &none);
    assert_eq!(f.handle(Ok, &none), vec![FinEffect::PlexPin]);
    f.on_plex_pin(Result::Ok("A1B2".into()));
    assert!(matches!(f.screen(), Some(Screen::PlexLink { code: Scan::Done(c) }) if c[0] == "A1B2"));
    let server = |name: &str| PlexServer {
        name: name.into(),
        id: "s1".into(),
        token: "t".into(),
        addresses: vec!["http://10.0.0.9:32400".into()],
        owned: true,
    };
    // Two servers: pick one.
    let eff = f.on_plex_linked(Result::Ok((
        "u".into(),
        "kat".into(),
        "cloud".into(),
        vec![server("Den"), server("Office")],
    )));
    assert!(eff.is_empty());
    f.handle(Down, &none);
    assert!(matches!(
        &f.handle(Ok, &none)[0],
        FinEffect::PlexUse { server, user_name, .. } if server.name == "Office" && user_name == "kat"
    ));
    // Can't reach it: the list again, with the error.
    f.on_login(Err("Can't reach Office".into()));
    assert!(matches!(
        f.screen(),
        Some(Screen::PlexServers { busy: false, .. })
    ));
    assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
}

#[cfg(feature = "plex")]
#[test]
fn plex_code_backs_out_and_retries() {
    let none = Accounts::default();
    let (mut f, _) = Fin::open(&none);
    f.handle(Up, &none);
    f.handle(Ok, &none); // the switch: Plex
    f.handle(Down, &none);
    f.handle(Ok, &none);
    // One server is used straight away.
    f.on_plex_pin(Result::Ok("ZZZZ".into()));
    f.on_plex_pin(Err("The code expired".into()));
    assert_eq!(
        f.handle(Ok, &none),
        vec![FinEffect::PlexStop, FinEffect::PlexPin]
    );
    let back = f.handle(Back, &none);
    assert_eq!(back[0], FinEffect::PlexStop);
    assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
    // A Plex address goes straight to the server (no user name).
    f.handle(Down, &none);
    f.handle(Ok, &none);
    type_text(&mut f, &none, "10.0.0.9");
    assert_eq!(
        submit(&mut f, &none),
        vec![FinEffect::PlexAddress("http://10.0.0.9:32400".into())]
    );
}

#[test]
fn switch_between_jellyfin_and_plex() {
    let mut a = signed_in();
    a.add(crate::jellyfin::Account {
        backend: Backend::Plex,
        server: "http://10.0.0.9:32400".into(),
        user_id: "p1".into(),
        ..Default::default()
    });
    a.active = 0;
    assert!(header_switch(&a));
    let (mut f, _) = Fin::open(&a);
    f.on_home(Result::Ok(HomeData::default()));
    // No rows: the bar has focus. After Home, the (no) libraries and Search
    // comes the switch, then the account button.
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
    assert_eq!(
        press(&mut f, &a, &[Right, Right, Ok]),
        vec![FinEffect::SwitchAccount(1), FinEffect::LoadHome]
    );
    f.handle(Right, &a);
    f.handle(Ok, &a);
    assert!(matches!(f.screen(), Some(Screen::Settings { .. })));
}

#[test]
fn browse_rows_play_and_open() {
    let a = signed_in();
    let (mut f, eff) = Fin::open(&a);
    assert_eq!(eff, vec![FinEffect::LoadHome]);
    let mut ep = item("e1", "Episode");
    ep.position = 100.0;
    f.on_home(Result::Ok(HomeData {
        resume: vec![ep.clone()],
        next_up: vec![],
        libraries: vec![item("lib", "CollectionFolder")],
        latest: vec![("Movies".into(), vec![item("m1", "Movie")])],
    }));
    assert_eq!(f.rows().len(), 3);
    assert_eq!(
        f.handle(Ok, &a),
        vec![FinEffect::Play {
            item: Box::new(ep),
            from_start: false
        }]
    );
    // Libraries row → library grid.
    f.handle(Down, &a);
    assert_eq!(f.handle(Ok, &a), vec![FinEffect::LoadLibrary("lib".into())]);
    f.on_library(
        "lib",
        Result::Ok(vec![item("s1", "Series"), item("m2", "Movie")]),
    );
    f.handle(Down, &a);
    assert_eq!(
        f.handle(Ok, &a),
        vec![
            FinEffect::LoadSeasons("s1".into()),
            FinEffect::LoadItem("s1".into())
        ]
    );
    let mut s1 = item("se1", "Season");
    s1.played = true;
    let eff = f.on_seasons("s1", Result::Ok(vec![s1, item("se2", "Season")]));
    assert_eq!(
        eff,
        vec![FinEffect::LoadEpisodes {
            series: "s1".into(),
            season: "se2".into()
        }]
    );
    f.on_episodes("se2", Result::Ok(vec![item("x1", "Episode")]));
    f.handle(Down, &a);
    assert!(matches!(&f.handle(Ok, &a)[0], FinEffect::Play { item, .. } if item.id == "x1"));
    // Back ×3: Series → library → its tab → close.
    f.handle(Back, &a);
    assert!(matches!(f.screen(), Some(Screen::Browse)));
    assert_eq!((&f.tab, f.header), (&lib("lib"), false));
    f.handle(Back, &a);
    assert!(f.header);
    assert_eq!(f.handle(Back, &a), vec![FinEffect::Close]);
}

#[test]
fn home_refresh_keeps_focus_on_a_remaining_card() {
    let a = signed_in();
    let (mut f, _) = Fin::open(&a);
    let mut data = HomeData {
        resume: vec![begun("m1", "Movie"), begun("m2", "Movie")],
        ..Default::default()
    };
    f.on_home(Result::Ok(data.clone()));
    f.handle(Right, &a);
    assert_eq!(f.focused_item().unwrap().id, "m2");
    data.resume.pop();
    f.on_home(Result::Ok(data));
    assert_eq!(f.focused_item().unwrap().id, "m1");
    assert!(matches!(&f.handle(Ok, &a)[..], [FinEffect::Play { item, .. }] if item.id == "m1"));
}

#[test]
fn details_actions() {
    let labels =
        |i: &Item| -> Vec<&str> { detail_actions(i).into_iter().map(|a| a.label(i)).collect() };
    let mut m = item("m", "Movie");
    assert_eq!(labels(&m), ["Play", "Mark as watched", "Favorite"]);
    m.position = 600.0;
    m.played = true;
    m.favorite = true;
    assert_eq!(
        labels(&m),
        [
            "Resume",
            "Play from start",
            "Mark as unwatched",
            "Remove from favorites"
        ]
    );
    let mut e = item("e", "Episode");
    e.series_id = "s".into();
    assert_eq!(
        labels(&e),
        ["Play", "Mark as watched", "Favorite", "Go to series"]
    );
    assert_eq!(
        labels(&item("s", "Series")),
        ["Episodes", "Mark as watched", "Favorite"]
    );
}

fn page(f: &Fin) -> &Details {
    match f.screen() {
        Some(Screen::Details(page)) => page,
        other => panic!("no title page: {other:?}"),
    }
}

fn mark(id: &str, flag: Flag, on: bool) -> FinEffect {
    FinEffect::Mark {
        id: id.into(),
        flag,
        on,
    }
}

/// The page of the half-watched film "half", opened from Home's Continue
/// watching (half, other). The focus is on the watched switch. "half" is
/// in the open library as well.
fn on_a_page() -> (Fin, Accounts) {
    let (mut f, a) = in_films();
    f.on_library("films", Result::Ok(vec![begun("half", "Movie")]));
    f.on_home(Result::Ok(HomeData {
        resume: vec![begun("half", "Movie"), begun("other", "Movie")],
        ..home_data()
    }));
    press(&mut f, &a, &[Up, Left, Ok, Up]);
    assert_eq!(f.focused_item().unwrap().id, "half");
    assert_eq!(f.handle(Options, &a), page_loads("half", "half"));
    press(&mut f, &a, &[Right, Right]);
    assert_eq!(page(&f).focused(), DetailAction::Watched);
    (f, a)
}

fn continue_ids(f: &Fin) -> Vec<String> {
    let row = f.rows().into_iter().find(|r| r.title == CONTINUE);
    row.map_or(Vec::new(), |r| r.items.into_iter().map(|i| i.id).collect())
}

#[test]
fn a_watched_switch_shows_everywhere_at_once() {
    let (mut f, a) = on_a_page();
    assert_eq!(f.handle(Ok, &a), [mark("half", Flag::Watched, true)]);
    assert!(page(&f).item.played);
    // Resume is gone, the focus stays on the switch.
    assert_eq!(page(&f).focused(), DetailAction::Watched);
    assert_eq!(
        detail_actions(&page(&f).item)[0].label(&page(&f).item),
        "Play"
    );
    assert_eq!(continue_ids(&f), ["other"]);
    let film = &f.pages["films"].items.items()[0];
    assert!(film.played && film.progress().is_none());
    // Old news, asked for before: the switch stays.
    f.on_item(&begun("half", "Movie"), &About::default());
    f.on_library("films", Result::Ok(vec![begun("half", "Movie")]));
    assert!(page(&f).item.played);
    assert!(f.pages["films"].items.items()[0].played);
    // Confirmed: the rest loads again.
    let again = f.on_marked("half", Flag::Watched, Result::Ok(()));
    assert_eq!(
        again,
        [FinEffect::LoadHome, FinEffect::LoadItem("half".into())]
    );
    // Its card is gone from the row, the next one has the focus.
    f.handle(Back, &a);
    assert_eq!(f.focused_item().unwrap().id, "other");
    // From now on the server's word counts.
    f.on_library("films", Result::Ok(vec![begun("half", "Movie")]));
    assert!(!f.pages["films"].items.items()[0].played);
}

#[test]
fn a_switch_that_fails_goes_back() {
    let (mut f, a) = on_a_page();
    f.handle(Ok, &a);
    let effects = f.on_marked("half", Flag::Watched, Err("No network".into()));
    assert_eq!(effects[0], FinEffect::Toast("Not saved. No network".into()));
    assert!(!page(&f).item.played);
    assert_eq!(page(&f).item.position, 600.0);
    assert_eq!(f.pages["films"].items.items()[0].position, 600.0);
    assert_eq!(continue_ids(&f), ["half", "other"]);
    // Back to the card it was opened from.
    f.handle(Back, &a);
    assert_eq!(f.focused_item().unwrap().id, "half");
    // The same for a favorite.
    f.handle(Options, &a);
    press(&mut f, &a, &[Right, Right, Right, Ok]);
    assert!(page(&f).item.favorite);
    f.on_marked("half", Flag::Favorite, Err("No network".into()));
    assert!(!page(&f).item.favorite);
    assert_eq!(page(&f).item.position, 600.0);
}

#[test]
fn quick_presses_end_on_the_last_one() {
    let (mut f, a) = on_a_page();
    assert_eq!(f.handle(Ok, &a), [mark("half", Flag::Watched, true)]);
    // Two more while the first is on its way: nothing to add.
    assert!(press(&mut f, &a, &[Ok, Ok]).is_empty());
    assert!(page(&f).item.played);
    // And a third one: that is asked for after the first.
    assert!(f.handle(Ok, &a).is_empty());
    assert!(!page(&f).item.played);
    assert_eq!(
        f.on_marked("half", Flag::Watched, Result::Ok(())),
        [mark("half", Flag::Watched, false)]
    );
    assert!(!page(&f).item.played);
    // It fails: what the server said yes to counts.
    let effects = f.on_marked("half", Flag::Watched, Err("No network".into()));
    assert!(matches!(&effects[0], FinEffect::Toast(_)));
    assert!(page(&f).item.played);
    // Pressed back before the first one failed: as it was, all is well.
    let (mut f, a) = on_a_page();
    press(&mut f, &a, &[Ok, Ok]);
    let effects = f.on_marked("half", Flag::Watched, Err("No network".into()));
    assert_eq!(effects[0], FinEffect::LoadHome);
    assert_eq!(page(&f).item.position, 600.0);
    // Watched and favorite do not wait for each other.
    assert_eq!(
        press(&mut f, &a, &[Ok, Right, Ok]),
        [
            mark("half", Flag::Watched, true),
            mark("half", Flag::Favorite, true)
        ]
    );
    // One that fails leaves the other alone.
    f.on_marked("half", Flag::Favorite, Result::Ok(()));
    f.on_marked("half", Flag::Watched, Err("No network".into()));
    assert!(page(&f).item.favorite && !page(&f).item.played);
}

#[test]
fn another_accounts_switch_is_forgotten() {
    let (mut f, a) = on_a_page();
    f.handle(Ok, &a);
    f.on_login(Result::Ok(()));
    assert!(
        f.on_marked("half", Flag::Watched, Err("No network".into()))
            .is_empty()
    );
}

#[test]
fn a_page_fills_in_and_keeps_its_button() {
    let (mut f, a) = on_a_page();
    let about = About {
        genres: vec!["Drama".into()],
        ..About::default()
    };
    // Watched on another device by now.
    let fresh = Item {
        played: true,
        overview: "New".into(),
        ..item("half", "Movie")
    };
    f.on_item(&fresh, &about);
    assert_eq!(page(&f).about, about);
    assert_eq!(page(&f).item.overview, "New");
    assert_eq!(page(&f).focused(), DetailAction::Watched);
    // An answer for another page changes nothing here.
    f.on_item(&item("n1", "Movie"), &About::default());
    assert_eq!(page(&f).about, about);
    // The first button is still a press or two away, and no further.
    press(&mut f, &a, &[Left, Left, Left]);
    assert_eq!(page(&f).focused(), DetailAction::Play);
}

#[test]
fn similar_titles_open_and_return() {
    let (mut f, a) = on_a_page();
    // Nothing there yet: the buttons keep the focus.
    f.handle(Down, &a);
    assert!(!page(&f).in_titles);
    f.on_similar("other", &movies(&["x"]));
    assert!(page(&f).titles.items().is_empty());
    f.on_similar("half", &[item("a", "Movie"), item("b", "Series")]);
    press(&mut f, &a, &[Down, Right, Right]);
    assert_eq!((page(&f).in_titles, page(&f).col), (true, 1));
    f.handle(Left, &a);
    assert_eq!(f.handle(Ok, &a), page_loads("a", "a"));
    assert!(!page(&f).in_titles);
    // Watched there: its poster here shows it.
    press(&mut f, &a, &[Right, Ok, Back]);
    assert!(page(&f).titles.items()[0].played);
    assert_eq!((page(&f).in_titles, page(&f).col), (true, 0));
    // A series opens its seasons.
    press(&mut f, &a, &[Right, Ok]);
    assert!(matches!(f.screen(), Some(Screen::Series { series, .. }) if series.id == "b"));
    f.handle(Back, &a);
    assert_eq!((page(&f).in_titles, page(&f).col), (true, 1));
    // Up: the button it came from.
    f.handle(Up, &a);
    assert_eq!(page(&f).focused(), DetailAction::Watched);
    // An episode asks for titles like its series.
    let mut e = item("e", "Episode");
    e.series_id = "s".into();
    assert_eq!(f.open_details(e), page_loads("e", "s"));
}

fn episode(id: &str) -> Item {
    Item {
        series_id: "s".into(),
        ..begun(id, "Episode")
    }
}

#[test]
fn a_series_has_a_watched_switch_above_its_seasons() {
    let (mut f, a) = at_home();
    f.open_series(item("s", "Series"));
    let area = |f: &Fin| match f.screen() {
        Some(Screen::Series { area, seasons, .. }) => series_area(*area, seasons),
        _ => panic!("no series"),
    };
    // It loads: the button shows the focus, but a double OK on the card
    // that led here does not mark a whole series.
    assert_eq!(area(&f), SeriesArea::Button);
    f.on_seasons("s", Err("No network".into()));
    assert_eq!(area(&f), SeriesArea::Button);
    assert_eq!(f.handle(Ok, &a), [FinEffect::LoadSeasons("s".into())]);
    f.on_seasons("s", Result::Ok(vec![item("s1", "Season")]));
    assert_eq!(area(&f), SeriesArea::Seasons);
    f.on_episodes("s1", Result::Ok(vec![episode("e1"), episode("e2")]));
    // Up from the episodes, one press at a time.
    press(&mut f, &a, &[Down, Down]);
    assert_eq!(area(&f), SeriesArea::Episodes);
    for want in [
        SeriesArea::Episodes,
        SeriesArea::Seasons,
        SeriesArea::Button,
        SeriesArea::Button,
    ] {
        f.handle(Up, &a);
        assert_eq!(area(&f), want);
    }
    assert_eq!(f.handle(Ok, &a), [mark("s", Flag::Watched, true)]);
    let played = |f: &Fin| match f.screen() {
        Some(Screen::Series {
            series, episodes, ..
        }) => (series.played, episodes.items().iter().all(|e| e.played)),
        _ => panic!("no series"),
    };
    assert_eq!(played(&f), (true, true));
    assert_eq!(
        f.on_marked("s", Flag::Watched, Result::Ok(())),
        [
            FinEffect::LoadHome,
            FinEffect::LoadItem("s".into()),
            FinEffect::LoadEpisodes {
                series: "s".into(),
                season: "s1".into()
            }
        ]
    );
    // And one that fails.
    f.handle(Ok, &a);
    assert_eq!(played(&f), (false, false));
    f.on_marked("s", Flag::Watched, Err("No network".into()));
    assert_eq!(played(&f), (true, true));
    f.handle(Down, &a);
    assert_eq!(area(&f), SeriesArea::Seasons);
}

#[test]
fn ok_does_not_mark_a_series_while_it_loads() {
    let (mut f, a) = at_home();
    f.open_series(item("s", "Series"));
    assert!(press(&mut f, &a, &[Ok, Down]).is_empty());
    // Without any seasons the switch is what is left.
    f.on_seasons("s", Result::Ok(vec![]));
    assert_eq!(f.handle(Ok, &a), [mark("s", Flag::Watched, true)]);
    assert!(f.handle(Back, &a).is_empty());
    assert_eq!(f.focused_item().unwrap().id, "n1");
}

#[test]
fn only_continue_watching_and_next_up_play_right_away() {
    let (mut f, a) = at_home();
    // Without them, "Latest in films" is the second row.
    f.on_home(Result::Ok(HomeData {
        next_up: vec![],
        ..home_data()
    }));
    f.handle(Down, &a);
    assert_eq!(f.handle(Ok, &a), page_loads("m1", "m1"));
}

#[test]
fn accounts_menu() {
    let mut a = signed_in();
    a.add(Account {
        server: "http://s:8096".into(),
        user_id: "u2".into(),
        token: "t2".into(),
        ..Account::default()
    });
    let (mut f, _) = Fin::open(&a);
    f.on_home(Result::Ok(HomeData::default()));
    assert!(f.header, "an empty Home leaves the focus in the bar");
    press(&mut f, &a, &[Right, Right, Ok]);
    assert!(matches!(
        f.screen(),
        Some(Screen::Settings { index: 1, .. })
    ));
    f.handle(Ok, &a); // menu of account 1
    assert_eq!(
        f.handle(Down, &a)
            .into_iter()
            .chain(f.handle(Ok, &a))
            .collect::<Vec<_>>(),
        vec![FinEffect::SetIncognito(1, true)]
    );
    f.handle(Up, &a);
    f.handle(Ok, &a);
    assert_eq!(
        f.handle(Ok, &a),
        vec![FinEffect::SwitchAccount(0), FinEffect::LoadHome]
    );
    assert!(matches!(f.screen(), Some(Screen::Browse)));
    // After the accounts (the screen opens on the active one, 1):
    // Add account, then playback settings.
    press(&mut f, &a, &[Right, Right, Ok]);
    f.handle(Down, &a);
    assert_eq!(f.handle(Down, &a), vec![]);
    assert_eq!(f.handle(Ok, &a), vec![FinEffect::ToggleAutoplay]);
    f.handle(Down, &a);
    assert_eq!(f.handle(Left, &a), vec![FinEffect::CountdownStep(-1)]);
    assert_eq!(f.handle(Right, &a), vec![FinEffect::CountdownStep(1)]);
    assert_eq!(f.handle(Down, &a), vec![]);
    assert_eq!(f.handle(Ok, &a), vec![FinEffect::SkipStep(1)]);
    assert_eq!(f.handle(Down, &a), vec![], "it is the last row");
    f.handle(Up, &a);
    f.handle(Up, &a);
    f.handle(Up, &a);
    assert_eq!(f.handle(Ok, &a), vec![FinEffect::Discover]);
}

#[test]
fn failed_home_retries_on_ok() {
    let a = signed_in();
    let (mut f, _) = Fin::open(&a);
    f.on_home(Err("Can't reach the server".into()));
    // The focus shows on Home's tab, whatever is pressed.
    f.handle(Down, &a);
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
    assert_eq!(f.handle(Ok, &a), vec![FinEffect::LoadHome]);
    assert!(matches!(f.home, Scan::Busy));
    // The app tries by itself as well: nothing moves.
    f.handle(Right, &a);
    f.on_home(Err("Can't reach the server".into()));
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Search));
}

#[test]
fn an_expired_sign_in_is_renewed_on_the_same_server() {
    let (mut f, a) = at_home();
    let den = Server {
        id: String::new(),
        name: "Den".into(),
        address: "http://10.0.0.5:8096".into(),
    };
    f.open_details(item("m1", "Movie"));
    f.on_expired(den.clone());
    assert!(matches!(f.stack.as_slice(), [Screen::Browse]));
    assert!(matches!(&f.home, Scan::Failed(e) if e == EXPIRED) && f.header);
    // Asking again and again would only look like an attack.
    assert!(f.retry().is_empty());
    for _ in 0..2 {
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::QuickConnect(den.clone())]);
        f.handle(Back, &a);
        assert!(matches!(f.stack.as_slice(), [Screen::Browse]));
    }
    f.handle(Ok, &a);
    assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
    assert!(!f.is_expired());
    // The server went away in the meantime: OK asks again, as the page says.
    f.on_expired(den);
    f.on_home(Err("off".into()));
    assert!(!f.is_expired());
    assert_eq!(f.handle(Ok, &a), vec![FinEffect::LoadHome]);
}

#[test]
fn what_did_not_load_is_asked_for_again() {
    let (mut f, _) = in_films();
    assert!(f.retry().is_empty());
    f.pages.values_mut().next().unwrap().items = Scan::Failed("off".into());
    assert!(matches!(f.retry()[..], [FinEffect::LoadLibrary(_)]));
    f.open_series(item("s1", "Series"));
    assert!(f.retry().is_empty());
    f.on_seasons("s1", Err("off".into()));
    assert_eq!(f.retry(), vec![FinEffect::LoadSeasons("s1".into())]);
    f.on_seasons("s1", Result::Ok(vec![item("se1", "Season")]));
    f.on_episodes("se1", Err("off".into()));
    assert!(matches!(&f.retry()[..], [FinEffect::LoadEpisodes { season, .. }] if season == "se1"));
    // A page that opened with what the card knew gets the rest later.
    let eff = f.open_details(item("m1", "Movie"));
    assert_eq!(f.retry(), eff);
    f.on_similar("m1", &[]);
    assert!(f.retry().is_empty());
}

#[test]
fn a_series_is_once_in_continue_watching() {
    // The most recent episode stays, the other half-watched ones of the
    // same show go.
    let ep = |id: &str, series: &str| {
        let mut e = begun(id, "Episode");
        e.series_id = series.into();
        e
    };
    let d = HomeData {
        resume: vec![
            ep("s1e3", "show1"),
            begun("film", "Movie"),
            ep("s1e2", "show1"),
            ep("x2", "show2"),
        ],
        ..Default::default()
    };
    let ids: Vec<String> = d.rows()[0].items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(ids, ["s1e3", "film", "x2"]);
}

#[test]
fn a_refresh_after_watching_keeps_the_focus() {
    let item = |id: &str| begun(id, "Movie");
    let data = |resume: &[&str], next: &[&str]| HomeData {
        resume: resume.iter().map(|i| item(i)).collect(),
        next_up: next.iter().map(|i| item(i)).collect(),
        ..HomeData::default()
    };
    let accounts = Accounts::default();
    let (mut f, _) = Fin::open(&accounts);
    f.stack = vec![Screen::Browse];
    f.on_home(Result::Ok(data(&["a", "b", "c"], &["x", "y"])));
    f.handle(Action::Right, &accounts);
    f.handle(Action::Right, &accounts);
    assert_eq!(f.focused_item().unwrap().id, "c");
    // The one just watched moves to the front, the focus goes with it.
    f.on_home(Result::Ok(data(&["c", "a", "b"], &["x", "y"])));
    assert_eq!(f.focused_item().unwrap().id, "c");
    // Watched to the end: its neighbour gets the focus.
    f.on_home(Result::Ok(data(&["a", "b"], &["x", "y"])));
    assert!(f.focused_item().is_some());
    // The row above is gone: still on the same title.
    f.handle(Action::Down, &accounts);
    f.handle(Action::Right, &accounts);
    assert_eq!(f.focused_item().unwrap().id, "y");
    f.on_home(Result::Ok(data(&[], &["x", "y"])));
    assert_eq!(f.focused_item().unwrap().id, "y");
}

/// A collection opened from the films: c1 and c3 watched, a series last.
fn on_a_collection() -> (Fin, Accounts) {
    let (mut f, a) = in_films();
    let mut films = movies(&["f0"]);
    films.push(item("box", "BoxSet"));
    f.on_library("films", Result::Ok(films));
    assert_eq!(
        press(&mut f, &a, &[Right, Ok]),
        [
            FinEffect::LoadItem("box".into()),
            FinEffect::LoadCollection("box".into())
        ]
    );
    (f, a)
}

fn in_the_box() -> Vec<Item> {
    let mut list = movies(&["c1", "c2", "c3"]);
    list[0].played = true;
    list[2].played = true;
    list.push(item("s", "Series"));
    list
}

fn plays(effects: &[FinEffect]) -> &str {
    match effects {
        [
            FinEffect::Play {
                item,
                from_start: false,
            },
        ] => &item.id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_collection_plays_its_next_film() {
    let (mut f, a) = on_a_collection();
    // Before its films are here: no switch under a second press.
    assert_eq!(page(&f).focused(), DetailAction::Play);
    assert!(f.handle(Ok, &a).is_empty());
    f.on_collection("box", Result::Ok(in_the_box()));
    assert_eq!(plays(&f.handle(Ok, &a)), "c2");
    // The label is about that film.
    let mut list = in_the_box();
    list[1].position = 600.0;
    f.on_collection("box", Result::Ok(list.clone()));
    assert_eq!(page(&f).label(DetailAction::Play), "Resume");
    // All watched: from the first one.
    list.iter_mut().for_each(|i| i.set(Flag::Watched, true));
    f.on_collection("box", Result::Ok(list));
    assert_eq!(plays(&f.handle(Ok, &a)), "c1");
    // Only series: nothing to play.
    f.on_collection("box", Result::Ok(vec![item("s", "Series")]));
    assert_eq!(page(&f).actions()[0], DetailAction::Watched);
}

#[test]
fn a_collections_titles_open_and_return() {
    let (mut f, a) = on_a_collection();
    f.on_collection("box", Result::Ok(in_the_box()));
    assert_eq!(
        press(&mut f, &a, &[Down, Right, Ok]),
        page_loads("c2", "c2")
    );
    f.handle(Back, &a);
    assert_eq!((page(&f).in_titles, page(&f).col), (true, 1));
    // Watching reloads it, and the focus stays on its poster.
    assert!(
        f.after_watching()
            .contains(&FinEffect::LoadCollection("box".into()))
    );
    f.on_collection("box", Result::Ok(in_the_box()[1..].to_vec()));
    assert_eq!((page(&f).in_titles, page(&f).col), (true, 0));
    press(&mut f, &a, &[Right, Right, Ok]);
    assert!(matches!(f.screen(), Some(Screen::Series { series, .. }) if series.id == "s"));
    press(&mut f, &a, &[Back, Back]);
    assert_eq!((f.library().unwrap().index, f.header), (1, false));
}

#[test]
fn a_collection_that_does_not_load_can_be_tried_again() {
    let (mut f, a) = on_a_collection();
    f.on_collection("box", Err("Can't reach the server".into()));
    assert_eq!(page(&f).focused(), DetailAction::Retry);
    assert_eq!(f.handle(Ok, &a), [FinEffect::LoadCollection("box".into())]);
    assert_eq!(page(&f).focused(), DetailAction::Play);
}

#[test]
fn marking_a_collection_marks_its_films() {
    let (mut f, a) = on_a_collection();
    f.on_collection("box", Result::Ok(in_the_box()));
    let played = |f: &Fin| {
        let titles = page(f).titles.items().iter();
        titles.map(|i| i.played).collect::<Vec<_>>()
    };
    assert_eq!(
        press(&mut f, &a, &[Right, Ok]),
        [mark("box", Flag::Watched, true)]
    );
    assert!(page(&f).item.played);
    assert_eq!(played(&f), [true; 4]);
    f.on_marked("box", Flag::Watched, Err("No connection".into()));
    assert!(!page(&f).item.played);
    assert_eq!(played(&f), [true, false, true, false]);
    // A favorite collection says nothing about its films.
    press(&mut f, &a, &[Right, Ok]);
    assert!(page(&f).item.favorite && !page(&f).titles.items()[0].favorite);
}

fn found(rows: &[(&str, &[&str])]) -> Vec<Row> {
    rows.iter()
        .map(|(title, ids)| Row {
            title: (*title).into(),
            items: movies(ids),
            libraries: false,
        })
        .collect()
}

fn search(text: &str, typing: bool) -> FinEffect {
    FinEffect::Search {
        text: text.into(),
        typing,
    }
}

/// The search page with "ab" typed, from `at_home`.
fn in_search() -> (Fin, Accounts) {
    let (mut f, a) = at_home();
    assert!(press(&mut f, &a, &[Up, Right, Right, Right, Ok]).is_empty());
    assert!(f.tab == Tab::Search && f.text_mode());
    assert_eq!(type_text(&mut f, &a, "ab"), [search("ab", true)]);
    (f, a)
}

/// Down until the keyboard is left.
fn to_results(f: &mut Fin, a: &Accounts) {
    for _ in 0..8 {
        if !f.search.in_results {
            f.handle(Down, a);
        }
    }
}

#[test]
fn search_shows_only_the_answer_to_what_is_typed() {
    let (mut f, a) = in_search();
    assert!(matches!(f.search.results, Scan::Busy));
    assert_eq!(type_text(&mut f, &a, "c"), [search("abc", true)]);
    f.on_search("ab", Result::Ok(found(&[("Films", &["old"])])));
    assert!(f.search.results.items().is_empty(), "an answer too late");
    f.on_search("abc", Result::Ok(found(&[("Films", &["x", "y"])])));
    assert_eq!(f.search.results.items().len(), 1);
    // Too short to look for.
    assert!(press(&mut f, &a, &[Erase, Erase]).len() == 1);
    assert!(matches!(f.search.results, Scan::Idle));
    assert!(
        f.after_watching()
            .iter()
            .all(|e| !matches!(e, FinEffect::Search { .. }))
    );
}

#[test]
fn search_results_open_and_return() {
    let (mut f, a) = in_search();
    // Nothing to go to yet: the keyboard keeps the focus.
    to_results(&mut f, &a);
    assert!(!f.search.in_results && !f.header);
    let rows = found(&[("Films", &["x", "y"]), ("Episodes", &["e"])]);
    f.on_search("ab", Result::Ok(rows.clone()));
    to_results(&mut f, &a);
    assert!(f.search.in_results && !f.text_mode());
    assert_eq!(press(&mut f, &a, &[Right, Right, Ok]), page_loads("y", "y"));
    f.handle(Back, &a);
    assert_eq!(f.search.focused_item().unwrap().id, "y");
    // The same results again, or an error, change nothing.
    assert!(f.after_watching().contains(&search("ab", false)));
    f.on_search("ab", Result::Ok(rows));
    f.on_search("ab", Err("No connection".into()));
    assert_eq!(f.search.focused_item().unwrap().id, "y");
    press(&mut f, &a, &[Down, Down]);
    assert_eq!(f.search.focused_item().unwrap().id, "e");
    press(&mut f, &a, &[Up]);
    assert_eq!(f.search.focused_item().unwrap().id, "y");
    // Back: the keyboard, the bar, out. The text stays.
    press(&mut f, &a, &[Back]);
    assert!(!f.search.in_results && !f.header);
    press(&mut f, &a, &[Back]);
    assert_eq!((f.header, &f.header_tab), (true, &Tab::Search));
    press(&mut f, &a, &[Left, Ok, Up, Right, Ok]);
    assert_eq!(f.search.osk.text(), "ab");
    press(&mut f, &a, &[Back]);
    assert_eq!(f.handle(Back, &a), [FinEffect::Close]);
}

#[test]
fn new_results_start_at_the_first_one() {
    let (mut f, a) = in_search();
    f.on_search("ab", Result::Ok(found(&[("Films", &["x", "y"])])));
    to_results(&mut f, &a);
    press(&mut f, &a, &[Right, Back]);
    type_text(&mut f, &a, "c");
    f.on_search("abc", Result::Ok(found(&[("Films", &["w", "y"])])));
    to_results(&mut f, &a);
    assert_eq!(f.search.focused_item().unwrap().id, "w");
    // A failed search says so.
    press(&mut f, &a, &[Back]);
    type_text(&mut f, &a, "d");
    f.on_search("abcd", Err("No connection".into()));
    assert!(matches!(f.search.results, Scan::Failed(_)));
}
