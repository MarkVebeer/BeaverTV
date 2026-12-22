//! The buttons of remotes that the window library does not report: Home,
//! Menu, Play/Pause, Stop, Fast Forward and Rewind.
//!
//! This looks at the window's messages before the library does. Windows
//! sends an "app command" for most of them, a key message, or both.
//!
//! A low-level keyboard hook is no use for this: Windows does not call it
//! while a window of the same program is in front, because the window library
//! reads raw input.

use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::SystemServices::{
    APPCOMMAND_BROWSER_HOME, APPCOMMAND_MEDIA_FAST_FORWARD, APPCOMMAND_MEDIA_PAUSE,
    APPCOMMAND_MEDIA_PLAY, APPCOMMAND_MEDIA_PLAY_PAUSE, APPCOMMAND_MEDIA_REWIND,
    APPCOMMAND_MEDIA_STOP,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_APPS, VK_BROWSER_HOME, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_STOP,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_APPCOMMAND, WM_KEYDOWN, WM_KEYUP};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteKey {
    /// "Browser Home". Windows would open the web browser for it.
    Home,
    /// The menu key of keyboards.
    Menu,
    PlayPause,
    Play,
    Pause,
    Stop,
    FastForward,
    Rewind,
}

type Callback = Box<dyn FnMut(RemoteKey) -> bool>;

struct Watch {
    callback: Callback,
    presses: Presses,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// The two messages of one press come less than a millisecond apart.
const SAME_PRESS: Duration = Duration::from_millis(100);
/// A held key repeats sooner than this. It also ends a hold whose release
/// went to another window.
const HELD: Duration = Duration::from_millis(1200);

/// Finds the presses among the messages.
#[derive(Default)]
struct Presses {
    /// The last message, until its partner has come.
    single: Option<(u32, RemoteKey, Instant)>,
    /// The last message of the key that is down.
    held: Option<(RemoteKey, Instant)>,
}

impl Presses {
    /// Whether this message starts a new press.
    fn starts(&mut self, message: u32, key: RemoteKey, now: Instant) -> bool {
        let repeat = self.held.is_some_and(|(k, at)| k == key && now - at < HELD);
        let partner = self
            .single
            .is_some_and(|(m, k, at)| m != message && k == key && now - at < SAME_PRESS);
        if repeat || message == WM_KEYDOWN {
            self.held = Some((key, now));
        }
        self.single = (!partner).then_some((message, key, now));
        !repeat && !partner
    }

