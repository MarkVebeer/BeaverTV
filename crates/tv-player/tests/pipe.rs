//! The named pipe against a small server that stands in for mpv.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::ptr::null;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use tv_player::json::{Json, parse_json};
use tv_player::transport::{Stream, unique_address};
use tv_player::{Client, Value};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

fn serve(address: &str, run: impl FnOnce(File) + Send + 'static) -> std::thread::JoinHandle<()> {
    let wide: Vec<u16> = address.encode_utf16().chain([0]).collect();
    // SAFETY: `wide` ends with a zero; the handle is checked and owned once.
    let pipe = unsafe {
        let handle = CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            1,
            4096,
            4096,
            0,
            null(),
        );
        assert_ne!(handle, INVALID_HANDLE_VALUE);
        File::from_raw_handle(handle)
    };
    std::thread::spawn(move || {
        // SAFETY: a valid handle; null means a waiting call. It also fails
        // when the client was faster, which is fine.
        unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) };
        run(pipe);
    })
}

fn id_of(line: &str) -> f64 {
    parse_json(line)
        .unwrap()
        .get("request_id")
        .unwrap()
        .as_f64()
        .unwrap()
}

#[test]
fn a_command_goes_out_while_a_read_waits() {
    let address = unique_address();
    let server = serve(&address, |pipe| {
        let mut out = pipe.try_clone().unwrap();
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            let id = id_of(&line);
            // An event, then a reply longer than the pipe's buffer.
            let long = "x".repeat(20_000);
            write!(
                out,
                "{{\"event\":\"idle\"}}\n{{\"request_id\":{id},\"error\":\"success\",\"data\":\"{long}\"}}\n"
            )
            .unwrap();
        }
    });
    let (send, events) = channel();
    let client = Client::new(Stream::connect(&address).unwrap(), move |e| {
        let _ = send.send(e.is_some());
    })
    .unwrap();
    // The reader is waiting by now. Without overlapped I/O this would hang.
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..50 {
        let data = client.get_property("path").unwrap();
        assert_eq!(data.as_str().unwrap().len(), 20_000);
        assert!(events.recv_timeout(Duration::from_secs(1)).unwrap());
    }
    let started = Instant::now();
    drop(client);
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(events.recv(), Ok(false));
    server.join().unwrap();
}

#[test]
fn a_closed_pipe_fails_the_waiting_command() {
    let address = unique_address();
    let server = serve(&address, |pipe| {
        let mut line = String::new();
        BufReader::new(pipe).read_line(&mut line).unwrap();
    });
    let client = Client::new(Stream::connect(&address).unwrap(), |_| {}).unwrap();
    let started = Instant::now();
    assert!(client.command(&["quit".into()]).is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
    server.join().unwrap();
    assert!(client.command(&["quit".into()]).is_err());
    assert_eq!(client.silence(), Duration::MAX);
}

#[test]
fn a_silent_mpv_times_out_and_later_replies_do_not_mix() {
    let address = unique_address();
    let server = serve(&address, |pipe| {
        let mut out = pipe.try_clone().unwrap();
        let mut lines = BufReader::new(pipe).lines().map_while(Result::ok);
        let first = id_of(&lines.next().unwrap());
        let second = id_of(&lines.next().unwrap());
        for (id, data) in [(first, 1), (second, 2)] {
            writeln!(
                out,
                "{{\"request_id\":{id},\"error\":\"success\",\"data\":{data}}}"
            )
            .unwrap();
        }
        let _ = lines.next();
    });
    let client = Client::new(Stream::connect(&address).unwrap(), |_| {}).unwrap();
    let error = client.get_property("a").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert_eq!(client.command(&[Value::from("b")]).unwrap(), Json::Num(2.0));
    drop(client);
    server.join().unwrap();
}

#[test]
fn an_mpv_that_takes_nothing_holds_nobody_up() {
    let address = unique_address();
    let (done, wait) = channel::<()>();
    let server = serve(&address, move |_pipe| {
        let _ = wait.recv();
    });
    let client = Client::new(Stream::connect(&address).unwrap(), |_| {}).unwrap();
    let started = Instant::now();
    // Much more than the pipe holds.
    let long = "x".repeat(1000);
    for _ in 0..100 {
        client
            .send(&["keypress".into(), long.as_str().into()])
            .unwrap();
    }
    assert!(started.elapsed() < Duration::from_millis(500));
    // Then the connection is given up, and that fails what waits.
    assert!(client.get_property("pid").is_err());
    assert!(client.send(&["keypress".into()]).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
    drop(client);
    drop(done);
    server.join().unwrap();
}

#[test]
fn an_mpv_that_hangs_costs_one_long_wait() {
    let address = unique_address();
    let server = serve(&address, move |pipe| {
        let mut out = pipe.try_clone().unwrap();
        let mut lines = BufReader::new(pipe).lines().map_while(Result::ok);
        for _ in 0..20 {
            lines.next().unwrap();
        }
        // It is back.
        let id = id_of(&lines.next().unwrap());
        writeln!(out, "{{\"request_id\":{id},\"error\":\"success\"}}").unwrap();
        let _ = lines.next();
    });
    let client = Client::new(Stream::connect(&address).unwrap(), |_| {}).unwrap();
    assert_eq!(client.silence(), Duration::ZERO);
    let started = Instant::now();
    std::thread::scope(|s| {
        let first = s.spawn(|| client.get_property("a").unwrap_err());
        std::thread::sleep(Duration::from_millis(300));
        assert!(client.silence() >= Duration::from_millis(200));
        client.give_up();
        assert_eq!(first.join().unwrap().kind(), std::io::ErrorKind::TimedOut);
    });
    for _ in 1..20 {
        assert!(client.get_property("a").is_err());
    }
    assert!(started.elapsed() < Duration::from_secs(3));
    client.get_property("a").unwrap();
    assert!(client.silence() < Duration::from_secs(1));
    drop(client);
    server.join().unwrap();
}
