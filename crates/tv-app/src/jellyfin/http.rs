//! The client for requests to the Jellyfin server. It keeps its connections
//! open, so a page does not wait for a new one, or for a new program, each time.

use catfyn_core::jellyfin as jf;
use std::io;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Error, Timeout};

const TIMEOUT: Duration = Duration::from_secs(25);
/// A server that is on answers much sooner. One that is off may never.
const CONNECT: Duration = Duration::from_secs(10);
/// Starting to convert a film can take a server this long.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long an unused connection is kept. Servers close theirs later.
const KEEP: Duration = Duration::from_secs(50);
/// No list or picture comes near this many bytes.
const MAX_REPLY: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub enum Ask<'a> {
    Get,
    Post(&'a str),
    Delete,
}

pub type Headers = [(&'static str, String)];

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// What the server answered. `None`: it was not reached, or stopped in the
    /// middle, so the same request can work later.
    pub status: Option<u16>,
    /// A sentence for the TV.
    pub text: String,
}

impl Failure {
    pub fn says(status: u16, text: impl Into<String>) -> Self {
        Self {
            status: Some(status),
            text: text.into(),
        }
    }
}

struct Reply {
    status: u16,
    /// Where the server sends the app instead.
    location: Option<String>,
    body: Vec<u8>,
}

pub fn request(url: &str, ask: Ask, headers: &Headers) -> Result<Vec<u8>, Failure> {
    send(url, ask, headers, TIMEOUT)
}

/// A part of a video that the server may still have to make.
pub fn patient(url: &str, headers: &Headers) -> Result<Vec<u8>, Failure> {
    send(url, Ask::Get, headers, PATIENCE)
}

fn send(url: &str, ask: Ask, headers: &Headers, timeout: Duration) -> Result<Vec<u8>, Failure> {
    let reply = send_by(agent(), url, ask, headers, timeout).or_else(|e| match e {
        // The server closed a kept connection in the meantime, or was started
        // again. The other kept ones are no better then.
        Error::Io(e) if was_closed(&e) => send_by(&new_agent(0), url, ask, headers, timeout),
        e => Err(e),
    });
    let failure = match reply {
        Ok(reply) if reply.status < 300 => return Ok(reply.body),
        Ok(reply) => {
            log_once(&format!("status {}", reply.status));
            Failure::says(reply.status, sentence(&reply))
        }
        Err(e) => {
            log_once(&e.to_string());
            Failure {
                status: None,
                text: no_answer(&e).into(),
            }
        }
    };
    Err(failure)
}

/// While a server is off, the same thing fails again and again.
fn log_once(what: &str) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last != what {
        tv_platform::log!("Jellyfin request failed: {what}");
        *last = what.into();
    }
}

fn send_by(
    agent: &Agent,
    url: &str,
    ask: Ask,
    headers: &Headers,
    timeout: Duration,
) -> Result<Reply, Error> {
    macro_rules! prepare {
        ($request:expr) => {
            headers
                .iter()
                .fold($request, |r, (k, v)| r.header(*k, v))
                .config()
                .timeout_global(Some(timeout))
                .build()
        };
    }
    let mut reply = match ask {
        Ask::Get => prepare!(agent.get(url)).call(),
        Ask::Post(body) => prepare!(agent.post(url)).send(body),
        Ask::Delete => prepare!(agent.delete(url)).call(),
    }?;
    let location = reply.headers().get("location");
    Ok(Reply {
        status: reply.status().as_u16(),
        location: location.and_then(|l| Some(l.to_str().ok()?.to_string())),
        body: reply
            .body_mut()
            .with_config()
            .limit(MAX_REPLY)
            .read_to_vec()?,
    })
}

fn was_closed(e: &io::Error) -> bool {
    use io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(
        e.kind(),
        BrokenPipe | ConnectionAborted | ConnectionReset | UnexpectedEof
    )
}

/// What a refusal means. Requests that know better replace this.
fn sentence(reply: &Reply) -> String {
    match reply.status {
        // The app does not follow: the sign-in is only for the server that the
        // user chose.
        300..=399 => match reply.location.as_deref().and_then(jf::origin) {
            Some(there) => format!("The server has moved to {there}. Add it with that address"),
            None => "The server has moved to another address".into(),
        },
        401 | 403 => "The server does not allow this for your account".into(),
        404 => "The server no longer has this".into(),
        500.. => "The Jellyfin server is starting or has a problem. Try again soon".into(),
        _ => "The server did not accept that".into(),
    }
}

fn no_answer(e: &Error) -> &'static str {
    use io::ErrorKind::{ConnectionRefused, HostUnreachable, NetworkUnreachable, TimedOut};
    /// Windows found no address for a name (WSAHOST_NOT_FOUND to WSANO_DATA).
    const NO_NAME: std::ops::RangeInclusive<i32> = 11001..=11004;
    const OFF: &str = "Can't reach the Jellyfin server. Is it turned on?";
    const UNKNOWN: &str = "Can't find the Jellyfin server. Check its address and the network";
    match e {
        Error::HostNotFound => UNKNOWN,
        Error::Io(io) if io.raw_os_error().is_some_and(|n| NO_NAME.contains(&n)) => UNKNOWN,
        Error::Io(io)
            if matches!(
                io.kind(),
                ConnectionRefused | HostUnreachable | NetworkUnreachable | TimedOut
            ) =>
        {
            OFF
        }
        Error::Timeout(Timeout::Connect) | Error::ConnectionFailed => OFF,
        Error::Timeout(_) => "The Jellyfin server took too long to answer",
        Error::Tls(_) | Error::NativeTls(_) => {
            "No secure connection to the server. Check its address and certificate"
        }
        _ => "The connection to the Jellyfin server broke. Try again",
    }
}

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| new_agent(12))
}

/// `keep`: how many unused connections stay open.
fn new_agent(keep: usize) -> Agent {
    let config = Agent::config_builder()
        .tls_config(crate::youtube::tls())
        .timeout_connect(Some(CONNECT))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_idle_connections(keep)
        .max_idle_connections_per_host(keep)
        .max_idle_age(KEEP)
        .build();
    Agent::with_parts(config, DefaultConnector::default(), Ipv4First::default())
}

/// Addresses are tried one after the other, and a server at home often has an
/// IPv6 address where nothing listens. Waiting for that one takes seconds.
#[derive(Debug, Default)]
struct Ipv4First(DefaultResolver);

impl Resolver for Ipv4First {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        let mut found = self.0.resolve(uri, config, timeout)?;
        found.sort_by_key(|a| a.is_ipv6());
        Ok(found)
    }
}
