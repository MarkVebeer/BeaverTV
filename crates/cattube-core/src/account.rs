//! Signing in the way the YouTube TV app does it: a code
//! shown on the TV, entered on a phone or computer (google.com/device), and
//! tokens that are refreshed as they run out. Several accounts can be kept.
//!
//! | What | Request |
//! |---|---|
//! | the TV app's client | `GET https://www.youtube.com/tv` → `base-js` script → `clientId:"…",…:"<secret>"` |
//! | a code | `POST https://www.youtube.com/o/oauth2/device/code` `{client_id, scope, device_id, device_model}` |
//! | signed in yet? | `POST https://www.youtube.com/o/oauth2/token` `{client_id, client_secret, code, grant_type: …device/1.0}` |
//! | fresh token | the same, `{refresh_token, grant_type: refresh_token}` |
//! | who | `POST /youtubei/v1/account/accounts_list` (signed in) |
//!
//! The client id is read from YouTube's own TV page each time it is needed,
//! not kept in this source. Tokens live in `accounts.conf`.

use crate::mpv::{Json, json_string, parse_json};
use std::path::{Path, PathBuf};

pub const TV_PAGE: &str = "https://www.youtube.com/tv";
pub const CODE_URL: &str = "https://www.youtube.com/o/oauth2/device/code";
pub const TOKEN_URL: &str = "https://www.youtube.com/o/oauth2/token";
const SCOPE: &str = "http://gdata.youtube.com https://www.googleapis.com/auth/youtube-paid-content";
/// The message for an account whose sign-in Google has taken back. The screens
/// know it, and offer to sign in again.
pub const SIGNED_OUT: &str = "YouTube has signed this account out";
const DEVICE_GRANT: &str = "http://oauth.net/grant_type/device/1.0";

/// The TV app's sign-in client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

/// The address of the TV app's script in the TV page: a plain
/// `<script id="base-js" src="…">`, or (for TV browsers) a script that
/// sets `s.src = '/s/_/kabuki/…/m=base'` and adds the tag itself.
pub fn base_js_path(tv_page: &str) -> Option<String> {
    let ok = |p: &str| {
        (p.starts_with('/') && !p.contains("..") && !p.contains('\\') && p.len() < 512)
            .then(|| p.to_string())
    };
    if let Some(at) = tv_page.find("id=\"base-js\"") {
        let rest = &tv_page[at..];
        if let Some(src) = rest.find("src=\"").map(|i| i + 5)
            && let Some(end) = rest[src..].find('"')
        {
            return ok(&rest[src..src + end]);
        }
    }
    tv_page
        .match_indices("'/s/_/kabuki/")
        .filter_map(|(i, _)| {
            let p = &tv_page[i + 1..];
            ok(&p[..p.find('\'')?])
        })
        .find(|p| p.ends_with("/m=base"))
}

/// `clientId:"…",<name>:"<secret>"` from the TV app's script.
pub fn parse_client(base_js: &str) -> Option<Client> {
    let at = base_js.find("clientId:\"")? + 10;
    let rest = &base_js[at..];
    let end = rest.find('"')?;
    let id = &rest[..end];
    // The secret is the next quoted value after the id.
    let after = &rest[end + 1..];
    let q1 = after.find(":\"")? + 2;
    if after[..q1].contains('}') || q1 > 40 {
        return None;
    }
    let q2 = after[q1..].find('"')?;
    let secret = &after[q1..q1 + q2];
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() < 200
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    };
    (ok(id) && ok(secret)).then(|| Client {
        id: id.to_string(),
        secret: secret.to_string(),
    })
}

/// A code for the TV: what to show, and what to ask with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCode {
    pub device_code: String,
    /// "WZY-WHH-FZQ".
    pub user_code: String,
    /// "https://www.google.com/device".
    pub url: String,
    pub interval: u64,
    pub expires_in: u64,
}

pub fn code_body(client: &Client, device_id: &str) -> String {
    format!(
        "{{\"client_id\":{},\"scope\":{},\"device_id\":{},\"device_model\":\"ytlr::\"}}",
        json_string(&client.id),
        json_string(SCOPE),
        json_string(device_id)
    )
}

