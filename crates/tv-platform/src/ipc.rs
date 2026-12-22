//! The channel to mpv's JSON IPC: a Unix socket on Linux, a named pipe
//! (`\\.\pipe\name`) on Windows.

use std::path::PathBuf;

/// The address to give mpv's `--input-ipc-server`.
pub fn address(name: &str) -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(format!(r"\\.\pipe\{name}"));
    #[cfg(not(windows))]
    return crate::dirs::runtime_dir().join(format!("{name}.sock"));
}

#[cfg(unix)]
pub use std::os::unix::net::UnixStream as IpcStream;

#[cfg(windows)]
pub use windows::IpcStream;

#[cfg(windows)]
mod windows {
    use std::io::{self, Read, Write};
    use std::path::Path;
    use std::time::Duration;

    /// Stands in for the named pipe until it is written: connecting always
    /// fails, so no value of this type ever exists. A plain `File` on the
    /// pipe is not enough, because the engines need read timeouts.
    #[derive(Debug)]
    pub enum IpcStream {}

    impl IpcStream {
        pub fn connect(_address: &Path) -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "player control is not available on Windows yet",
            ))
        }
        pub fn set_read_timeout(&self, _: Option<Duration>) -> io::Result<()> {
            match *self {}
        }
        pub fn set_write_timeout(&self, _: Option<Duration>) -> io::Result<()> {
            match *self {}
        }
        pub fn try_clone(&self) -> io::Result<Self> {
            match *self {}
        }
    }

    impl Read for IpcStream {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            match *self {}
        }
    }
    impl Read for &IpcStream {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            match **self {}
        }
    }
    impl Write for IpcStream {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            match *self {}
        }
        fn flush(&mut self) -> io::Result<()> {
            match *self {}
        }
    }
}
