//! The client for requests to the Jellyfin server. It keeps its connections
//! open, so a page does not wait for a new one, or for a new program, each time.

use catfyn_core::jellyfin as jf;
use std::io;
use std::sync::OnceLock;
use std::time::Duration;
use ureq::config::Config;
use ureq::http::{Response, Uri};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Body, Error, Timeout};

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

/// The answer, or a sentence for the TV.
pub fn request(url: &str, ask: Ask, headers: &Headers) -> Result<Vec<u8>, String> {
    let answer = send(url, ask, headers)
        .or_else(|e| match e {
            // The server may have closed a kept connection in the meantime.
            Error::Io(e) if was_closed(&e) => send(url, ask, headers),
            e => Err(e),
        })
        .and_then(|mut reply| {
            let status = reply.status().as_u16();
            let body = reply.body_mut().with_config().limit(MAX_REPLY);
            Ok((status, body.read_to_vec()?))
        });
    let failed = match answer {
        Ok((status, body)) if status < 400 => return Ok(body),
        Ok((status, body)) => format!("error: {status} {}", String::from_utf8_lossy(&body)),
        Err(e) => describe(&e),
    };
    tv_platform::log!("Jellyfin request failed: {failed}");
    Err(jf::friendly_error(&failed))
}

fn send(url: &str, ask: Ask, headers: &Headers) -> Result<Response<Body>, Error> {
    macro_rules! with_headers {
        ($request:expr) => {
            headers.iter().fold($request, |r, (k, v)| r.header(*k, v))
        };
    }
    match ask {
        Ask::Get => with_headers!(agent().get(url)).call(),
        Ask::Post(body) => with_headers!(agent().post(url)).send(body),
        Ask::Delete => with_headers!(agent().delete(url)).call(),
    }
}

/// A part of a video that the server may still have to make.
pub fn patient(url: &str, headers: &Headers) -> Result<Vec<u8>, String> {
    let request = headers
        .iter()
        .fold(agent().get(url), |r, (k, v)| r.header(*k, v));
    let request = request.config().timeout_global(Some(PATIENCE)).build();
    let mut reply = request.call().map_err(|e| describe(&e))?;
    if reply.status().as_u16() >= 400 {
        return Err(format!("error: {}", reply.status().as_u16()));
    }
    let body = reply.body_mut().with_config().limit(MAX_REPLY);
    body.read_to_vec().map_err(|e| describe(&e))
}

fn was_closed(e: &io::Error) -> bool {
    use io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(
        e.kind(),
        BrokenPipe | ConnectionAborted | ConnectionReset | UnexpectedEof
    )
}

/// An error in the words that [`jf::friendly_error`] knows.
fn describe(e: &Error) -> String {
    use io::ErrorKind::{ConnectionRefused, HostUnreachable, NetworkUnreachable, TimedOut};
    /// Windows found no address for a name (WSAHOST_NOT_FOUND to WSANO_DATA).
    const NO_NAME: std::ops::RangeInclusive<i32> = 11001..=11004;
    let what = match e {
        Error::HostNotFound => "could not resolve",
        Error::Io(io) if io.raw_os_error().is_some_and(|n| NO_NAME.contains(&n)) => {
            "could not resolve"
        }
        Error::Io(io)
            if matches!(
                io.kind(),
                ConnectionRefused | HostUnreachable | NetworkUnreachable | TimedOut
            ) =>
        {
            "failed to connect"
        }
        Error::Timeout(Timeout::Connect) | Error::ConnectionFailed => "failed to connect",
        Error::Timeout(_) => "timed out",
        _ => "no answer",
    };
    format!("{what} ({e})")
}

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = Agent::config_builder()
            .tls_config(crate::youtube::tls())
            .timeout_global(Some(TIMEOUT))
            .timeout_connect(Some(CONNECT))
            .http_status_as_error(false)
            .max_redirects(0)
            .max_idle_connections(24)
            .max_idle_connections_per_host(12)
            .max_idle_age(KEEP)
            .build();
        Agent::with_parts(config, DefaultConnector::default(), Ipv4First::default())
    })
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