pub fn parse_code(body: &str) -> Option<DeviceCode> {
    let v = parse_json(body.trim())?;
    let s = |k: &str| v.get(k).and_then(Json::as_str).map(str::to_string);
    let n = |k: &str| v.get(k).and_then(Json::as_f64).map(|f| f as u64);
    Some(DeviceCode {
        device_code: s("device_code")?,
        user_code: s("user_code")?,
        url: s("verification_url").unwrap_or_else(|| "https://www.google.com/device".into()),
        interval: n("interval").unwrap_or(5).clamp(1, 60),
        expires_in: n("expires_in").unwrap_or(1800),
    })
}

pub fn poll_body(client: &Client, device_code: &str) -> String {
    format!(
        "{{\"client_id\":{},\"client_secret\":{},\"code\":{},\"grant_type\":{}}}",
        json_string(&client.id),
        json_string(&client.secret),
        json_string(device_code),
        json_string(DEVICE_GRANT)
    )
}

pub fn refresh_body(client: &Client, refresh_token: &str) -> String {
    format!(
        "{{\"client_id\":{},\"client_secret\":{},\"refresh_token\":{},\"grant_type\":\"refresh_token\"}}",
        json_string(&client.id),
        json_string(&client.secret),
        json_string(refresh_token)
    )
}

/// What a token request said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenReply {
    /// Signed in: the token, how long it lasts (s), and the refresh token
    /// (only on the first sign-in).
    Token {
        access: String,
        expires_in: u64,
        refresh: Option<String>,
    },
    /// Not entered yet: ask again.
    Pending,
    /// Asked too often: wait longer.
    SlowDown,
    /// The code is too old.
    Expired,
    /// Refused on the phone.
    Denied,
    /// The code was used, or the account's sign-in was taken back. Only this
    /// one means that the account is signed out.
    Invalid,
    /// YouTube's TV app has another client by now.
    OldClient,
    /// Anything else, for the log. It says nothing about the sign-in.
    Unclear(String),
}

pub fn parse_token(body: &str) -> TokenReply {
    let Some(v) = parse_json(body.trim()) else {
        return TokenReply::Unclear("unreadable answer".into());
    };
    if let Some(err) = v.get("error").and_then(Json::as_str) {
        return match err {
            "authorization_pending" => TokenReply::Pending,
            "slow_down" => TokenReply::SlowDown,
            "expired_token" => TokenReply::Expired,
            "access_denied" => TokenReply::Denied,
            "invalid_grant" => TokenReply::Invalid,
            "invalid_client" | "unauthorized_client" => TokenReply::OldClient,
            other => TokenReply::Unclear(other.to_string()),
        };
    }
    match v.get("access_token").and_then(Json::as_str) {
        Some(a) if !a.is_empty() && !a.contains(['\n', '\r']) => TokenReply::Token {
            access: a.to_string(),
            // A day at most, whatever the answer says.
            expires_in: v
                .get("expires_in")
                .and_then(Json::as_f64)
                .unwrap_or(3600.0)
                .clamp(0.0, 86_400.0) as u64,
            refresh: v
                .get("refresh_token")
                .and_then(Json::as_str)
                .filter(|r| !r.is_empty() && !r.contains(['\n', '\r']))
                .map(str::to_string),
        },
        _ => TokenReply::Unclear("no token in the answer".into()),
    }
}

/// Who an account is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Owner {
    pub id: String,
    pub name: String,
    pub photo: String,
}

/// `account/accounts_list` → who is signed in.
pub fn parse_owner(body: &str) -> Option<Owner> {
    let v = parse_json(body.trim())?;
    fn find<'a>(v: &'a Json, key: &str) -> Option<&'a Json> {
        match v {
            Json::Obj(kv) => kv
                .iter()
                .find_map(|(k, x)| if k == key { Some(x) } else { find(x, key) }),
            Json::Arr(a) => a.iter().find_map(|x| find(x, key)),
            _ => None,
        }
    }
    /// The text with this name, however deep. Some are inside an object of
    /// the same name.
    fn text_of(v: &Json, key: &str) -> Option<String> {
        match find(v, key)? {
            Json::Str(s) => Some(s.clone()).filter(|s| !s.is_empty()),
            inner => text_of(inner, key),
        }
    }
    let item = find(&v, "accountItem").or_else(|| find(&v, "accountItemRenderer"))?;
    let name = crate::youtube::text(item.get("accountName"));
    let photo = item
        .get("accountPhoto")
        .and_then(|p| p.get("thumbnails"))
        .and_then(Json::as_arr)
        .and_then(|t| t.last())
        .and_then(|t| t.get("url"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    // Names and pictures can be the same.
    let id = ["obfuscatedGaiaId", "datasyncIdToken", "clientCacheKey"]
        .iter()
        .find_map(|key| text_of(item, key))
        .unwrap_or_default();
    (!name.is_empty()).then_some(Owner { id, name, photo })
}

pub fn accounts_list_body(ctx: &str) -> String {
    format!("{{\"context\":{ctx},\"accountReadMask\":{{\"returnOwner\":true}}}}")
}

// ---------------------------------------------------------------- accounts

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Account {
    /// What YouTube knows the account by. Empty when it did not say.
    pub id: String,
    pub name: String,
    pub photo: String,
    pub refresh_token: String,
}

/// The signed-in accounts (`accounts.conf`) and the device id YouTube
/// knows this TV by.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Accounts {
    pub device_id: String,
    pub list: Vec<Account>,
    pub active: usize,
    /// The file with the accounts could not be read yet. They are in there.
    pub unread: bool,
}

