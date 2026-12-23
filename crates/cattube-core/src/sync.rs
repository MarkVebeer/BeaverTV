//! Telling YouTube what was watched, so the account's history and the places
//! where videos were left match on every device.
//!
//! YouTube's own players do it like this: the `player` answer for a video
//! names two addresses (`playbackTracking`). The first is called once when the
//! video starts, the second again and again with the part that was played
//! since. Both carry the same random id (`cpn`) for one viewing.
//!
//! Pure: it builds the addresses and decides when to call them.

use crate::util::percent_encode;
use crate::youtube::{CLIENT_NAME, CLIENT_VERSION, is_video_id, parse_json_path};

/// Seconds played before the first report, and between the later ones.
const FIRST: f64 = 10.0;
const EVERY: f64 = 30.0;
/// The position moves less than this between two looks, even at 3x speed.
const JUMP: f64 = 5.0;
/// Shorter pieces are not worth a report.
const SHORT: f64 = 1.0;
/// How many parts wait for the internet at most.
const KEEP: usize = 200;

/// The addresses YouTube gave for reporting one video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracking {
    playback: String,
    watchtime: String,
}

/// The page that names YouTube's current player script.
pub const PLAYER_PAGE: &str = "https://www.youtube.com/iframe_api";

/// The player script's address, from [`PLAYER_PAGE`].
pub fn player_script(page: &str) -> Option<String> {
    let page = page.replace('\\', "");
    let version = page.split("/player/").skip(1).find_map(|rest| {
        let v = rest.split('/').next()?;
        (v.len() == 8 && v.bytes().all(|b| b.is_ascii_hexdigit())).then(|| v.to_string())
    })?;
    Some(format!(
        "https://www.youtube.com/s/player/{version}/player_ias.vflset/en_US/base.js"
    ))
}

/// The number that says how old the player script is, as the TV app sends it:
/// the script's first five digits and "001". Without it YouTube calls every
/// video unplayable ("The page needs to be reloaded").
pub fn signature_timestamp(script: &str) -> Option<u32> {
    ["signatureTimestamp:", "sts:"].iter().find_map(|name| {
        script.split(name).skip(1).find_map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            (5..=8)
                .contains(&digits.len())
                .then(|| format!("{}001", &digits[..5]).parse().ok())
                .flatten()
        })
    })
}

/// The `player` request, whose answer has the [`Tracking`] addresses.
pub fn player_body(ctx: &str, id: &str, timestamp: u32) -> Option<String> {
    is_video_id(id).then(|| {
        format!(
            "{{\"context\":{ctx},\"videoId\":\"{id}\",\"contentCheckOk\":true,\"racyCheckOk\":true,\"playbackContext\":{{\"contentPlaybackContext\":{{\"html5Preference\":\"HTML5_PREF_WANTS\",\"signatureTimestamp\":{timestamp}}}}}}}"
        )
    })
}

pub fn parse_tracking(body: &str) -> Option<Tracking> {
    let address = |name| {
        parse_json_path(body, &["playbackTracking", name, "baseUrl"]).filter(|a| is_youtube(a))
    };
    Some(Tracking {
        playback: address("videostatsPlaybackUrl")?,
        watchtime: address("videostatsWatchtimeUrl")?,
    })
}

/// The sign-in goes along with a report, so only YouTube itself may get one.
fn is_youtube(address: &str) -> bool {
    address
        .strip_prefix("https://")
        .and_then(|a| a.split(['/', '?', '#']).next())
        .is_some_and(|host| host == "youtube.com" || host.ends_with(".youtube.com"))
}

impl Tracking {
    /// The video started, at `at` seconds.
    pub fn started(&self, cpn: &str, at: f64) -> String {
        with(
            &self.playback,
            &[
                ("ver", "2".into()),
                ("cpn", cpn.into()),
                ("cmt", secs(at)),
                ("el", "detailpage".into()),
            ],
        )
    }

