//! Signing in: the code on the TV, waiting for it to be entered on a phone,
//! and the tokens that follow. The request formats are in
//! `cattube_core::account`.

use super::http::{self, request};
use super::now;
use cattube_core::account::{self, Client, DeviceCode, Owner, SIGNED_OUT, TokenReply};
use cattube_core::mpv;
use cattube_core::youtube as yt;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How much longer to wait when YouTube says that we ask too often.
const SLOWER: Duration = Duration::from_secs(5);

/// Nobody entered the code in time. It takes a new one.
pub const CODE_EXPIRED: &str = "The code has expired";

/// The sign-in cannot work before this app knows YouTube's new page.
fn changed(what: &str) -> String {
    tv_platform::log!("YouTube's TV {what} has changed");
    "YouTube has changed its sign-in. Look for an update in the menu".into()
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

/// The YouTube TV app's sign-in client, cached for a day between runs.
fn client() -> Result<Client, String> {
    let mut saved = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = saved.clone() {
        return Ok(c);
    }
    let path = cattube_core::env::cache_dir().join("youtube-client.json");
    if let Some(c) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| cached_client(&s, now()))
    {
        *saved = Some(c.clone());
        return Ok(c);
    }
    let page = request(account::TV_PAGE, None, None)?;
    let js = account::base_js_path(&page).ok_or_else(|| changed("page"))?;
    let base = request(&format!("https://www.youtube.com{js}"), None, None)?;
    let c = account::parse_client(&base).ok_or_else(|| changed("app"))?;
    let text = format!(
        "{{\"saved_at\":{},\"id\":{},\"secret\":{}}}",
        now(),
        mpv::json_string(&c.id),
        mpv::json_string(&c.secret)
    );
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = cattube_core::util::write_private(&path, &text);
    }
    *saved = Some(c.clone());
    Ok(c)
}

fn cached_client(text: &str, now: u64) -> Option<Client> {
    let value = mpv::parse_json(text)?;
    let saved = value.get("saved_at")?.as_f64()? as u64;
    if saved > now || now - saved >= 24 * 60 * 60 {
        return None;
    }
    let field = |key| {
        value
            .get(key)?
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control))
            .map(str::to_string)
    };
    Some(Client {
        id: field("id")?,
        secret: field("secret")?,
    })
}

fn forget_client() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_file(cattube_core::env::cache_dir().join("youtube-client.json"));
}

/// A code to show on the TV.
pub fn sign_in_code(device_id: &str) -> Result<DeviceCode, String> {
    let c = client()?;
    let body = request(
        account::CODE_URL,
        Some(&account::code_body(&c, &account::device_uuid(device_id))),
        None,
    )?;
    account::parse_code(&body).ok_or_else(|| "YouTube didn't give a code".into())
}

/// What a token request to `url` said. An error is the network's or YouTube's
/// trouble, and says nothing about the sign-in.
fn ask(url: &str, body: &str) -> Result<TokenReply, String> {
    // "Not yet" comes as an HTTP error with an answer in it.
    let (status, text) = http::send(url, Some(body), None, http::As::Tv)?;
    match account::parse_token(&text) {
        TokenReply::Unclear(what) => {
            tv_platform::log!("YouTube's sign-in answered {status}: {what}");
            Err(if status >= 500 {
                http::TROUBLE.into()
            } else {
                "YouTube didn't renew the sign-in. Try again later".into()
            })
        }
        reply => Ok(reply),
    }
}

/// Wait for the code to be entered. `keep_going` turns false when the
/// screen is left. Returns (refresh token, access token, expires at).
pub fn sign_in_wait(
    code: &DeviceCode,
    keep_going: &dyn Fn() -> bool,
) -> Result<(String, String, u64), String> {
    wait_at(account::TOKEN_URL, &client()?, code, keep_going)
}

