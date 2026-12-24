//! The Jellyfin side of Catfyn: server discovery, sign-in, several
//! accounts (each may be "incognito": nothing is marked as watched),
//! library browsing, playback in mpv and watch-progress reporting.
//!
//! Everything here is pure or builds `mpv` options, so it is
//! unit-tested without a server. Network access happens in the app's
//! background jobs. API facts (Jellyfin 10.9/10.10 REST API):
//!
//! | What | Request |
//! |---|---|
//! | discovery | UDP broadcast `who is JellyfinServer?` to port 7359 → JSON `{Address, Id, Name}` |
//! | sign in | `POST /Users/AuthenticateByName {"Username","Pw"}` → `{User{Id,Name}, AccessToken}` |
//! | libraries | `GET /Users/{u}/Views` |
//! | continue watching | `GET /Users/{u}/Items/Resume` |
//! | next up | `GET /Shows/NextUp?UserId={u}` |
//! | latest | `GET /Users/{u}/Items/Latest?ParentId={lib}` (bare array) |
//! | a library | `GET /Users/{u}/Items?ParentId=…&Recursive=true&IncludeItemTypes=Movie,Series` |
//! | seasons / episodes | `GET /Shows/{s}/Seasons`, `GET /Shows/{s}/Episodes?SeasonId=…` |
//! | more like this | `GET /Items/{id}/Similar?userId={u}` |
//! | watched / favorite | `POST` or `DELETE /UserPlayedItems/{id}?userId={u}`, `/UserFavoriteItems/{id}?userId={u}` |
//! | images | `GET /Items/{id}/Images/{Primary|Backdrop/0}?maxWidth=…&format=Png` (no auth) |
//! | play | `GET /Videos/{id}/stream?static=true` (direct play, any codec mpv can decode: 4K, HDR) |
//! | progress | `POST /Sessions/Playing`, `/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped` |
//!
//! The access token never appears on a command line: requests are sent by the
//! app itself, and mpv gets its header over the pipe.

use crate::error::{Error, Result};
use crate::mpv::{Json, json_string, parse_json};
use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const CLIENT: &str = "BeaverTV";
/// The name Jellyfin shows for this device: the machine's hostname.
pub fn device_name() -> String {
    tv_platform::system::hostname()
        .map(|h| {
            h.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "-_. ".contains(*c))
                .collect::<String>()
        })
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "Windows".into())
}
pub const DISCOVERY_PORT: u16 = 7359;
pub const DISCOVERY_MESSAGE: &str = "who is JellyfinServer?";
/// Ticks per second (Jellyfin positions are 100 ns ticks).
pub const TICKS: f64 = 10_000_000.0;

// ------------------------------------------------------------------ servers

/// A server that answered discovery (or was typed in).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// Base URL, e.g. `http://192.168.1.20:8096` (no trailing slash).
    pub address: String,
}

/// Parse one discovery reply.
pub fn parse_discovery(text: &str) -> Option<Server> {
    let v = parse_json(text.trim())?;
    let address = normalize_address(v.get("Address")?.as_str()?)?;
    Some(Server {
        id: v.get("Id").and_then(Json::as_str).unwrap_or("").to_string(),
        name: v
            .get("Name")
            .and_then(Json::as_str)
            .unwrap_or("Jellyfin")
            .to_string(),
        address,
    })
}

/// Broadcast a discovery request and collect answers for `wait`.
pub fn discover(wait: Duration) -> Vec<Server> {
    let mut out: Vec<Server> = Vec::new();
    let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return out;
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.send_to(
        DISCOVERY_MESSAGE.as_bytes(),
        (Ipv4Addr::BROADCAST, DISCOVERY_PORT),
    );
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 2048];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if left.is_zero() || sock.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                if let Some(s) = parse_discovery(&String::from_utf8_lossy(&buf[..n]))
                    && !out.iter().any(|o| o.address == s.address)
                {
                    out.push(s);
                }
            }
            // Windows reports a refused send here; other servers may still answer.
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
            Err(_) => break,
        }
    }
    if out.is_empty() {
        out = scan(Duration::from_millis(300));
    }
    out
}

/// Servers that did not answer discovery (often one in a container without
/// its discovery port): hosts of this network with Jellyfin's port open
/// that say who they are at `/System/Info/Public`.
fn scan(timeout: Duration) -> Vec<Server> {
    crate::net::scan_lan(8096, timeout)
        .into_iter()
        .filter_map(|ip| {
            let addr = std::net::SocketAddrV4::new(ip, 8096);
            let body = crate::net::get_small(
                addr,
                "/System/Info/Public",
                &[],
                Duration::from_secs(2),
                16 * 1024,
            )
            .ok()?;
            parse_public_info(&body, &format!("http://{ip}:8096"))
        })
        .collect()
}

/// `/System/Info/Public` → the server (name and id), at `address`.
pub fn parse_public_info(text: &str, address: &str) -> Option<Server> {
    let v = parse_json(text.trim())?;
    let name = v.get("ServerName")?.as_str()?.to_string();
    Some(Server {
        id: v.get("Id").and_then(Json::as_str).unwrap_or("").to_string(),
        name,
        address: address.to_string(),
    })
}

