//! mpv's JSON IPC (mpv manual, "JSON IPC"): one JSON object per line.

use crate::json::{Json, json_string, parse_json};
use crate::transport::Stream;
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long a command may take. mpv answers from its main loop, so this only
/// runs out when mpv hangs.
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);
/// The same for an mpv that hangs already: one long wait is enough.
const HUNG_TIMEOUT: Duration = Duration::from_millis(100);
/// A longer line than this is not a reply we asked for.
const MAX_LINE: usize = 4 * 1024 * 1024;

/// A value sent to mpv.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
    Map(Vec<(String, Value)>),
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::Str(v.into())
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Self::Num(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl Value {
    fn encode(&self) -> String {
        match self {
            Self::Str(s) => json_string(s),
            Self::Num(n) if n.is_finite() => n.to_string(),
            Self::Num(_) => "0".into(),
            Self::Bool(b) => b.to_string(),
            Self::Map(entries) => {
                let entries: Vec<String> = entries
                    .iter()
                    .map(|(k, v)| format!("{}:{}", json_string(k), v.encode()))
                    .collect();
                format!("{{{}}}", entries.join(","))
            }
        }
    }
}

type Reply = Result<Json, String>;

struct Pending {
    /// Commands without a reply, and who waits for it, if anyone does.
    commands: HashMap<u64, Option<SyncSender<Reply>>>,
    /// When mpv last said something, or when the oldest of the commands was
    /// sent, if that was later.
    heard: Instant,
    /// See [`Client::give_up`].
    given_up: bool,
}

impl Pending {
    fn add(&mut self, id: u64, waiting: Option<SyncSender<Reply>>) {
        if self.commands.is_empty() {
            self.heard = Instant::now();
        }
        self.commands.insert(id, waiting);
    }

    fn silence(&self) -> Duration {
        if self.commands.is_empty() {
            return Duration::ZERO;
        }
        self.heard.elapsed()
    }

    fn timeout(&self) -> Duration {
        if self.given_up || self.silence() >= REPLY_TIMEOUT {
            HUNG_TIMEOUT
        } else {
            REPLY_TIMEOUT
        }
    }
}

struct Shared {
    stream: Stream,
    /// `None` once the connection is gone.
    pending: Mutex<Option<Pending>>,
}

impl Shared {
    fn is_closed(&self) -> bool {
        self.pending.lock().unwrap().is_none()
    }
}

/// One connection. A thread reads it for as long as it is open, and another
/// one writes: an mpv that hangs takes nothing, and must not hold up the
/// thread that draws.
pub struct Client {
    shared: Arc<Shared>,
    /// `None` only while it is dropped.
    lines: Option<Sender<String>>,
    next_id: AtomicU64,
    threads: Vec<JoinHandle<()>>,
}

impl Client {
    /// `on_event` gets every event line on the reader thread, then `None`
    /// when the connection ends. It must not send commands itself: the
    /// replies come through the same thread.
    pub fn new(
        stream: Stream,
        mut on_event: impl FnMut(Option<&Json>) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            stream,
            pending: Mutex::new(Some(Pending {
                commands: HashMap::new(),
                heard: Instant::now(),
                given_up: false,
            })),
        });
        let for_reader = shared.clone();
        let reader = std::thread::Builder::new()
            .name("mpv-ipc".into())
            .spawn(move || {
                read_loop(&for_reader, &mut on_event);
                // Dropping the senders fails the waiting commands.
                *for_reader.pending.lock().unwrap() = None;
                on_event(None);
            })?;
        let mut client = Self {
            shared,
            lines: None,
            next_id: AtomicU64::new(1),
            threads: vec![reader],
        };
        let (lines, queue) = channel();
        let shared = client.shared.clone();
        let writer = std::thread::Builder::new()
            .name("mpv-ipc-write".into())
            .spawn(move || write_loop(&shared.stream, &queue))?;
        client.lines = Some(lines);
        client.threads.push(writer);
        Ok(client)
    }

    /// Runs a command with positional arguments.
    pub fn command(&self, args: &[Value]) -> io::Result<Json> {
        let args: Vec<String> = args.iter().map(Value::encode).collect();
        self.request(&format!("[{}]", args.join(",")))
    }

    /// Runs a command with named arguments. `loadfile` needs these: its
    /// positional arguments changed in mpv 0.38.
    pub fn command_named(&self, args: Vec<(String, Value)>) -> io::Result<Json> {
        self.request(&Value::Map(args).encode())
    }

    /// Sends a command without waiting for the answer, so it is safe on the
    /// thread that draws. mpv's reply is dropped.
    pub fn send(&self, args: &[Value]) -> io::Result<()> {
        let args: Vec<String> = args.iter().map(Value::encode).collect();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.expect(id, None)?;
        self.write(&format!("[{}]", args.join(",")), id)
    }

    /// Like [`Client::send`], and mpv goes on with our later commands while
    /// this one runs. For commands that wait for the network.
    pub fn send_async(&self, args: &[Value]) -> io::Result<()> {
        let args: Vec<String> = args.iter().map(Value::encode).collect();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.write(&format!("[{}],\"async\":true", args.join(",")), id)
    }

    pub fn set_property(&self, name: &str, value: impl Into<Value>) -> io::Result<()> {
        self.command(&["set_property".into(), name.into(), value.into()])
            .map(|_| ())
    }

    pub fn get_property(&self, name: &str) -> io::Result<Json> {
        self.command(&["get_property".into(), name.into()])
    }

    /// How long mpv has left a command without an answer. Zero when it has
    /// answered everything, and endless when it is gone.
    pub fn silence(&self) -> Duration {
        let pending = self.shared.pending.lock().unwrap();
        pending.as_ref().map_or(Duration::MAX, Pending::silence)
    }

    /// Fail the commands that wait now, and wait only shortly for later ones
    /// until mpv says something again.
    pub fn give_up(&self) {
        if let Some(pending) = self.shared.pending.lock().unwrap().as_mut() {
            pending.given_up = true;
            pending.commands.values_mut().for_each(|w| *w = None);
        }
    }

    /// Returns how long to wait for the reply.
    fn expect(&self, id: u64, waiting: Option<SyncSender<Reply>>) -> io::Result<Duration> {
        let mut pending = self.shared.pending.lock().unwrap();
        let pending = pending.as_mut().ok_or_else(closed)?;
        let timeout = pending.timeout();
        pending.add(id, waiting);
        Ok(timeout)
    }

    fn request(&self, command: &str) -> io::Result<Json> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (send, receive) = sync_channel(1);
        let timeout = self.expect(id, Some(send))?;
        self.write(command, id)?;
        match receive.recv_timeout(timeout) {
            Ok(Ok(data)) => Ok(data),
            Ok(Err(e)) => Err(io::Error::other(format!("mpv: {e}"))),
            Err(RecvTimeoutError::Disconnected) if self.shared.is_closed() => Err(closed()),
            Err(_) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "mpv did not answer",
            )),
        }
    }

    fn write(&self, command: &str, id: u64) -> io::Result<()> {
        let line = format!("{{\"command\":{command},\"request_id\":{id}}}\n");
        match &self.lines {
            Some(lines) if !self.shared.is_closed() => lines.send(line).map_err(|_| closed()),
            _ => Err(closed()),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shared.stream.close();
        self.lines = None;
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "mpv is not running")
}

