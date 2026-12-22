//! The byte stream to mpv.
//!
//! Both versions allow a read and a write at the same time from different
//! threads, and `close` wakes a read that is waiting.

use std::io;
use std::path::Path;
use std::time::Duration;

/// Longest wait for mpv to accept a command.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(unix)]
pub use unix::Stream;
#[cfg(windows)]
pub use windows::Stream;

/// A new IPC address for one mpv process.
pub fn unique_address() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let name = format!(
        "tv-kliens-mpv-{}-{}-{nanos:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    if cfg!(windows) {
        format!(r"\\.\pipe\{name}")
    } else {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map_or_else(std::env::temp_dir, Into::into)
            .join(name)
            .to_string_lossy()
            .into_owned()
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::{Read, Write};
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;

    pub struct Stream(UnixStream);

    impl Stream {
        pub fn connect(address: &str) -> io::Result<Self> {
            let stream = UnixStream::connect(Path::new(address))?;
            stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
            Ok(Self(stream))
        }

        /// Waits for data. `Ok(0)` means the connection is closed.
        pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
            (&self.0).read(buf)
        }

        pub fn write_all(&self, data: &[u8]) -> io::Result<()> {
            (&self.0).write_all(data)
        }

        pub fn close(&self) {
            let _ = self.0.shutdown(Shutdown::Both);
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{
        ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, ERROR_PIPE_NOT_CONNECTED,
        GetLastError, HANDLE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, ReadFile, SECURITY_IDENTIFICATION, WriteFile,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
    };

    /// A named pipe opened for overlapped I/O. With a plain handle Windows
    /// runs one operation at a time, so the waiting read would block every
    /// command.
    pub struct Stream {
        pipe: File,
        closing: OwnedHandle,
    }

    fn event() -> io::Result<OwnedHandle> {
        // SAFETY: all arguments are allowed to be null; the handle is checked
        // and has no other owner.
        unsafe {
            let handle = CreateEventW(null(), 1, 0, null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(OwnedHandle::from_raw_handle(handle))
        }
    }

    impl Stream {
        pub fn connect(address: &str) -> io::Result<Self> {
            let pipe = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                // The server may see who we are, but not act as us.
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(Path::new(address))?;
            Ok(Self {
                pipe,
                closing: event()?,
            })
        }

        /// Runs one overlapped operation to its end, also when it is
        /// cancelled: the kernel must be done with the buffer on return.
        fn run(
            &self,
            timeout_ms: u32,
            start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
        ) -> io::Result<usize> {
            let pipe = self.pipe.as_raw_handle();
            let done = event()?;
            let mut overlapped = OVERLAPPED {
                hEvent: done.as_raw_handle(),
                ..Default::default()
            };
            // SAFETY: `overlapped` and the caller's buffer outlive the
            // operation, because GetOverlappedResult waits for its end.
            unsafe {
                if start(pipe, &mut overlapped) == 0 {
                    let error = GetLastError();
                    if error != ERROR_IO_PENDING {
                        return Err(io::Error::from_raw_os_error(error as i32));
                    }
                }
                let events = [done.as_raw_handle(), self.closing.as_raw_handle()];
                let woke = WaitForMultipleObjects(2, events.as_ptr(), 0, timeout_ms);
                if woke != WAIT_OBJECT_0 {
                    CancelIoEx(pipe, &overlapped);
                }
                let mut count = 0;
                if GetOverlappedResult(pipe, &overlapped, &mut count, 1) == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(count as usize)
            }
        }

        /// Waits for data. `Ok(0)` means the connection is closed.
        pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
            let len = buf.len().min(u32::MAX as usize) as u32;
            loop {
                let result = self.run(INFINITE, |pipe, overlapped| {
                    // SAFETY: `run` keeps the buffer borrowed until the read ends.
                    unsafe {
                        ReadFile(
                            pipe,
                            buf.as_mut_ptr(),
                            len,
                            std::ptr::null_mut(),
                            overlapped,
                        )
                    }
                });
                match result {
                    // An empty message, not the end of the pipe.
                    Ok(0) if len > 0 => continue,
                    Err(e)
                        if [
                            ERROR_BROKEN_PIPE,
                            ERROR_PIPE_NOT_CONNECTED,
                            ERROR_OPERATION_ABORTED,
                        ]
                        .map(|c| Some(c as i32))
                        .contains(&e.raw_os_error()) =>
                    {
                        return Ok(0);
                    }
                    other => return other,
                }
            }
        }

        pub fn write_all(&self, mut data: &[u8]) -> io::Result<()> {
            while !data.is_empty() {
                let len = data.len().min(u32::MAX as usize) as u32;
                let result = self.run(WRITE_TIMEOUT.as_millis() as u32, |pipe, overlapped| {
                    // SAFETY: `run` keeps the buffer borrowed until the write ends.
                    unsafe { WriteFile(pipe, data.as_ptr(), len, std::ptr::null_mut(), overlapped) }
                });
                match result {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => data = &data[n..],
                    Err(e) if e.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) => {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        }

        pub fn close(&self) {
            // SAFETY: the event lives as long as `self`.
            unsafe { SetEvent(self.closing.as_raw_handle()) };
        }
    }
}