/// `192.168.1.5`, `jelly.lan:8096/`, `https://x` → a base URL, or `None`
/// for anything that is not a plain http(s) host[:port][/path].
pub fn normalize_address(input: &str) -> Option<String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let with_scheme = if s.starts_with("http://") || s.starts_with("https://") {
        s.to_string()
    } else if s.contains("://") || s.split('/').next().is_some_and(|h| h.ends_with(':')) {
        // Another scheme, or "host:" without a port.
        return None;
    } else {
        // Jellyfin's default port when none is given.
        let host_has_port = s.split('/').next().is_some_and(|h| h.contains(':'));
        if host_has_port {
            format!("http://{s}")
        } else {
            let (host, path) = s.split_once('/').unwrap_or((s, ""));
            if path.is_empty() {
                format!("http://{host}:8096")
            } else {
                format!("http://{host}:8096/{path}")
            }
        }
    };
    crate::mpv::is_playable_url(&with_scheme).then_some(with_scheme)
}

/// `https://host:port` of an address, or `None` when it has no host.
pub fn origin(address: &str) -> Option<&str> {
    let host = address.find("://")? + 3;
    let end = address[host..]
        .find(['/', '?', '#'])
        .map_or(address.len(), |i| host + i);
    (end > host).then(|| &address[..end])
}

// ----------------------------------------------------------------- accounts

/// The kind of media server an account (and an item) belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Backend {
    #[default]
    Jellyfin,
    Plex,
}

impl Backend {
    pub const ALL: [Backend; 2] = [Backend::Jellyfin, Backend::Plex];

    pub fn key(self) -> &'static str {
        match self {
            Self::Jellyfin => "jellyfin",
            Self::Plex => "plex",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Jellyfin => "Jellyfin",
            Self::Plex => "Plex",
        }
    }

    pub fn from_key(s: &str) -> Self {
        if s == "plex" {
            Self::Plex
        } else {
            Self::Jellyfin
        }
    }
}

/// A signed-in user on a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Account {
    pub backend: Backend,
    pub server: String,
    pub server_name: String,
    pub user_id: String,
    pub user_name: String,
    /// Jellyfin: the access token. Plex: the server's own token (empty for
    /// a server on the home network that lets everyone in).
    pub token: String,
    /// Watch progress is not reported (nothing is marked as watched).
    pub incognito: bool,
    /// Plex: the plex.tv sign-in, to find the server again when its
    /// address changes, and the server's id.
    pub cloud_token: String,
    pub server_id: String,
}

/// All Catfyn accounts (`accounts.conf` in [`crate::env::config_dir`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Accounts {
    pub device_id: String,
    pub list: Vec<Account>,
    /// The account Catfyn opens with.
    pub active: usize,
}

impl Accounts {
    pub fn active(&self) -> Option<&Account> {
        self.list.get(self.active)
    }

    /// Kinds of server that have an account (for the Jellyfin | Plex
    /// switch).
    pub fn backends(&self) -> Vec<Backend> {
        Backend::ALL
            .into_iter()
            .filter(|&b| self.list.iter().any(|a| a.backend == b))
            .collect()
    }

    /// Add (or replace the same user on the same server) and make it active.
    pub fn add(&mut self, a: Account) {
        if let Some(i) = self
            .list
            .iter()
            .position(|x| x.backend == a.backend && x.server == a.server && x.user_id == a.user_id)
        {
            let incognito = self.list[i].incognito;
            self.list[i] = Account { incognito, ..a };
            self.active = i;
        } else {
            self.list.push(a);
            self.active = self.list.len() - 1;
        }
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.list.len() {
            self.list.remove(i);
        }
        self.active = self.active.min(self.list.len().saturating_sub(1));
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
                if let Some(a) = cur.take().filter(has_sign_in) {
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
                (None, "device_id") if is_token_like(&v) => acc.device_id = v,
                (None, "active") => acc.active = v.parse().unwrap_or(0),
                (Some(a), "server") => a.server = normalize_address(&v).unwrap_or_default(),
                (Some(a), "server_name") => a.server_name = v,
                (Some(a), "user_id") if is_token_like(&v) => a.user_id = v,
                (Some(a), "user_name") => a.user_name = v,
                (Some(a), "token") if is_token_like(&v) => a.token = v,
                (Some(a), "incognito") => a.incognito = v == "true",
                (Some(a), "backend") => a.backend = Backend::from_key(&v),
                (Some(a), "cloud_token") if is_token_like(&v) => a.cloud_token = v,
                (Some(a), "server_id") if is_token_like(&v) => a.server_id = v,
                _ => {}
            }
        }
        if let Some(a) = cur.filter(has_sign_in) {
            acc.list.push(a);
        }
        acc.list
            .retain(|a| !a.server.is_empty() && !a.user_id.is_empty());
        acc.active = acc.active.min(acc.list.len().saturating_sub(1));
        acc
    }

    pub fn to_conf(&self) -> String {
        let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
        let mut s = format!(
            "# Catfyn accounts (contains sign-in tokens)\ndevice_id = {}\nactive = {}\n",
            self.device_id, self.active
        );
        for a in &self.list {
            s.push_str(&format!(
                "\n[account]\nbackend = {}\nserver = {}\nserver_name = {}\nuser_id = {}\nuser_name = {}\ntoken = {}\nincognito = {}\n",
                a.backend.key(),
                clean(&a.server),
                clean(&a.server_name),
                clean(&a.user_id),
                clean(&a.user_name),
                clean(&a.token),
                a.incognito
            ));
            if !a.cloud_token.is_empty() {
                s.push_str(&format!("cloud_token = {}\n", clean(&a.cloud_token)));
            }
            if !a.server_id.is_empty() {
                s.push_str(&format!("server_id = {}\n", clean(&a.server_id)));
            }
        }
        s
    }
}

