//! How often the screen draws, and changing that for a video.
//!
//! Windows has whole numbers for the rates: 23 is 24/1.001, 59 is 60/1.001.

use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CDS_FULLSCREEN, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, DM_BITSPERPEL, DM_DISPLAYFREQUENCY,
    DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplaySettingsW,
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
};
use windows_sys::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;

/// `DM_INTERLACED`: half of the lines at a time.
const INTERLACED: u32 = 2;

/// `\\.\DISPLAY1` and the like, with a zero at the end.
type Name = [u16; 32];

/// A screen.
///
/// On a PC with two screens, Windows may swap their names when one of them
/// changes its rate. So the screen is known by its monitor, and its name is
/// looked up every time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The path of the monitor. `None`: Windows has none for it.
    monitor: Option<[u16; 128]>,
    /// The name when it was found.
    name: Name,
}

impl Screen {
    /// The screen that a window (its `HWND`) is on.
    pub fn of(window: isize) -> Option<Self> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `info` says how big it is and outlives the call.
        let ok = unsafe {
            let monitor = MonitorFromWindow(window as HWND, MONITOR_DEFAULTTOPRIMARY);
            GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>())
        };
        let name = info.szDevice;
        (ok != 0).then(|| Self {
            monitor: monitors(&name).next(),
            name,
        })
    }

    /// The name now. `None`: the screen is not there, for example turned off.
    fn name(&self) -> Option<Name> {
        let Some(monitor) = self.monitor else {
            return Some(self.name);
        };
        (0..)
            .map_while(|number| device(null(), number, 0))
            .filter(|d| d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0)
            .map(|d| d.DeviceName)
            .find(|name| monitors(name).any(|m| m == monitor))
    }

    fn mode(&self) -> Option<DEVMODEW> {
        mode(&self.name()?, ENUM_CURRENT_SETTINGS)
    }

    /// The rate now.
    pub fn rate(&self) -> Option<u32> {
        self.mode().map(|m| m.dmDisplayFrequency)
    }

    /// Every rate that the screen has in the resolution of now.
    pub fn rates(&self) -> Vec<u32> {
        let Some(name) = self.name() else {
            return Vec::new();
        };
        let Some(now) = mode(&name, ENUM_CURRENT_SETTINGS) else {
            return Vec::new();
        };
        let picture = |m: &DEVMODEW| (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel);
        let mut rates: Vec<u32> = (0..)
            .map_while(|number| mode(&name, number))
            // SAFETY: for a screen, Windows fills in this side of the union.
            .filter(|m| unsafe { m.Anonymous2.dmDisplayFlags } & INTERLACED == 0)
            .filter(|m| picture(m) == picture(&now))
            .map(|m| m.dmDisplayFrequency)
            .collect();
        rates.sort_unstable();
        rates.dedup();
        rates
    }

    /// Change the rate for now. Windows does not save it, and takes it back
    /// when this program ends. The screen can be black for a moment.
    pub fn set_rate(&self, rate: u32) -> bool {
        let Some(mut mode) = self.mode() else {
            return false;
        };
        mode.dmDisplayFrequency = rate;
        mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
        self.change(&mode, CDS_FULLSCREEN)
    }

    /// Back to what is saved in Windows.
    pub fn restore(&self) -> bool {
        self.change(null(), 0)
    }

    fn change(&self, mode: *const DEVMODEW, flags: u32) -> bool {
        let Some(name) = self.name() else {
            crate::log!("the screen is not there, so its rate stays");
            return false;
        };
        // SAFETY: the name ends with a zero, `mode` is null or a whole mode,
        // and the other two are not used.
        let answer = unsafe {
            ChangeDisplaySettingsExW(name.as_ptr(), mode, std::ptr::null_mut(), flags, null())
        };
        if answer != DISP_CHANGE_SUCCESSFUL {
            crate::log!("the screen did not change its rate ({answer})");
        }
        answer == DISP_CHANGE_SUCCESSFUL
    }
}

/// One of the modes of the screen with this name.
fn mode(name: &Name, number: u32) -> Option<DEVMODEW> {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: the name ends with a zero, and `mode` says how big it is.
    let ok = unsafe { EnumDisplaySettingsW(name.as_ptr(), number, &mut mode) };
    (ok != 0).then_some(mode)
}

/// The monitors that show the screen with this name.
fn monitors(name: &Name) -> impl Iterator<Item = [u16; 128]> {
    (0..)
        .map_while(|number| device(name.as_ptr(), number, EDD_GET_DEVICE_INTERFACE_NAME))
        .map(|d| d.DeviceID)
        .filter(|path| path[0] != 0)
}

/// `of`: null for the screens, or the name of a screen for its monitors.
fn device(of: *const u16, number: u32, flags: u32) -> Option<DISPLAY_DEVICEW> {
    let mut device = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `of` is null or ends with a zero, and `device` says how big it is.
    let ok = unsafe { EnumDisplayDevicesW(of, number, &mut device, flags) };
    (ok != 0).then_some(device)
}

