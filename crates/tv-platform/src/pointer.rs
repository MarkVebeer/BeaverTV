//! No mouse pointer over the app's window. An air mouse moves it all the
//! time, and nothing here is pointed at.
//!
//! The window library sets an arrow on every move and hides it only after the
//! next frame, and not at all over a window inside ours. So this answers
//! Windows first. Clicks still arrive.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, IsChild, SetCursor, WM_SETCURSOR, WM_SETFOCUS, WM_WINDOWPOSCHANGED,
    WindowFromPoint,
};

/// Hide the pointer wherever it is over `window` or a window inside it. Other
/// windows keep theirs. Call this once, on the thread that made the window.
pub fn hide(window: isize) {
    // SAFETY: the function has the signature Windows asks for and lives as
    // long as the program. A bad window handle only makes the call fail.
    if unsafe { SetWindowSubclass(window as HWND, Some(messages), 3, 0) } == 0 {
        crate::log!("cannot hide the mouse pointer");
    }
}

/// The answer to `WM_SETCURSOR`: no pointer, and nobody else is to set one.
pub(crate) fn none() -> LRESULT {
    // SAFETY: without a pointer to show, this has no conditions.
    unsafe { SetCursor(null_mut()) };
    1
}

/// Whether the pointer is over the window or a window inside it.
fn is_over(window: HWND) -> bool {
    let mut at = POINT::default();
    // SAFETY: `at` outlives the call; bad handles only make the calls fail.
    unsafe {
        if GetCursorPos(&mut at) == 0 {
            return false;
        }
        let under = WindowFromPoint(at);
        under == window || IsChild(window, under) != 0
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
    // A window inside asks here too, before it sets a pointer of its own.
    if message == WM_SETCURSOR {
        return none();
    }
    // SAFETY: passes on exactly what Windows gave us.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    // The window came under a pointer that rests, or came to the front.
    if matches!(message, WM_WINDOWPOSCHANGED | WM_SETFOCUS) && is_over(window) {
        none();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GW_CHILD, GetCursor, GetWindow, HTCAPTION, HTCLIENT,
        IDC_ARROW, LoadCursorW, SendMessageW, WM_LBUTTONDOWN, WM_MOUSEMOVE, WS_CHILD, WS_POPUP,
    };
    use windows_sys::w;

    /// Hidden windows of a class that has an arrow of its own (`Static`).
    fn window(parent: HWND) -> HWND {
        let style = if parent.is_null() { WS_POPUP } else { WS_CHILD };
        // SAFETY: a system class and valid or null handles.
        let window = unsafe {
            let class = w!("Static");
            let none = null_mut();
            CreateWindowExW(
                0,
                class,
                null(),
                style,
                0,
                0,
                64,
                36,
                parent,
                none,
                none,
                null(),
            )
        };
        assert!(!window.is_null());
        window
    }

    /// Whether a pointer is left after the mouse moves over `window`.
    fn shows_pointer(window: HWND, hit: u32, message: u32) -> bool {
        // SAFETY: a window of this thread, and a pointer that Windows owns.
        unsafe {
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            assert!(!GetCursor().is_null());
            let lparam = (hit | message << 16) as LPARAM;
            SendMessageW(window, WM_SETCURSOR, window as WPARAM, lparam);
            !GetCursor().is_null()
        }
    }

    #[test]
    fn no_pointer_over_the_window_and_what_is_inside_it() {
        let (ours, other) = (window(null_mut()), window(null_mut()));
        hide(ours as isize);
        // The place for videos, and a window in it as mpv has.
        crate::video_window::create(ours as isize).unwrap();
        // SAFETY: a window of this thread.
        let place = unsafe { GetWindow(ours, GW_CHILD) };
        let player = window(place);
        for (hit, message) in [
            (HTCLIENT, WM_MOUSEMOVE),
            (HTCLIENT, WM_LBUTTONDOWN),
            (HTCAPTION, WM_MOUSEMOVE),
            (HTCLIENT, 0),
        ] {
            for window in [ours, place, player] {
                assert!(!shows_pointer(window, hit, message));
            }
        }
        assert!(shows_pointer(other, HTCLIENT, WM_MOUSEMOVE));
        // SAFETY: windows of this thread.
        unsafe {
            DestroyWindow(ours);
            DestroyWindow(other);
        }
    }
}
