//! The HTTP client a provider adapter calls through ([`HttpClient`]), and the one implementation
//! of this build, [`PlainHttp`]: HTTP/1.1 over TCP, `http://` only. Tests point an adapter at a
//! stub on loopback through it; an `https://` address (Runpod's own) is refused as
//! [`TransportError::Unsupported`] until a TLS client is built (`docs/provider-registry.md`).
//!
//! An [`HttpRequest`] has no `Debug`: its headers may carry a secret. No error of this module
//! names a header or a body.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The largest answer read, in bytes.
const MAX_ANSWER: u64 = 16 * 1024 * 1024;

/// One request an adapter sends.
pub struct HttpRequest {
    /// The method, such as `POST`.
    pub method: &'static str,
    /// The absolute URL.
    pub url: String,
    /// The headers, besides `Host`, `Content-Length` and `Connection`, which the client writes.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

/// One answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpAnswer {
    /// The status code.
    pub status: u16,
    /// The body.
    pub body: Vec<u8>,
}

/// Why no answer came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// The URL's scheme is not one this client speaks.
    Unsupported { scheme: String },
    /// No connection, or it failed before the answer was read.
    Unreachable { detail: String },
    /// The bytes that came back are not an HTTP answer this client reads.
    Malformed { detail: String },
}

/// Sends one request and reads its answer.
pub trait HttpClient: Send + Sync {
    /// The answer to `request`.
    ///
    /// # Errors
    ///
    /// A [`TransportError`] when no answer came.
    fn send(&self, request: &HttpRequest) -> Result<HttpAnswer, TransportError>;
}

/// HTTP/1.1 over TCP for `http://` URLs: one request per connection, the answer read to its end.
/// `timeout` bounds the connect and each read and write.
#[derive(Debug, Clone, Copy)]
pub struct PlainHttp {
    timeout: Duration,
}

impl PlainHttp {
    /// A client whose connect, reads and writes each wait at most `timeout`.
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }
}

impl HttpClient for PlainHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpAnswer, TransportError> {
        let Some(rest) = request.url.strip_prefix("http://") else {
            let scheme = request
                .url
                .split_once("://")
                .map_or("none", |(scheme, _)| scheme);
            return Err(TransportError::Unsupported {
                scheme: scheme.to_owned(),
            });
        };
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        let unreachable = |detail: String| TransportError::Unreachable { detail };
        let addresses: Vec<SocketAddr> = authority
            .to_socket_addrs()
            .map_err(|error| unreachable(format!("{authority}: {error}")))?
            .collect();
        let mut stream = None;
        let mut last = format!("{authority} names no address");
        for address in addresses {
            match TcpStream::connect_timeout(&address, self.timeout) {
                Ok(connected) => {
                    stream = Some(connected);
                    break;
                }
                Err(error) => last = format!("{address}: {error}"),
            }
        }
        let mut stream = stream.ok_or_else(|| unreachable(last))?;
        let io = |error: std::io::Error| unreachable(format!("{authority}: {error}"));
        stream.set_read_timeout(Some(self.timeout)).map_err(io)?;
        stream.set_write_timeout(Some(self.timeout)).map_err(io)?;
        let mut head = format!(
            "{} {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Length: {}\r\nConnection: close\r\n",
            request.method,
            request.body.len()
        );
        for (name, value) in &request.headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).map_err(io)?;
        stream.write_all(&request.body).map_err(io)?;
        stream.flush().map_err(io)?;
        let mut answer = Vec::new();
        stream
            .take(MAX_ANSWER)
            .read_to_end(&mut answer)
            .map_err(io)?;
        parse(&answer)
    }
}

/// The status and body of the answer `bytes`: a body by its `Content-Length`, else to the end.
fn parse(bytes: &[u8]) -> Result<HttpAnswer, TransportError> {
    let malformed = |detail: &str| TransportError::Malformed {
        detail: detail.to_owned(),
    };
    let end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| malformed("the answer has no end of its head"))?;
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| malformed("the head is not text"))?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .filter(|line| line.starts_with("HTTP/1."))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse::<u16>().ok())
        .ok_or_else(|| malformed("no status line"))?;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(malformed("a transfer encoding is not read"));
        }
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(
                value
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| malformed("a content length that is not a number"))?,
            );
        }
    }
    let body = &bytes[end + 4..];
    let body = match length {
        Some(length) if length > body.len() => return Err(malformed("the body ends early")),
        Some(length) => &body[..length],
        None => body,
    };
    Ok(HttpAnswer {
        status,
        body: body.to_vec(),
    })
}
