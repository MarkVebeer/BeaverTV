//! `tube.rs` with made-up pages.

use super::*;
use crate::input::Action::*;
use crate::youtube::{Kind, Shelf};

fn tile(id: &str, kind: Kind) -> Tile {
    Tile {
        kind,
        id: id.into(),
        title: id.into(),
        channel_id: "UCabc".into(),
        ..Tile::default()
    }
}

fn page(rows: &[&[&str]]) -> Page {
    Page {
        shelves: rows
            .iter()
            .enumerate()
            .map(|(i, ids)| Shelf {
                title: format!("Row {i}"),
                tiles: ids.iter().map(|id| tile(id, Kind::Video)).collect(),
                ..Shelf::default()
            })
            .collect(),
        ..Page::default()
    }
}

const OUT: Ctx = Ctx {
    signed_in: false,
    accounts: 0,
    sponsorblock: true,
};
const IN: Ctx = Ctx {
    signed_in: true,
    accounts: 1,
    sponsorblock: true,
};
fn no(_: &str) -> bool {
    false
}

fn ok<T>(v: T) -> Result<T, String> {
    Result::Ok(v)
}

#[test]
fn opens_on_home_and_plays() {
    let (mut t, eff) = Tube::open(IN);
    assert_eq!(eff, vec![Effect::Load("FEwhat_to_watch".into())]);
    t.on_page(
        "FEwhat_to_watch",
        ok(page(&[&["aaaaaaaaaaa", "bbbbbbbbbbb"], &["ccccccccccc"]])),
    );
    assert!(!t.header);
    t.handle(Right, IN, &no);
    assert_eq!(t.focused().unwrap().id, "bbbbbbbbbbb");
    let e = t.handle(Ok, IN, &no);
    assert!(matches!(&e[0], Effect::Play { tile, from_start: false } if tile.id == "bbbbbbbbbbb"));
    // Down then Up keeps each row's place.
    t.handle(Down, IN, &no);
    t.handle(Up, IN, &no);
    assert_eq!(t.focused().unwrap().id, "bbbbbbbbbbb");
    // Up from the first row: the tabs; Back there closes.
    t.handle(Up, IN, &no);
    assert!(t.header);
    assert_eq!(t.handle(Back, IN, &no), vec![Effect::Close]);
}

#[test]
fn refreshed_history_preserves_the_selected_video() {
    let (mut t, _) = Tube::open(IN);
    t.on_page("FEwhat_to_watch", ok(page(&[&["a", "b", "c"]])));
    t.handle(Right, IN, &no);
    t.replace_page("FEwhat_to_watch", ok(page(&[&["new", "a", "b", "c"]])));
    assert_eq!(t.focused().unwrap().id, "b");
    t.open_page("UCchannel".into());
    t.replace_page(
        "FEwhat_to_watch",
        ok(page(&[&["newer", "new", "a", "b", "c"]])),
    );
    t.handle(Back, IN, &no);
    assert_eq!(t.focused().unwrap().id, "b");
}

#[test]
fn refresh_brings_new_videos_and_moves_to_the_first() {
    let (mut t, _) = Tube::open(IN);
    // Nothing to refresh yet.
    t.header = true;
    t.handle(Left, IN, &no);
    assert!(!t.on_refresh);
    t.on_page("FEwhat_to_watch", ok(page(&[&["a", "b"], &["c", "d"]])));
    t.header = false;
    t.handle(Down, IN, &no);
    t.handle(Right, IN, &no);
    t.handle(Back, IN, &no);
    t.handle(Left, IN, &no);
    assert!(t.header && t.on_refresh);
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::Refresh]);
    // The old list stays, and a second press asks for nothing.
    assert!(t.refreshing && t.has_rows());
    assert!(t.handle(Ok, IN, &no).is_empty());
    t.on_refreshed(page(&[&["kept"], &["x", "y"]]), 1);
    assert!(!t.refreshing && !t.header && !t.on_refresh);
    assert_eq!(t.focused().unwrap().id, "x");

    // Gone on to a video meanwhile: the focus is left alone.
    t.handle(Right, IN, &no);
    t.handle(Back, IN, &no);
    t.handle(Left, IN, &no);
    t.handle(Ok, IN, &no);
    t.handle(Down, IN, &no);
    assert_eq!(t.focused().unwrap().id, "y");
    t.on_refreshed(page(&[&["new"], &["z", "y"]]), 0);
    assert_eq!(t.focused().unwrap().id, "y");

    // Right goes back to the Home tab.
    t.handle(Back, IN, &no);
    t.handle(Left, IN, &no);
    t.handle(Right, IN, &no);
    assert_eq!((t.on_refresh, t.header_index), (false, 0));
    t.handle(Right, IN, &no);
    assert_eq!(t.header_index, 1);
}

