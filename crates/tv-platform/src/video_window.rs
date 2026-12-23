//! The place of the video inside the app's window: a child window in the
//! middle, always 16:9. mpv draws into it and fills it, so the picture and
//! the controls keep that shape on a wider screen too.
//!
//! It only shows while mpv has a window in it. Otherwise it would cover the
//! app's own screens.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GW_CHILD, GetClientRect, GetWindow, KillTimer, PostMessageW,
    RegisterClassW, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SetTimer, SetWindowPos,
    ShowWindow, WM_APP, WM_SETCURSOR, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS,
};
use windows_sys::w;

/// `wparam` is 1 when a video is about to play and 0 when it is over.
const WM_PLAYING: u32 = WM_APP + 1;
const TIMER: usize = 1;
/// How often to look whether mpv's window has come or gone, in milliseconds.
const LOOK_EVERY: u32 = 15;

/// Make it inside the window `parent` and return its `HWND`. Call this on the
/// thread that made `parent`. `None` when Windows refuses.
pub fn create(parent: isize) -> Option<isize> {
    let parent = parent as HWND;
    // SAFETY: both functions have the signatures Windows asks for and live as
    // long as the program. Every handle is checked by Windows.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(messages),
            hInstance: instance,
            hbrBackground: GetStockObject(BLACK_BRUSH),
            lpszClassName: w!("TvKliensVideo"),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            0,
            class.lpszClassName,
            null(),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            let error = std::io::Error::last_os_error();
            crate::log!("no window for videos: {error}");
            return None;
        }
        place(parent, window);
        SetWindowSubclass(parent, Some(parent_messages), 2, window as usize);
        Some(window as isize)
    }
}

/// Say that a video is about to play, or that it is over. Works from any
/// thread and does not wait.
pub fn set_playing(window: isize, playing: bool) {
    // SAFETY: a bad handle only makes the call fail.
    unsafe { PostMessageW(window as HWND, WM_PLAYING, usize::from(playing), 0) };
}

/// The largest centred 16:9 area: x, y, width, height.
fn fit(w: i32, h: i32) -> (i32, i32, i32, i32) {
    let width = w.min(h * 16 / 9);
    let height = h.min(w * 9 / 16);
    ((w - width) / 2, (h - height) / 2, width, height)
}

unsafe fn place(parent: HWND, window: HWND) {
    let mut area = RECT::default();
    // SAFETY: `area` outlives the call; bad handles only make the calls fail.
    unsafe {
        if GetClientRect(parent, &mut area) != 0 {
            let (x, y, w, h) = fit(area.right, area.bottom);
            SetWindowPos(
                window,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

unsafe extern "system" fn parent_messages(
    parent: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    window: usize,
) -> LRESULT {
    // SAFETY: passes on exactly what Windows gave us.
    unsafe {
        if message == WM_SIZE {
            place(parent, window as HWND);
        }
        DefSubclassProc(parent, message, wparam, lparam)
    }
}

unsafe extern "system" fn messages(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: only calls about our own window, on its own thread.
    unsafe {
        match message {
            WM_PLAYING if wparam != 0 => {
                SetTimer(window, TIMER, LOOK_EVERY, None);
            }
            WM_PLAYING => {
                KillTimer(window, TIMER);
                ShowWindow(window, SW_HIDE);
            }
            WM_TIMER => {
                let filled = !GetWindow(window, GW_CHILD).is_null();
                ShowWindow(window, if filled { SW_SHOWNA } else { SW_HIDE });
            }
            // mpv's window asks here until mpv hides the pointer itself.
            WM_SETCURSOR => return crate::pointer::none(),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn the_video_is_always_16_to_9() {
        assert_eq!(fit(1920, 1080), (0, 0, 1920, 1080));
        assert_eq!(fit(3840, 2160), (0, 0, 3840, 2160));
        // Ultrawide: black at the sides.
        assert_eq!(fit(3440, 1440), (440, 0, 2560, 1440));
        // 16:10: black above and below.
        assert_eq!(fit(1920, 1200), (0, 60, 1920, 1080));
    }
}