fn wait_at(
    url: &str,
    client: &Client,
    code: &DeviceCode,
    keep_going: &dyn Fn() -> bool,
) -> Result<(String, String, u64), String> {
    let started = Instant::now();
    let mut every = Duration::from_secs(code.interval);
    loop {
        std::thread::sleep(every);
        if !keep_going() {
            return Err("Cancelled".into());
        }
        if started.elapsed() > Duration::from_secs(code.expires_in) {
            return Err(CODE_EXPIRED.into());
        }
        // Without internet the code still works. It may be back next time.
        let Ok(reply) = ask(url, &account::poll_body(client, &code.device_code)) else {
            continue;
        };
        return match reply {
            TokenReply::Pending => continue,
            TokenReply::SlowDown => {
                every += SLOWER;
                continue;
            }
            TokenReply::Token {
                access,
                expires_in,
                refresh: Some(refresh),
            } => Ok((refresh, access, now() + expires_in)),
            TokenReply::Denied => Err("The sign-in was refused on the phone".into()),
            TokenReply::Expired | TokenReply::Invalid => Err(CODE_EXPIRED.into()),
            _ => Err("YouTube didn't keep the sign-in".into()),
        };
    }
}

/// Google's endpoint to cancel a sign-in.
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";

/// Signing out: the sign-in stops working at Google too (not only on this
/// TV), and its access token is forgotten at once. True when Google confirms.
pub fn revoke(refresh: &str) -> bool {
    TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .remove(refresh);
    let form = format!("token={}", cattube_core::util::percent_encode(refresh));
    http::form(REVOKE_URL, &form).0 == 200
}

/// Earlier access tokens that are kept for each account.
const EARLIER: usize = 8;

/// An access token (they last an hour).
struct Access {
    token: String,
    expires_at: u64,
    /// The ones before it. A request that went out with one of them can still
    /// come back refused.
    earlier: Vec<String>,
}

/// By refresh token.
static TOKENS: Mutex<Option<HashMap<String, Access>>> = Mutex::new(None);

pub fn remember_token(refresh: &str, access: &str, expires_at: u64) {
    let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let known = tokens
        .get_or_insert_with(HashMap::new)
        .entry(refresh.to_string())
        .or_insert_with(|| Access {
            token: access.into(),
            expires_at,
            earlier: Vec::new(),
        });
    if known.token != access {
        let old = std::mem::replace(&mut known.token, access.into());
        known.earlier.insert(0, old);
        known.earlier.truncate(EARLIER);
    }
    known.expires_at = expires_at;
}

/// A working token for the account with this refresh token.
pub fn bearer(refresh: &str) -> Result<String, String> {
    if let Some(known) = TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(refresh))
        && now() + 60 < known.expires_at
    {
        return Ok(known.token.clone());
    }
    let mut reply = renew(account::TOKEN_URL, &client()?, refresh)?;
    if reply == TokenReply::OldClient {
        forget_client();
        reply = renew(account::TOKEN_URL, &client()?, refresh)?;
    }
    match reply {
        TokenReply::Token {
            access, expires_in, ..
        } => {
            remember_token(refresh, &access, now() + expires_in);
            Ok(access)
        }
        TokenReply::Invalid => Err(SIGNED_OUT.into()),
        _ => Err("YouTube didn't renew the sign-in. Try again later".into()),
    }
}

fn renew(url: &str, client: &Client, refresh: &str) -> Result<TokenReply, String> {
    ask(url, &account::refresh_body(client, refresh))
}

/// YouTube refused this access token: a new one for the same account. `None`
/// when it is not known here.
pub fn renewed(access: &str) -> Option<Result<String, String>> {
    owner_of_refused(access).map(|refresh| bearer(&refresh))
}

/// The refresh token of a refused access token, which is not used again.
/// Several requests can be refused at the same time: the first one's new token
/// is good for all of them.
fn owner_of_refused(access: &str) -> Option<String> {
    let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let (refresh, known) = tokens
        .as_mut()?
        .iter_mut()
        .find(|(_, a)| a.token == access || a.earlier.iter().any(|t| t == access))?;
    if known.token == access {
        known.expires_at = 0;
    }
    Some(refresh.clone())
}

pub fn token(refresh: Option<&str>) -> Result<Option<String>, String> {
    refresh.map(bearer).transpose()
}