#[test]
fn history_loads_again_each_time_it_is_opened() {
    let (mut t, _) = Tube::open(IN);
    t.on_page("FEhistory", ok(page(&[&["a", "b"]])));
    t.header = true;
    t.header_index = 2;
    assert_eq!(
        t.handle(Ok, IN, &no),
        vec![Effect::Load("FEhistory".into())]
    );
    assert!(!t.header && t.has_rows());
}

#[test]
fn tabs_load_once_and_ask_to_sign_in() {
    let (mut t, _) = Tube::open(OUT);
    t.on_page("FEwhat_to_watch", ok(Page::default()));
    assert!(t.header);
    t.handle(Right, OUT, &no);
    // Subscriptions signed out: the sign-in screen.
    assert_eq!(t.handle(Ok, OUT, &no), vec![Effect::SignInStart]);
    t.on_sign_in_code(ok((
        "WZY-WHH-FZQ".into(),
        "https://www.google.com/device".into(),
    )));
    assert_eq!(t.handle(Back, OUT, &no), vec![Effect::SignInStop]);
    // Signed in: Subscriptions loads, and only once.
    let (mut t, _) = Tube::open(IN);
    t.header = true;
    t.header_index = 1;
    assert_eq!(
        t.handle(Ok, IN, &no),
        vec![Effect::Load("FEsubscriptions".into())]
    );
    t.header = true;
    assert!(t.handle(Ok, IN, &no).is_empty());
    // The last pill is the account button: Settings.
    t.header = true;
    t.header_index = Section::ALL.len();
    t.handle(Ok, IN, &no);
    assert!(matches!(t.screen(), Some(Screen::Settings { .. })));
}

#[test]
fn ok_signs_in_again_when_the_sign_in_has_ended() {
    let (mut t, _) = Tube::open(IN);
    let failed = |e: &str| Err(e.to_string());
    t.on_page(feeds::HOME, failed("No internet"));
    assert_eq!(
        t.handle(Action::Ok, IN, &no),
        [Effect::Load(feeds::HOME.into())]
    );
    t.on_page(feeds::HOME, failed(SIGNED_OUT));
    for header in [true, false] {
        t.header = header;
        assert_eq!(t.handle(Action::Ok, IN, &no), [Effect::SignInStart]);
        assert_eq!(t.handle(Action::Back, IN, &no), [Effect::SignInStop]);
    }
    t.open_page("UCx".into());
    t.on_page("UCx", failed(SIGNED_OUT));
    assert_eq!(t.handle(Action::Ok, IN, &no), [Effect::SignInStart]);
}

#[test]
fn channels_and_playlists_open_pages() {
    let (mut t, _) = Tube::open(IN);
    let mut p = page(&[&[]]);
    p.shelves[0].tiles = vec![tile("UCxyz", Kind::Channel), tile("PLabc", Kind::Playlist)];
    t.on_page("FEwhat_to_watch", ok(p));
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::Load("UCxyz".into())]);
    t.handle(Back, IN, &no);
    t.handle(Right, IN, &no);
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::Load("VLPLabc".into())]);
    t.on_page("VLPLabc", ok(page(&[&["ddddddddddd"]])));
    assert!(
        matches!(&t.handle(Ok, IN, &no)[0], Effect::Play { tile, .. } if tile.id == "ddddddddddd")
    );
}

