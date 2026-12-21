//! Health checks over loopback TCP: Redis `PING`, an HTTP `GET`, and
//! Redis's `SHUTDOWN`. Plain sockets with short timeouts, so a status check
//! stays in the milliseconds and needs no client library.

use crate::config::LISTEN_ADDRESS;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(500);

fn connect(port: u16) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&SocketAddr::from((LISTEN_ADDRESS, port)), TIMEOUT)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    Ok(stream)
}

/// Read until `done` says the reply is complete, the peer closes, or 4 KB.
fn read_reply(stream: &mut TcpStream, done: impl Fn(&[u8]) -> bool) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    while buf.len() < 4096 && !done(&buf) {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(buf)
}

fn first_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.lines().next().unwrap_or_default().trim().to_owned()
}

/// Redis is alive if it answers `PING`; an authentication error still
/// proves it is (a password set in redis.conf).
pub fn redis_ping(port: u16) -> Result<(), String> {
    let mut s = connect(port).map_err(|e| e.to_string())?;
    s.write_all(b"*1\r\n$4\r\nPING\r\n")
        .map_err(|e| e.to_string())?;
    let reply = read_reply(&mut s, |b| b.ends_with(b"\r\n")).map_err(|e| e.to_string())?;
    check_redis_reply(&reply)
}

fn check_redis_reply(reply: &[u8]) -> Result<(), String> {
    let line = first_line(reply);
    if line == "+PONG" || line.starts_with("-NOAUTH") || line.starts_with("-WRONGPASS") {
        Ok(())
    } else if line.is_empty() {
        Err("no answer to PING".into())
    } else {
        Err(format!("unexpected answer to PING: {line}"))
    }
}

/// Ask Redis to shut down (it saves first if configured). `Ok` once the
/// command was accepted: Redis closes the connection without a reply.
pub fn redis_shutdown(port: u16) -> Result<(), String> {
    let mut s = connect(port).map_err(|e| e.to_string())?;
    s.write_all(b"*1\r\n$8\r\nSHUTDOWN\r\n")
        .map_err(|e| e.to_string())?;
    // Saving a large dataset can take a while: wait for the close.
    s.set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;
    match read_reply(&mut s, |b| b.ends_with(b"\r\n")) {
        // Closed without a reply: shutting down.
        Ok(reply) if reply.is_empty() => Ok(()),
        Ok(reply) => Err(first_line(&reply).trim_start_matches('-').to_owned()),
        // A reset also means it went away.
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// `GET path` over HTTP/1.0; `Ok` for a 2xx status.
pub fn http_ok(port: u16, path: &str) -> Result<(), String> {
    let mut s = connect(port).map_err(|e| e.to_string())?;
    let request = format!("GET {path} HTTP/1.0\r\nHost: {LISTEN_ADDRESS}:{port}\r\n\r\n");
    s.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
    let reply =
        read_reply(&mut s, |b| b.windows(2).any(|w| w == b"\r\n")).map_err(|e| e.to_string())?;
    check_http_status(&reply)
}

fn check_http_status(reply: &[u8]) -> Result<(), String> {
    let line = first_line(reply);
    let code = line
        .strip_prefix("HTTP/")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok());
    match code {
        Some(200..=299) => Ok(()),
        Some(_) => Err(format!("HTTP status: {line}")),
        None if line.is_empty() => Err("no HTTP answer".into()),
        None => Err(format!("not an HTTP answer: {line}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn redis_replies() {
        assert!(check_redis_reply(b"+PONG\r\n").is_ok());
        assert!(check_redis_reply(b"-NOAUTH Authentication required.\r\n").is_ok());
        assert!(check_redis_reply(b"").is_err());
        assert!(check_redis_reply(b"-ERR unknown\r\n").is_err());
    }

    #[test]
    fn http_statuses() {
        assert!(check_http_status(b"HTTP/1.1 200 OK\r\n").is_ok());
        assert!(check_http_status(b"HTTP/1.0 204 No Content\r\n").is_ok());
        assert!(check_http_status(b"HTTP/1.1 503 Service Unavailable\r\n").is_err());
        assert!(check_http_status(b"+PONG\r\n").is_err());
        assert!(check_http_status(b"").is_err());
    }

    /// A one-shot server on a free loopback port answering `reply`.
    fn serve(reply: &'static [u8]) -> u16 {
        let listener = TcpListener::bind((LISTEN_ADDRESS, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 256];
                let _ = s.read(&mut buf);
                let _ = s.write_all(reply);
            }
        });
        port
    }

    #[test]
    fn probes_over_tcp() {
        assert!(redis_ping(serve(b"+PONG\r\n")).is_ok());
        assert!(
            http_ok(
                serve(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"),
                "/livez"
            )
            .is_ok()
        );
        assert!(http_ok(serve(b"HTTP/1.1 404 Not Found\r\n\r\n"), "/livez").is_err());
        assert!(redis_shutdown(serve(b"")).is_ok());
        assert_eq!(
            redis_shutdown(serve(b"-NOAUTH Authentication required.\r\n")),
            Err("NOAUTH Authentication required.".into())
        );
        // Nothing listening
        let free = TcpListener::bind((LISTEN_ADDRESS, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(redis_ping(free).is_err());
    }
}
