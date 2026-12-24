//! `jellyfin.rs` with answers as a server gives them.

use super::*;

fn acct() -> Account {
    Account {
        server: "http://10.0.0.5:8096".into(),
        server_name: "Home".into(),
        user_id: "u1".into(),
        user_name: "ok".into(),
        token: "tok123".into(),
        incognito: false,
    }
}

#[test]
fn collections_and_search_urls() {
    let a = acct();
    let base = "http://10.0.0.5:8096/Users/u1/Items?";
    // Only alone does the server find collections.
    let url = collections_url(&a, 600);
    assert!(url.starts_with(base) && url.contains("&IncludeItemTypes=BoxSet&"));
    assert!(url.ends_with("&StartIndex=600&Limit=600"));
    let url = collection_url(&a, "b1");
    assert!(url.contains("ParentId=b1&SortBy=PremiereDate,"));
    let url = search_url(&a, "űr & én", "Movie", 5);
    assert!(url.contains("searchTerm=%C5%B1r%20%26%20%C3%A9n&"), "{url}");
    assert!(url.contains("&CollapseBoxSetItems=false&"));

    let views = parse_items(
        r#"{"Items":[{"Id":"l1","Type":"CollectionFolder","CollectionType":"boxsets"},{"Id":"l2","Type":"CollectionFolder","CollectionType":"music"},{"Id":"b","Type":"BoxSet"}]}"#,
    )
    .unwrap();
    assert_eq!(views[2].kind(), Kind::Collection);
    let shown = video_libraries(views[..2].to_vec());
    assert_eq!(shown.len(), 1);
    assert!(shown[0].holds_collections());
}

#[test]
fn public_info_names_a_server_found_by_scanning() {
    let s = parse_public_info(
        r#"{"LocalAddress":"http://172.17.0.2:8096","ServerName":"Den","Version":"10.10.7","Id":"abc"}"#,
        "http://10.0.0.5:8096",
    )
    .unwrap();
    // The address it was reached at, not the container's own.
    assert_eq!(
        (s.name.as_str(), s.id.as_str(), s.address.as_str()),
        ("Den", "abc", "http://10.0.0.5:8096")
    );
    assert_eq!(parse_public_info("{}", "http://x"), None);
}