/// The real number behind a rate of Windows, as mpv reads it.
pub fn exact(rate: u32) -> f64 {
    let whole = f64::from(rate);
    match rate {
        23 | 29 | 47 | 59 | 71 | 89 | 95 | 119 | 143 | 164 | 239 | 359 | 479 => {
            (whole + 1.0) / 1.001
        }
        _ => whole,
    }
}

/// How far the rate is from drawing every picture equally often. `None` when
/// it is too far: more than between 23.976 and 24.
fn misfit(rate: u32, fps: f64) -> Option<f64> {
    let times = exact(rate) / fps;
    let off = (times / times.round().max(1.0) - 1.0).abs();
    (off < 0.0015).then_some(off)
}

/// The rate for a video with so many pictures a second. `None`: none of them
/// is better than `usual`.
pub fn pick(fps: f64, usual: u32, rates: &[u32]) -> Option<u32> {
    if !(10.0..=240.0).contains(&fps) || misfit(usual, fps).is_some() {
        return None;
    }
    rates
        .iter()
        .filter_map(|r| Some(((misfit(*r, fps)? * 2000.0).round() as u32, *r)))
        // The nearest one. Of those that are as near, the fastest, because
        // the menus move better on it.
        .min_by_key(|(off, rate)| (*off, std::cmp::Reverse(*rate)))
        .map(|(_, rate)| rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_rate_that_draws_every_picture_equally_often() {
        const TV: [u32; 7] = [23, 24, 25, 29, 50, 59, 60];
        let film = 24.0 / 1.001;
        assert_eq!(pick(film, 60, &TV), Some(23));
        assert_eq!(pick(24.0, 60, &TV), Some(24));
        assert_eq!(pick(25.0, 60, &TV), Some(50));
        assert_eq!(pick(50.0, 60, &TV), Some(50));
        assert_eq!(pick(60.0, 50, &TV), Some(60));
        assert_eq!(pick(film, 60, &[24, 60]), Some(24));
        assert_eq!(pick(film, 60, &[23, 60, 119, 120]), Some(119));
    }

    #[test]
    fn leaves_the_screen_alone_when_it_fits_or_nothing_does() {
        let film = 24.0 / 1.001;
        for (fps, usual) in [
            (30.0, 60),
            (30.0 / 1.001, 60),
            (film, 120),
            (film, 144),
            (60.0, 60),
        ] {
            assert_eq!(
                pick(fps, usual, &[23, 24, 50, 60]),
                None,
                "{fps} on {usual}"
            );
        }
        assert_eq!(pick(film, 60, &[50, 60]), None);
        // More pictures than the screen can draw.
        assert_eq!(pick(60.0, 50, &[30, 50]), None);
        for strange in [0.0, 1.0, 1000.0, f64::NAN] {
            assert_eq!(pick(strange, 60, &[23, 24, 60]), None);
        }
    }

    #[test]
    fn the_rate_of_now_is_one_of_the_rates() {
        // A PC without a screen has none.
        if let Some(screen) = Screen::of(0)
            && let Some(rate) = screen.rate()
        {
            assert!(screen.rates().contains(&rate), "{rate}");
        }
    }

    /// Changes the screen twice. The second time in a program that ends
    /// without cleaning up, as after a crash.
    #[test]
    #[ignore = "changes the refresh rate of the screen for a moment"]
    fn the_rate_changes_and_always_comes_back() {
        const CRASH: &str = "BEAVERTV_TEST_CRASH";
        let wait = || std::thread::sleep(std::time::Duration::from_secs(3));
        let screen = Screen::of(0).expect("no screen");
        let show = |when| {
            let name = screen.name().map(|n| String::from_utf16_lossy(&n));
            let name = name.as_deref().map(|n| n.trim_end_matches('\0'));
            println!("{when}: {name:?} at {:?} Hz", screen.rate());
        };
        show("before");
        let usual = screen.rate().expect("no rate");
        let rates = screen.rates();
        println!("{usual} Hz of {rates:?}");
        let Some(other) = rates.into_iter().rev().find(|r| *r != usual) else {
            println!("the screen has no other rate");
            return;
        };
        if std::env::var_os(CRASH).is_some() {
            let done = screen.set_rate(other);
            wait();
            let done = done && screen.rate() == Some(other);
            std::process::exit(if done { 7 } else { 1 });
        }
        let changed = screen.set_rate(other);
        wait();
        show("changed");
        let during = screen.rate();
        let restored = screen.restore();
        wait();
        show("restored");
        assert!(changed && restored);
        assert_eq!(during, Some(other));
        assert_eq!(screen.rate(), Some(usual));

        let crash = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "the_rate_changes_and_always_comes_back"])
            .env(CRASH, "1")
            .status()
            .unwrap();
        wait();
        show("after a crash");
        let after = screen.rate();
        screen.restore();
        assert_eq!(crash.code(), Some(7));
        assert_eq!(after, Some(usual));
    }
}
