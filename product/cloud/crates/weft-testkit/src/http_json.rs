//! A minimal HTTP/1.1 server and client over the standard library, for the programs of
//! `model-gateway-host` ([`crate::credential_pool`], [`crate::model_gateway`]) and their tests.
//!
//! One request per connection: every answer carries `Connection: close` and a `Content-Length`,
//! and a request body is read by its `Content-Length`; a request without one has no body (RFC 9112
//! § 6.3). The client reads an answer in `Transfer-Encoding: chunked` (RFC 9112 § 7.1) as the
//! bytes of its chunks, up to its last chunk and trailer, as Ollama and other local runtimes may
//! send one; an answer with neither ends where its connection closes. The server takes no chunked
//! request. No keep-alive. The server speaks plain HTTP on loopback only; the client speaks
//! `http://` and, for a hosted provider, `https://` (rustls, the server verified against the
//! host's root certificates: `weft_platform::providers::tls`).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use weft_platform::providers::tls::{self, Tls};

/// The largest request or answer body read, in bytes.
const MAX_BODY: usize = 16 * 1024 * 1024;

/// How long a server waits for a request's bytes.
const READ_LIMIT: Duration = Duration::from_secs(30);

/// One request as the server read it.
#[derive(Debug, Clone)]
pub struct Request {
    /// The method, such as `GET`.
    pub method: String,
    /// The path without its query.
    pub path: String,
    /// The headers, names in lower case, in order.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Request {
    /// The value of the first header named `name` (lower case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// One answer a handler gives.
#[derive(Debug, Clone)]
pub struct Response {
    /// The HTTP status.
    pub status: u16,
    /// The content type.
    pub content_type: &'static str,
    /// More headers, such as `Retry-After`, written after the content type.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Response {
    /// An answer with the JSON `body`.
    pub fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            content_type: "application/json",
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        }
    }

    /// This answer with the header `name: value` added.
    #[must_use]
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

/// Serves `handler` on `address` (such as `127.0.0.1:0`), one thread per connection, from a thread
/// of its own; returns the address it listens on.
///
/// # Errors
///
/// The error of binding the address.
pub fn serve<F>(address: &str, handler: F) -> io::Result<SocketAddr>
where
    F: Fn(&Request) -> Response + Send + Sync + 'static,
{
    let listener = TcpListener::bind(address)?;
    let local = listener.local_addr()?;
    let handler = Arc::new(handler);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let handler = Arc::clone(&handler);
            std::thread::spawn(move || {
                let _ = answer_one(stream, handler.as_ref());
            });
        }
    });
    Ok(local)
}

fn answer_one(stream: TcpStream, handler: &dyn Fn(&Request) -> Response) -> io::Result<()> {
    stream.set_read_timeout(Some(READ_LIMIT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let response = match read_request(&mut reader) {
        Ok(request) => handler(&request),
        Err(error) => Response::json(400, &serde_json::json!({"error": error.to_string()})),
    };
    write_response(stream, &response)
}

fn read_request(reader: &mut impl BufRead) -> io::Result<Request> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let (Some(method), Some(target)) = (words.next(), words.next()) else {
        return Err(invalid("no request line"));
    };
    let path = target.split('?').next().unwrap_or(target).to_string();
    let method = method.to_string();
    let headers = read_headers(reader)?;
    let body = read_body(reader, &headers, Side::Request)?;
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

fn read_headers(reader: &mut impl BufRead) -> io::Result<Vec<(String, String)>> {
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(invalid("the headers end early"));
        }
        let line = line.trim_end();
        if line.is_empty() {
            return Ok(headers);
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
}

/// Which message a body belongs to: its length rule differs when neither `Content-Length` nor
/// `Transfer-Encoding` is sent (RFC 9112 § 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// A request: no length means no body (the client waits for the answer on the same
    /// connection, so reading to its close would wait until the client gives up).
    Request,
    /// An answer: no length means the body ends where the connection closes.
    Answer,
}

fn read_body(
    reader: &mut impl BufRead,
    headers: &[(String, String)],
    side: Side,
) -> io::Result<Vec<u8>> {
    let header = |wanted: &str| {
        headers
            .iter()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value)
    };
    // An answer's chunked coding wins over a Content-Length (RFC 9112 § 6.3, rule 3).
    let chunked = header("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().trim_end().ends_with("chunked"));
    if side == Side::Answer && chunked {
        return read_chunked(reader);
    }
    let length = header("content-length")
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid("a content length that is not a number"))?;
    match length {
        Some(length) if length > MAX_BODY => Err(invalid("a body over the limit")),
        Some(length) => {
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            Ok(body)
        }
        None if side == Side::Request && header("transfer-encoding").is_some() => {
            Err(invalid("a request body in a transfer encoding is not read"))
        }
        None if side == Side::Request => Ok(Vec::new()),
        None => {
            let mut body = Vec::new();
            reader.take(MAX_BODY as u64).read_to_end(&mut body)?;
            Ok(body)
        }
    }
}

