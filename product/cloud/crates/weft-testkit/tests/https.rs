//! The provider registry's client ([`PlainHttp`]) and the gateway's client to its provider
//! ([`http_json::request_with`]) over `https://`: a TLS stub on loopback whose certificate is made
//! here, issued by a test-only root that is given to the client, or not. No request leaves the
//! host: the stub listens on 127.0.0.1 and every URL names it.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use weft_platform::providers::{HttpClient, HttpRequest, PlainHttp, Tls, TransportError};
use weft_testkit::http_json;

const WAIT: Duration = Duration::from_secs(5);

/// A value in the request's `Authorization` header that no error may name. Not a real token.
const SECRET: &str = "test-only-value-not-a-token";

/// The stub's answer body.
const OK_BODY: &[u8] = br#"{"ok":true}"#;

/// A test-only root and the certificate it issued for 127.0.0.1, with that certificate's key.
struct Authority {
    root: Vec<u8>,
    leaf: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

fn authority() -> Authority {
    let root_key = KeyPair::generate().expect("a root key");
    let mut root_params = CertificateParams::new(Vec::<String>::new()).expect("root params");
    root_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let root = root_params
        .self_signed(&root_key)
        .expect("a root certificate");
    let issuer = Issuer::from_params(&root_params, &root_key);
    let leaf_key = KeyPair::generate().expect("a leaf key");
    let leaf = CertificateParams::new(vec!["127.0.0.1".to_owned()])
        .expect("leaf params")
        .signed_by(&leaf_key, &issuer)
        .expect("a leaf certificate");
    Authority {
        root: root.der().to_vec(),
        leaf: leaf.der().clone(),
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
    }
}

/// Serves TLS with `authority`'s certificate on 127.0.0.1, one thread per connection: reads one
/// request (its head and its `Content-Length` body) and answers `200` with [`OK_BODY`]. Returns
/// the port.
fn stub(authority: &Authority) -> u16 {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_no_client_auth()
        .with_single_cert(vec![authority.leaf.clone()], authority.key.clone_key())
        .expect("the stub's certificate");
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").expect("the stub binds");
    let port = listener.local_addr().expect("the stub's address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let config = Arc::clone(&config);
            std::thread::spawn(move || {
                let _ = answer(config, stream);
            });
        }
    });
    port
}

fn answer(config: Arc<rustls::ServerConfig>, tcp: TcpStream) -> io::Result<()> {
    tcp.set_read_timeout(Some(WAIT))?;
    let connection = rustls::ServerConnection::new(config).map_err(io::Error::other)?;
    let mut tls = rustls::StreamOwned::new(connection, tcp);
    let mut seen = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let read = tls.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        seen.extend_from_slice(&buffer[..read]);
        let Some(end) = seen.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&seen[..end]).to_ascii_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        if seen.len() >= end + 4 + length {
            break;
        }
    }
    write!(
        tls,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        OK_BODY.len()
    )?;
    tls.write_all(OK_BODY)?;
    tls.conn.send_close_notify();
    tls.flush()
}

fn registry_request(port: u16) -> HttpRequest {
    HttpRequest {
        method: "POST",
        url: format!("https://127.0.0.1:{port}/graphql"),
        headers: vec![("Authorization".to_owned(), format!("Bearer {SECRET}"))],
        body: br#"{"query":"{ myself { id } }"}"#.to_vec(),
    }
}

fn gateway_request(tls: &Tls, port: u16) -> io::Result<http_json::Answer> {
    let authorization = format!("Bearer {SECRET}");
    http_json::request_with(
        tls,
        &format!("https://127.0.0.1:{port}"),
        "POST",
        "/v1/messages",
        &[("Authorization", &authorization)],
        b"{}",
        WAIT,
    )
}

#[test]
fn the_registry_client_reads_200_over_https_with_a_given_root() {
    let authority = authority();
    let port = stub(&authority);
    let tls = Tls::with_root(&authority.root).expect("the root reads");
    let answer = PlainHttp::with_tls(WAIT, tls)
        .send(&registry_request(port))
        .expect("an answer over https");
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, OK_BODY);
}

#[test]
fn the_gateway_client_reads_200_over_https_with_a_given_root() {
    let authority = authority();
    let port = stub(&authority);
    let tls = Tls::with_root(&authority.root).expect("the root reads");
    let answer = gateway_request(&tls, port).expect("an answer over https");
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, OK_BODY);
}

#[test]
fn the_registry_client_refuses_an_untrusted_certificate_naming_the_host() {
    let port = stub(&authority());
    let other = Tls::with_root(&authority().root).expect("the root reads");
    let error = PlainHttp::with_tls(WAIT, other)
        .send(&registry_request(port))
        .expect_err("a certificate of another root is refused");
    let TransportError::Unreachable { detail } = &error else {
        panic!("refused as unreachable, got {error:?}");
    };
    assert!(detail.contains("127.0.0.1"), "names the host: {detail}");
    assert!(detail.contains("certificate"), "says why: {detail}");
    assert!(
        !format!("{error:?}").contains(SECRET),
        "names no header: {error:?}"
    );
}

#[test]
fn the_gateway_client_refuses_an_untrusted_certificate_naming_the_host() {
    let port = stub(&authority());
    let other = Tls::with_root(&authority().root).expect("the root reads");
    let error =
        gateway_request(&other, port).expect_err("a certificate of another root is refused");
    let text = error.to_string();
    assert!(text.contains("127.0.0.1"), "names the host: {text}");
    assert!(text.contains("certificate"), "says why: {text}");
    assert!(
        !format!("{error:?}").contains(SECRET),
        "names no header: {error:?}"
    );
}

/// The clients a program builds by default verify against the host's roots, which do not hold
/// the test-only root: `https://` is spoken (no longer `Unsupported`) and the stub is refused.
#[test]
fn the_default_clients_verify_against_the_host_roots() {
    let port = stub(&authority());
    let error = PlainHttp::new(WAIT)
        .send(&registry_request(port))
        .expect_err("the host's roots do not hold the test-only root");
    let TransportError::Unreachable { detail } = &error else {
        panic!("refused as unreachable, got {error:?}");
    };
    assert!(detail.contains("127.0.0.1"), "names the host: {detail}");
    assert!(detail.contains("certificate"), "says why: {detail}");
    let authorization = format!("Bearer {SECRET}");
    let error = http_json::request(
        &format!("https://127.0.0.1:{port}"),
        "GET",
        "/v1/models",
        &[("Authorization", &authorization)],
        &[],
        WAIT,
    )
    .expect_err("the host's roots do not hold the test-only root");
    let text = error.to_string();
    assert!(text.contains("127.0.0.1"), "names the host: {text}");
    assert!(text.contains("certificate"), "says why: {text}");
}