    /// This part was played. Each report is a "final" one: YouTube only
    /// remembers the place from those, and a later one still counts. So the
    /// place is there even when the app never gets to say goodbye.
    pub fn watched(&self, cpn: &str, part: Part) -> String {
        let mut fields = vec![
            ("ver", "2".to_string()),
            ("cpn", cpn.into()),
            ("cmt", secs(part.to)),
            ("el", "detailpage".into()),
            ("st", secs(part.from)),
            ("et", secs(part.to)),
            ("final", "1".into()),
        ];
        if let Some(length) = part.length {
            fields.push(("len", secs(length)));
        }
        with(&self.watchtime, &fields)
    }
}

fn secs(x: f64) -> String {
    format!("{:.3}", x.max(0.0))
}

/// `address` with these query fields, in place of its own of the same name.
/// It goes to the host that knows the sign-in, as the TV app.
fn with(address: &str, fields: &[(&str, String)]) -> String {
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    let path = path
        .strip_prefix("https://")
        .and_then(|p| p.split_once('/'))
        .map_or("", |(_, path)| path);
    let mut fields = fields.to_vec();
    fields.extend([
        ("c", CLIENT_NAME.to_ascii_lowercase()),
        ("cver", CLIENT_VERSION.into()),
        ("cbrver", CLIENT_VERSION.into()),
    ]);
    let mut all: Vec<String> = query
        .split('&')
        .filter(|f| {
            let name = f.split('=').next().unwrap_or_default();
            !name.is_empty() && !fields.iter().any(|(k, _)| *k == name)
        })
        .map(str::to_string)
        .collect();
    all.extend(
        fields
            .iter()
            .map(|(k, v)| format!("{k}={}", percent_encode(v))),
    );
    format!("https://www.youtube.com/{path}?{}", all.join("&"))
}

/// A part of a video that was played without a jump (seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub from: f64,
    pub to: f64,
    pub length: Option<f64>,
}

/// Follows the position and cuts what was played into [`Part`]s.
#[derive(Debug, Clone)]
pub struct Follow {
    from: f64,
    at: f64,
    length: Option<f64>,
    first: bool,
}

impl Follow {
    pub fn new(start: f64) -> Self {
        Self {
            from: start,
            at: start,
            length: None,
            first: true,
        }
    }

    /// The video is at `place` now. Gives the part to report, when it is time.
    pub fn look(&mut self, place: f64, length: Option<f64>) -> Option<Part> {
        self.length = length.or(self.length);
        if !(0.0..JUMP).contains(&(place - self.at)) {
            // A jump: what was played ends where it began.
            let part = self.rest();
            (self.from, self.at) = (place, place);
            return part;
        }
        self.at = place;
        let due = if self.first { FIRST } else { EVERY };
        if self.at - self.from < due {
            return None;
        }
        self.first = false;
        self.rest()
    }

    /// What was played and not reported yet.
    pub fn rest(&mut self) -> Option<Part> {
        let part = Part {
            from: self.from,
            to: self.at,
            length: self.length,
        };
        self.from = self.at;
        (part.to - part.from >= SHORT).then_some(part)
    }
}

/// A part that could not be sent, for when the internet is back.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsent {
    /// Which account it is for (never the sign-in itself).
    pub account: String,
    pub id: String,
    pub part: Part,
}

pub fn parse_unsent(text: &str) -> Vec<Unsent> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let [account, id, from, to, length] = f[..] else {
                return None;
            };
            let num = |s: &str| s.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
            let part = Part {
                from: num(from)?,
                to: num(to)?,
                length: num(length).filter(|l| *l > 0.0),
            };
            (is_video_id(id) && part.to > part.from).then(|| Unsent {
                account: account.into(),
                id: id.into(),
                part,
            })
        })
        .collect()
}