/// Who is signed in with this.
pub fn owner(ctx: &str, refresh: &str) -> Option<Owner> {
    let t = bearer(refresh).ok()?;
    let body = request(
        &yt::endpoint_url("account/accounts_list"),
        Some(&account::accounts_list_body(ctx)),
        Some(&t),
    )
    .ok()?;
    account::parse_owner(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn client_cache_expires_and_rejects_incomplete_entries() {
        let saved = r#"{"saved_at":100000,"id":"test-client","secret":"test-secret"}"#;
        assert_eq!(
            cached_client(saved, 100001),
            Some(Client {
                id: "test-client".into(),
                secret: "test-secret".into()
            })
        );
        assert!(cached_client(saved, 100000 + 86400).is_none());
        assert!(cached_client(saved, 99999).is_none());
        assert!(cached_client(r#"{"saved_at":100000,"id":"test-client"}"#, 100001).is_none());
        assert!(
            cached_client(
                r#"{"saved_at":100000,"id":"test-client","secret":"bad\nvalue"}"#,
                100001
            )
            .is_none()
        );
    }

    /// A server that gives these answers (status, body), one per request.
    fn server(answers: &'static [(u16, &'static str)]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/token", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for ((status, body), stream) in answers.iter().zip(listener.incoming()) {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap());
                let (mut line, mut length) = (String::new(), 0);
                while lines.read_line(&mut line).unwrap() > 2 {
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    line.clear();
                }
                lines.read_exact(&mut vec![0; length]).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        url
    }

    fn a_client() -> Client {
        Client {
            id: "i".into(),
            secret: "s".into(),
        }
    }

    fn code(expires_in: u64) -> DeviceCode {
        DeviceCode {
            device_code: "d".into(),
            user_code: "u".into(),
            url: String::new(),
            interval: 0,
            expires_in,
        }
    }

    const PENDING: (u16, &str) = (428, r#"{"error":"authorization_pending"}"#);
    const TOKEN: (u16, &str) = (
        200,
        r#"{"access_token":"a","expires_in":3600,"refresh_token":"r"}"#,
    );

    #[test]
    fn waiting_for_the_code_outlives_trouble() {
        let wait = |url: &str| wait_at(url, &a_client(), &code(60), &|| true);
        let url = server(&[PENDING, (503, "<html>"), PENDING, TOKEN]);
        let (refresh, access, _) = wait(&url).unwrap();
        assert_eq!((refresh.as_str(), access.as_str()), ("r", "a"));
        let url = server(&[PENDING, (403, r#"{"error":"access_denied"}"#)]);
        assert!(wait(&url).unwrap_err().contains("refused"));
        let url = server(&[(400, r#"{"error":"expired_token"}"#)]);
        assert!(wait(&url).unwrap_err().contains("expired"));
    }

    #[test]
    fn requests_that_are_refused_together_share_the_new_token() {
        let later = now() + 3600;
        remember_token("shared", "first", later);
        assert_eq!(owner_of_refused("first").as_deref(), Some("shared"));
        // One of them has renewed it, the other one hears "no" only now.
        remember_token("shared", "second", later);
        assert_eq!(owner_of_refused("first").as_deref(), Some("shared"));
        assert_eq!(bearer("shared"), Ok("second".into()));
        assert_eq!(owner_of_refused("unknown"), None);
    }

    #[test]
    fn a_code_ends_with_the_screen_or_its_time() {
        let left = wait_at("", &a_client(), &code(60), &|| false);
        assert_eq!(left, Err("Cancelled".into()));
        let mut old = code(0);
        old.interval = 1;
        let old = wait_at("", &a_client(), &old, &|| true);
        assert!(old.unwrap_err().contains("expired"));
    }

    #[test]
    fn only_a_clear_no_means_signed_out() {
        let ask = |url: &str| renew(url, &a_client(), "r");
        let url = server(&[(400, r#"{"error":"invalid_grant"}"#)]);
        assert_eq!(ask(&url), Ok(TokenReply::Invalid));
        let url = server(&[
            (502, "Bad gateway"),
            (400, r#"{"error":"internal_failure"}"#),
        ]);
        assert_eq!(ask(&url), Err(http::TROUBLE.into()));
        assert!(ask(&url).is_err());
        // Nobody answers there.
        let gone = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let error = ask(&format!("http://{gone}/")).unwrap_err();
        assert!(http::passes(&error), "{error}");
    }
}
