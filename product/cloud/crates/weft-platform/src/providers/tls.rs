//! The connection an HTTP client of this build opens ([`connect`]): TCP for `http://`, TLS over
//! TCP for `https://`. TLS is rustls with ring as its crypto provider; the server is verified
//! against the host's root certificates (rustls-native-certs: `SSL_CERT_FILE` and `SSL_CERT_DIR`
//! when set, else the system's store), loaded once per process at the first `https://` request, or
//! against a root a test gives ([`Tls::with_root`]).
//!
//! The handshake ends before a byte of the request is written, so a certificate that does not
//! verify is refused with an error naming the host and never a header or a body.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

/// The roots an `https://` server is verified against.
#[derive(Debug, Clone, Default)]
pub struct Tls {
    /// The configuration of a given root; `None` for the host's roots.
    given: Option<Arc<ClientConfig>>,
}

impl Tls {
    /// The host's root certificates.
    pub fn host() -> Self {
        Self::default()
    }

    /// Only the root certificate `der` (DER), such as a test's own root.
    ///
    /// # Errors
    ///
    /// The reason `der` is not a root certificate rustls takes.
    pub fn with_root(der: &[u8]) -> Result<Self, String> {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(der.to_vec()))
            .map_err(|error| format!("the root certificate does not read: {error}"))?;
        Ok(Self {
            given: Some(client_config(roots)?),
        })
    }

    fn config(&self) -> io::Result<Arc<ClientConfig>> {
        if let Some(given) = &self.given {
            return Ok(Arc::clone(given));
        }
        static HOST: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
        HOST.get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            client_config(roots)
        })
        .clone()
        .map_err(io::Error::other)
    }
}

fn client_config(roots: RootCertStore) -> Result<Arc<ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("TLS: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// One open connection: plain TCP, or TLS over TCP after its handshake.
pub enum Connection {
    /// `http://`.
    Plain(TcpStream),
    /// `https://`.
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            // A server that closes the TCP connection without TLS's close_notify (many do after
            // `Connection: close`) ends the answer as a plain connection would; a body short of
            // its `Content-Length` is still refused by the reader.
            Self::Tls(stream) => match stream.read(buf) {
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
                read => read,
            },
        }
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

/// Opens a connection to `authority` (`host[:port]`; the port defaults to 443 when `secure`, else
/// 80): TCP whose connect, reads and writes each wait at most `timeout`, then, when `secure`, the
/// TLS handshake verified with `tls`.
///
/// # Errors
///
/// An authority that names no address, a failed connect, or a failed handshake; each names the
/// authority. A timeout keeps its kind (`TimedOut` or `WouldBlock`).
pub fn connect(
    authority: &str,
    secure: bool,
    timeout: Duration,
    tls: &Tls,
) -> io::Result<Connection> {
    let (host, port) = split_authority(authority, if secure { 443 } else { 80 })?;
    let named = |error: io::Error| io::Error::new(error.kind(), format!("{authority}: {error}"));
    let addresses: Vec<SocketAddr> = (host, port).to_socket_addrs().map_err(named)?.collect();
    let mut last = io::Error::new(
        io::ErrorKind::NotFound,
        format!("{authority} names no address"),
    );
    let mut stream = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(error) => last = io::Error::new(error.kind(), format!("{address}: {error}")),
        }
    }
    let mut stream = stream.ok_or(last)?;
    stream.set_read_timeout(Some(timeout)).map_err(named)?;
    stream.set_write_timeout(Some(timeout)).map_err(named)?;
    if !secure {
        return Ok(Connection::Plain(stream));
    }
    let name = ServerName::try_from(host.to_owned()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{authority}: not a host name TLS verifies"),
        )
    })?;
    let mut connection = ClientConnection::new(tls.config()?, name).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{authority}: TLS: {error}"),
        )
    })?;
    while connection.is_handshaking() {
        connection.complete_io(&mut stream).map_err(|error| {
            let why = match error
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<rustls::Error>())
            {
                Some(rustls::Error::InvalidCertificate(reason)) => {
                    format!("the server's certificate does not verify ({reason:?})")
                }
                _ => format!("the TLS handshake failed: {error}"),
            };
            io::Error::new(error.kind(), format!("{authority}: {why}"))
        })?;
    }
    Ok(Connection::Tls(Box::new(StreamOwned::new(
        connection, stream,
    ))))
}

/// The host and port of `authority`: `host`, `host:port`, `[v6]` or `[v6]:port`.
fn split_authority(authority: &str, default_port: u16) -> io::Result<(&str, u16)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{authority} is not host[:port]"),
        )
    };
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or_else(invalid)?;
        match after {
            "" => (host, None),
            _ => (host, Some(after.strip_prefix(':').ok_or_else(invalid)?)),
        }
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() {
        return Err(invalid());
    }
    let port = match port {
        Some(port) => port.parse().map_err(|_| invalid())?,
        None => default_port,
    };
    Ok((host, port))
}