/// A body in the chunked transfer coding (RFC 9112 § 7.1): each chunk a size in hex (an extension
/// after `;` skipped), its bytes and CRLF; the chunk of size 0 ends it, then the trailer lines up to
/// an empty one, which are read and dropped. Bounded by [`MAX_BODY`].
fn read_chunked(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(invalid("the chunked body ends early"));
        }
        let size = line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size, 16)
            .map_err(|_| invalid("a chunk size that is not a hex number"))?;
        if size == 0 {
            break;
        }
        if size > MAX_BODY - body.len() {
            return Err(invalid("a body over the limit"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..])?;
        let mut end = [0_u8; 2];
        reader.read_exact(&mut end)?;
        if &end != b"\r\n" {
            return Err(invalid("a chunk that does not end in CRLF"));
        }
    }
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            return Ok(body);
        }
    }
}

fn write_response(mut stream: TcpStream, response: &Response) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)?;
    stream.flush()
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        504 => "Gateway Timeout",
        _ => "Status",
    }
}

/// One answer a client read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The headers, names in lower case, in order.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Answer {
    /// The value of the first header named `name` (lower case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Sends one request to `base` (`http://<host>[:<port>]` or `https://<host>[:<port>]`, an optional
/// path prefix allowed) at `path`, with `headers` and `body`; `timeout` bounds the connect and each
/// read and write. An `https://` server is verified against the host's root certificates.
///
/// # Errors
///
/// A base that is neither `http://` nor `https://`, a failed connect, handshake (a certificate that
/// does not verify, named with the host), read or write (`ErrorKind::TimedOut` or `WouldBlock`
/// when `timeout` passed), or an answer that is not HTTP. No error names a header or the body.
pub fn request(
    base: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> io::Result<Answer> {
    request_with(&Tls::host(), base, method, path, headers, body, timeout)
}

/// [`request`], with an `https://` server verified against `tls`, such as a test's own root.
///
/// # Errors
///
/// Those of [`request`].
pub fn request_with(
    tls: &Tls,
    base: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> io::Result<Answer> {
    let (secure, rest) = if let Some(rest) = base.strip_prefix("http://") {
        (false, rest)
    } else if let Some(rest) = base.strip_prefix("https://") {
        (true, rest)
    } else {
        return Err(invalid("only http:// and https:// are served"));
    };
    let (authority, prefix) = match rest.find('/') {
        Some(at) => (&rest[..at], rest[at..].trim_end_matches('/')),
        None => (rest, ""),
    };
    let mut stream = tls::connect(authority, secure, timeout, tls)?;
    let mut head = format!(
        "{method} {prefix}{path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| invalid("not an HTTP answer"))?;
    let headers = read_headers(&mut reader)?;
    let body = read_body(&mut reader, &headers, Side::Answer)?;
    Ok(Answer {
        status,
        headers,
        body,
    })
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}
