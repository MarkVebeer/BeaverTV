//! The media buttons of remotes: Play/Pause, Stop, Fast Forward and Rewind.
//!
//! The window library does not report these keys, so this looks at the
//! window's messages before it does. Depending on the remote, Windows sends
//! them as keys or as "app commands".

use std::cell::RefCell;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::SystemServices::{
    APPCOMMAND_MEDIA_FAST_FORWARD, APPCOMMAND_MEDIA_PAUSE, APPCOMMAND_MEDIA_PLAY,
    APPCOMMAND_MEDIA_PLAY_PAUSE, APPCOMMAND_MEDIA_REWIND, APPCOMMAND_MEDIA_STOP,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_MEDIA_PLAY_PAUSE, VK_MEDIA_STOP};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_APPCOMMAND, WM_KEYDOWN};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    Play,
    Pause,
    Stop,
    FastForward,
    Rewind,
}

type Callback = Box<dyn FnMut(MediaKey) -> bool>;

thread_local! {
    static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
}

/// Call `callback` for every press that reaches the window, on the window's
/// thread. It returns false to leave the press to Windows, which gives it to
/// the program that plays music, for example.
///
/// Call this once, on the thread that made the window.
pub fn watch(window: isize, callback: impl FnMut(MediaKey) -> bool + 'static) {
    CALLBACK.set(Some(Box::new(callback)));
    // SAFETY: the function has the signature Windows asks for and lives as
    // long as the program. A bad window handle only makes the call fail.
    if unsafe { SetWindowSubclass(window as HWND, Some(messages), 1, 0) } == 0 {
        eprintln!("tv-kliens: cannot watch the media buttons");
    }
}

fn media_key(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<MediaKey> {
    match message {
        WM_KEYDOWN if wparam == usize::from(VK_MEDIA_PLAY_PAUSE) => Some(MediaKey::PlayPause),
        WM_KEYDOWN if wparam == usize::from(VK_MEDIA_STOP) => Some(MediaKey::Stop),
        // The command is in the high word; its top four bits name the device.
        WM_APPCOMMAND => match (lparam >> 16) as u32 & 0x0FFF {
            APPCOMMAND_MEDIA_PLAY_PAUSE => Some(MediaKey::PlayPause),
            APPCOMMAND_MEDIA_PLAY => Some(MediaKey::Play),
            APPCOMMAND_MEDIA_PAUSE => Some(MediaKey::Pause),
            APPCOMMAND_MEDIA_STOP => Some(MediaKey::Stop),
            APPCOMMAND_MEDIA_FAST_FORWARD => Some(MediaKey::FastForward),
            APPCOMMAND_MEDIA_REWIND => Some(MediaKey::Rewind),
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
    if let Some(key) = media_key(message, wparam, lparam) {
        // Bit 30 of a key message: the key was already down.
        let repeated = message == WM_KEYDOWN && lparam & (1 << 30) != 0;
        let used = CALLBACK.with(|c| match c.try_borrow_mut() {
            Ok(mut callback) => callback.as_mut().is_some_and(|c| repeated || c(key)),
            Err(_) => false,
        });
        if used {
            // "Handled" is 1 for an app command and 0 for a key.
            return LRESULT::from(message == WM_APPCOMMAND);
        }
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_app_commands_mean_the_same() {
        let key = media_key(WM_KEYDOWN, usize::from(VK_MEDIA_PLAY_PAUSE), 1);
        assert_eq!(key, Some(MediaKey::PlayPause));
        // 0x8000: from a mouse. 0x1000: from a remote.
        for device in [0, 0x1000, 0x8000] {
            let lparam = ((APPCOMMAND_MEDIA_PLAY_PAUSE | device) as LPARAM) << 16;
            assert_eq!(media_key(WM_APPCOMMAND, 0, lparam), key);
        }
        assert_eq!(media_key(WM_KEYDOWN, 0x41, 1), None);
    }
}