/// A Jellyfin account needs its token; a Plex one may have none (a
/// server on the home network that lets everyone in).
fn has_sign_in(a: &Account) -> bool {
    !a.token.is_empty() || a.backend == Backend::Plex
}

/// Ids and tokens are hex / GUID-like (Plex tokens also use `_`).
pub fn is_token_like(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `config` is Catfyn's config folder ([`crate::env::config_dir`]).
pub fn accounts_path(config: &Path) -> PathBuf {
    config.join("accounts.conf")
}

pub fn load_accounts(config: &Path) -> Accounts {
    let path = accounts_path(config);
    let mut a = tv_platform::secret::load(&path, &path.with_extension("conf.tmp"))
        .map(|t| Accounts::from_conf(&t))
        .unwrap_or_default();
    if a.device_id.is_empty() {
        a.device_id = crate::util::random_hex(16).unwrap_or_else(|_| "catfyn".into());
    }
    a
}

/// Save atomically, encrypted for this Windows user (tokens).
pub fn save_accounts(config: &Path, a: &Accounts) -> std::io::Result<()> {
    let path = accounts_path(config);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    tv_platform::secret::write(&path, &path.with_extension("conf.tmp"), &a.to_conf())
}

// ------------------------------------------------------------------ requests

/// The `Authorization` header value (`Token` only once signed in).
pub fn auth_value(device_id: &str, token: Option<&str>) -> String {
    let mut s = format!(
        "MediaBrowser Client=\"{CLIENT}\", Device=\"{}\", DeviceId=\"{device_id}\", Version=\"{}\"",
        device_name(),
        crate::env::version()
    );
    if let Some(t) = token {
        s.push_str(&format!(", Token=\"{t}\""));
    }
    s
}

/// The headers of every request to the server.
pub fn headers(device_id: &str, token: Option<&str>) -> [(&'static str, String); 3] {
    [
        ("Authorization", auth_value(device_id, token)),
        ("Accept", "application/json".into()),
        ("Content-Type", "application/json".into()),
    ]
}
/// Percent-encode a query value.
pub(crate) fn q(s: &str) -> String {
    crate::util::percent_encode(s)
}

pub fn login_body(user: &str, password: &str) -> String {
    format!(
        "{{\"Username\":{},\"Pw\":{}}}",
        json_string(user),
        json_string(password)
    )
}

pub fn login_url(server: &str) -> String {
    format!("{server}/Users/AuthenticateByName")
}

/// `AuthenticateByName` reply → (user id, user name, token).
pub fn parse_login(text: &str) -> Option<(String, String, String)> {
    let v = parse_json(text.trim())?;
    let token = v.get("AccessToken")?.as_str()?.to_string();
    let user = v.get("User")?;
    let id = user.get("Id")?.as_str()?.to_string();
    let name = user
        .get("Name")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    (is_token_like(&token) && is_token_like(&id)).then_some((id, name, token))
}

/// How long the server keeps a Quick Connect code.
pub const QUICK_LIFETIME: Duration = Duration::from_secs(10 * 60);

/// A Quick Connect request: the user approves `code` on a device that is
/// signed in, and `secret` then gives us the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quick {
    pub code: String,
    pub secret: String,
    pub approved: bool,
}

pub fn quick_enabled_url(server: &str) -> String {
    format!("{server}/QuickConnect/Enabled")
}

/// POST, with an empty body.
pub fn quick_start_url(server: &str) -> String {
    format!("{server}/QuickConnect/Initiate")
}

/// Whether the code is approved. GET, with [`quick_query`].
pub fn quick_state_url(server: &str) -> String {
    format!("{server}/QuickConnect/Connect")
}

pub fn quick_query(secret: &str) -> String {
    format!("secret={}", q(secret))
}

/// Answers like a password sign-in: see [`parse_login`].
pub fn quick_login_url(server: &str) -> String {
    format!("{server}/Users/AuthenticateWithQuickConnect")
}

pub fn quick_login_body(secret: &str) -> String {
    format!("{{\"Secret\":{}}}", json_string(secret))
}

/// Reply of `Initiate` and `Connect`.
pub fn parse_quick(text: &str) -> Option<Quick> {
    let v = parse_json(text.trim())?;
    let field = |name: &str| Some(v.get(name)?.as_str()?.to_string());
    let (code, secret) = (field("Code")?, field("Secret")?);
    (is_token_like(&code) && is_token_like(&secret)).then_some(Quick {
        code,
        secret,
        approved: v.get("Authenticated").and_then(Json::as_bool) == Some(true),
    })
}

const ITEM_FIELDS: &str =
    "Overview,PrimaryImageAspectRatio,ProductionYear,CommunityRating,OfficialRating";

pub fn views_url(a: &Account) -> String {
    format!("{}/Users/{}/Views", a.server, a.user_id)
}

pub fn resume_url(a: &Account, limit: usize) -> String {
    format!(
        "{}/Users/{}/Items/Resume?Limit={limit}&MediaTypes=Video&Fields={ITEM_FIELDS}&EnableImageTypes=Primary,Backdrop,Thumb",
        a.server, a.user_id
    )
}

pub fn next_up_url(a: &Account, limit: usize) -> String {
    format!(
        "{}/Shows/NextUp?UserId={}&Limit={limit}&Fields={ITEM_FIELDS}",
        a.server, a.user_id
    )
}

pub fn latest_url(a: &Account, library: &str, limit: usize) -> String {
    format!(
        "{}/Users/{}/Items/Latest?ParentId={}&Limit={limit}&Fields={ITEM_FIELDS}",
        a.server,
        a.user_id,
        q(library)
    )
}

/// Everything in a library. In place of films the server sends the collection
/// they are in, when its own settings say so.
pub fn library_url(a: &Account, library: &str) -> String {
    format!(
        "{}/Users/{}/Items?ParentId={}&Recursive=true&IncludeItemTypes=Movie,Series,Video,MusicVideo&SortBy=SortName&SortOrder=Ascending&Fields={ITEM_FIELDS}&Limit=600",
        a.server,
        a.user_id,
        q(library)
    )
}

/// Every collection. The library of the collections has no other items, and
/// the server finds them only when nothing else is asked for.
pub fn collections_url(a: &Account) -> String {
    format!(
        "{}/Users/{}/Items?Recursive=true&IncludeItemTypes=BoxSet&SortBy=SortName&SortOrder=Ascending&Fields={ITEM_FIELDS}&Limit=600",
        a.server, a.user_id
    )
}

/// What is in a collection, the oldest first.
pub fn collection_url(a: &Account, collection: &str) -> String {
    format!(
        "{}/Users/{}/Items?ParentId={}&SortBy=PremiereDate,ProductionYear,SortName&SortOrder=Ascending&Fields={ITEM_FIELDS}",
        a.server,
        a.user_id,
        q(collection)
    )
}

/// Items of these types whose name matches `term`. The server does not mind
/// missing accents. Films show up themselves, not the collection they are in.
pub fn search_url(a: &Account, term: &str, types: &str, limit: usize) -> String {
    format!(
        "{}/Users/{}/Items?searchTerm={}&Recursive=true&IncludeItemTypes={types}&CollapseBoxSetItems=false&Fields={ITEM_FIELDS}&Limit={limit}",
        a.server,
        a.user_id,
        q(term)
    )
}

pub fn seasons_url(a: &Account, series: &str) -> String {
    format!(
        "{}/Shows/{}/Seasons?UserId={}",
        a.server,
        q(series),
        a.user_id
    )
}

pub fn episodes_url(a: &Account, series: &str, season: &str) -> String {
    format!(
        "{}/Shows/{}/Episodes?UserId={}&SeasonId={}&Fields={ITEM_FIELDS}",
        a.server,
        q(series),
        a.user_id,
        q(season)
    )
}

/// Picture of an item. `kind` is `Primary` (poster / episode still) or
/// `Backdrop`. PNG because the app decodes PNG only.
pub fn image_url(server: &str, item_id: &str, kind: &str, max_width: u32) -> String {
    let kind = if kind == "Backdrop" {
        "Backdrop/0"
    } else {
        "Primary"
    };
    format!(
        "{server}/Items/{}/Images/{kind}?maxWidth={max_width}&quality=85&format=Png",
        q(item_id)
    )
}

/// An item's poster (an episode's series poster on Plex), from whichever
/// server it came from.
pub fn poster_url(it: &Item) -> String {
    match it.backend {
        Backend::Plex => {
            let path = if it.kind() == Kind::Episode && !it.series_thumb.is_empty() {
                &it.series_thumb
            } else {
                &it.thumb
            };
            crate::plex::image_url(&it.server, path, 2160, 3240, 0)
        }
        Backend::Jellyfin => image_url(&it.server, &it.id, "Primary", 2160),
    }
}

/// A landscape picture: the episode still, else the backdrop.
pub fn wide_url(it: &Item) -> String {
    match it.backend {
        Backend::Plex => {
            let path = if it.kind() == Kind::Episode || it.art.is_empty() {
                &it.thumb
            } else {
                &it.art
            };
            crate::plex::image_url(&it.server, path, 3840, 2160, 0)
        }
        Backend::Jellyfin => match (it.kind(), &it.backdrop_item) {
            (Kind::Episode, _) if it.has_primary => image_url(&it.server, &it.id, "Primary", 3840),
            (_, Some(b)) => image_url(&it.server, b, "Backdrop", 3840),
            _ => image_url(&it.server, &it.id, "Primary", 3840),
        },
    }
}

/// The softened backdrop behind a page, when the item has one.
pub fn backdrop_url(it: &Item, blur: u32) -> Option<String> {
    match it.backend {
        // No backdrop art: the item's own picture, softened a little more.
        Backend::Plex => match (it.art.is_empty(), it.thumb.is_empty()) {
            (false, _) => Some(crate::plex::image_url(
                &it.server, &it.art, 3840, 2160, blur,
            )),
            (true, false) => Some(crate::plex::image_url(
                &it.server,
                &it.thumb,
                3840,
                2160,
                blur * 2,
            )),
            _ => None,
        },
        Backend::Jellyfin => it
            .backdrop_item
            .as_ref()
            .map(|b| image_url_blurred(&it.server, b, "Backdrop", 3840, blur)),
    }
}

/// The still or poster for the "Next episode" card.
pub fn still_url(it: &Item) -> String {
    match it.backend {
        Backend::Plex => crate::plex::image_url(&it.server, &it.thumb, 3840, 2160, 0),
        Backend::Jellyfin => image_url(&it.server, &it.id, "Primary", 3840),
    }
}

/// [`image_url`] with the server's own Gaussian blur (`blur` = sigma in
/// pixels of the scaled image): soft backdrops for the TV screens.
pub fn image_url_blurred(
    server: &str,
    item_id: &str,
    kind: &str,
    max_width: u32,
    blur: u32,
) -> String {
    format!(
        "{}&blur={blur}",
        image_url(server, item_id, kind, max_width)
    )
}

/// `POST /Items/{id}/PlaybackInfo`: the media sources with their streams,
/// used for subtitles delivered as separate files.
pub fn playback_info_url(a: &Account, item_id: &str) -> String {
    format!(
        "{}/Items/{}/PlaybackInfo?UserId={}",
        a.server,
        q(item_id),
        q(&a.user_id)
    )
}

pub fn playback_info_body(a: &Account) -> String {
    format!("{{\"UserId\":{}}}", json_string(&a.user_id))
}

/// A subtitle track the server serves as its own file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExternalSub {
    /// The server's number for it.
    pub index: Option<i64>,
    pub url: String,
    pub title: String,
    pub language: String,
    /// The server picked this one for the user, by their subtitle settings.
    pub chosen: bool,
}

