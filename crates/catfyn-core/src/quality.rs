//! The picture quality of a Jellyfin video: as the file is, or smaller, made
//! by the server while it plays. The app asks for a smaller one only when the
//! file is larger than what the viewer picked.

use crate::jellyfin::{Account, text};
use crate::mpv::{Json, json_string, parse_json};

/// The heights offered, besides the original.
pub const HEIGHTS: [u32; 3] = [1080, 720, 480];
/// The limits offered for the bandwidth, in Mbps.
pub const LIMITS: [u32; 11] = [1, 2, 3, 4, 6, 8, 10, 15, 20, 40, 80];
/// A picture may be this much larger: 1088 lines are 1080p as well.
const SLACK: u32 = 16;

/// What the viewer picked. Nothing means the file as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Quality {
    /// One of [`HEIGHTS`].
    pub height: Option<u32>,
    /// At most this many Mbps, one of [`LIMITS`].
    pub mbps: Option<u32>,
}

impl Quality {
    /// From two words, each a number or anything else for "no limit".
    pub fn parse(height: &str, mbps: &str) -> Self {
        let known = |text: &str, list: &[u32]| {
            let n = text.trim().parse().ok()?;
            list.contains(&n).then_some(n)
        };
        Self {
            height: known(height, &HEIGHTS),
            mbps: known(mbps, &LIMITS),
        }
    }

    /// The file is already as small as this.
    pub fn fits(self, source: &Source) -> bool {
        let small = self.height.is_none_or(|h| {
            source.height > 0 && source.height <= h + SLACK && source.width <= width(h) + SLACK
        });
        let slow = self
            .mbps
            .is_none_or(|m| source.bitrate > 0 && source.bitrate <= u64::from(m) * 1_000_000);
        small && slow
    }

    /// Bits per second for the server, picture and sound together.
    pub fn bitrate(self) -> u64 {
        let mbps = self.mbps.unwrap_or(match self.height {
            None => 80,
            Some(1080..) => 15,
            Some(720..) => 6,
            Some(_) => 3,
        });
        u64::from(mbps) * 1_000_000
    }
}

/// Of a 16:9 picture. Wider films are lower instead.
fn width(height: u32) -> u32 {
    (height * 16).div_ceil(9)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sound {
    /// The server's number for it.
    pub index: i64,
    pub title: String,
    pub language: String,
}

/// The file on the server, from the answer to `PlaybackInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Source {
    pub id: String,
    pub width: u32,
    pub height: u32,
    /// Bits per second. 0 when the server does not know.
    pub bitrate: u64,
    pub sounds: Vec<Sound>,
    /// What the server would play for this user.
    pub default_sound: Option<i64>,
    pub default_subtitle: Option<i64>,
    /// The languages of the subtitles inside the file.
    pub subtitles: Vec<String>,
}

impl Source {
    /// The first one in a language.
    pub fn sound_in(&self, language: &str) -> Option<&Sound> {
        self.sounds
            .iter()
            .find(|s| same_language(&s.language, language))
    }

    pub fn has_subtitles_in(&self, language: &str) -> bool {
        self.subtitles.iter().any(|l| same_language(l, language))
    }
}

fn first_source(reply: &Json) -> Option<&Json> {
    reply.get("MediaSources")?.as_arr()?.first()
}

pub fn parse_source(body: &str) -> Option<Source> {
    let reply = parse_json(body)?;
    let source = first_source(&reply)?;
    let number = |v: &Json, name| v.get(name).and_then(Json::as_f64);
    let index = |name| number(source, name).map(|n| n as i64).filter(|n| *n >= 0);
    let mut found = Source {
        id: text(source, "Id"),
        bitrate: number(source, "Bitrate").unwrap_or(0.0) as u64,
        default_sound: index("DefaultAudioStreamIndex"),
        default_subtitle: index("DefaultSubtitleStreamIndex"),
        ..Source::default()
    };
    let streams = source.get("MediaStreams").and_then(Json::as_arr);
    for s in streams.unwrap_or_default() {
        let external = s.get("IsExternal").and_then(Json::as_bool) == Some(true);
        match text(s, "Type").as_str() {
            "Video" if found.height == 0 => {
                found.width = number(s, "Width").unwrap_or(0.0) as u32;
                found.height = number(s, "Height").unwrap_or(0.0) as u32;
            }
            "Audio" => {
                let Some(index) = number(s, "Index") else {
                    continue;
                };
                found.sounds.push(Sound {
                    index: index as i64,
                    title: text(s, "DisplayTitle"),
                    language: text(s, "Language"),
                });
            }
            "Subtitle" if !external => found.subtitles.push(text(s, "Language")),
            _ => {}
        }
    }
    Some(found)
}