impl Accounts {
    pub fn active(&self) -> Option<&Account> {
        self.list.get(self.active)
    }

    /// Add an account and make it the one in use. [`Accounts::name`] finds out
    /// if it was here before.
    pub fn add(&mut self, a: Account) {
        self.list.retain(|x| x.refresh_token != a.refresh_token);
        self.list.push(a);
        self.active = self.list.len() - 1;
    }

    /// The account in use stays the same, unless it is the one that goes.
    pub fn remove(&mut self, i: usize) {
        if i < self.list.len() {
            self.list.remove(i);
            if i < self.active {
                self.active -= 1;
            }
        }
        self.active = self.active.min(self.list.len().saturating_sub(1));
    }

    /// Who has this sign-in is known now. When the account is here twice, only
    /// the new sign-in stays: that one works.
    pub fn name(&mut self, refresh_token: &str, owner: Owner) {
        let Some(at) = self
            .list
            .iter()
            .position(|a| a.refresh_token == refresh_token)
        else {
            return;
        };
        let Owner { id, name, photo } = owner;
        let new = self.list[at].name.is_empty();
        let twin = self.list.iter().position(|a| {
            a.refresh_token != refresh_token
                && if a.id.is_empty() || id.is_empty() {
                    // From before the ids were kept.
                    new && a.name == name && a.photo == photo
                } else {
                    a.id == id
                }
        });
        self.list[at].id = id;
        self.list[at].name = name;
        self.list[at].photo = photo;
        if let Some(twin) = twin {
            let in_use = self.active == twin;
            self.remove(twin);
            if in_use {
                self.active = at - usize::from(twin < at);
            }
        }
    }

    pub fn from_conf(text: &str) -> Self {
        let mut acc = Accounts::default();
        let mut cur: Option<Account> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[account]" {
                if let Some(a) = cur.take().filter(|a| !a.refresh_token.is_empty()) {
                    acc.list.push(a);
                }
                cur = Some(Account::default());
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim().to_string());
            match (&mut cur, k) {
                (None, "device_id") if v.len() <= 64 => acc.device_id = v,
                (None, "active") => acc.active = v.parse().unwrap_or(0),
                (Some(a), "id") => a.id = v,
                (Some(a), "name") => a.name = v,
                (Some(a), "photo") => a.photo = v,
                (Some(a), "refresh_token") => a.refresh_token = v,
                _ => {}
            }
        }
        if let Some(a) = cur.filter(|a| !a.refresh_token.is_empty()) {
            acc.list.push(a);
        }
        acc.active = acc.active.min(acc.list.len().saturating_sub(1));
        acc
    }

    pub fn to_conf(&self) -> String {
        let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
        let mut s = format!(
            "# YouTube accounts (contains sign-in tokens)\ndevice_id = {}\nactive = {}\n",
            clean(&self.device_id),
            self.active
        );
        for a in &self.list {
            s.push_str(&format!(
                "\n[account]\nid = {}\nname = {}\nphoto = {}\nrefresh_token = {}\n",
                clean(&a.id),
                clean(&a.name),
                clean(&a.photo),
                clean(&a.refresh_token)
            ));
        }
        s
    }
}

pub fn accounts_path(config: &Path) -> PathBuf {
    config.join("accounts.conf")
}

pub fn load(config: &Path) -> Accounts {
    let path = accounts_path(config);
    let mut a = match tv_platform::secret::load(&path, &path.with_extension("conf.tmp")) {
        Ok(text) => text.map(|t| Accounts::from_conf(&t)).unwrap_or_default(),
        Err(_) => Accounts {
            unread: true,
            ..Accounts::default()
        },
    };
    if a.device_id.is_empty() {
        a.device_id = crate::util::random_hex(16).unwrap_or_else(|_| "cattube".into());
    }
    a
}