#[test]
fn video_menu() {
    let (mut t, _) = Tube::open(IN);
    t.on_page("FEwhat_to_watch", ok(page(&[&["aaaaaaaaaaa"]])));
    let resumable = |id: &str| id == "aaaaaaaaaaa";
    assert_eq!(
        t.handle(OkLong, IN, &resumable),
        vec![Effect::Details("aaaaaaaaaaa".into())]
    );
    // The menu button closes the menu and opens it again.
    t.handle(Options, IN, &resumable);
    assert!(matches!(t.stack.last(), Some(Screen::Browse)));
    t.handle(Options, IN, &resumable);
    // Play, Start over, Channel, Like, Dislike, Subscribe, Watch later.
    t.handle(Down, IN, &resumable);
    assert!(matches!(
        &t.handle(Ok, IN, &resumable)[0],
        Effect::Play {
            from_start: true,
            ..
        }
    ));
    t.handle(OkLong, IN, &resumable);
    t.on_details(
        "aaaaaaaaaaa",
        ok(Details {
            channel_id: "UCchan".into(),
            subscribed: true,
            ..Details::default()
        }),
    );
    for _ in 0..5 {
        t.handle(Down, IN, &resumable);
    }
    assert_eq!(
        t.handle(Ok, IN, &resumable),
        vec![Effect::Subscribe {
            channel_id: "UCchan".into(),
            on: false
        }]
    );
    // Signed out: no rating or subscribing.
    assert_eq!(
        menu_items(false, false),
        vec![MenuItem::Play, MenuItem::Channel]
    );
}

#[test]
fn search_results_are_a_channel_row_and_a_grid_of_videos() {
    let ids: Vec<String> = (0..10).map(|i| format!("v{i:010}")).collect();
    let mut main: Vec<Tile> = ids.iter().map(|i| tile(i, Kind::Video)).collect();
    main.insert(1, tile("UCchannel01", Kind::Channel));
    main.push(tile("shortshort1", Kind::Short));
    let reply = Page {
        shelves: vec![
            Shelf {
                title: "Search results for cats".into(),
                tiles: main,
                continuation: Some("next".into()),
                ..Shelf::default()
            },
            // YouTube's own extra rows: left out.
            Shelf {
                title: "Shorts".into(),
                tiles: vec![tile("shortshort2", Kind::Short)],
                ..Shelf::default()
            },
            Shelf {
                title: "People also watched".into(),
                tiles: vec![tile("othervideo1", Kind::Video)],
                ..Shelf::default()
            },
        ],
        ..Page::default()
    };
    let (found, more) = search_results(&reply);
    assert_eq!(found.len(), 11, "no Shorts, no other rows");
    assert_eq!(more.as_deref(), Some("next"));
    let p = search_layout(&found, more);
    let titles: Vec<&str> = p.shelves.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, [CHANNELS_ROW, "Videos", "", ""]);
    assert_eq!(p.shelves[1].tiles.len(), SEARCH_COLS);
    assert_eq!(p.shelves[3].tiles.len(), 2);
    assert_eq!(p.continuation.as_deref(), Some("next"));

    // On screen: Down from a video keeps its column; near the end the
    // next results are asked for, once.
    let (mut t, _) = Tube::open(IN);
    t.stack.push(search_screen());
    t.on_search("", ok(reply));
    assert!(matches!(
        t.screen(),
        Some(Screen::Search {
            in_results: true,
            ..
        })
    ));
    t.handle(Down, IN, &no); // channels → videos
    t.handle(Right, IN, &no);
    t.handle(Right, IN, &no);
    assert_eq!(t.focused().unwrap().id, ids[2]);
    assert_eq!(
        t.handle(Down, IN, &no),
        vec![Effect::SearchMore("next".into())]
    );
    assert_eq!(t.focused().unwrap().id, ids[6], "same column");
    assert!(t.handle(Down, IN, &no).is_empty(), "already loading");
    let more: Vec<Tile> = (10..14)
        .map(|i| tile(&format!("v{i:010}"), Kind::Video))
        .collect();
    t.on_search_more(ok(Page {
        shelves: vec![Shelf {
            tiles: more,
            ..Shelf::default()
        }],
        ..Page::default()
    }));
    if let Some(Screen::Search {
        results,
        found,
        more,
        ..
    }) = t.screen()
    {
        assert_eq!(found.len(), 15);
        assert_eq!(*more, None);
        assert_eq!(results.items()[0].shelves.len(), 5);
    } else {
        panic!();
    }
}