/// External subtitle tracks of the first media source: Jellyfin delivers
/// them at `DeliveryUrl` (relative to the server); embedded tracks need
/// nothing (mpv reads them from the stream).
pub fn parse_external_subs(a: &Account, body: &str) -> Vec<ExternalSub> {
    let Some(j) = crate::mpv::parse_json(body) else {
        return vec![];
    };
    let Some(sources) = j.get("MediaSources").and_then(|m| m.as_arr()) else {
        return vec![];
    };
    let mut v = Vec::new();
    for src in sources.iter().take(1) {
        let Some(streams) = src.get("MediaStreams").and_then(|m| m.as_arr()) else {
            continue;
        };
        let chosen = src.get("DefaultSubtitleStreamIndex").and_then(Json::as_f64);
        for st in streams {
            let is_sub = st.get("Type").and_then(|t| t.as_str()) == Some("Subtitle");
            let external = st
                .get("DeliveryMethod")
                .and_then(|t| t.as_str())
                .is_some_and(|d| d == "External")
                || st.get("IsExternal").and_then(|b| b.as_bool()) == Some(true);
            let Some(path) = st.get("DeliveryUrl").and_then(|t| t.as_str()) else {
                continue;
            };
            if !is_sub || !external || !path.starts_with('/') || path.contains("..") {
                continue;
            }
            let index = st.get("Index").and_then(Json::as_f64);
            v.push(ExternalSub {
                index: index.map(|i| i as i64),
                chosen: chosen.is_some() && index == chosen,
                url: format!("{}{path}", a.server),
                title: st
                    .get("DisplayTitle")
                    .and_then(|t| t.as_str())
                    .unwrap_or("Subtitles")
                    .to_string(),
                language: st
                    .get("Language")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    v
}

/// The user's subtitle setting on the server (Jellyfin's "Subtitle mode").
/// Catfyn follows it, like the other Jellyfin clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubMode {
    /// Jellyfin "Default"/"Smart": subtitles in the preferred language when
    /// the audio is in another; forced ones otherwise.
    #[default]
    Default,
    /// "Always": subtitles on whenever a track exists.
    Always,
    /// "Only forced".
    OnlyForced,
    /// "None": off until picked.
    None,
}

/// Language preferences and subtitle mode from `GET /Users/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayPrefs {
    pub sub_mode: SubMode,
    /// ISO 639 codes as the server stores them ("eng"); empty = any.
    pub sub_lang: String,
    pub audio_lang: String,
}

pub fn user_url(a: &Account) -> String {
    format!("{}/Users/{}", a.server, q(&a.user_id))
}

fn lang_code(v: Option<&Json>) -> String {
    v.and_then(Json::as_str)
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// `Configuration.{SubtitleMode, SubtitleLanguagePreference,
/// AudioLanguagePreference}` of a user reply; defaults when missing.
pub fn parse_play_prefs(body: &str) -> PlayPrefs {
    let Some(j) = crate::mpv::parse_json(body) else {
        return PlayPrefs::default();
    };
    let Some(c) = j.get("Configuration") else {
        return PlayPrefs::default();
    };
    let sub_mode = match c.get("SubtitleMode").and_then(Json::as_str) {
        Some("Always") => SubMode::Always,
        Some("OnlyForced") => SubMode::OnlyForced,
        Some("None") => SubMode::None,
        _ => SubMode::Default,
    };
    PlayPrefs {
        sub_mode,
        sub_lang: lang_code(c.get("SubtitleLanguagePreference")),
        audio_lang: lang_code(c.get("AudioLanguagePreference")),
    }
}

/// Every episode of a series, in order (seasons and specials as the
/// server sorts them), for the "Next episode" card.
pub fn series_episodes_url(a: &Account, series_id: &str) -> String {
    format!(
        "{}/Shows/{}/Episodes?UserId={}&Fields={ITEM_FIELDS}",
        a.server,
        q(series_id),
        a.user_id
    )
}

/// An item's media segments (`Intro`, `Outro`, …; Jellyfin 10.10+, filled
/// by plugins such as intro-skipper).
pub fn segments_url(a: &Account, item_id: &str) -> String {
    format!("{}/MediaSegments/{}", a.server, q(item_id))
}

/// A marked part of a video, in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaSegment {
    /// `Intro`, `Outro`, `Recap`, `Preview`, `Commercial` or `Unknown`.
    pub kind: String,
    pub start: f64,
    pub end: f64,
}

/// The answer to [`segments_url`].
pub fn parse_media_segments(body: &str) -> Vec<MediaSegment> {
    const TICKS: f64 = 10_000_000.0;
    let Some(reply) = parse_json(body.trim()) else {
        return Vec::new();
    };
    let list = reply.get("Items").and_then(Json::as_arr);
    list.unwrap_or_default()
        .iter()
        .filter_map(|s| {
            let ticks = |name| Some(s.get(name)?.as_f64()? / TICKS);
            Some(MediaSegment {
                kind: s.get("Type")?.as_str()?.to_string(),
                start: ticks("StartTicks")?,
                end: ticks("EndTicks")?,
            })
        })
        .filter(|s| s.end > s.start)
        .collect()
}

/// What a user can switch on an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    Watched,
    Favorite,
}

/// `POST` switches a flag on, `DELETE` off. These are the routes since 10.9;
/// 12.1 still has the older `/Users/{uid}/PlayedItems/{id}`, but only "for
/// backwards compatibility", and later versions drop such ones.
pub fn mark_url(a: &Account, item_id: &str, flag: Flag) -> String {
    let route = match flag {
        Flag::Watched => "UserPlayedItems",
        Flag::Favorite => "UserFavoriteItems",
    };
    format!("{}/{route}/{}?userId={}", a.server, q(item_id), a.user_id)
}

/// Titles like this one. An episode has none, its series does.
pub fn similar_url(a: &Account, item_id: &str, limit: usize) -> String {
    format!(
        "{}/Items/{}/Similar?userId={}&limit={limit}&fields={ITEM_FIELDS}",
        a.server,
        q(item_id),
        a.user_id
    )
}

/// One item with the user's data (`GET /Users/{uid}/Items/{id}`), and all its
/// fields: this request takes no list of them.
pub fn item_url(a: &Account, item_id: &str) -> String {
    format!("{}/Users/{}/Items/{}", a.server, a.user_id, q(item_id))
}

pub fn parse_single_item(body: &str) -> Option<Item> {
    parse_item(&crate::mpv::parse_json(body.trim())?)
}

/// Who made a title and what kind it is: the part of [`item_url`]'s answer
/// that lists do not have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    pub genres: Vec<String>,
    pub directors: Vec<String>,
    pub cast: Vec<Person>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// The character.
    pub role: String,
    pub has_picture: bool,
}