/// The body for `PlaybackInfo` that asks for a smaller video. Subtitles come
/// as files beside it, so they can be switched as always. `amplifier`: Dolby
/// sound can go on undecoded.
pub fn convert_body(
    a: &Account,
    source: &Source,
    quality: Quality,
    sound: Option<i64>,
    amplifier: bool,
) -> String {
    let limits: Vec<String> = quality
        .height
        .map(|h| [("Width", width(h)), ("Height", h)])
        .into_iter()
        .flatten()
        .map(|(name, most)| {
            format!(
                r#"{{"Condition":"LessThanEqual","Property":"{name}","Value":"{most}","IsRequired":false}}"#
            )
        })
        .collect();
    // The server makes the first one when it cannot copy the sound.
    let sounds = if amplifier {
        "ac3,eac3,aac"
    } else {
        "aac,ac3,eac3"
    };
    let subtitles = ["srt", "subrip", "ass", "ssa", "vtt", "webvtt", "pgssub"]
        .map(|f| format!(r#"{{"Format":"{f}","Method":"External"}}"#))
        .join(",");
    format!(
        concat!(
            r#"{{"UserId":{user},"MediaSourceId":{id},"MaxStreamingBitrate":{rate},{sound}"#,
            // None in the picture: the player shows them.
            r#""SubtitleStreamIndex":-1,"#,
            r#""EnableDirectPlay":false,"EnableDirectStream":false,"EnableTranscoding":true,"#,
            r#""AllowVideoStreamCopy":true,"AllowAudioStreamCopy":true,"#,
            r#""DeviceProfile":{{"MaxStreamingBitrate":{rate},"DirectPlayProfiles":[],"#,
            r#""TranscodingProfiles":[{{"Type":"Video","Context":"Streaming","Protocol":"hls","#,
            r#""Container":"ts","VideoCodec":"h264","AudioCodec":"{sounds}","MaxAudioChannels":"6"}}],"#,
            r#""CodecProfiles":[{{"Type":"Video","Codec":"h264","Conditions":[{limits}]}}],"#,
            r#""SubtitleProfiles":[{subtitles}]}}}}"#
        ),
        user = json_string(&a.user_id),
        id = json_string(&source.id),
        rate = quality.bitrate(),
        sound = sound.map_or_else(String::new, |i| format!(r#""AudioStreamIndex":{i},"#)),
        sounds = sounds,
        limits = limits.join(","),
        subtitles = subtitles,
    )
}

/// A smaller video that the server makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub url: String,
    /// The server's name for this playback.
    pub session: String,
}

/// `None` when the server does not convert, for example because this user is
/// not allowed to ask for it.
pub fn parse_converted(a: &Account, body: &str) -> Option<Converted> {
    let reply = parse_json(body)?;
    let path = text(first_source(&reply)?, "TranscodingUrl");
    (path.starts_with('/') && !path.contains("..")).then(|| Converted {
        url: format!("{}{path}", a.server),
        session: text(&reply, "PlaySessionId"),
    })
}

/// `DELETE`: the server stops converting and removes its files.
pub fn stop_converting_url(a: &Account, device: &str, session: &str) -> String {
    format!(
        "{}/Videos/ActiveEncodings?deviceId={}&playSessionId={}",
        a.server,
        crate::jellyfin::q(device),
        crate::jellyfin::q(session)
    )
}

/// Languages with more than one code: ISO 639-1, then 639-2.
const CODES: [&[&str]; 42] = [
    &["ar", "ara"],
    &["bg", "bul"],
    &["ca", "cat"],
    &["cs", "cze", "ces"],
    &["da", "dan"],
    &["de", "ger", "deu"],
    &["el", "gre", "ell"],
    &["en", "eng"],
    &["es", "spa"],
    &["et", "est"],
    &["eu", "baq", "eus"],
    &["fa", "per", "fas"],
    &["fi", "fin"],
    &["fr", "fre", "fra"],
    &["he", "heb"],
    &["hi", "hin"],
    &["hr", "hrv"],
    &["hu", "hun"],
    &["hy", "arm", "hye"],
    &["id", "ind"],
    &["is", "ice", "isl"],
    &["it", "ita"],
    &["ja", "jpn"],
    &["ka", "geo", "kat"],
    &["ko", "kor"],
    &["lt", "lit"],
    &["lv", "lav"],
    &["mk", "mac", "mkd"],
    &["ms", "may", "msa"],
    &["nl", "dut", "nld"],
    &["no", "nor"],
    &["pl", "pol"],
    &["pt", "por"],
    &["ro", "rum", "ron"],
    &["ru", "rus"],
    &["sk", "slo", "slk"],
    &["sl", "slv"],
    &["sr", "srp"],
    &["sv", "swe"],
    &["tr", "tur"],
    &["uk", "ukr"],
    &["zh", "chi", "zho"],
];

/// Files say "hu" or "hun", "ger" or "deu", for the same language. A region
/// ("pt-BR") does not count.
pub fn same_language(a: &str, b: &str) -> bool {
    let plain = |code: &str| {
        let code = code.split(['-', '_']).next().unwrap_or("");
        let code = code.to_ascii_lowercase();
        match CODES.iter().find(|c| c.contains(&code.as_str())) {
            Some(codes) => codes[0].to_string(),
            None => code,
        }
    };
    let a = plain(a);
    !a.is_empty() && a != "und" && a == plain(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = r#"{"MediaSources":[{"Id":"s1","Bitrate":42000000,
        "DefaultAudioStreamIndex":1,"DefaultSubtitleStreamIndex":-1,"MediaStreams":[
        {"Type":"Video","Index":0,"Width":3840,"Height":1600},
        {"Type":"Audio","Index":1,"Language":"eng","DisplayTitle":"English TrueHD"},
        {"Type":"Audio","Index":2,"Language":"hun","DisplayTitle":"Magyar"},
        {"Type":"Subtitle","Index":3,"Language":"ger"},
        {"Type":"Subtitle","Index":4,"Language":"fre","IsExternal":true}]}]}"#;

    fn account() -> Account {
        Account {
            server: "http://10.0.0.5:8096".into(),
            user_id: "u1".into(),
            ..Account::default()
        }
    }

    #[test]
    fn the_file_is_described() {
        let s = parse_source(INFO).unwrap();
        assert_eq!((s.width, s.height, s.bitrate), (3840, 1600, 42_000_000));
        assert_eq!((s.default_sound, s.default_subtitle), (Some(1), None));
        assert_eq!(s.sound_in("hu").map(|s| s.index), Some(2));
        assert_eq!(s.sound_in("jpn"), None);
        // The one beside the file is not in it.
        assert!(s.has_subtitles_in("deu") && !s.has_subtitles_in("fra"));
        assert_eq!(parse_source(r#"{"MediaSources":[]}"#), None);
    }

    #[test]
    fn only_a_larger_file_is_converted() {
        let file = |width, height, mbps: u64| Source {
            width,
            height,
            bitrate: mbps * 1_000_000,
            ..Source::default()
        };
        let q = Quality::parse;
        assert!(q("", "").fits(&file(3840, 2160, 90)));
        assert!(q("1080", "").fits(&file(1920, 1088, 30)));
        // As wide as 4K, although it has few lines.
        assert!(!q("1080", "").fits(&file(2560, 1070, 30)));
        assert!(!q("720", "").fits(&file(1920, 1080, 5)));
        assert!(q("1080", "8").fits(&file(1920, 800, 8)));
        assert!(!q("1080", "8").fits(&file(1920, 800, 9)));
        assert!(!q("", "4").fits(&file(640, 480, 0)));
        assert_eq!(q("999", "7"), Quality::default());
        assert_eq!(q("720", "auto").bitrate(), 6_000_000);
        assert_eq!(q("720", "2").bitrate(), 2_000_000);
    }

    #[test]
    fn the_server_is_asked_for_a_smaller_one() {
        let s = parse_source(INFO).unwrap();
        let body = convert_body(&account(), &s, Quality::parse("720", "4"), Some(2), false);
        let v = parse_json(&body).unwrap();
        let number = |name| v.get(name).and_then(Json::as_f64);
        assert_eq!(number("MaxStreamingBitrate"), Some(4e6));
        assert_eq!(number("AudioStreamIndex"), Some(2.0));
        assert_eq!(number("SubtitleStreamIndex"), Some(-1.0));
        assert!(body.contains(r#""Property":"Width","Value":"1280""#));
        assert!(body.contains(r#""Property":"Height","Value":"720""#));
        assert!(body.contains(r#""AudioCodec":"aac,"#));
        let body = convert_body(&account(), &s, Quality::parse("", "4"), None, true);
        assert!(parse_json(&body).is_some());
        assert!(body.contains(r#""Conditions":[]"#) && body.contains(r#""AudioCodec":"ac3,"#));
    }

    #[test]
    fn the_answer_has_an_address_or_not() {
        let reply = |url: &str| {
            format!(r#"{{"PlaySessionId":"p1","MediaSources":[{{"TranscodingUrl":"{url}"}}]}}"#)
        };
        let a = account();
        let got = parse_converted(&a, &reply("/videos/s1/master.m3u8?x=1")).unwrap();
        assert_eq!(got.url, "http://10.0.0.5:8096/videos/s1/master.m3u8?x=1");
        assert_eq!(got.session, "p1");
        assert_eq!(parse_converted(&a, &reply("http://evil/x")), None);
        assert_eq!(parse_converted(&a, r#"{"MediaSources":[{}]}"#), None);
        assert!(stop_converting_url(&a, "d 1", "p1").ends_with("?deviceId=d%201&playSessionId=p1"));
    }

    #[test]
    fn languages_have_more_than_one_code() {
        for (a, b) in [
            ("hu", "hun"),
            ("ger", "deu"),
            ("ja", "jpn"),
            ("pt-BR", "por"),
            ("tgl", "TGL"),
        ] {
            assert!(same_language(a, b), "{a} {b}");
        }
        for (a, b) in [("eng", "enm"), ("", ""), ("und", "und"), ("spa", "eng")] {
            assert!(!same_language(a, b), "{a} {b}");
        }
    }
}