fn write_loop(stream: &Stream, lines: &Receiver<String>) {
    for line in lines {
        if stream.write_all(line.as_bytes()).is_err() {
            // Part of a line may be out, so the stream is of no more use.
            return stream.close();
        }
    }
}

fn read_loop(shared: &Shared, on_event: &mut impl FnMut(Option<&Json>)) {
    let mut buffer = Vec::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        let count = match shared.stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        if let Some(pending) = shared.pending.lock().unwrap().as_mut() {
            pending.heard = Instant::now();
            pending.given_up = false;
        }
        buffer.extend_from_slice(&chunk[..count]);
        let mut start = 0;
        while let Some(end) = buffer[start..].iter().position(|b| *b == b'\n') {
            handle_line(shared, &buffer[start..start + end], on_event);
            start += end + 1;
        }
        buffer.drain(..start);
        if buffer.len() > MAX_LINE {
            return;
        }
    }
}

fn handle_line(shared: &Shared, line: &[u8], on_event: &mut impl FnMut(Option<&Json>)) {
    // mpv passes on names from files, which need not be valid UTF-8.
    let Some(message) = parse_json(&String::from_utf8_lossy(line)) else {
        return;
    };
    if message.get("event").is_some() {
        on_event(Some(&message));
        return;
    }
    let Some(id) = message.get("request_id").and_then(Json::as_f64) else {
        return;
    };
    let waiting = shared
        .pending
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|p| p.commands.remove(&(id as u64)))
        .flatten();
    if let Some(waiting) = waiting {
        let reply = match message.get("error").and_then(Json::as_str) {
            Some("success") => Ok(message.get("data").cloned().unwrap_or(Json::Null)),
            Some(e) => Err(e.to_string()),
            None => Err("reply without a status".into()),
        };
        let _ = waiting.send(reply);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_encode_as_json() {
        let value = Value::Map(vec![
            ("url".into(), r"C:\Videók\a, b=c.mkv".into()),
            ("start".into(), 1.5.into()),
            ("on".into(), true.into()),
            ("bad".into(), f64::NAN.into()),
        ]);
        assert_eq!(
            value.encode(),
            r#"{"url":"C:\\Videók\\a, b=c.mkv","start":1.5,"on":true,"bad":0}"#
        );
    }
}
