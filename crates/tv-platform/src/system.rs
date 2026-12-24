//! Random bytes, checksums and the machine's name.

use std::io;
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptGenRandom, BCryptHashData,
};

/// Fill `buf` from the system's secure random source.
pub fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    let len = u32::try_from(buf.len()).map_err(io::Error::other)?;
    // SAFETY: the pointer and length describe `buf`, which is ours to
    // write; a null algorithm is what this flag asks for.
    good("BCryptGenRandom", unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            len,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    })
}

/// The machine's name as the system gives it.
pub fn hostname() -> Option<String> {
    let name = std::env::var("COMPUTERNAME").ok();
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

/// The SHA-256 of `data`, as lowercase hexadecimal.
pub fn sha256(data: &[u8]) -> io::Result<String> {
    let mut sum = Sha256::new()?;
    sum.add(data)?;
    sum.finish()
}

/// A SHA-256 of data that comes piece by piece.
pub struct Sha256(BCRYPT_HASH_HANDLE);

// SAFETY: the handle belongs to this value alone and to no thread.
unsafe impl Send for Sha256 {}

impl Sha256 {
    pub fn new() -> io::Result<Self> {
        let mut hash = std::ptr::null_mut();
        // SAFETY: `hash` is ours to write. Windows keeps its own memory for
        // it, and there is no key.
        good("BCryptCreateHash", unsafe {
            BCryptCreateHash(
                BCRYPT_SHA256_ALG_HANDLE,
                &mut hash,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                0,
                0,
            )
        })?;
        Ok(Self(hash))
    }

    pub fn add(&mut self, data: &[u8]) -> io::Result<()> {
        let len = u32::try_from(data.len()).map_err(io::Error::other)?;
        // SAFETY: the pointer comes with its length.
        good("BCryptHashData", unsafe {
            BCryptHashData(self.0, data.as_ptr(), len, 0)
        })
    }

    /// Lowercase hexadecimal.
    pub fn finish(self) -> io::Result<String> {
        let mut sum = [0u8; 32];
        // SAFETY: the pointer comes with its length.
        good("BCryptFinishHash", unsafe {
            BCryptFinishHash(self.0, sum.as_mut_ptr(), sum.len() as u32, 0)
        })?;
        Ok(sum.iter().map(|b| format!("{b:02x}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nobody uses it any more.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

fn good(what: &str, status: i32) -> io::Result<()> {
    if status < 0 {
        return Err(io::Error::other(format!("{what} failed ({status:#x})")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_bytes_differ() {
        let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
        fill_random(&mut a).unwrap();
        fill_random(&mut b).unwrap();
        assert_ne!(a, [0u8; 32]);
        assert_ne!(a, b);
    }

    #[test]
    fn machine_has_a_name() {
        assert!(hostname().is_some());
    }

    #[test]
    fn sha256_of_a_known_text() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut pieces = Sha256::new().unwrap();
        for piece in [&b"a"[..], b"", b"bc"] {
            pieces.add(piece).unwrap();
        }
        assert_eq!(pieces.finish().unwrap(), sha256(b"abc").unwrap());
    }
}
