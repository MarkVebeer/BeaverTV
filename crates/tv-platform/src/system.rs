//! Random bytes, checksums and the machine's name.

use std::io;

/// Fill `buf` from the system's secure random source.
pub fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            algorithm: *mut std::ffi::c_void,
            buffer: *mut u8,
            len: u32,
            flags: u32,
        ) -> i32;
    }
    const USE_SYSTEM_PREFERRED_RNG: u32 = 2;
    let len = u32::try_from(buf.len()).map_err(io::Error::other)?;
    // SAFETY: the pointer and length describe `buf`, which is ours to
    // write; a null algorithm is what this flag asks for.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            len,
            USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!(
            "BCryptGenRandom failed ({status:#x})"
        )));
    }
    Ok(())
}

/// The machine's name as the system gives it.
pub fn hostname() -> Option<String> {
    let name = std::env::var("COMPUTERNAME").ok();
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

/// The SHA-256 of `data`, as lowercase hexadecimal.
pub fn sha256(data: &[u8]) -> io::Result<String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let len = u32::try_from(data.len()).map_err(io::Error::other)?;
    let mut sum = [0u8; 32];
    // SAFETY: both pointers come with their lengths, and there is no key.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            len,
            sum.as_mut_ptr(),
            sum.len() as u32,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!("BCryptHash failed ({status:#x})")));
    }
    Ok(sum.iter().map(|b| format!("{b:02x}")).collect())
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
            super::sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