#[test]
fn right_and_down_off_the_keyboard_reach_suggestions_and_results() {
    let (mut t, _) = Tube::open(IN);
    t.stack.push(search_screen());
    if let Some(Screen::Search { osk, .. }) = t.stack.last_mut() {
        osk.set_text("mkbh");
    }
    t.on_suggestions("mkbh", vec!["mkbhd".into(), "mkbhd iphone".into()]);
    // Along the top row of keys to its right end, then one more.
    for _ in 0..12 {
        t.handle(Right, IN, &no);
    }
    assert!(matches!(
        t.screen(),
        Some(Screen::Search {
            suggestion: Some(0),
            ..
        })
    ));
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::Search("mkbhd".into())]);
    t.on_search("mkbhd", ok(page(&[&["eeeeeeeeeee"]])));
    // Up out of the results, then Down off the keyboard's last row.
    t.handle(Up, IN, &no);
    assert!(t.text_mode());
    for _ in 0..6 {
        t.handle(Down, IN, &no);
    }
    assert!(matches!(
        t.screen(),
        Some(Screen::Search {
            in_results: true,
            ..
        })
    ));
}

#[test]
fn search_with_suggestions() {
    let (mut t, _) = Tube::open(IN);
    t.header = true;
    t.header_index = 5;
    t.handle(Ok, IN, &no);
    assert!(t.text_mode());
    // Typing "ca" (the keyboard's own keys stand in for typed text).
    if let Some(Screen::Search { osk, .. }) = t.stack.last_mut() {
        osk.set_text("ca");
    }
    t.on_suggestions("ca", vec!["cats".into(), "cars".into()]);
    if let Some(Screen::Search { suggestion, .. }) = t.stack.last_mut() {
        *suggestion = Some(1);
    }
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::Search("cars".into())]);
    t.on_search("cars", ok(page(&[&["eeeeeeeeeee"]])));
    assert_eq!(t.focused().unwrap().id, "eeeeeeeeeee");
    // Back from results: the keyboard; again: out of Search.
    t.handle(Back, IN, &no);
    assert!(t.text_mode());
    t.handle(Back, IN, &no);
    assert!(matches!(t.screen(), Some(Screen::Browse)));
    assert_eq!(t.section, Section::Home);
}

#[test]
fn recent_searches_show_while_the_box_is_empty() {
    let (mut t, _) = Tube::open(IN);
    t.remember_search("cats");
    t.remember_search("dogs ");
    t.remember_search("Cats");
    assert_eq!(t.recent, ["Cats", "dogs"]);
    t.header = true;
    t.header_index = search_tab();
    t.handle(Ok, IN, &no);
    let sugg = |t: &Tube| match t.screen() {
        Some(Screen::Search { suggestions, .. }) => suggestions.clone(),
        _ => vec![],
    };
    assert_eq!(sugg(&t), ["Cats", "dogs"]);
    // Picking one searches it.
    for _ in 0..12 {
        t.handle(Right, IN, &no);
    }
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::Search("Cats".into())]);
    for _ in 0..30 {
        t.remember_search(&format!("q{}", t.recent.len()));
    }
    assert_eq!(t.recent.len(), RECENT_SEARCHES);
}