pub fn parse_about(body: &str) -> About {
    let Some(v) = parse_json(body.trim()) else {
        return About::default();
    };
    let list = |name| v.get(name).and_then(Json::as_arr).unwrap_or_default();
    let mut about = About {
        genres: list("Genres")
            .iter()
            .filter_map(|g| Some(g.as_str()?.to_string()))
            .collect(),
        ..About::default()
    };
    for p in list("People") {
        let person = Person {
            id: text(p, "Id"),
            name: text(p, "Name"),
            role: text(p, "Role"),
            has_picture: p.get("PrimaryImageTag").and_then(Json::as_str).is_some(),
        };
        if person.name.is_empty() {
            continue;
        }
        match text(p, "Type").as_str() {
            "Director" => about.directors.push(person.name),
            // Someone with two characters is listed twice.
            "Actor" | "GuestStar" if !about.cast.iter().any(|c| c.name == person.name) => {
                about.cast.push(person);
            }
            _ => {}
        }
    }
    about
}

/// Direct play (no transcoding: mpv decodes 4K / HDR / any codec itself).
pub fn stream_url(a: &Account, item_id: &str) -> String {
    format!(
        "{}/Videos/{}/stream?static=true&MediaSourceId={}",
        a.server,
        q(item_id),
        q(item_id)
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Start,
    Progress,
    Stopped,
}

/// URL and JSON body of a playback report. `session` is the server's name for
/// a video that it converts, and empty for the file as it is.
pub fn report(
    a: &Account,
    kind: Report,
    item_id: &str,
    seconds: f64,
    paused: bool,
    session: &str,
) -> (String, String) {
    // Without the name, the server ends a conversion during a long pause.
    let method = if session.is_empty() {
        "\"DirectPlay\"".to_string()
    } else {
        format!("\"Transcode\",\"PlaySessionId\":{}", json_string(session))
    };
    let ticks = (seconds.max(0.0) * TICKS) as u64;
    let path = match kind {
        Report::Start => "Sessions/Playing",
        Report::Progress => "Sessions/Playing/Progress",
        Report::Stopped => "Sessions/Playing/Stopped",
    };
    (
        format!("{}/{path}", a.server),
        format!(
            "{{\"ItemId\":{},\"PositionTicks\":{ticks},\"IsPaused\":{paused},\"PlayMethod\":{method},\"CanSeek\":true}}",
            json_string(item_id)
        ),
    )
}

// --------------------------------------------------------------------- items

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Series,
    Season,
    Episode,
    /// Films that belong together ("BoxSet").
    Collection,
    /// A library (Views).
    Library,
    Other,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    /// Where it came from: the server's address and kind (Home mixes
    /// items from several servers).
    pub server: String,
    pub backend: Backend,
    pub id: String,
    pub name: String,
    pub kind_raw: String,
    pub series_name: String,
    pub series_id: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub year: Option<u32>,
    pub overview: String,
    /// Seconds.
    pub runtime: Option<f64>,
    /// Seconds already watched.
    pub position: f64,
    /// The server's own 0–100 figure (set when the runtime is unknown too).
    pub played_pct: Option<f32>,
    pub played: bool,
    pub favorite: bool,
    pub has_primary: bool,
    /// Item that holds the backdrop (the series for an episode).
    pub backdrop_item: Option<String>,
    /// `CollectionType` of a library: "movies", "tvshows", …
    pub collection: String,
    /// Community rating (0–10) and age rating ("PG-13"), for the pills.
    pub rating: Option<f32>,
    pub age_rating: String,
    /// Plex picture paths (`/library/metadata/1/thumb/…`): the poster or
    /// episode still, the backdrop, and an episode's series poster.
    pub thumb: String,
    pub art: String,
    pub series_thumb: String,
    /// Plex: the file to play (`/library/parts/…`), when the listing had it.
    pub part: String,
}

