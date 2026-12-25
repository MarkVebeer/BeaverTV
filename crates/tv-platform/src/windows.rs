//! Windows of other programs, and bringing our own back to the front.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MB_ICONERROR,
    MB_SETFOREGROUND, MessageBoxW, PostMessageW, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindowAsync, WM_CLOSE,
    WM_DISPLAYCHANGE,
};

/// Left of every screen.
const AWAY: i32 = -20000;

/// A visible window of another program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    handle: isize,
    /// The name of its window class. It tells windows of one program apart.
    pub class: String,
}

impl Window {
    /// Ask the program to close it, as its close button does.
    pub fn close(&self) {
        // SAFETY: a window that is gone only makes the call fail.
        unsafe { PostMessageW(self.handle as HWND, WM_CLOSE, 0, 0) };
    }

    /// Move it off the screen. The program does not notice, as it would when
    /// hidden or minimized. False when it is there already.
    pub fn move_away(&self) -> bool {
        let window = self.handle as HWND;
        let mut place = RECT::default();
        // SAFETY: `place` outlives the call; a window that is gone only makes
        // the calls fail.
        unsafe {
            if GetWindowRect(window, &mut place) == 0 || place.left <= AWAY {
                return false;
            }
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
            SetWindowPos(window, null_mut(), AWAY, AWAY, 0, 0, flags);
        }
        true
    }
}

struct Search {
    process: u32,
    found: Vec<Window>,
}

/// The visible windows of a process.
pub fn of_process(process: u32) -> Vec<Window> {
    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> i32 {
        // SAFETY: `search` is the one below, which outlives the search.
        let search = unsafe { &mut *(search as *mut Search) };
        let mut process = 0;
        let mut class = [0u16; 128];
        // SAFETY: both buffers outlive the calls, with the right length.
        let len = unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process != search.process || IsWindowVisible(window) == 0 {
                return 1;
            }
            GetClassNameW(window, class.as_mut_ptr(), class.len() as i32)
        };
        search.found.push(Window {
            handle: window as isize,
            class: String::from_utf16_lossy(&class[..len.max(0) as usize]),
        });
        1
    }
    let mut search = Search {
        process,
        found: Vec::new(),
    };
    // SAFETY: Windows only calls `visit` before this returns.
    unsafe { EnumWindows(Some(visit), &raw mut search as LPARAM) };
    search.found
}

/// Let a program that we started come to the front.
pub fn allow_front(process: u32) {
    // SAFETY: a process that is gone only makes the call fail.
    unsafe { AllowSetForegroundWindow(process) };
}

/// Bring our window (its `HWND`) to the front. False when Windows refused.
pub fn bring_to_front(window: isize) -> bool {
    let window = window as HWND;
    // SAFETY: bad handles only make these calls fail, and every attached
    // thread is detached again.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE);
        }
        let is_front = || is_front(window as isize);
        if is_front() || (SetForegroundWindow(window) != 0 && is_front()) {
            return true;
        }
        // Windows only lets the program with the last input do this. Joined
        // to the thread of the window in front, we count as that program.
        let own = GetCurrentThreadId();
        let front = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        if front != 0 && front != own && AttachThreadInput(own, front, 1) != 0 {
            BringWindowToTop(window);
            SetForegroundWindow(window);
            AttachThreadInput(own, front, 0);
        }
        is_front()
    }
}

/// Whether `window` is the one that gets the keys.
pub fn is_front(window: isize) -> bool {
    // SAFETY: no pointers involved.
    unsafe { GetForegroundWindow() == window as HWND }
}

/// The process of the window in front.
pub fn front_process() -> u32 {
    let mut process = 0;
    // SAFETY: `process` outlives the call.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process
}

/// Keep our window (its `HWND`) as large as its screen when that gets another
/// resolution, for example after the TV was off. The window library only looks
/// when the window moves. Call this once, on the thread that made the window.
pub fn fill_screen(window: isize) {
    unsafe extern "system" fn messages(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
        if message == WM_DISPLAYCHANGE
            && let Some(area) = screen_of(window)
        {
            let (w, h) = (area.right - area.left, area.bottom - area.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: our own window, on its own thread.
            unsafe { SetWindowPos(window, null_mut(), area.left, area.top, w, h, flags) };
        }
        result
    }
    // SAFETY: the function has the signature Windows asks for and lives as
    // long as the program. A bad window handle only makes the call fail.
    if unsafe { SetWindowSubclass(window as HWND, Some(messages), 4, 0) } == 0 {
        crate::log!("cannot follow the size of the screen");
    }
}

/// Width and height of the screen that our window is on, in pixels.
pub fn screen_size(window: isize) -> Option<(u32, u32)> {
    let area = screen_of(window as HWND)?;
    let size = |from: i32, to: i32| u32::try_from(to - from).ok();
    Some((size(area.left, area.right)?, size(area.top, area.bottom)?))
}

/// The place of the screen that a window is on.
fn screen_of(window: HWND) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` says how big it is and outlives the call.
    let ok = unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info)
    };
    (ok != 0).then_some(info.rcMonitor)
}

/// Say why the app cannot start, when it has no window of its own to say it
/// in. Returns after the user closes the message.
pub fn show_error(title: &str, text: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both texts end with a zero and live until it returns.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, WS_POPUP,
    };
    use windows_sys::w;

    #[test]
    fn the_window_fills_a_screen_that_has_changed() {
        let none = null_mut();
        // SAFETY: a system class and null handles; the window is this
        // thread's own.
        unsafe {
            let class = w!("Static");
            let window = CreateWindowExW(
                0,
                class,
                null(),
                WS_POPUP,
                0,
                0,
                64,
                36,
                none,
                none,
                none,
                null(),
            );
            assert!(!window.is_null());
            fill_screen(window as isize);
            SendMessageW(window, WM_DISPLAYCHANGE, 32, 0);
            let mut place = RECT::default();
            GetWindowRect(window, &mut place);
            let size = (place.right as u32, place.bottom as u32);
            assert_eq!(Some(size), screen_size(window as isize));
            DestroyWindow(window);
        }
    }
}
