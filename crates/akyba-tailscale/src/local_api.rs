//! The one request Akyba makes of Tailscale's local API: to log the node out.

use std::io::{self, Read as _, Write as _};
use std::time::Duration;

use base64::Engine as _;

/// How long Tailscale may take to answer, its own servers included.
const PATIENCE: Duration = Duration::from_secs(15);

/// Asks the local API at `address` (on loopback) to log out; an error when it didn't, or couldn't
/// reach Tailscale to.
pub fn log_out(address: &str, password: &str) -> io::Result<()> {
    let to: std::net::SocketAddr =
        address.parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "no address for the local API"))?;
    if !to.ip().is_loopback() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the local API isn't on this Mac alone"));
    }
    let mut stream = std::net::TcpStream::connect_timeout(&to, PATIENCE)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    let key = base64::engine::general_purpose::STANDARD.encode(format!(":{password}"));
    stream.write_all(
        format!(
            "POST /localapi/v0/logout HTTP/1.1\r\nHost: {address}\r\nSec-Tailscale: localapi\r\nAuthorization: Basic {key}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )?;
    let mut answer = Vec::new();
    stream.take(16 * 1024).read_to_end(&mut answer)?;
    let answer = String::from_utf8_lossy(&answer);
    let status = answer.lines().next().unwrap_or_default();
    if status.split(' ').nth(1).is_some_and(|code| code.starts_with('2')) {
        Ok(())
    } else {
        Err(io::Error::other(format!("Tailscale didn't log out: {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the local API, answering one request with `status`; what it was asked.
    fn answering(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("[::1]:0").expect("listens");
        let address = listener.local_addr().expect("an address").to_string();
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a request");
            let mut asked = Vec::new();
            let mut byte = [0];
            while !asked.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).expect("a whole request");
                asked.push(byte[0]);
            }
            write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\n\r\n").expect("answers");
            String::from_utf8(asked).expect("text")
        });
        (address, asked)
    }

    #[test]
    fn logs_out_with_the_password_and_says_when_it_couldnt() {
        let (address, asked) = answering("204 No Content");
        assert!(log_out(&address, "secret").is_ok());
        let asked = asked.join().expect("asked");
        assert!(asked.starts_with("POST /localapi/v0/logout HTTP/1.1\r\n"));
        assert!(
            asked.contains("Sec-Tailscale: localapi\r\n") && asked.contains("Authorization: Basic OnNlY3JldA==\r\n")
        );
        let (address, _asked) = answering("500 Internal Server Error");
        assert!(log_out(&address, "secret").is_err());
        assert!(log_out("192.0.2.1:80", "secret").is_err(), "only ever on this Mac");
        assert!(log_out("", "secret").is_err());
    }
}