impl Item {
    pub fn kind(&self) -> Kind {
        match self.kind_raw.as_str() {
            "Movie" | "Video" | "MusicVideo" => Kind::Movie,
            "Series" => Kind::Series,
            "Season" => Kind::Season,
            "Episode" => Kind::Episode,
            "BoxSet" => Kind::Collection,
            "CollectionFolder" | "UserView" => Kind::Library,
            _ => Kind::Other,
        }
    }

    pub fn is(&self, flag: Flag) -> bool {
        match flag {
            Flag::Watched => self.played,
            Flag::Favorite => self.favorite,
        }
    }

    /// Like the server does it: both ways, a watched switch also forgets the
    /// position.
    pub fn set(&mut self, flag: Flag, on: bool) {
        match flag {
            Flag::Watched => {
                self.played = on;
                self.position = 0.0;
                self.played_pct = None;
            }
            Flag::Favorite => self.favorite = on,
        }
    }

    /// Take over what `flag` switches.
    pub fn copy_mark(&mut self, flag: Flag, from: &Item) {
        match flag {
            Flag::Watched => {
                self.played = from.played;
                self.position = from.position;
                self.played_pct = from.played_pct;
            }
            Flag::Favorite => self.favorite = from.favorite,
        }
    }

    /// The library of the collections.
    pub fn holds_collections(&self) -> bool {
        self.kind() == Kind::Library && self.collection == "boxsets"
    }

