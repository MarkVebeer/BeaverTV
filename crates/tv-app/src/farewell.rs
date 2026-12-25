//! The end of a connection to one of our own small servers.

use std::io::Read;
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

/// End the connection once the other side has the whole answer. When a program
/// closes it right after the last byte, Windows sometimes resets it, and the
/// other side loses what it has not read yet.
pub fn finish(mut stream: TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut rest = [0; 1024];
    // The other side closes it now. One that goes on talking has to stop, too.
    for _ in 0..64 {
        if !stream.read(&mut rest).is_ok_and(|count| count > 0) {
            break;
        }
    }
}
