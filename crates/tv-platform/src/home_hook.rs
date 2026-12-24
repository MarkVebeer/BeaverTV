//! The Home button while another program is in front.
//!
//! This is a low-level keyboard hook. Windows calls it for the windows of
//! other programs; for the app's own window there is [`crate::remote_keys`].

use std::cell::RefCell;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_BROWSER_HOME;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WM_QUIT,
};

struct Watch {
    pressed: Box<dyn FnMut()>,
    held: bool,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// Catches the button until it is dropped.
pub struct HomeHook {
    thread: u32,
    worker: Option<JoinHandle<()>>,
}

impl HomeHook {
    /// Call `pressed` once for every press. It must be quick: every key of
    /// the PC waits for it. The program in front never sees the button.
    pub fn new(pressed: impl FnMut() + Send + 'static) -> io::Result<Self> {
        let (send, started) = channel();
        let worker = std::thread::spawn(move || {
            WATCH.set(Some(Watch {
                pressed: Box::new(pressed),
                held: false,
            }));
            // SAFETY: the function has the signature Windows asks for and
            // lives as long as the program. This thread reads messages until
            // it removes the hook.
            unsafe {
                let mut message = MSG::default();
                // This makes the thread's queue, so that the message that ends
                // it cannot come too early and get lost.
                PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
                let hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), GetModuleHandleW(null()), 0);
                if hook.is_null() {
                    let _ = send.send(Err(io::Error::last_os_error()));
                    return;
                }
                let _ = send.send(Ok(GetCurrentThreadId()));
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {}
                UnhookWindowsHookEx(hook);
            }
        });
        let thread = started
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("the thread stopped")))?;
        Ok(Self {
            thread,
            worker: Some(worker),
        })
    }
}

impl Drop for HomeHook {
    fn drop(&mut self) {
        // SAFETY: only sends a message. The thread runs until it gets it.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

unsafe extern "system" fn key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with this code, `lparam` points to the key's data.
        let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if key.vkCode == u32::from(VK_BROWSER_HOME) {
            let up = key.flags & LLKHF_UP != 0;
            let ours = WATCH.with_borrow_mut(|w| {
                let Some(w) = w else { return false };
                let was_held = std::mem::replace(&mut w.held, !up);
                if !up && !was_held {
                    (w.pressed)();
                }
                // A release belongs to whoever got the press.
                !up || was_held
            });
            if ours {
                return 1;
            }
        }
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}