#[test]
fn up_from_search_reaches_the_top_bar() {
    let (mut t, _) = Tube::open(IN);
    t.header = true;
    t.header_index = search_tab();
    t.handle(Ok, IN, &no);
    assert!(!t.header, "the keyboard has focus");
    // Up through the keys, into the field, then the top bar.
    for _ in 0..8 {
        t.handle(Up, IN, &no);
    }
    assert!(t.header);
    assert_eq!(t.header_index, search_tab());
    // Down: back to the search; Up again, Left to History, OK opens it.
    t.handle(Down, IN, &no);
    assert!(!t.header && t.text_mode());
    for _ in 0..8 {
        t.handle(Up, IN, &no);
    }
    t.handle(Left, IN, &no);
    t.handle(Left, IN, &no);
    t.handle(Ok, IN, &no);
    assert!(matches!(t.screen(), Some(Screen::Browse)));
    assert_eq!(t.section, Section::ALL[search_tab() - 2]);
}

#[test]
fn rows_fetch_more_near_the_end() {
    let (mut t, _) = Tube::open(IN);
    let mut p = page(&[&["a0000000000", "a1111111111"]]);
    p.shelves[0].continuation = Some("TOK".into());
    t.on_page("FEwhat_to_watch", ok(p));
    assert_eq!(
        t.handle(Right, IN, &no),
        vec![Effect::LoadMore {
            browse_id: "FEwhat_to_watch".into(),
            token: "TOK".into()
        }]
    );
    let more = page(&[&["a2222222222"]]);
    t.on_more("FEwhat_to_watch", "TOK", more);
    let p = t.current().unwrap().items()[0].clone();
    assert_eq!(p.shelves[0].tiles.len(), 3);
    assert_eq!(p.shelves[0].continuation, None);
}

#[test]
fn settings_rows() {
    assert_eq!(
        setting_rows(2, false)[..3],
        [
            SettingRow::Account(0),
            SettingRow::Account(1),
            SettingRow::AddAccount
        ]
    );
    let all = setting_rows(0, true);
    assert!(all.contains(&SettingRow::Category(0)));
    assert_eq!(*all.last().unwrap(), SettingRow::UpdateYtDlp);
    let (mut t, _) = Tube::open(IN);
    t.stack.push(Screen::Settings {
        index: 2,
        groups: false,
        asks: false,
    });
    assert_eq!(
        t.handle(Right, IN, &no),
        vec![Effect::Setting(SettingRow::Quality, 1)]
    );
    assert_eq!(
        t.handle(Left, IN, &no),
        vec![Effect::Setting(SettingRow::Quality, -1)]
    );
    t.stack.push(Screen::Settings {
        index: 0,
        groups: false,
        asks: false,
    });
    // Signing out takes a second press, and any other button keeps the account.
    for other in [Back, Down, Left] {
        assert!(t.handle(OkLong, IN, &no).is_empty());
        assert!(t.handle(other, IN, &no).is_empty());
        assert!(matches!(
            t.screen(),
            Some(Screen::Settings {
                index: 0,
                groups: false,
                asks: false
            })
        ));
    }
    assert!(t.handle(Options, IN, &no).is_empty());
    assert_eq!(t.handle(Ok, IN, &no), vec![Effect::SignOut(0)]);
}