/// Save atomically, encrypted for this Windows user (tokens). Accounts that
/// were not read yet come along first.
pub fn save(config: &Path, a: &mut Accounts) -> std::io::Result<()> {
    if a.unread {
        let mut all = load(config);
        if all.unread {
            return Err(std::io::Error::other("another program uses the file"));
        }
        for new in std::mem::take(&mut a.list) {
            all.add(new);
        }
        *a = all;
    }
    std::fs::create_dir_all(config)?;
    let path = accounts_path(config);
    tv_platform::secret::write(&path, &path.with_extension("conf.tmp"), &a.to_conf())
}

/// A UUID-shaped device id from 16 random hex bytes.
pub fn device_uuid(hex32: &str) -> String {
    let h: String = hex32
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(32)
        .collect();
    if h.len() < 32 {
        return "00000000-0000-4000-8000-000000000000".into();
    }
    format!(
        "{}-{}-4{}-a{}-{}",
        &h[0..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_from_the_tv_app() {
        let page = r#"<script id="base-js" src="/s/_/kabuki/_/js/k=kabuki.base/m=base" nonce="x"></script>"#;
        assert_eq!(
            base_js_path(page).as_deref(),
            Some("/s/_/kabuki/_/js/k=kabuki.base/m=base")
        );
        assert_eq!(base_js_path(r#"id="base-js" src="https://evil/x""#), None);
        // What a TV browser gets: the tag is made by a script.
        let page = r#"s.src = policy.createScriptURL('/s/_/kabuki/_/js/k\x3dkabuki.base\/m\x3dbase'); }}); } else {s.src = '/s/_/kabuki/_/js/k=kabuki.base/am=A/m=base';}s.id = 'base-js';"#;
        assert_eq!(
            base_js_path(page).as_deref(),
            Some("/s/_/kabuki/_/js/k=kabuki.base/am=A/m=base")
        );
        let js = r#"a.b={clientId:"12345-abc.apps.googleusercontent.com",Za:"SeCrEt_1"},c=2"#;
        assert_eq!(
            parse_client(js),
            Some(Client {
                id: "12345-abc.apps.googleusercontent.com".into(),
                secret: "SeCrEt_1".into()
            })
        );
        assert_eq!(parse_client(r#"clientId:"x"}"#), None);
    }

    #[test]
    fn code_and_tokens() {
        let c = parse_code(
            r#"{"device_code":"dc","user_code":"WZY-WHH-FZQ","expires_in":1800,"interval":5,"verification_url":"https://www.google.com/device"}"#,
        )
        .unwrap();
        assert_eq!((c.user_code.as_str(), c.interval), ("WZY-WHH-FZQ", 5));
        assert_eq!(
            parse_token(r#"{"error":"authorization_pending"}"#),
            TokenReply::Pending
        );
        assert_eq!(
            parse_token(r#"{"error":"slow_down"}"#),
            TokenReply::SlowDown
        );
        let error = |name: &str| parse_token(&format!("{{\"error\":\"{name}\"}}"));
        assert_eq!(error("expired_token"), TokenReply::Expired);
        assert_eq!(error("access_denied"), TokenReply::Denied);
        assert_eq!(error("invalid_grant"), TokenReply::Invalid);
        assert_eq!(error("invalid_client"), TokenReply::OldClient);
        // Trouble at YouTube never reads as signed out.
        for body in ["", "<html>", "{}", r#"{"error":"internal_failure"}"#] {
            assert!(
                matches!(parse_token(body), TokenReply::Unclear(_)),
                "{body}"
            );
        }
        assert_eq!(
            parse_token(
                r#"{"access_token":"ya29.x","expires_in":3599,"refresh_token":"1//r","token_type":"Bearer"}"#
            ),
            TokenReply::Token {
                access: "ya29.x".into(),
                expires_in: 3599,
                refresh: Some("1//r".into())
            }
        );
        let cl = Client {
            id: "i".into(),
            secret: "s".into(),
        };
        assert!(
            poll_body(&cl, "dc")
                .contains(r#""grant_type":"http://oauth.net/grant_type/device/1.0""#)
        );
        assert!(refresh_body(&cl, "1//r").contains(r#""refresh_token":"1//r""#));
        assert!(code_body(&cl, "dev").contains(r#""device_model":"ytlr::""#));
    }

    fn owner(id: &str, name: &str) -> Owner {
        Owner {
            id: id.into(),
            name: name.into(),
            photo: "p.jpg".into(),
        }
    }

    fn account(refresh_token: &str) -> Account {
        Account {
            refresh_token: refresh_token.into(),
            ..Account::default()
        }
    }

    #[test]
    fn accounts_round_trip_and_switch() {
        let mut a = Accounts {
            device_id: "dev".into(),
            ..Accounts::default()
        };
        a.add(account("1//a"));
        a.name("1//a", owner("g1", "Kat"));
        a.add(account("1//b"));
        a.name("1//b", owner("", "Tom"));
        assert_eq!(a.active, 1);
        assert_eq!(Accounts::from_conf(&a.to_conf()), a);
        // Another one goes: the one in use stays in use.
        a.add(account("1//c"));
        a.active = 1;
        a.remove(0);
        assert_eq!(a.active().unwrap().name, "Tom");
        // The new sign-in of an account that is here takes its place.
        a.add(account("1//t2"));
        a.name("1//t2", owner("g2", "Tom"));
        let left: Vec<&str> = a.list.iter().map(|a| a.refresh_token.as_str()).collect();
        assert_eq!((left, a.active), (vec!["1//c", "1//t2"], 1));
        a.remove(1);
        a.remove(0);
        assert_eq!((a.active(), a.active), (None, 0));
    }

    #[test]
    fn accounts_that_look_alike_both_stay() {
        let mut a = Accounts::default();
        for (token, id) in [("1//a", ""), ("1//b", "")] {
            a.add(account(token));
            a.list[a.active].name = "Kat".into();
            a.list[a.active].photo = "p.jpg".into();
            a.list[a.active].id = id.into();
        }
        // Their ids come later.
        a.name("1//a", owner("g1", "Kat"));
        a.name("1//b", owner("g2", "Kat"));
        assert_eq!(a.list.len(), 2);
        // A new sign-in of the first one, with another picture by now.
        a.add(account("1//c"));
        a.name("1//c", owner("g1", "Kat"));
        let left: Vec<&str> = a.list.iter().map(|a| a.refresh_token.as_str()).collect();
        assert_eq!((left, a.active), (vec!["1//b", "1//c"], 1));
    }

    #[test]
    fn accounts_in_a_locked_file_are_not_lost() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("cattube-locked-{}", std::process::id()));
        let mut old = load(&dir);
        old.add(account("1//old"));
        save(&dir, &mut old).unwrap();
        let open = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .open(accounts_path(&dir))
            .unwrap();
        let mut a = load(&dir);
        assert!(a.unread && a.list.is_empty());
        a.add(account("1//new"));
        assert!(save(&dir, &mut a).is_err());
        drop(open);
        save(&dir, &mut a).unwrap();
        assert_eq!((a.list.len(), a.active), (2, 1));
        assert_eq!(load(&dir), a);
        assert_eq!(a.device_id, old.device_id);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn account_name() {
        let body = r#"{"contents":[{"accountSectionListRenderer":{"contents":[{"accountItemSectionRenderer":{"contents":[{"accountItem":{"accountName":{"simpleText":"Kat Cat"},"accountPhoto":{"thumbnails":[{"url":"https://yt3/a=s48"},{"url":"https://yt3/a=s88"}]}}}]}}]}}]}"#;
        assert_eq!(
            parse_owner(body),
            Some(Owner {
                id: String::new(),
                name: "Kat Cat".into(),
                photo: "https://yt3/a=s88".into()
            })
        );
        let with = |token: &str| {
            let item =
                format!(r#""accountItem":{{"serviceEndpoint":{{"supportedTokens":[{token}]}},"#);
            parse_owner(&body.replace(r#""accountItem":{"#, &item))
                .unwrap()
                .id
        };
        let gaia = r#"{"accountStateToken":{"hasChannel":true,"obfuscatedGaiaId":"g1"}}"#;
        assert_eq!(with(gaia), "g1");
        let nested = r#"{"datasyncIdToken":{"datasyncIdToken":"d1"}}"#;
        assert_eq!(with(nested), "d1");
        assert_eq!(
            device_uuid("0123456789abcdef0123456789abcdef"),
            "01234567-89ab-4def-a123-456789abcdef"
        );
    }
}
