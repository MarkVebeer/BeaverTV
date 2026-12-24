//! Files that only this Windows user can read, for sign-ins.
//!
//! Windows encrypts the text with a key of the user's account (DPAPI). A copy
//! of the file is of no use on another PC or to another user. Files from
//! before there was encryption are still read, and are encrypted the next
//! time they are written.

use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

/// How an encrypted file begins. The rest is the data in hexadecimal. This
/// has the app's first name, so that sign-ins from before BeaverTV stay.
const MARK: &str = "tv-kliens encrypted 1\n";

/// Write `text` encrypted, in one step through `tmp` (in the same folder).
pub fn write(path: &Path, tmp: &Path, text: &str) -> io::Result<()> {
    let hidden = convert(text.as_bytes(), true)?;
    crate::fs::write_private(path, tmp, &format!("{MARK}{}\n", to_hex(&hidden)))
}

/// Read what [`write`] wrote, or a plain file.
pub fn read(path: &Path) -> io::Result<String> {
    let text = crate::fs::patiently(|| std::fs::read_to_string(path))?;
    reveal(text)
}

fn reveal(text: String) -> io::Result<String> {
    let Some(hex) = text.strip_prefix(MARK) else {
        return Ok(text);
    };
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "damaged file");
    let hidden = from_hex(hex.trim()).ok_or_else(invalid)?;
    String::from_utf8(convert(&hidden, false)?).map_err(|_| invalid())
}

/// Like [`read`], and encrypts a plain file on the way. A damaged file, or one
/// from another PC, is set aside as `.unreadable`, so the next sign-in does
/// not write over it. An error means that the file is there and may be fine
/// the next time: nothing may be written over it before that.
pub fn load(path: &Path, tmp: &Path) -> io::Result<Option<String>> {
    let text = match crate::fs::patiently(|| std::fs::read_to_string(path)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            crate::log!("could not read {}: {e}", path.display());
            if e.kind() == io::ErrorKind::InvalidData {
                set_aside(path);
                return Ok(None);
            }
            return Err(e);
        }
    };
    let plain = !text.starts_with(MARK);
    match reveal(text) {
        Ok(text) => {
            if plain && let Err(e) = write(path, tmp, &text) {
                crate::log!("could not encrypt {}: {e}", path.display());
            }
            Ok(Some(text))
        }
        Err(e) => {
            crate::log!("could not decrypt {}: {e}", path.display());
            set_aside(path);
            Ok(None)
        }
    }
}

fn set_aside(path: &Path) {
    let mut aside = path.as_os_str().to_owned();
    aside.push(".unreadable");
    let _ = std::fs::rename(path, aside);
}

fn convert(data: &[u8], hide: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(io::Error::other)?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: `input` describes `data`, which Windows only reads. On success
    // `output` is a block from Windows, which is copied and then freed.
    unsafe {
        let done = if hide {
            CryptProtectData(&input, null(), null(), null(), null(), flags, &mut output)
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                flags,
                &mut output,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| char::from(b).to_digit(16);
    text.as_bytes()
        .chunks(2)
        .map(|pair| match pair {
            [a, b] => Some((digit(*a)? * 16 + digit(*b)?) as u8),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn sign_ins_are_encrypted_and_old_files_still_work() {
        let dir = std::env::temp_dir().join(format!("tv-secret-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, tmp) = (dir.join("a.conf"), dir.join("a.tmp"));
        let on_disk = || std::fs::read_to_string(&file).unwrap();
        let load = |file: &Path, tmp: &Path| super::load(file, tmp).unwrap();
        assert_eq!(load(&file, &tmp), None);
        // From an older version.
        std::fs::write(&file, "token = titok, árvíz").unwrap();
        for _ in 0..2 {
            assert_eq!(load(&file, &tmp).as_deref(), Some("token = titok, árvíz"));
            assert!(on_disk().starts_with(MARK) && !on_disk().contains("titok"));
        }
        write(&file, &tmp, "").unwrap();
        assert_eq!(read(&file).unwrap(), "");
        // Damaged, or from another PC.
        std::fs::write(&file, format!("{MARK}00ff\n")).unwrap();
        assert_eq!(load(&file, &tmp), None);
        assert!(!file.exists() && dir.join("a.conf.unreadable").exists());
        // Another program has it open: it stays where it is.
        write(&file, &tmp, "token").unwrap();
        let open = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert!(super::load(&file, &tmp).is_err());
        drop(open);
        assert_eq!(load(&file, &tmp).as_deref(), Some("token"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(from_hex(&to_hex(&[0, 15, 255])), Some(vec![0, 15, 255]));
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("zz"), None);
    }
}
