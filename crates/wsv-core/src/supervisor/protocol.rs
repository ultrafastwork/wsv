//! The supervisor's protocol: one JSON object per line, each way. A client
//! sends a request and reads one reply. Two requests keep the connection:
//! `hold` (released by the next line or by closing it) and `subscribe`
//! (updates follow, one per line, until either side closes it).

use super::{Info, Update};
use crate::service::ServiceKind;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read, Write};

/// Longer lines are refused: a peer can't make the other side buffer
/// without bound. A status update of every service is ~5 KB.
pub const MAX_LINE: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Who runs: the supervisor's [`Info`].
    Hello,
    /// A client started (`running: true`) or stopped these services.
    Want {
        services: Vec<ServiceKind>,
        running: bool,
    },
    /// A client is working on these services (start, stop, install): leave
    /// them alone until this connection sends another line or closes. The
    /// reply comes once no restart of theirs is under way.
    Hold { services: Vec<ServiceKind> },
    /// Send every service's status, and the supervisor's, as it changes.
    Subscribe,
    /// Read the settings again (a client changed them).
    Reload,
    /// Exit. The services keep running.
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<Info>,
}

impl Reply {
    pub fn ok() -> Self {
        Self {
            ok: true,
            error: None,
            info: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            info: None,
        }
    }

    pub fn with_info(info: Info) -> Self {
        Self {
            info: Some(info),
            ..Self::ok()
        }
    }
}

/// Write `value` as one line.
pub fn send(mut w: impl Write, value: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(value).map_err(io::Error::other)?;
    line.push(b'\n');
    w.write_all(&line)?;
    w.flush()
}

/// Read one line; `None` at the end of the stream (the peer closed it).
pub fn read_line(r: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let n = r.by_ref().take(MAX_LINE + 1).read_line(&mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if n as u64 > MAX_LINE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the line is too long",
        ));
    }
    Ok(Some(line))
}

/// Read one line as `T`; `None` at the end of the stream.
pub fn recv<T: for<'de> Deserialize<'de>>(r: &mut impl BufRead) -> io::Result<Option<T>> {
    match read_line(r)? {
        Some(line) => serde_json::from_str(&line)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        None => Ok(None),
    }
}

/// An update as one line, ready to send to every subscriber.
pub fn update_line(u: &Update) -> io::Result<String> {
    let mut s = serde_json::to_string(u).map_err(io::Error::other)?;
    s.push('\n');
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    #[test]
    fn requests_round_trip() {
        let reqs = [
            Request::Hello,
            Request::Want {
                services: vec![ServiceKind::Nginx, ServiceKind::Php],
                running: true,
            },
            Request::Hold {
                services: vec![ServiceKind::Mysql],
            },
            Request::Subscribe,
            Request::Reload,
            Request::Shutdown,
        ];
        let mut buf = Vec::new();
        for r in &reqs {
            send(&mut buf, r).unwrap();
        }
        let text = String::from_utf8(buf.clone()).unwrap();
        assert!(text.starts_with("{\"op\":\"hello\"}\n"));
        assert!(text.contains(r#"{"op":"want","services":["nginx","php"],"running":true}"#));
        let mut r = BufReader::new(Cursor::new(buf));
        for want in &reqs {
            assert_eq!(recv::<Request>(&mut r).unwrap().as_ref(), Some(want));
        }
        assert_eq!(recv::<Request>(&mut r).unwrap(), None);
    }

    #[test]
    fn refuses_bad_and_long_lines() {
        let mut r = BufReader::new(Cursor::new(b"{\"op\":\"dance\"}\n".to_vec()));
        assert!(recv::<Request>(&mut r).is_err());
        let long = vec![b'x'; MAX_LINE as usize + 10];
        let mut r = BufReader::new(Cursor::new(long));
        assert!(read_line(&mut r).is_err());
    }
}
