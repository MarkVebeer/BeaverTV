//! As much of HTTP as the page on a phone needs.

use std::borrow::Cow;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

/// No request of the page is larger than these.
const LONGEST_HEAD: u64 = 16 * 1024;
const LONGEST_BODY: usize = 16 * 1024;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// What comes after the `?`.
    pub query: String,
    /// The address that the phone knows us by.
    pub host: String,
    /// The page that asks, when a page does.
    pub origin: Option<String>,
    pub body: String,
    /// Nothing comes after it on this connection.
    pub last: bool,
}

/// The next request. `None` when there is none, or none that makes sense.
pub fn read(from: &mut BufReader<TcpStream>) -> Option<Request> {
    let mut head = from.by_ref().take(LONGEST_HEAD);
    let mut line = String::new();
    head.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?.to_string());
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut request = Request {
        method,
        path: path.into(),
        query: query.into(),
        last: words.next() != Some("HTTP/1.1"),
        ..Request::default()
    };
    let mut length = 0;
    loop {
        line.clear();
        if head.read_line(&mut line).ok()? == 0 {
            // It ends in the middle, or it is too long.
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => request.host = value.into(),
            "origin" => request.origin = Some(value.into()),
            "connection" => request.last |= value.eq_ignore_ascii_case("close"),
            "content-length" => length = value.parse().ok().filter(|n| *n <= LONGEST_BODY)?,
            // The page never sends one of unknown length.
            "transfer-encoding" => return None,
            _ => {}
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).ok()?;
    request.body = String::from_utf8(body).ok()?;
    Some(request)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub kind: &'static str,
    pub body: Cow<'static, [u8]>,
}

impl Answer {
    pub fn json(status: u16, text: String) -> Self {
        Self {
            status,
            kind: "application/json",
            body: Cow::Owned(text.into_bytes()),
        }
    }

    pub fn file(kind: &'static str, body: impl Into<Cow<'static, [u8]>>) -> Self {
        Self {
            status: 200,
            kind,
            body: body.into(),
        }
    }

    /// `origin` is the page that may read it.
    pub fn write(
        &self,
        to: &mut impl Write,
        origin: Option<&str>,
        last: bool,
    ) -> std::io::Result<()> {
        let what = match self.status {
            200 => "OK",
            204 => "No Content",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            409 => "Conflict",
            _ => "Unavailable",
        };
        let mut text = format!(
            "HTTP/1.1 {} {what}\r\n\
             Content-Type: {}\r\n\
             Content-Length: {}\r\n\
             Cache-Control: no-store\r\n\
             Content-Security-Policy: default-src 'self'; connect-src http: https:; \
             frame-ancestors 'none'\r\n\
             Referrer-Policy: no-referrer\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Vary: Origin\r\n",
            self.status,
            self.kind,
            self.body.len(),
        );
        if let Some(origin) = origin {
            text.push_str(&format!(
                "Access-Control-Allow-Origin: {origin}\r\n\
                 Access-Control-Allow-Private-Network: true\r\n"
            ));
        }
        text.push_str(if last {
            "Connection: close\r\n\r\n"
        } else {
            "Connection: keep-alive\r\n\r\n"
        });
        // In one piece: the network then carries it in one, too.
        let mut bytes = text.into_bytes();
        bytes.extend_from_slice(&self.body);
        to.write_all(&bytes)
    }
}

/// `name` in a query, or in the part after a `#`.
pub fn value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    let mut parts = query.split('&').filter_map(|p| p.split_once('='));
    parts.find(|(key, _)| *key == name).map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn sent(text: &str) -> BufReader<TcpStream> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut phone = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        phone.write_all(text.as_bytes()).unwrap();
        BufReader::new(listener.accept().unwrap().0)
    }

    #[test]
    fn requests_come_one_after_the_other() {
        let mut from = sent(
            "POST /keys HTTP/1.1\r\nHOST: tv.local:8765\r\nOrigin: http://a\r\n\
             content-length: 5\r\n\r\n\"\u{151}\" \
             GET /?k=1&x=2 HTTP/1.1\r\nHost: b\r\nConnection: close\r\n\r\n",
        );
        let first = read(&mut from).unwrap();
        assert_eq!(
            (first.method.as_str(), first.path.as_str()),
            ("POST", "/keys")
        );
        assert_eq!(first.host, "tv.local:8765");
        assert_eq!(first.origin.as_deref(), Some("http://a"));
        assert_eq!((first.body.as_str(), first.last), ("\"\u{151}\" ", false));
        let second = read(&mut from).unwrap();
        assert_eq!((second.path.as_str(), second.last), ("/", true));
        assert_eq!(value(&second.query, "x"), Some("2"));
        assert_eq!(second.origin, None);
        assert_eq!(read(&mut from), None);
    }

    #[test]
    fn what_is_no_request_ends_the_connection() {
        let long = format!("GET / HTTP/1.1\r\nA: {}\r\n\r\n", "a".repeat(20_000));
        for text in [
            "\r\n",
            "GET\r\n\r\n",
            "GET / HTTP/1.1\r\nno header\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            &long,
        ] {
            assert_eq!(read(&mut sent(text)), None, "{text:.60}");
        }
    }
}
