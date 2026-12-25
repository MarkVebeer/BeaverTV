//! The volume of Windows: of the speakers that it uses now.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::Result;

/// How loud it is, as the volume control of Windows shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// 0 to 100.
    pub percent: u8,
    pub muted: bool,
}

/// `None` when the PC has no speakers.
pub fn get() -> Option<Volume> {
    with(|speakers| {
        // SAFETY: plain calls on an object that lives until after them.
        let (level, muted) = unsafe {
            (
                speakers.GetMasterVolumeLevelScalar()?,
                speakers.GetMute()?.as_bool(),
            )
        };
        Ok(Volume {
            percent: (level.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted,
        })
    })
}

/// Set it to 0 to 100. That also ends the silence, as it does in Windows.
pub fn set(percent: u8) {
    with(|speakers| {
        let level = f32::from(percent.min(100)) / 100.0;
        // SAFETY: as in `get`. Null: nobody has to know who changed it.
        unsafe {
            speakers.SetMasterVolumeLevelScalar(level, std::ptr::null())?;
            speakers.SetMute(false, std::ptr::null())
        }
    });
}

pub fn mute(on: bool) {
    // SAFETY: as in `set`.
    with(|speakers| unsafe { speakers.SetMute(on, std::ptr::null()) });
}

/// The speakers can change at any time, so they are looked up every time.
fn with<T>(work: impl FnOnce(&IAudioEndpointVolume) -> Result<T>) -> Option<T> {
    // SAFETY: every successful start of COM on this thread has its end below,
    // after the objects are gone.
    let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let result = (|| {
        // SAFETY: COM runs on this thread, in one mode or the other.
        let speakers: IAudioEndpointVolume = unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            devices
                .GetDefaultAudioEndpoint(eRender, eConsole)?
                .Activate(CLSCTX_ALL, None)?
        };
        work(&speakers)
    })();
    if started {
        // SAFETY: see above.
        unsafe { CoUninitialize() };
    }
    result.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PC without speakers has none, and nothing breaks.
    #[test]
    fn the_volume_is_a_percentage() {
        if let Some(volume) = get() {
            assert!(volume.percent <= 100);
        }
    }

    /// Changes the volume for a moment: `cargo test -p tv-platform loud -- --ignored`
    #[test]
    #[ignore = "changes the volume of the PC"]
    fn sets_how_loud_it_is() {
        let before = get().expect("no speakers");
        set(before.percent.saturating_sub(4));
        let after = get().unwrap();
        set(before.percent);
        mute(before.muted);
        assert_eq!(after.percent, before.percent.saturating_sub(4));
        assert_eq!(get(), Some(before));
    }
}
