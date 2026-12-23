//! One running app per Windows session. A second start only tells the first
//! one to come to the front.

use std::ptr::null;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// The app is the running one for as long as this lives.
///
/// It is a named event of Windows: its name is taken while the app runs, and
/// a second start sets it. Zero when Windows did not give one.
pub struct Single(isize);

/// Take the name. `None`: the app runs already, and has been called.
pub fn claim(name: &str) -> Option<Arc<Single>> {
    let name: Vec<u16> = format!("Local\\{name}").encode_utf16().chain([0]).collect();
    // SAFETY: the name ends with a zero and outlives the call.
    let (event, error) = unsafe {
        let event = CreateEventW(null(), 0, 0, name.as_ptr());
        (event, GetLastError())
    };
    // Without an event it is better to run twice than not at all.
    let single = Arc::new(Single(event as isize));
    if event.is_null() || error != ERROR_ALREADY_EXISTS {
        return Some(single);
    }
    // SAFETY: the event is open. We have the user's last input, so only we
    // can let the other one come to the front.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event);
    }
    None
}

impl Single {
    /// Call `called` on its own thread whenever the app is started again.
    pub fn watch(self: Arc<Self>, called: impl Fn() + Send + 'static) {
        if self.0 == 0 {
            return;
        }
        std::thread::spawn(move || {
            // SAFETY: this thread keeps the event open.
            while unsafe { WaitForSingleObject(self.0 as HANDLE, INFINITE) } == WAIT_OBJECT_0 {
                called();
            }
        });
    }
}

impl Drop for Single {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: ours, and nobody uses it any more.
            unsafe { CloseHandle(self.0 as HANDLE) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_second_start_calls_the_first_one() {
        let name = format!("tv-single-{}", std::process::id());
        // Given back, so it can be taken again.
        drop(claim(&name).unwrap());
        let first = claim(&name).unwrap();
        let (send, calls) = channel();
        first.watch(move || send.send(()).unwrap());
        for _ in 0..2 {
            assert!(claim(&name).is_none());
            calls.recv_timeout(Duration::from_secs(5)).unwrap();
        }
    }
}
