use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use sowl_core::protocol::{ControlRequest, ControlResponse};

pub fn write_json_line<W: Write + ?Sized, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()
}

pub fn read_json_line<R: BufRead, T: DeserializeOwned>(
    reader: &mut R,
    max_len: usize,
) -> io::Result<T> {
    let mut line = String::new();
    let n = reader.take((max_len as u64) + 1).read_line(&mut line)?;
    if n == 0 || line.len() > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid or oversized json line",
        ));
    }
    serde_json::from_str(&line).map_err(io::Error::other)
}

pub fn send_request(
    socket_path: &Path,
    req: &ControlRequest,
    read_timeout: Duration,
) -> io::Result<ControlResponse> {
    let mut stream = UnixStream::connect(socket_path)?;
    stream.set_read_timeout(Some(read_timeout))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write_json_line(&mut stream, req)?;
    let mut reader = BufReader::new(stream);
    read_json_line(&mut reader, 1024 * 1024)
}

pub fn wait_server_ready(socket_path: &Path, max_wait: Duration) -> bool {
    let deadline = Instant::now() + max_wait;
    loop {
        match UnixStream::connect(socket_path) {
            Ok(stream) => {
                drop(stream);
                return true;
            }
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            Err(_) => return false,
        }
    }
}

pub fn socket_reachable(socket_path: &Path) -> bool {
    UnixStream::connect(socket_path).is_ok()
}

pub fn is_connection_absent(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset
    )
}
