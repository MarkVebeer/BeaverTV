//! Streams with a stand-in for Moonlight: this test program itself, started
//! again as [`stand_in`].
//!
//! They open windows and press the Home button of the whole PC, so they only
//! run when asked for: `cargo test -p tv-app stream_test -- --ignored`.

use super::stream::Stream;
use crate::playback::Exit;
use eframe::egui;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    KEYEVENTF_KEYUP, VK_BROWSER_HOME, keybd_event,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, MSG, PostQuitMessage, RegisterClassW, SetForegroundWindow, WM_CLOSE, WM_KEYDOWN,
    WNDCLASSW, WS_POPUP, WS_VISIBLE,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

/// How the stand-in behaves.
const MODE: &str = "BEAVERTV_STAND_IN";
/// Its exit code when the Home button reached it.
const SAW_HOME: i32 = 77;

unsafe extern "system" fn messages(
    window: *mut std::ffi::c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    let mode = std::env::var(MODE).unwrap_or_default();
    // SAFETY: only calls about the window that got the message.
    unsafe {
        match message {
            WM_KEYDOWN if wparam == usize::from(VK_BROWSER_HOME) => std::process::exit(SAW_HOME),
            WM_CLOSE if mode == "hangs" => {}
            WM_CLOSE => {
                DestroyWindow(window);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    0
}

/// Open a window, call `ready` with it, and run it until it closes.
fn window(class: PCWSTR, ready: impl FnOnce(isize)) {
    // SAFETY: the class name lives as long as the program.
    unsafe {
        let info = WNDCLASSW {
            lpfnWndProc: Some(messages),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class,
            ..std::mem::zeroed()
        };
        RegisterClassW(&info);
        let window = CreateWindowExW(
            0,
            class,
            class,
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            400,
            300,
            null_mut(),
            null_mut(),
            info.hInstance,
            null(),
        );
        assert!(!window.is_null());
        SetForegroundWindow(window);
        ready(window as isize);
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

#[test]
#[ignore = "the stand-in for Moonlight, only for the tests below"]
fn stand_in() {
    match std::env::var(MODE).as_deref() {
        Ok("quits") => {}
        // An access violation.
        Ok("crashes") => std::process::exit(0xC000_0005_u32 as i32),
        Ok("flashes") => window(w!("SDL_app"), |_| {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                std::process::exit(0);
            });
        }),
        Ok("slow") => {
            std::thread::sleep(Duration::from_secs(1));
            window(w!("SDL_app"), |_| {});
        }
        Ok(_) => window(w!("SDL_app"), |_| {}),
        // Asked for by hand, or by `--ignored`.
        Err(_) => {}
    }
}

fn start(mode: &str, app: isize) -> Stream {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["moonlight::stream_test::stand_in", "--exact", "--ignored"])
        .env(MODE, mode);
    Stream::start(&egui::Context::default(), app, command)
}

fn app_window() -> isize {
    let (send, handle) = channel();
    std::thread::spawn(move || window(w!("BeaverTvTest"), |w| send.send(w).unwrap()));
    handle.recv().unwrap()
}

fn until(what: &str, limit: Duration, done: impl Fn() -> bool) -> Duration {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
    start.elapsed()
}

fn press_home() {
    // SAFETY: plain key events.
    unsafe {
        keybd_event(VK_BROWSER_HOME as u8, 0, 0, 0);
        keybd_event(VK_BROWSER_HOME as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn front() -> isize {
    // SAFETY: takes nothing.
    unsafe { GetForegroundWindow() as isize }
}

const SOON: Duration = Duration::from_secs(5);

/// One test, because there is only one keyboard.
#[test]
#[ignore = "opens windows and presses Home"]
fn home_ends_the_stream_and_brings_the_app_back() {
    let app = app_window();

    for round in 0..3 {
        let stream = start("streams", app);
        until("the picture", SOON, || stream.showing() && front() != app);
        press_home();
        let back = until("the app in front", SOON, || front() == app);
        let gone = until("the end", SOON, || stream.exit().is_some());
        assert_eq!(stream.exit(), Some(&Exit::Home));
        assert_eq!(front(), app);
        println!("round {round}: app in front after {back:?}, Moonlight gone {gone:?} later");
    }

    // Home before there is a window.
    let stream = start("slow", app);
    std::thread::sleep(Duration::from_millis(500));
    press_home();
    until("the end", SOON, || stream.exit().is_some());
    assert_eq!(stream.exit(), Some(&Exit::Home));

    // Moonlight ends by itself, before or right after there is a picture.
    for mode in ["quits", "flashes"] {
        let stream = start(mode, app);
        until("the end", SOON, || stream.exit().is_some());
        assert_eq!(stream.exit(), Some(&Exit::Back));
        assert!(stream.never_came(), "{mode}");
    }
    let stream = start("crashes", app);
    until("the end", SOON, || stream.exit().is_some());
    assert!(matches!(stream.exit(), Some(Exit::Failed(_))));

    // Back while it starts.
    let stream = start("streams", app);
    until("the picture", SOON, || stream.showing());
    stream.stop();
    until("the end", SOON, || stream.exit().is_some());
    assert_eq!(stream.exit(), Some(&Exit::Back));
    assert!(!stream.never_came(), "the user ended it");

    // It hangs: the app is back at once, and Moonlight is stopped.
    let stream = start("hangs", app);
    until("the picture", SOON, || stream.showing() && front() != app);
    press_home();
    until("the app in front", SOON, || front() == app);
    until("the end", SOON * 3, || stream.exit().is_some());
    assert_eq!(stream.exit(), Some(&Exit::Home));
}