    fn release(&mut self) {
        self.held = None;
    }
}

/// Call `callback` for every press that reaches the window, on the window's
/// thread. It returns false to leave the press to Windows, which gives it to
/// the program that plays music, for example.
///
/// Call this once, on the thread that made the window.
pub fn watch(window: isize, callback: impl FnMut(RemoteKey) -> bool + 'static) {
    WATCH.set(Some(Watch {
        callback: Box::new(callback),
        presses: Presses::default(),
    }));
    // SAFETY: the function has the signature Windows asks for and lives as
    // long as the program. A bad window handle only makes the call fail.
    if unsafe { SetWindowSubclass(window as HWND, Some(messages), 1, 0) } == 0 {
        eprintln!("tv-kliens: cannot watch the buttons of remotes");
    }
}

fn remote_key(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<RemoteKey> {
    match message {
        WM_KEYDOWN if wparam == usize::from(VK_BROWSER_HOME) => Some(RemoteKey::Home),
        WM_KEYDOWN if wparam == usize::from(VK_APPS) => Some(RemoteKey::Menu),
        WM_KEYDOWN if wparam == usize::from(VK_MEDIA_PLAY_PAUSE) => Some(RemoteKey::PlayPause),
        WM_KEYDOWN if wparam == usize::from(VK_MEDIA_STOP) => Some(RemoteKey::Stop),
        // The command is in the high word; its top four bits name the device.
        WM_APPCOMMAND => match (lparam >> 16) as u32 & 0x0FFF {
            APPCOMMAND_BROWSER_HOME => Some(RemoteKey::Home),
            APPCOMMAND_MEDIA_PLAY_PAUSE => Some(RemoteKey::PlayPause),
            APPCOMMAND_MEDIA_PLAY => Some(RemoteKey::Play),
            APPCOMMAND_MEDIA_PAUSE => Some(RemoteKey::Pause),
            APPCOMMAND_MEDIA_STOP => Some(RemoteKey::Stop),
            APPCOMMAND_MEDIA_FAST_FORWARD => Some(RemoteKey::FastForward),
            APPCOMMAND_MEDIA_REWIND => Some(RemoteKey::Rewind),
            _ => None,
        },
        _ => None,
    }
}

unsafe extern "system" fn messages(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if let Some(key) = remote_key(message, wparam, lparam) {
        let used = WATCH.with(|w| match w.try_borrow_mut().as_deref_mut() {
            Ok(Some(w)) => !w.presses.starts(message, key, Instant::now()) || (w.callback)(key),
            _ => false,
        });
        if used {
            // "Handled" is 1 for an app command and 0 for a key.
            return LRESULT::from(message == WM_APPCOMMAND);
        }
    } else if message == WM_KEYUP {
        WATCH.with(|w| {
            if let Ok(Some(w)) = w.try_borrow_mut().as_deref_mut() {
                w.presses.release();
            }
        });
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_counts_once() {
        let start = Instant::now();
        let mut presses = Presses::default();
        let mut starts = |message, ms| {
            presses.starts(
                message,
                RemoteKey::PlayPause,
                start + Duration::from_millis(ms),
            )
        };
        // Measured on Windows 11: the app command, then the key.
        assert!(starts(WM_APPCOMMAND, 0));
        assert!(!starts(WM_KEYDOWN, 1));
        // Held down, both repeat.
        for ms in [500, 533, 566] {
            assert!(!starts(WM_APPCOMMAND, ms));
            assert!(!starts(WM_KEYDOWN, ms + 1));
        }
        presses.release();
        // A quick second press, in the other order.
        let mut starts = |message, ms| {
            presses.starts(
                message,
                RemoteKey::PlayPause,
                start + Duration::from_millis(ms),
            )
        };
        assert!(starts(WM_KEYDOWN, 600));
        assert!(!starts(WM_APPCOMMAND, 601));
        // The release was lost.
        assert!(starts(WM_APPCOMMAND, 3000));
    }

    #[test]
    fn remotes_that_send_one_kind_of_message_work() {
        let start = Instant::now();
        let mut presses = Presses::default();
        for i in 0..3 {
            let now = start + Duration::from_millis(150 * i);
            assert!(presses.starts(WM_APPCOMMAND, RemoteKey::Rewind, now));
        }
        for i in 10..13 {
            let now = start + Duration::from_millis(150 * i);
            assert!(presses.starts(WM_KEYDOWN, RemoteKey::Stop, now));
            presses.release();
        }
    }

    #[test]
    fn keys_and_app_commands_mean_the_same() {
        let key = remote_key(WM_KEYDOWN, usize::from(VK_MEDIA_PLAY_PAUSE), 1);
        assert_eq!(key, Some(RemoteKey::PlayPause));
        // 0x8000: from a mouse. 0x1000: from a remote.
        for device in [0, 0x1000, 0x8000] {
            let lparam = ((APPCOMMAND_MEDIA_PLAY_PAUSE | device) as LPARAM) << 16;
            assert_eq!(remote_key(WM_APPCOMMAND, 0, lparam), key);
        }
        let home = Some(RemoteKey::Home);
        assert_eq!(remote_key(WM_KEYDOWN, 0xAC, 1), home);
        let lparam = (APPCOMMAND_BROWSER_HOME as LPARAM) << 16;
        assert_eq!(remote_key(WM_APPCOMMAND, 0, lparam), home);
        assert_eq!(remote_key(WM_KEYDOWN, 0x41, 1), None);
    }
}