#[test]
fn settings_move_between_groups_and_rows() {
    // From the top bar's gear: the groups have focus. Down picks the
    // next group, Right goes into it, Down stays inside it, Left on a
    // value changes it, Back returns to the groups, Back again leaves.
    let (mut t, _) = Tube::open(IN);
    t.stack.push(Screen::Settings {
        index: 0,
        groups: true,
        asks: false,
    });
    let idx = |t: &Tube| match t.screen() {
        Some(Screen::Settings { index, groups, .. }) => (*index, *groups),
        _ => (usize::MAX, false),
    };
    let rows = setting_rows(IN.accounts, IN.sponsorblock);
    let video = rows.iter().position(|r| *r == SettingRow::Quality).unwrap();
    t.handle(Down, IN, &no);
    assert_eq!(idx(&t), (video, true));
    t.handle(Right, IN, &no);
    assert_eq!(idx(&t), (video, false));
    for _ in 0..5 {
        t.handle(Down, IN, &no);
    }
    assert_eq!(rows[idx(&t).0], SettingRow::Hdr, "stays in Video");
    t.handle(Up, IN, &no);
    assert_eq!(
        t.handle(Left, IN, &no),
        vec![Effect::Setting(SettingRow::Codec, -1)]
    );
    t.handle(Down, IN, &no);
    // A toggle: Left goes back to the groups (OK switches it).
    assert!(t.handle(Left, IN, &no).is_empty());
    assert!(idx(&t).1);
    t.handle(Right, IN, &no);
    t.handle(Back, IN, &no);
    assert!(idx(&t).1);
    t.handle(Back, IN, &no);
    assert!(!matches!(t.screen(), Some(Screen::Settings { .. })));
}

#[test]
fn a_new_list_of_suggestions_keeps_the_selection_inside() {
    let (mut t, _) = Tube::open(IN);
    t.stack.push(search_screen());
    let selected = |t: &Tube| match t.screen() {
        Some(Screen::Search { suggestion, .. }) => *suggestion,
        _ => None,
    };
    t.on_suggestions("", (0..12).map(|i| format!("cat {i}")).collect());
    if let Some(Screen::Search { suggestion, .. }) = t.stack.last_mut() {
        *suggestion = Some(0);
    }
    for _ in 0..12 {
        t.handle(Down, IN, &no);
    }
    assert_eq!(selected(&t), Some(SUGGESTIONS - 1), "no further than shown");
    t.on_suggestions("", vec!["dogs".into(), "dog food".into()]);
    assert_eq!(selected(&t), Some(1));
    t.on_suggestions("", vec![]);
    assert_eq!(selected(&t), None);
}

#[test]
fn results_arrive_under_a_menu_and_while_typing_on() {
    let (mut t, _) = Tube::open(IN);
    t.stack.push(search_screen());
    let in_results = |t: &Tube| match &t.stack[1] {
        Screen::Search { in_results, .. } => *in_results,
        _ => panic!("no search"),
    };
    t.on_search("cats", ok(page(&[&["eeeeeeeeeee"]])));
    assert!(!in_results(&t), "the box says something else by now");
    t.on_search("", ok(page(&[&["eeeeeeeeeee"]])));
    assert!(in_results(&t));
    t.handle(OkLong, IN, &no);
    assert!(matches!(t.screen(), Some(Screen::Menu { .. })));
    t.on_search_more(ok(page(&[&["fffffffffff"]])));
    let Screen::Search { found, .. } = &t.stack[1] else {
        panic!("no search");
    };
    assert_eq!(found.len(), 2);
}

#[test]
fn a_new_page_keeps_the_selection_in_its_own_row() {
    let (mut t, _) = Tube::open(IN);
    t.on_page(
        feeds::HOME,
        ok(page(&[&["aaaaaaaaaaa"], &["bbbbbbbbbbb", "ccccccccccc"]])),
    );
    t.handle(Down, IN, &no);
    t.handle(Right, IN, &no);
    // The video just watched is now in the first row too.
    let new = page(&[
        &["ccccccccccc", "aaaaaaaaaaa"],
        &["bbbbbbbbbbb", "ccccccccccc"],
    ]);
    t.replace_page(feeds::HOME, ok(new));
    assert_eq!((t.row, t.cols[1]), (1, 1));
}

#[test]
fn a_channel_or_playlist_opens_instead_of_a_menu() {
    let (mut t, _) = Tube::open(IN);
    let mut p = page(&[&["UCchan"]]);
    p.shelves[0].tiles[0].kind = Kind::Channel;
    t.on_page(feeds::HOME, ok(p));
    assert_eq!(
        t.handle(OkLong, IN, &no),
        vec![Effect::Load("UCchan".into())]
    );
}