    pub fn playable(&self) -> bool {
        matches!(self.kind(), Kind::Movie | Kind::Episode)
    }

    /// 0–1 watched, for progress bars.
    pub fn progress(&self) -> Option<f32> {
        if let Some(r) = self.runtime
            && r > 0.0
            && self.position > 0.0
        {
            return Some((self.position / r).clamp(0.0, 1.0) as f32);
        }
        self.played_pct
            .filter(|p| *p > 0.0)
            .map(|p| (p / 100.0).clamp(0.0, 1.0))
    }

    /// "12 min left" for something half watched.
    pub fn time_left(&self) -> Option<String> {
        let r = self.runtime?;
        if self.position <= 0.0 || self.position >= r {
            return None;
        }
        let mins = ((r - self.position) / 60.0).round().max(1.0) as u32;
        Some(if mins >= 60 {
            format!("{}h {:02}m left", mins / 60, mins % 60)
        } else {
            format!("{mins} min left")
        })
    }

    /// "S2 · E5" for episodes.
    pub fn episode_label(&self) -> Option<String> {
        match (self.season, self.episode) {
            (Some(s), Some(e)) => Some(format!("S{s} · E{e}")),
            (None, Some(e)) => Some(format!("E{e}")),
            _ => None,
        }
    }

    /// "1 h 45 min" / "45 min".
    pub fn runtime_label(&self) -> Option<String> {
        let mins = (self.runtime? / 60.0).round() as u32;
        if mins == 0 {
            return None;
        }
        Some(if mins >= 60 {
            format!("{} h {} min", mins / 60, mins % 60)
        } else {
            format!("{mins} min")
        })
    }

    /// Short facts for the pills under a title: episode or year, runtime,
    /// age rating, score.
    pub fn pills(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(l) = self.episode_label() {
            v.push(l);
        } else if let Some(y) = self.year {
            v.push(y.to_string());
        }
        if let Some(r) = self.runtime_label() {
            v.push(r);
        }
        if !self.age_rating.is_empty() {
            v.push(self.age_rating.clone());
        }
        if let Some(r) = self.rating {
            v.push(format!("★ {r:.1}"));
        }
        v
    }

    /// Title for a tile: the series name for episodes.
    pub fn title(&self) -> &str {
        if self.kind() == Kind::Episode && !self.series_name.is_empty() {
            &self.series_name
        } else {
            &self.name
        }
    }

    /// Line under the title: "S1 · E3 · Name", a year, or "".
    pub fn subtitle(&self) -> String {
        match self.kind() {
            Kind::Episode => match self.episode_label() {
                Some(l) => format!("{l} · {}", self.name),
                None => self.name.clone(),
            },
            _ => self.year.map(|y| y.to_string()).unwrap_or_default(),
        }
    }
}

fn num(v: &Json, k: &str) -> Option<f64> {
    v.get(k).and_then(Json::as_f64)
}

pub(crate) fn text(v: &Json, k: &str) -> String {
    v.get(k).and_then(Json::as_str).unwrap_or("").to_string()
}