/// The newest are kept when there are too many.
pub fn unsent_text(list: &[Unsent]) -> String {
    list[list.len().saturating_sub(KEEP)..]
        .iter()
        .map(|u| {
            format!(
                "{} {} {} {} {}\n",
                u.account,
                u.id,
                secs(u.part.from),
                secs(u.part.to),
                secs(u.part.length.unwrap_or(0.0))
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"playbackTracking":{
        "videostatsPlaybackUrl":{"baseUrl":"https://s.youtube.com/api/stats/playback?docid=aqz-KE-bpKQ&len=635&el=leanback"},
        "videostatsWatchtimeUrl":{"baseUrl":"https://s.youtube.com/api/stats/watchtime?docid=aqz-KE-bpKQ&len=635"}}}"#;

    #[test]
    fn reports_carry_the_place_and_keep_youtubes_fields() {
        let t = parse_tracking(ANSWER).unwrap();
        let app = format!("&c=tvhtml5&cver={CLIENT_VERSION}&cbrver={CLIENT_VERSION}");
        assert_eq!(
            t.started("CPN", 3.0),
            format!(
                "https://www.youtube.com/api/stats/playback?docid=aqz-KE-bpKQ&len=635&ver=2&cpn=CPN&cmt=3.000&el=detailpage{app}"
            )
        );
        let part = Part {
            from: 3.0,
            to: 13.5,
            length: Some(634.6),
        };
        assert_eq!(
            t.watched("CPN", part),
            format!(
                "https://www.youtube.com/api/stats/watchtime?docid=aqz-KE-bpKQ&ver=2&cpn=CPN&cmt=13.500&el=detailpage&st=3.000&et=13.500&final=1&len=634.600{app}"
            )
        );
    }

    #[test]
    fn the_sign_in_only_goes_to_youtube() {
        for bad in [
            "https://youtube.com.evil.example/x",
            "https://evilyoutube.com/x",
            "http://s.youtube.com/x",
            "https://evil.example/?a=.youtube.com",
        ] {
            assert!(!is_youtube(bad), "{bad}");
        }
        assert!(parse_tracking(&ANSWER.replace("s.youtube.com", "evil.example")).is_none());
        assert!(parse_tracking("{}").is_none());
        assert!(player_body("{}", "--bad", 1).is_none());
        assert!(crate::mpv::parse_json(&player_body("{}", "aqz-KE-bpKQ", 1).unwrap()).is_some());
    }

    #[test]
    fn the_player_script_gives_its_timestamp() {
        let page = r"var scriptUrl = 'https:\/\/www.youtube.com\/s\/player\/0004de42\/www-widgetapi.vflset\/www-widgetapi.js';";
        assert_eq!(
            player_script(page).unwrap(),
            "https://www.youtube.com/s/player/0004de42/player_ias.vflset/en_US/base.js"
        );
        assert!(player_script("nothing").is_none());
        assert_eq!(
            signature_timestamp("a={sts:x};b={signatureTimestamp:20802,c:1}"),
            Some(20802001)
        );
        assert_eq!(signature_timestamp("sts:20802004}"), Some(20802001));
        assert_eq!(signature_timestamp("signatureTimestamp:12"), None);
    }

    #[test]
    fn only_what_was_played_is_reported() {
        let mut f = Follow::new(100.0);
        let mut parts = Vec::new();
        let play = |f: &mut Follow, from: f64, to: f64, parts: &mut Vec<(f64, f64)>| {
            let mut at = from;
            while at <= to {
                parts.extend(f.look(at, Some(600.0)).map(|p| (p.from, p.to)));
                at += 0.25;
            }
        };
        play(&mut f, 100.0, 145.0, &mut parts);
        assert_eq!(parts, [(100.0, 110.0), (110.0, 140.0)]);
        // A jump ahead, and one back: the parts between are not claimed.
        play(&mut f, 300.0, 304.0, &mut parts);
        play(&mut f, 20.0, 22.0, &mut parts);
        assert_eq!(parts[2..], [(140.0, 145.0), (300.0, 304.0)]);
        assert_eq!(f.rest().map(|p| (p.from, p.to)), Some((20.0, 22.0)));
        // Paused: nothing new.
        assert_eq!(f.look(22.0, None), None);
        assert_eq!(f.rest(), None);
    }

    #[test]
    fn unsent_parts_survive_the_file() {
        let one = Unsent {
            account: "a1".into(),
            id: "aqz-KE-bpKQ".into(),
            part: Part {
                from: 1.0,
                to: 11.0,
                length: None,
            },
        };
        let text = unsent_text(&vec![one.clone(); KEEP + 5]);
        assert_eq!(parse_unsent(&text), vec![one; KEEP]);
        assert!(parse_unsent("a1 --bad 1 2 3\nx\na1 aqz-KE-bpKQ 5 5 9\n").is_empty());
    }
}
