//! Shows which code each button of a remote sends:
//! `cargo run -p tv-platform --example keys`
//!
//! For a new remote, or a button that BeaverTV does not know yet.

use std::process::ExitCode;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_BROWSER_BACK, VK_BROWSER_HOME, VK_DOWN, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn print_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            let key = &*(lparam as *const KBDLLHOOKSTRUCT);
            let note = match key.vkCode as u16 {
                VK_BROWSER_HOME => "  (browser_home)",
                VK_BROWSER_BACK => "  (browser_back)",
                VK_HOME => "  (home)",
                VK_ESCAPE => "  (esc)",
                VK_BACK => "  (backspace)",
                VK_RETURN => "  (enter)",
                VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN => "  (arrow)",
                _ => "",
            };
            println!(
                "code: 0x{:02X}  scan: 0x{:02X}{note}",
                key.vkCode, key.scanCode
            );
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

/// Some buttons of air mouse remotes come as clicks.
unsafe extern "system" fn print_click(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            match wparam as u32 {
                WM_LBUTTONDOWN => println!("mouse: left click"),
                WM_RBUTTONDOWN => println!("mouse: right click"),
                WM_MBUTTONDOWN => println!("mouse: middle click"),
                WM_XBUTTONDOWN => println!("mouse: side button"),
                _ => {}
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

fn main() -> ExitCode {
    println!("Press the buttons of the remote. Ctrl+C ends it.");
    println!(
        "It sees every key, in other windows too, so do not type a password now.\nNothing is saved.\n"
    );
    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(print_key), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            eprintln!(
                "Could not watch the keyboard: {}",
                std::io::Error::last_os_error()
            );
            return ExitCode::FAILURE;
        }
        let clicks = SetWindowsHookExW(WH_MOUSE_LL, Some(print_click), GetModuleHandleW(null()), 0);
        if clicks.is_null() {
            eprintln!("Clicks will not show.");
        }
        if !watch_hid() {
            eprintln!("HID buttons will not show.");
        }
        message_loop();
    }
    ExitCode::SUCCESS
}

/// Some buttons are no keys but HID reports: media buttons (page 0x0C) or the
/// power button (0x80). The hook does not see those.
fn watch_hid() -> bool {
    let class = wide("BeaverTvKeysHid");
    unsafe {
        let instance = GetModuleHandleW(null());
        let info = WNDCLASSW {
            lpfnWndProc: Some(print_hid),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&info);
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null(),
        );
        let devices = [(0x0C, 0x01), (0x01, 0x80)].map(|(page, usage)| RAWINPUTDEVICE {
            usUsagePage: page,
            usUsage: usage,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: window,
        });
        !window.is_null()
            && RegisterRawInputDevices(
                devices.as_ptr(),
                devices.len() as u32,
                size_of::<RAWINPUTDEVICE>() as u32,
            ) != 0
    }
}

unsafe extern "system" fn print_hid(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_INPUT {
            // u64, because RAWINPUT needs that alignment.
            let mut data = [0u64; 64];
            let mut size = size_of_val(&data) as u32;
            let header = size_of::<RAWINPUTHEADER>();
            let read = GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                data.as_mut_ptr().cast(),
                &mut size,
                header as u32,
            );
            if read != u32::MAX {
                let raw = &*data.as_ptr().cast::<RAWINPUT>();
                if raw.header.dwType == RIM_TYPEHID {
                    let hid = &raw.data.hid;
                    let start = (&raw const hid.bRawData).cast::<u8>();
                    let offset = start.offset_from(data.as_ptr().cast::<u8>()) as usize;
                    let length = (hid.dwSizeHid as usize).saturating_mul(hid.dwCount as usize);
                    let length = length.min((read as usize).saturating_sub(offset));
                    let bytes: Vec<String> = std::slice::from_raw_parts(start, length)
                        .iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect();
                    println!("HID report: {}", bytes.join(" "));
                }
            }
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

unsafe fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
