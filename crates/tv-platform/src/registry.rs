//! The current user's part of the registry.

use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_QWORD,
    RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A text value, `None` when it is missing or not a text. `key` is the path
/// below `HKEY_CURRENT_USER`.
pub fn text(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut bytes = 0u32;
    let read = |data: *mut u16, bytes: &mut u32| {
        // SAFETY: both names end with a zero, and `bytes` is the size of
        // `data`, which is null only when Windows is asked for the size.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                data.cast(),
                bytes,
            )
        }
    };
    if read(null_mut(), &mut bytes) != 0 {
        return None;
    }
    let mut data = vec![0u16; (bytes as usize).div_ceil(2)];
    if read(data.as_mut_ptr(), &mut bytes) != 0 {
        return None;
    }
    let end = data.iter().position(|&c| c == 0).unwrap_or(data.len());
    Some(String::from_utf16_lossy(&data[..end]))
}

/// A number value of either size, if it fits.
pub fn number(key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let (mut value, mut bytes) = (0u64, 8u32);
    // SAFETY: both names end with a zero, and `value` has room for 8 bytes. A
    // number of 4 bytes fills its lower half, because Windows is little-endian.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD | RRF_RT_REG_QWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut bytes,
        )
    };
    (error == 0).then(|| u32::try_from(value).ok()).flatten()
}

/// The start of a binary value, at most 64 bytes long.
pub fn binary(key: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut data = [0u8; 64];
    let mut bytes = data.len() as u32;
    // SAFETY: both names end with a zero, and `bytes` is the size of `data`.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (error == 0).then(|| data[..bytes as usize].to_vec())
}

/// Write a text value. A missing key is made.
pub fn set_text(key: &str, name: &str, text: &str) -> io::Result<()> {
    let (key, name, text) = (wide(key), wide(name), wide(text));
    let bytes = u32::try_from(text.len() * 2).map_err(io::Error::other)?;
    // SAFETY: both names end with a zero, and `bytes` is the size of `text`
    // with its zero.
    done(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            bytes,
        )
    })
}

/// Delete a value. One that is not there is fine.
pub fn remove(key: &str, name: &str) -> io::Result<()> {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: both names end with a zero.
    let result =
        done(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) });
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn done(error: u32) -> io::Result<()> {
    match error {
        0 => Ok(()),
        e => Err(io::Error::from_raw_os_error(e as i32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_value_is_none() {
        assert_eq!(text(r"Software\no-such-key-tv", "x"), None);
        assert_eq!(number(r"Software\no-such-key-tv", "x"), None);
    }

    #[test]
    fn reads_what_every_windows_has() {
        // The user's temp folder, set for every account.
        assert!(text("Environment", "TEMP").is_some_and(|t| !t.is_empty()));
        // A text is not a number.
        assert_eq!(number("Environment", "TEMP"), None);
    }
}
