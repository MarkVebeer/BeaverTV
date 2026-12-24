//! Sleep and shutdown, as in the Start menu.

use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Power::{
    ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES,
    SetSuspendState, SetThreadExecutionState,
};
use windows_sys::Win32::System::Shutdown::{
    EWX_HYBRID_SHUTDOWN, EWX_POWEROFF, EWX_SHUTDOWN, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND,
};

/// Somebody uses the app: the time until the screen goes off starts again.
/// Windows does not count a controller by itself.
pub fn in_use() {
    // SAFETY: only flags go in.
    unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) };
}

/// Put the PC to sleep. On most PCs this returns only when it wakes up, so
/// run it on a job thread.
pub fn sleep() -> io::Result<()> {
    allow()?;
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: `can` is ours to write.
    if unsafe { GetPwrCapabilities(&mut can) } && can.AoAc {
        // With Modern Standby the PC sleeps when its screen goes off.
        const OFF: isize = 2;
        // SAFETY: the message carries no pointers.
        return done(unsafe {
            PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER as usize, OFF)
        });
    }
    // SAFETY: three plain values: sleep instead of hibernation, no force (it
    // has no effect any more), and the PC may still wake up by itself.
    done(unsafe { SetSuspendState(false, false, false) }.into())
}

/// Shut the PC down. Windows closes the programs and asks about one that
/// still has something to save.
pub fn shut_down() -> io::Result<()> {
    allow()?;
    let how = EWX_SHUTDOWN | EWX_POWEROFF | EWX_HYBRID_SHUTDOWN;
    // SAFETY: plain values.
    done(unsafe { ExitWindowsEx(how, SHTDN_REASON_FLAG_PLANNED) })
}

/// Windows lets a program do this only after it has asked.
fn allow() -> io::Result<()> {
    let mut token: HANDLE = null_mut();
    // SAFETY: `token` is ours to write, and is closed below.
    done(unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    })?;
    let mut luid = LUID::default();
    // SAFETY: the name ends with a zero, and `luid` is ours to write.
    let mut result = done(unsafe { LookupPrivilegeValueW(null(), SE_SHUTDOWN_NAME, &mut luid) });
    if result.is_ok() {
        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        // SAFETY: `wanted` has the one entry that it counts, and the state
        // from before is not asked for.
        let error = unsafe {
            AdjustTokenPrivileges(token, 0, &wanted, 0, null_mut(), null_mut());
            // It also reports success when it granted nothing.
            GetLastError()
        };
        if error != 0 {
            result = Err(io::Error::from_raw_os_error(error as i32));
        }
    }
    // SAFETY: `token` was opened above.
    unsafe { CloseHandle(token) };
    result
}

fn done(ok: i32) -> io::Result<()> {
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // The rest would put this PC to sleep.
    #[test]
    fn windows_allows_it() {
        super::allow().unwrap();
    }
}
