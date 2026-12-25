//! Whether other devices at home reach this program through Windows Firewall,
//! and the one question of Windows that lets them.

use std::io;
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, HWND};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

const RULES: &str =
    r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";

/// What the rules of Windows Firewall say about a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    Open,
    /// There is a rule against it. Windows makes one when somebody closes its
    /// question without a yes.
    Shut,
    /// There is no rule. Windows asks when the program starts to listen.
    Unknown,
}

/// Whether `program` may be reached at the TCP port `port`.
pub fn look(program: &Path, port: u16) -> Door {
    let program = program.display().to_string();
    let rules = rules();
    door(rules.iter().map(String::as_str), &program, port)
}

/// Every rule is one line, such as
/// `v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=8765|App=C:\a.exe|Name=x|`.
fn door<'a>(rules: impl Iterator<Item = &'a str>, program: &str, port: u16) -> Door {
    let mut door = Door::Unknown;
    for rule in rules {
        let has = |name: &str, wanted: &str| {
            let mut values = rule.split('|').filter_map(|part| {
                let (key, value) = part.split_once('=')?;
                (key == name).then_some(value)
            });
            values.any(|value| value.eq_ignore_ascii_case(wanted))
        };
        let any = |name: &str| {
            !rule
                .split('|')
                .any(|p| p.split_once('=').is_some_and(|p| p.0 == name))
        };
        if !has("App", program)
            || !has("Active", "TRUE")
            || !has("Dir", "In")
            || !(has("Protocol", "6") || any("Protocol"))
            || !(has("LPort", &port.to_string()) || any("LPort"))
        {
            continue;
        }
        if has("Action", "Block") {
            // One rule against it is stronger than all the others.
            return Door::Shut;
        }
        door = Door::Open;
    }
    door
}

fn rules() -> Vec<String> {
    let path: Vec<u16> = RULES.encode_utf16().chain([0]).collect();
    let mut key: HKEY = null_mut();
    // SAFETY: the path ends with a zero, and `key` is ours to write.
    let error = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) };
    if error != 0 {
        return Vec::new();
    }
    let mut rules = Vec::new();
    let (mut name, mut data) = (vec![0u16; 16 * 1024], vec![0u16; 32 * 1024]);
    for index in 0.. {
        let (mut name_length, mut bytes, mut kind) = (name.len() as u32, 2 * data.len() as u32, 0);
        // SAFETY: both buffers come with their sizes, and the key is open.
        let error = unsafe {
            RegEnumValueW(
                key,
                index,
                name.as_mut_ptr(),
                &mut name_length,
                null_mut(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match error {
            0 if kind == REG_SZ => {
                let text = &data[..bytes as usize / 2];
                let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
                rules.push(String::from_utf16_lossy(&text[..end]));
            }
            0 => {}
            // The last one was the last one, or something is wrong for good.
            _ => break,
        }
    }
    // SAFETY: opened above.
    unsafe { RegCloseKey(key) };
    rules
}

/// Let devices of the home network reach `program` at the TCP port `port`.
/// Windows asks the user once, over `window`. Waits for the answer: false when
/// it was no.
pub fn open(window: isize, name: &str, program: &Path, port: u16) -> io::Result<bool> {
    let command = command(name, &program.display().to_string(), port)?;
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let shell = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    let (verb, shell, command) = (wide("runas"), wide(&shell), wide(&command));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: window as HWND,
        lpVerb: verb.as_ptr(),
        lpFile: shell.as_ptr(),
        lpParameters: command.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: the texts end with a zero and outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        // SAFETY: asks for the error of the call before.
        return match unsafe { GetLastError() } {
            ERROR_CANCELLED => Ok(false),
            e => Err(io::Error::from_raw_os_error(e as i32)),
        };
    }
    let mut code = 1;
    // SAFETY: the flag above makes the process ours to wait for and to close.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
    }
    if code != 0 {
        return Err(io::Error::other(format!("netsh ended with {code}")));
    }
    Ok(true)
}

/// Take away what was said about the program before, also the rules against it,
/// and add the one it needs.
fn command(name: &str, program: &str, port: u16) -> io::Result<String> {
    // `cmd` would read these as something else, even between quotes.
    if [name, program].iter().any(|t| t.contains(['"', '%', '\n'])) {
        return Err(io::Error::other("the program's folder has a strange name"));
    }
    let netsh = "netsh advfirewall firewall";
    Ok(format!(
        "/d /s /c \"{netsh} delete rule name=all dir=in program=\"{program}\" & \
         {netsh} add rule name=\"{name}\" dir=in action=allow program=\"{program}\" \
         protocol=TCP localport={port} remoteip=localsubnet\""
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TV: &str = r"C:\Program Files\BeaverTV\BeaverTV.exe";

    fn rule(action: &str, rest: &str) -> String {
        format!("v2.33|Action={action}|Active=TRUE|Dir=In|{rest}App={TV}|Name=BeaverTV|")
    }

    #[test]
    fn a_rule_against_the_program_wins() {
        let look =
            |rules: &[String]| door(rules.iter().map(String::as_str), &TV.to_uppercase(), 8765);
        assert_eq!(look(&[]), Door::Unknown);
        let ours = rule("Allow", "Protocol=6|LPort=8765|RA4=LocalSubnet|");
        assert_eq!(look(std::slice::from_ref(&ours)), Door::Open);
        assert_eq!(look(&[rule("Allow", "")]), Door::Open);
        for other in [
            rule("Allow", "Protocol=17|"),
            rule("Allow", "Protocol=6|LPort=80|"),
            ours.replace("Active=TRUE", "Active=FALSE"),
            ours.replace("Dir=In", "Dir=Out"),
            ours.replace("BeaverTV.exe", "other.exe"),
        ] {
            assert_eq!(look(&[other]), Door::Unknown);
        }
        let shut = rule("Block", "Protocol=6|Profile=Public|");
        assert_eq!(look(&[ours, shut]), Door::Shut);
    }

    #[test]
    fn the_rule_is_for_this_program_port_and_network_only() {
        let text = command("BeaverTV", TV, 8765).unwrap();
        assert!(text.contains(&format!(
            "program=\"{TV}\" protocol=TCP localport=8765 remoteip=localsubnet"
        )));
        assert!(command("BeaverTV", r"C:\100% TV\a.exe", 1).is_err());
        // Reads the real rules. Every Windows has some.
        assert_eq!(look(Path::new(r"C:\no\such.exe"), 1), Door::Unknown);
    }
}
