//! Signing in: the code on the TV, waiting for it to be entered on a phone,
//! and the tokens that follow. The request formats are in
//! `cattube_core::account`.

use super::http::{friendly, post_form, request, token_request};
use super::now;
use cattube_core::account::{self, Client, DeviceCode, TokenReply};
use cattube_core::mpv;
use cattube_core::youtube as yt;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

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
    let js = account::base_js_path(&page).ok_or("YouTube's TV page has changed")?;
    let base = request(&format!("https://www.youtube.com{js}"), None, None)?;
    let c = account::parse_client(&base).ok_or("YouTube's TV app has changed")?;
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

/// Wait for the code to be entered. `keep_going` turns false when the
/// screen is left. Returns (refresh token, access token, expires at).
pub fn sign_in_wait(
    code: &DeviceCode,
    keep_going: &dyn Fn() -> bool,
) -> Result<(String, String, u64), String> {
    let c = client()?;
    let started = Instant::now();
    let mut every = Duration::from_secs(code.interval);
    while keep_going() {
        std::thread::sleep(every);
        if !keep_going() {
            break;
        }
        if started.elapsed() > Duration::from_secs(code.expires_in) {
            return Err("The code expired. Press OK for a new one".into());
        }
        let out = token_request(&account::poll_body(&c, &code.device_code));
        let Ok(out) = out else { continue };
        match account::parse_token(&out.stdout) {
            TokenReply::Token {
                access,
                expires_in,
                refresh: Some(refresh),
            } => return Ok((refresh, access, now() + expires_in)),
            TokenReply::Token { .. } => return Err("YouTube didn't keep the sign-in".into()),
            TokenReply::Pending => {}
            TokenReply::SlowDown => every += Duration::from_secs(2),
            TokenReply::Failed(e) => return Err(e),
        }
    }
    Err("Cancelled".into())
}

/// Google's endpoint to cancel a sign-in.
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";

/// Signing out: the sign-in stops working at Google too (not only on this
/// TV), and its access token is forgotten at once. The token goes in
/// through a private file, never on a command line. Best effort: true when
pub fn revoke(refresh: &str) -> bool {
    TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .remove(refresh);
    let form = format!("token={}", cattube_core::util::percent_encode(refresh));
    post_form(REVOKE_URL, &form).as_deref() == Some("200")
}

/// Access tokens by refresh token (they last an hour).
static TOKENS: Mutex<Option<HashMap<String, (String, u64)>>> = Mutex::new(None);

pub fn remember_token(refresh: &str, access: &str, expires_at: u64) {
    TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(refresh.to_string(), (access.to_string(), expires_at));
}

/// A working token for the account with this refresh token.
pub fn bearer(refresh: &str) -> Result<String, String> {
    if let Some((a, exp)) = TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(refresh).cloned())
        && now() + 60 < exp
    {
        return Ok(a);
    }
    for retry in 0..2 {
        let c = client()?;
        let out = token_request(&account::refresh_body(&c, refresh));
        let out = out.map_err(|e: String| friendly(&e))?;
        match account::parse_token(&out.stdout) {
            TokenReply::Token {
                access, expires_in, ..
            } => {
                remember_token(refresh, &access, now() + expires_in);
                return Ok(access);
            }
            TokenReply::Failed(e)
                if retry == 0 && matches!(e.as_str(), "invalid_client" | "unauthorized_client") =>
            {
                forget_client()
            }
            TokenReply::Failed(e) => return Err(e),
            _ => return Err("YouTube didn't renew the sign-in".into()),
        }
    }
    Err("YouTube didn't renew the sign-in".into())
}

pub fn token(refresh: Option<&str>) -> Result<Option<String>, String> {
    refresh.map(bearer).transpose()
}

/// The signed-in account's name and picture.
pub fn account_name(ctx: &str, refresh: &str) -> Option<(String, String)> {
    let t = bearer(refresh).ok()?;
    let body = request(
        &yt::endpoint_url("account/accounts_list"),
        Some(&account::accounts_list_body(ctx)),
        Some(&t),
    )
    .ok()?;
    account::parse_account_name(&body)
}

#[cfg(test)]
mod client_tests {
    use super::*;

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
}
