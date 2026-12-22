//! The Home button of remotes.
//!
//! Many remotes send "Browser Home". The window library does not report that
//! key, and Windows would open the web browser for it. A low-level keyboard
//! hook sees it first and keeps it from Windows while the app wants it.
//! Remotes that send no key but an app command come in through
//! [`crate::media_keys`], which reads the window's messages.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_BROWSER_HOME;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, SetWindowsHookExW,
    WH_KEYBOARD_LL,
};

type Callback = Box<dyn Fn(bool) + Send + Sync>;

// Windows passes no data of ours to the hook, so these are global.
static CALLBACK: OnceLock<Callback> = OnceLock::new();
static WANTED: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);

/// Call `callback` with `true` when the button goes down and with `false`
/// when it comes up. It must return at once: Windows skips a slow hook. Only
/// the first call has an effect.
pub fn watch(callback: impl Fn(bool) + Send + Sync + 'static) {
    if CALLBACK.set(Box::new(callback)).is_ok() {
        std::thread::spawn(run);
    }
}

/// Whether the button belongs to the app now. Otherwise Windows gets it.
pub fn set_wanted(wanted: bool) {
    WANTED.store(wanted, Ordering::Relaxed);
}

/// The button came as an app command, which has no release. Some remotes send
/// only that.
pub(crate) fn app_command() {
    if let Some(callback) = CALLBACK.get() {
        callback(true);
        callback(false);
    }
}

fn run() {
    // SAFETY: the hook function has the signature Windows asks for and lives
    // as long as the program. This thread then only waits for messages, which
    // is how Windows calls the hook.
    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            let error = std::io::Error::last_os_error();
            eprintln!("tv-kliens: cannot watch the Home button: {error}");
            return;
        }
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {}
    }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with this code, lparam points to the key's data.
        let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if key.vkCode == u32::from(VK_BROWSER_HOME) && take(key.flags & LLKHF_UP == 0) {
            return 1;
        }
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// Handle one event of the button. Returns false when Windows should get it.
fn take(down: bool) -> bool {
    if down && !HELD.load(Ordering::Relaxed) && !WANTED.load(Ordering::Relaxed) {
        return false;
    }
    let was_held = HELD.swap(down, Ordering::Relaxed);
    // An up whose down went to Windows goes there too.
    if !down && !was_held {
        return false;
    }
    if down != was_held
        && let Some(callback) = CALLBACK.get()
    {
        callback(down);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn a_press_goes_to_the_app_or_to_windows_as_a_whole() {
        static SEEN: Mutex<Vec<bool>> = Mutex::new(Vec::new());
        let _ = CALLBACK.set(Box::new(|down| SEEN.lock().unwrap().push(down)));

        // Not wanted: Windows gets both halves.
        assert_eq!([take(true), take(false)], [false, false]);
        assert!(SEEN.lock().unwrap().is_empty());

        // Wanted: one press, however often the remote repeats it, and the
        // release still counts after the app lost interest.
        set_wanted(true);
        assert_eq!([take(true), take(true)], [true, true]);
        set_wanted(false);
        assert!(take(false));
        assert_eq!(*SEEN.lock().unwrap(), [true, false]);
    }
}
