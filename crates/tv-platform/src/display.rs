//! How often the screen draws, and changing that for a video.
//!
//! Windows has whole numbers for the rates: 23 is 24/1.001, 59 is 60/1.001.

use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CDS_FULLSCREEN, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
};

/// `DM_INTERLACED`: half of the lines at a time.
const INTERLACED: u32 = 2;

/// A screen, by the name that Windows has for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen([u16; 32]);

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
        (ok != 0).then_some(Self(info.szDevice))
    }

    fn mode(&self, number: u32) -> Option<DEVMODEW> {
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: the name ends with a zero, and `mode` says how big it is.
        let ok = unsafe { EnumDisplaySettingsW(self.0.as_ptr(), number, &mut mode) };
        (ok != 0).then_some(mode)
    }

    /// The rate now.
    pub fn rate(&self) -> Option<u32> {
        self.mode(ENUM_CURRENT_SETTINGS)
            .map(|m| m.dmDisplayFrequency)
    }

    /// Every rate that the screen has in the resolution of now.
    pub fn rates(&self) -> Vec<u32> {
        let Some(now) = self.mode(ENUM_CURRENT_SETTINGS) else {
            return Vec::new();
        };
        let picture = |m: &DEVMODEW| (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel);
        let mut rates: Vec<u32> = (0..)
            .map_while(|number| self.mode(number))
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
        let Some(mut mode) = self.mode(ENUM_CURRENT_SETTINGS) else {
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
        // SAFETY: the name ends with a zero, `mode` is null or a whole mode,
        // and the other two are not used.
        let answer = unsafe {
            ChangeDisplaySettingsExW(self.0.as_ptr(), mode, std::ptr::null_mut(), flags, null())
        };
        if answer != DISP_CHANGE_SUCCESSFUL {
            crate::log!("the screen did not change its rate ({answer})");
        }
        answer == DISP_CHANGE_SUCCESSFUL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_of_now_is_one_of_the_rates() {
        // A PC without a screen has none.
        if let Some(screen) = Screen::of(0)
            && let Some(rate) = screen.rate()
        {
            assert!(screen.rates().contains(&rate), "{rate}");
        }
    }
}