pub fn parse_item(v: &Json) -> Option<Item> {
    let id = v.get("Id")?.as_str()?.to_string();
    if !is_token_like(&id) {
        return None;
    }
    let user = v.get("UserData");
    let has_backdrop = matches!(v.get("BackdropImageTags"), Some(Json::Arr(a)) if !a.is_empty());
    let parent_backdrop = v
        .get("ParentBackdropItemId")
        .and_then(Json::as_str)
        .map(str::to_string);
    let has_primary = v.get("ImageTags").and_then(|t| t.get("Primary")).is_some();
    Some(Item {
        name: text(v, "Name"),
        kind_raw: text(v, "Type"),
        series_name: text(v, "SeriesName"),
        series_id: text(v, "SeriesId"),
        season: num(v, "ParentIndexNumber").map(|n| n as u32),
        episode: num(v, "IndexNumber").map(|n| n as u32),
        year: num(v, "ProductionYear").map(|n| n as u32),
        overview: text(v, "Overview"),
        runtime: num(v, "RunTimeTicks").map(|t| t / TICKS),
        position: user
            .and_then(|u| num(u, "PlaybackPositionTicks"))
            .map_or(0.0, |t| t / TICKS),
        played_pct: user
            .and_then(|u| num(u, "PlayedPercentage"))
            .map(|p| p as f32),
        played: user
            .and_then(|u| u.get("Played"))
            .and_then(Json::as_bool)
            .unwrap_or(false),
        favorite: user
            .and_then(|u| u.get("IsFavorite"))
            .and_then(Json::as_bool)
            .unwrap_or(false),
        has_primary,
        backdrop_item: if has_backdrop {
            Some(id.clone())
        } else {
            parent_backdrop
        },
        collection: text(v, "CollectionType"),
        rating: num(v, "CommunityRating").map(|n| n as f32),
        age_rating: text(v, "OfficialRating"),
        id,
        ..Item::default()
    })
}

/// `{"Items":[…]}` or a bare `[…]` (Latest) → items.
pub fn parse_items(text: &str) -> Result<Vec<Item>> {
    let v = parse_json(text.trim()).ok_or_else(|| Error::msg("unreadable server reply"))?;
    let arr = match &v {
        Json::Arr(a) => a,
        Json::Obj(_) => match v.get("Items") {
            Some(Json::Arr(a)) => a,
            _ => return Err(Error::msg("unexpected server reply")),
        },
        _ => return Err(Error::msg("unexpected server reply")),
    };
    Ok(arr.iter().filter_map(parse_item).collect())
}

/// Libraries worth showing (video ones; music/books/photos are not
/// something Catfyn plays).
pub fn video_libraries(views: Vec<Item>) -> Vec<Item> {
    views
        .into_iter()
        .filter(|v| {
            matches!(
                v.collection.as_str(),
                "movies" | "tvshows" | "homevideos" | "musicvideos" | "boxsets" | ""
            )
        })
        .collect()
}

// -------------------------------------------------------------------- cache

/// `images/<hash>.png` in Catfyn's cache folder `cache`
/// ([`crate::env::cache_dir`]) for an image URL (FNV-1a).
pub fn image_cache_path(cache: &Path, url: &str) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    cache.join("images").join(format!("{h:016x}.png"))
}

// --------------------------------------------------------------------- mpv

/// "English (eng)"-style label for the Subtitles list, without the
/// characters mpv's `--script-opts` parser or the list separator use.
pub fn sub_display_name(sub: &ExternalSub) -> String {
    let clean = |t: &str| -> String {
        t.chars()
            .filter(|c| !c.is_control() && !matches!(c, ',' | ';' | '=' | '|'))
            .take(40)
            .collect()
    };
    let title = clean(&sub.title);
    let title = if title.trim().is_empty() {
        "Subtitles".to_string()
    } else {
        title.trim().to_string()
    };
    let lang = clean(&sub.language);
    if lang.is_empty() || title.to_lowercase().contains(&lang.to_lowercase()) {
        title
    } else {
        format!("{title} ({lang})")
    }
}

/// mpv's track-selection options for a subtitle mode. mpv picks the
/// subtitle track at start from `--slang`, `--subs-fallback` (what to do
/// when no track matches) and `--subs-with-matching-audio` (what to show
/// when the audio already is in the preferred language).
pub fn sub_args(p: &PlayPrefs) -> Vec<String> {
    let mut v = Vec::new();
    if !p.audio_lang.is_empty() {
        v.push(format!("--alang={}", p.audio_lang));
    }
    match p.sub_mode {
        SubMode::None => v.push("--sid=no".into()),
        SubMode::OnlyForced => {
            v.push("--sid=auto".into());
            v.push("--subs-fallback=no".into());
            v.push("--subs-with-matching-audio=forced".into());
        }
        SubMode::Always => {
            v.push("--sid=auto".into());
            if !p.sub_lang.is_empty() {
                v.push(format!("--slang={}", p.sub_lang));
            }
            v.push("--subs-fallback=yes".into());
            v.push("--subs-with-matching-audio=yes".into());
        }
        SubMode::Default => {
            v.push("--sid=auto".into());
            if !p.sub_lang.is_empty() {
                v.push(format!("--slang={}", p.sub_lang));
            }
            v.push("--subs-fallback=default".into());
            v.push("--subs-with-matching-audio=forced".into());
        }
    }
    v
}

#[cfg(test)]
#[path = "jellyfin_test.rs"]
mod tests;