#[test]
fn discovery_reply() {
    let s = parse_discovery(
        r#"{"Address":"http://192.168.1.20:8096","Id":"abc","Name":"Den","EndpointAddress":null}"#,
    )
    .unwrap();
    assert_eq!(s.address, "http://192.168.1.20:8096");
    assert_eq!(s.name, "Den");
    assert!(parse_discovery("garbage").is_none());
    assert!(parse_discovery(r#"{"Address":"file:///etc"}"#).is_none());
}

#[test]
fn addresses_are_normalized() {
    assert_eq!(
        normalize_address("192.168.1.5").unwrap(),
        "http://192.168.1.5:8096"
    );
    assert_eq!(
        normalize_address("jelly.lan:8920/").unwrap(),
        "http://jelly.lan:8920"
    );
    assert_eq!(
        normalize_address("https://media.example.org/jf/").unwrap(),
        "https://media.example.org/jf"
    );
    assert_eq!(
        normalize_address("nas/jellyfin").unwrap(),
        "http://nas:8096/jellyfin"
    );
    assert!(normalize_address("").is_none());
    assert!(normalize_address("a b").is_none());
}

#[test]
fn accounts_round_trip() {
    let mut a = Accounts {
        device_id: "dev1".into(),
        ..Default::default()
    };
    a.add(acct());
    a.add(Account {
        user_id: "u2".into(),
        user_name: "guest".into(),
        incognito: true,
        ..acct()
    });
    assert_eq!(a.active, 1);
    let b = Accounts::from_conf(&a.to_conf());
    assert_eq!(a, b);
    // Re-signing in keeps the incognito choice.
    a.add(Account {
        user_id: "u2".into(),
        token: "new".into(),
        ..acct()
    });
    assert!(a.list[1].incognito && a.list[1].token == "new");
    a.remove(0);
    assert_eq!((a.list.len(), a.active), (1, 0));
    assert_eq!(
        Accounts::from_conf("[account]\nserver=\ntoken=x\n")
            .list
            .len(),
        0
    );
}

#[test]
fn the_last_time_an_item_was_watched() {
    let last = |body| parse_single_item(body).unwrap().last_played;
    let body = r#"{"Id":"m1","Name":"Film","Type":"Movie","UserData":{"LastPlayedDate":"1970-01-02T00:00:01.1234567Z"}}"#;
    assert_eq!(last(body), Some(86_401));
    assert_eq!(
        last(r#"{"Id":"m1","Name":"Film","Type":"Movie","UserData":{}}"#),
        None
    );
}

#[test]
fn quick_connect_replies() {
    let waiting = r#"{"Authenticated":false,"Secret":"AB12","Code":"123456"}"#;
    let quick = parse_quick(waiting).unwrap();
    assert_eq!((&*quick.code, &*quick.secret), ("123456", "AB12"));
    assert!(!quick.approved);
    assert!(
        parse_quick(&waiting.replace("false", "true"))
            .unwrap()
            .approved
    );
    assert!(parse_quick(r#"{"Secret":"AB12"}"#).is_none());
    assert!(parse_quick("Quick connect is not active").is_none());
    assert_eq!(quick_login_body("AB12"), r#"{"Secret":"AB12"}"#);
}

#[test]
fn media_segments_are_read() {
    let body = r#"{"Items":[
        {"Id":"a","ItemId":"b","Type":"Intro","StartTicks":605000000,"EndTicks":1505000000},
        {"Type":"Outro","StartTicks":9,"EndTicks":9},{"Type":"Recap"}],
        "TotalRecordCount":3,"StartIndex":0}"#;
    let intro = MediaSegment {
        kind: "Intro".into(),
        start: 60.5,
        end: 150.5,
    };
    assert_eq!(parse_media_segments(body), [intro]);
    assert!(parse_media_segments("Not Found").is_empty());
}

#[test]
fn login() {
    let body = login_body("o\"k", "p");
    assert_eq!(body, r#"{"Username":"o\"k","Pw":"p"}"#);
    let r =
        parse_login(r#"{"User":{"Name":"ok","Id":"a1b2"},"AccessToken":"f00d","ServerId":"s"}"#)
            .unwrap();
    assert_eq!(r, ("a1b2".into(), "ok".into(), "f00d".into()));
    assert!(parse_login(r#"{"User":{"Id":"x y"},"AccessToken":"t"}"#).is_none());
}

#[test]
fn items_parse() {
    let json = r#"{"Items":[
      {"Id":"e1","Name":"Pilot","Type":"Episode","SeriesName":"Show","SeriesId":"s1",
       "ParentIndexNumber":1,"IndexNumber":2,"RunTimeTicks":36000000000,
       "UserData":{"PlaybackPositionTicks":9000000000,"Played":false},
       "ImageTags":{"Primary":"t"},"ParentBackdropItemId":"s1"},
      {"Id":"m1","Name":"Film","Type":"Movie","ProductionYear":2024,"BackdropImageTags":["b"],
       "CommunityRating":7.84,"OfficialRating":"PG-13","RunTimeTicks":63000000000},
      {"Name":"no id"}
    ],"TotalRecordCount":3}"#;
    let items = parse_items(json).unwrap();
    assert_eq!(items.len(), 2);
    let e = &items[0];
    assert_eq!(e.kind(), Kind::Episode);
    assert_eq!(e.title(), "Show");
    assert_eq!(e.progress(), Some(0.25));
    assert_eq!(e.backdrop_item.as_deref(), Some("s1"));
    assert!(e.playable() && e.has_primary);
    let m = &items[1];
    assert_eq!((m.kind(), m.year), (Kind::Movie, Some(2024)));
    assert_eq!(m.backdrop_item.as_deref(), Some("m1"));
    assert_eq!(m.pills(), ["2024", "1 h 45 min", "PG-13", "★ 7.8"]);
    // Latest replies are a bare array.
    assert_eq!(
        parse_items(r#"[{"Id":"x","Type":"Series"}]"#).unwrap()[0].kind(),
        Kind::Series
    );
    assert!(parse_items("{}").is_err());
    let libs = video_libraries(
        parse_items(r#"{"Items":[{"Id":"l1","Type":"CollectionFolder","CollectionType":"movies"},{"Id":"l2","Type":"CollectionFolder","CollectionType":"music"}]}"#).unwrap(),
    );
    assert_eq!(libs.len(), 1);
}

#[test]
fn urls_and_reports() {
    let a = acct();
    assert_eq!(views_url(&a), "http://10.0.0.5:8096/Users/u1/Views");
    assert!(resume_url(&a, 12).contains("/Users/u1/Items/Resume?Limit=12"));
    assert!(next_up_url(&a, 8).contains("/Shows/NextUp?UserId=u1"));
    assert!(latest_url(&a, "lib 1", 5).contains("ParentId=lib%201"));
    assert_eq!(
        image_url(&a.server, "m1", "Backdrop", 1280),
        "http://10.0.0.5:8096/Items/m1/Images/Backdrop/0?maxWidth=1280&quality=85&format=Png"
    );
    assert!(stream_url(&a, "m1").ends_with("/Videos/m1/stream?static=true&MediaSourceId=m1"));
    let (url, body) = report(&a, Report::Progress, "m1", 90.5, true, "");
    assert!(body.contains("\"PlayMethod\":\"DirectPlay\"") && !body.contains("PlaySession"));
    let converted = report(&a, Report::Progress, "m1", 90.5, true, "p1").1;
    assert!(converted.contains("\"PlayMethod\":\"Transcode\",\"PlaySessionId\":\"p1\""));
    assert_eq!(url, "http://10.0.0.5:8096/Sessions/Playing/Progress");
    assert!(body.contains("\"PositionTicks\":905000000") && body.contains("\"IsPaused\":true"));
    let auth = auth_value("dev", Some("tok"));
    assert!(
        auth.starts_with("MediaBrowser Client=\"BeaverTV\"") && auth.ends_with("Token=\"tok\"")
    );
    // External subtitles.
    let info = r#"{"MediaSources":[{"MediaStreams":[
        {"Type":"Video"},
        {"Type":"Subtitle","IsExternal":true,"DeliveryMethod":"External","DeliveryUrl":"/Videos/m1/m1/Subtitles/2/0/Stream.srt","DisplayTitle":"English","Language":"eng"},
        {"Type":"Subtitle","IsExternal":false,"DeliveryMethod":"Embed"},
        {"Type":"Subtitle","IsExternal":true,"DeliveryUrl":"http://evil/x.srt"}
    ]}]}"#;
    let subs = parse_external_subs(&a, info);
    assert_eq!(subs.len(), 1);
    assert_eq!(
        subs[0].url,
        "http://10.0.0.5:8096/Videos/m1/m1/Subtitles/2/0/Stream.srt"
    );
    assert_eq!(subs[0].language, "eng");
    assert!(playback_info_url(&a, "m1").contains("/Items/m1/PlaybackInfo?UserId="));
}

#[test]
fn subtitle_prefs_follow_the_server_user() {
    let a = Account {
        server: "http://10.0.0.5:8096".into(),
        server_name: "s".into(),
        user_id: "u1".into(),
        user_name: "me".into(),
        token: "tok123".into(),
        incognito: false,
    };
    assert_eq!(user_url(&a), "http://10.0.0.5:8096/Users/u1");
    let p = parse_play_prefs(
        r#"{"Name":"me","Configuration":{"SubtitleMode":"Always","SubtitleLanguagePreference":"eng","AudioLanguagePreference":"jpn; rm"}}"#,
    );
    assert_eq!(p.sub_mode, SubMode::Always);
    assert_eq!(p.sub_lang, "eng");
    assert_eq!(p.audio_lang, "jpnrm");
    assert_eq!(
        sub_args(&p),
        [
            "--alang=jpnrm",
            "--sid=auto",
            "--slang=eng",
            "--subs-fallback=yes",
            "--subs-with-matching-audio=yes"
        ]
    );
    assert_eq!(parse_play_prefs("junk"), PlayPrefs::default());
    assert_eq!(
        parse_play_prefs(r#"{"Configuration":{"SubtitleMode":"Smart"}}"#).sub_mode,
        SubMode::Default
    );
    assert_eq!(
        sub_args(&parse_play_prefs(
            r#"{"Configuration":{"SubtitleMode":"None"}}"#
        )),
        ["--sid=no"]
    );
    assert_eq!(
        sub_args(&parse_play_prefs(
            r#"{"Configuration":{"SubtitleMode":"OnlyForced"}}"#
        )),
        [
            "--sid=auto",
            "--subs-fallback=no",
            "--subs-with-matching-audio=forced"
        ]
    );
    let s = ExternalSub {
        index: None,
        chosen: false,
        url: String::new(),
        title: "Eng,lish; forced=1".into(),
        language: "eng".into(),
    };
    assert_eq!(sub_display_name(&s), "English forced1");
    let s = ExternalSub {
        index: None,
        chosen: false,
        url: String::new(),
        title: "  ".into(),
        language: "spa".into(),
    };
    assert_eq!(sub_display_name(&s), "Subtitles (spa)");
}

#[test]
fn switches_and_similar_titles() {
    let a = acct();
    assert_eq!(
        mark_url(&a, "m1", Flag::Watched),
        "http://10.0.0.5:8096/UserPlayedItems/m1?userId=u1"
    );
    assert_eq!(
        mark_url(&a, "m1", Flag::Favorite),
        "http://10.0.0.5:8096/UserFavoriteItems/m1?userId=u1"
    );
    assert_eq!(
        similar_url(&a, "m1", 16),
        format!("http://10.0.0.5:8096/Items/m1/Similar?userId=u1&limit=16&fields={ITEM_FIELDS}")
    );

    let mut item = parse_single_item(
        r#"{"Id":"m1","Type":"Movie","RunTimeTicks":100,"UserData":
           {"PlaybackPositionTicks":50,"PlayedPercentage":50,"Played":false,"IsFavorite":true}}"#,
    )
    .unwrap();
    assert!(item.is(Flag::Favorite) && !item.is(Flag::Watched));
    item.set(Flag::Watched, true);
    assert!(item.played && item.favorite && item.progress().is_none());
    item.set(Flag::Favorite, false);
    assert!(item.played && !item.favorite);
}

#[test]
fn genres_and_people_are_read() {
    let about = parse_about(
        r#"{"Id":"m1","Genres":["Drama","Mystery"],"People":[
            {"Name":"Ada","Id":"p1","Role":"Keeper","Type":"Actor","PrimaryImageTag":"t"},
            {"Name":"Bo","Id":"p2","Type":"GuestStar"},
            {"Name":"Ada","Id":"p1","Role":"Her sister","Type":"Actor"},
            {"Name":"Greta","Id":"p3","Type":"Director"},
            {"Name":"Tom","Id":"p4","Type":"Writer"},{"Type":"Actor"}]}"#,
    );
    assert_eq!(about.genres, ["Drama", "Mystery"]);
    assert_eq!(about.directors, ["Greta"]);
    let cast: Vec<_> = about.cast.iter().map(|p| (&*p.name, &*p.role)).collect();
    assert_eq!(cast, [("Ada", "Keeper"), ("Bo", "")]);
    assert!(about.cast[0].has_picture && !about.cast[1].has_picture);
    // Nothing known, or no answer that can be read.
    assert_eq!(
        parse_about(r#"{"Id":"m1","People":null}"#),
        About::default()
    );
    assert_eq!(parse_about("Not Found"), About::default());
}

#[test]
fn next_episode_lookup() {
    let a = Account {
        server: "http://10.0.0.5:8096".into(),
        server_name: "s".into(),
        user_id: "u1".into(),
        user_name: "me".into(),
        token: "tok123".into(),
        incognito: false,
    };
    // the whole series in order, its credits segments, watched.
    assert_eq!(
        series_episodes_url(&a, "ser1"),
        format!("http://10.0.0.5:8096/Shows/ser1/Episodes?UserId=u1&isMissing=false&Fields={ITEM_FIELDS}")
    );
    assert_eq!(
        segments_url(&a, "ep5"),
        "http://10.0.0.5:8096/MediaSegments/ep5"
    );
    assert_eq!(
        item_url(&a, "ep6"),
        "http://10.0.0.5:8096/Users/u1/Items/ep6"
    );
    let one = parse_single_item(r#"{"Id":"ep6","Name":"Six","Type":"Episode"}"#).unwrap();
    assert_eq!(one.name, "Six");
}

#[test]
fn shared_art_requests_4k_landscapes_and_high_resolution_posters() {
    let mut item = Item {
        id: "movie".into(),
        server: "https://media.example".into(),
        kind_raw: "Movie".into(),
        backdrop_item: Some("movie".into()),
        ..Item::default()
    };
    assert!(wide_url(&item).contains("Backdrop/0?maxWidth=3840"));
    assert!(poster_url(&item).contains("maxWidth=2160"));
    assert!(backdrop_url(&item, 6).unwrap().contains("maxWidth=3840"));
    item.kind_raw = "Episode".into();
    item.has_primary = true;
    assert!(wide_url(&item).contains("/movie/Images/Primary?maxWidth=3840"));
    assert!(still_url(&item).contains("maxWidth=3840"));
}

#[test]
fn a_plex_account_of_catfyn_is_left_out() {
    let account = |kind: &str, server: &str| {
        format!("[account]\nbackend = {kind}\nserver = {server}\nuser_id = u1\ntoken = t1\n")
    };
    let conf =
        account("plex", "http://10.0.0.9:32400") + &account("jellyfin", "http://10.0.0.5:8096");
    let list = Accounts::from_conf(&conf).list;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].server, "http://10.0.0.5:8096");
}

#[test]
fn the_servers_own_subtitle_choice_is_marked() {
    let a = Account {
        server: "http://tv:8096".into(),
        ..Account::default()
    };
    let subs = parse_external_subs(
        &a,
        r#"{"MediaSources":[{"DefaultSubtitleStreamIndex":3,"MediaStreams":[
            {"Type":"Audio","Index":1},
            {"Type":"Subtitle","Index":2,"DeliveryMethod":"External","DeliveryUrl":"/a.srt"},
            {"Type":"Subtitle","Index":3,"DeliveryMethod":"External","DeliveryUrl":"/b.srt"}]}]}"#,
    );
    let chosen: Vec<bool> = subs.iter().map(|s| s.chosen).collect();
    assert_eq!(chosen, [false, true]);
}

