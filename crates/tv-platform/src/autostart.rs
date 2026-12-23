//! Starting with Windows. The installer can turn it on as well, with the same
//! value (`installer/beavertv.nsi`).

use crate::{dirs, registry};
use std::io;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Windows keeps what is turned off in Settings or in Task Manager.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub fn is_on() -> bool {
    is_on_in(RUN, APPROVED)
}

pub fn set(on: bool) -> io::Result<()> {
    set_in(RUN, APPROVED, on)
}

fn is_on_in(run: &str, approved: &str) -> bool {
    // An odd first byte means that the user turned it off in Windows.
    let off = registry::binary(approved, dirs::APP)
        .is_some_and(|b| b.first().is_some_and(|b| b % 2 == 1));
    !off && registry::text(run, dirs::APP).is_some_and(|t| !t.is_empty())
}

fn set_in(run: &str, approved: &str, on: bool) -> io::Result<()> {
    if on {
        let exe = std::env::current_exe()?;
        registry::set_text(run, dirs::APP, &format!("\"{}\"", exe.display()))?;
    } else {
        registry::remove(run, dirs::APP)?;
    }
    registry::remove(approved, dirs::APP)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_BINARY, RegDeleteTreeW, RegSetKeyValueW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// What Windows writes when the user turns a program off.
    fn turn_off(key: &str) {
        let mark = [3u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        let (key, name) = (wide(key), wide(dirs::APP));
        // SAFETY: the names end with a zero, and the length is that of `mark`.
        let error = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_BINARY,
                mark.as_ptr().cast(),
                mark.len() as u32,
            )
        };
        assert_eq!(error, 0);
    }

    #[test]
    fn follows_the_switch_and_what_windows_says() {
        let root = format!(r"Software\beavertv-test-{}", std::process::id());
        let (run, approved) = (format!(r"{root}\Run"), format!(r"{root}\Approved"));
        let on = || is_on_in(&run, &approved);
        assert!(!on());
        set_in(&run, &approved, false).unwrap();
        set_in(&run, &approved, true).unwrap();
        assert!(on());
        let value = registry::text(&run, dirs::APP).unwrap();
        assert!(
            value.starts_with('"') && value.ends_with(".exe\""),
            "{value}"
        );
        turn_off(&approved);
        assert!(!on());
        set_in(&run, &approved, true).unwrap();
        assert!(on());
        set_in(&run, &approved, false).unwrap();
        assert!(!on());
        assert_eq!(registry::text(&run, dirs::APP), None);
        // SAFETY: the name ends with a zero; the key is this test's own.
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, wide(&root).as_ptr());
        }
    }
}
