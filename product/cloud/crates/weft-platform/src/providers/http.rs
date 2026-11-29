//! The HTTP client a provider adapter calls through ([`HttpClient`]), and the one implementation
//! of this build, [`PlainHttp`]: plain HTTP/1.1, one request per connection, over TCP for
//! `http://` (tests point an adapter at a stub on loopback) and over TLS for `https://` (Runpod's
//! own address), the server verified against the host's root certificates ([`super::tls`]). Any
//! other scheme is refused as [`TransportError::Unsupported`]; a certificate that does not verify
//! as [`TransportError::Unreachable`], naming the host.
//!
//! An [`HttpRequest`] has no `Debug`: its headers may carry a secret. No error of this module
//! names a header or a body.

use std::io::{Read, Write};
use std::time::Duration;

use super::tls::{self, Tls};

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
    /// No connection, a server certificate that does not verify, or a connection that failed
    /// before the answer was read. `detail` names the host, never a header or a body.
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

/// HTTP/1.1 for `http://` and `https://` URLs: one request per connection, the answer read to its
/// end. `timeout` bounds the connect and each read and write.
#[derive(Debug, Clone)]
pub struct PlainHttp {
    timeout: Duration,
    tls: Tls,
}

impl PlainHttp {
    /// A client whose connect, reads and writes each wait at most `timeout`, verifying an
    /// `https://` server against the host's root certificates.
    pub fn new(timeout: Duration) -> Self {
        Self::with_tls(timeout, Tls::host())
    }

    /// A client that verifies an `https://` server against `tls`, such as a test's own root.
    pub fn with_tls(timeout: Duration, tls: Tls) -> Self {
        Self { timeout, tls }
    }
}

impl HttpClient for PlainHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpAnswer, TransportError> {
        let (secure, rest) = if let Some(rest) = request.url.strip_prefix("http://") {
            (false, rest)
        } else if let Some(rest) = request.url.strip_prefix("https://") {
            (true, rest)
        } else {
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
        let mut stream = tls::connect(authority, secure, self.timeout, &self.tls)
            .map_err(|error| unreachable(error.to_string()))?;
        let io = |error: std::io::Error| unreachable(format!("{authority}: {error}"));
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

/// The status and body of the answer `bytes`: a body in the chunked coding by its chunks
/// ([`crate::chunked`]), else by its `Content-Length`, else to the end. Any transfer coding other
/// than `chunked` alone is refused.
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
    let mut chunked = false;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if !value.trim().eq_ignore_ascii_case("chunked") {
                return Err(malformed(
                    "a transfer coding other than chunked is not read",
                ));
            }
            chunked = true;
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
    // The chunked coding wins over a Content-Length (RFC 9112 § 6.3).
    let body = match length {
        _ if chunked => crate::chunked::decode(body).map_err(malformed)?,
        Some(length) if length > body.len() => return Err(malformed("the body ends early")),
        Some(length) => body[..length].to_vec(),
        None => body.to_vec(),
    };
    Ok(HttpAnswer { status, body })
}