/// As Jellyfin answers for a file that it does not convert: no `DeliveryUrl`.
#[test]
fn subtitles_beside_the_video_have_an_address() {
    let info = r#"{"MediaSources":[{"Id":"m1","MediaStreams":[
        {"Type":"Video","Index":0,"Codec":"h264"},
        {"Type":"Subtitle","Index":2,"Codec":"subrip","IsExternal":true,"IsTextSubtitleStream":true,"Language":"hun"},
        {"Type":"Subtitle","Index":3,"Codec":"ass","IsExternal":true,"IsTextSubtitleStream":true},
        {"Type":"Subtitle","Index":4,"Codec":"microdvd","IsExternal":true,"IsTextSubtitleStream":true},
        {"Type":"Subtitle","Index":5,"Codec":"pgssub","IsExternal":true,"IsTextSubtitleStream":false},
        {"Type":"Subtitle","Index":6,"Codec":"subrip","IsExternal":false}]}]}"#;
    let subs = parse_external_subs(&acct(), info);
    let urls: Vec<_> = subs
        .iter()
        .map(|s| s.url.rsplit_once("/Subtitles/").unwrap().1)
        .collect();
    assert_eq!(urls, ["2/0/Stream.srt", "3/0/Stream.ass", "4/0/Stream.srt"]);
    assert!(
        subs[0]
            .url
            .starts_with("http://10.0.0.5:8096/Videos/m1/m1/")
    );
}
