//! The provider registry's client ([`PlainHttp`]) reads an answer in `Transfer-Encoding: chunked`
//! (RFC 9112 § 7.1), as Runpod sends its `gpuTypes` answer (`story:runpod-chunked-answers`): the
//! chunk sizes in hex, an extension after `;`, the last chunk and its trailers. It refuses a chunk
//! size that is not one, a body that ends inside a chunk and any other transfer coding.
//!
//! No request leaves the host: each stub is a listener of this test process on 127.0.0.1 that
//! writes the answer bytes the test names.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use weft_platform::providers::{
    runpod, Adapter, Contribution, HttpClient, HttpRequest, PlainHttp, Secret, TransportError,
};

const WAIT: Duration = Duration::from_secs(5);

/// The bearer the Runpod stub takes. Not a real token.
const SECRET_VALUE: &str = "test-value-chunked-4b1e";

const GPU_TYPES: &str = include_str!("providers/runpod-gpu-types.json");
const ENDPOINTS: &str = include_str!("providers/runpod-endpoints.json");
const MYSELF: &str = include_str!("providers/runpod-myself.json");

/// Reads one request from `stream`: its head and its `Content-Length` body. The body, as text.
fn read_request(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(WAIT))
        .expect("the stub sets a read timeout");
    let mut seen = Vec::new();
    let mut buffer = [0_u8; 4096];
    while let Ok(read) = stream.read(&mut buffer) {
        if read == 0 {
            break;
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
            return String::from_utf8_lossy(&seen[end + 4..end + 4 + length]).into_owned();
        }
    }
    String::new()
}

/// A stub on 127.0.0.1 that reads each request and writes the bytes `answer` makes of its body,
/// then closes the connection. Returns the URL of its `/graphql`.
fn stub(answer: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the stub binds");
    let address = listener.local_addr().expect("the stub's address");
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let answer = Arc::clone(&answer);
            std::thread::spawn(move || {
                let body = read_request(&mut stream);
                let _ = stream.write_all(&answer(&body));
                let _ = stream.flush();
            });
        }
    });
    format!("http://{address}/graphql")
}

/// A stub that writes `raw` to every request.
fn raw_stub(raw: &'static [u8]) -> String {
    stub(move |_| raw.to_vec())
}

/// `body` as a `200` answer in chunks of at most `size` bytes, each size in hex, the first chunk
/// with an extension, ended by the last chunk and one trailer.
fn chunked(body: &str, size: usize) -> Vec<u8> {
    let mut raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
    for (index, chunk) in body.as_bytes().chunks(size).enumerate() {
        let extension = if index == 0 { ";name=value" } else { "" };
        raw.extend_from_slice(format!("{:X}{extension}\r\n", chunk.len()).as_bytes());
        raw.extend_from_slice(chunk);
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(b"0\r\nX-Trailer: done\r\n\r\n");
    raw
}

/// `body` as a `200` answer with its `Content-Length`.
fn whole(body: &str) -> Vec<u8> {
    let mut raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    raw.extend_from_slice(body.as_bytes());
    raw
}

fn send(url: String) -> Result<Vec<u8>, TransportError> {
    PlainHttp::new(WAIT)
        .send(&HttpRequest {
            method: "POST",
            url,
            headers: Vec::new(),
            body: br#"{"query":"{ myself { id } }"}"#.to_vec(),
        })
        .map(|answer| {
            assert_eq!(answer.status, 200);
            answer.body
        })
}

fn assert_malformed(result: Result<Vec<u8>, TransportError>, what: &str) {
    assert!(
        matches!(result, Err(TransportError::Malformed { .. })),
        "{what} is refused as malformed: {result:?}"
    );
}

/// Acceptance 1: a chunked body arrives whole, in chunks with sizes in either case, an
/// extension, the last chunk and a trailer.
#[test]
fn a_chunked_answer_arrives_whole() {
    let url = stub(|_| chunked(GPU_TYPES, 7));
    assert_eq!(
        send(url).expect("the chunked answer reads"),
        GPU_TYPES.as_bytes()
    );
    let url = raw_stub(
        b"HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\na\r\n0123456789\r\n1a;x=\"y\"\r\nabcdefghijklmnopqrstuvwxyz\r\n0\r\n\r\n",
    );
    assert_eq!(
        send(url).expect("the chunked answer reads"),
        b"0123456789abcdefghijklmnopqrstuvwxyz"
    );
}

/// The chunked coding wins over a `Content-Length` the answer also carries (RFC 9112 § 6.3).
#[test]
fn a_chunked_answer_with_a_content_length_is_read_by_its_chunks() {
    let url = raw_stub(
        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
    );
    assert_eq!(send(url).expect("the chunked answer reads"), b"hello");
}

/// Acceptance 1: a chunk size that is not a hex number is refused.
#[test]
fn a_bad_chunk_size_is_refused() {
    for raw in [
        &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhello\r\n0\r\n\r\n"[..],
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+5\r\nhello\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\r\nhello\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffffff\r\nhello\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nhello\r\n0\r\n\r\n",
    ] {
        assert_malformed(
            send(raw_stub(raw)),
            &format!("{:?}", String::from_utf8_lossy(raw)),
        );
    }
}

/// Acceptance 1: a body that ends inside a chunk, after a chunk without its CRLF or before its
/// last chunk is refused.
#[test]
fn a_chunked_body_that_ends_early_is_refused() {
    for raw in [
        &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\na\r\nhello"[..],
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhelloXY0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5",
    ] {
        assert_malformed(
            send(raw_stub(raw)),
            &format!("{:?}", String::from_utf8_lossy(raw)),
        );
    }
}

/// A transfer coding other than `chunked` alone is refused.
#[test]
fn a_transfer_coding_other_than_chunked_is_refused() {
    for raw in [
        &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nhello"[..],
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
    ] {
        assert_malformed(
            send(raw_stub(raw)),
            &format!("{:?}", String::from_utf8_lossy(raw)),
        );
    }
}

/// Acceptance 2: Runpod's `gpuTypes` answer in chunks, its other answers with a `Content-Length`
/// (as Runpod answered on 2026-11-29): the adapter checks the secret and lists the GPU types.
#[test]
fn runpod_lists_gpu_types_answered_chunked() {
    let url = stub(|body| {
        let query: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let query = query["query"].as_str().unwrap_or_default();
        if query.contains("gpuTypes") {
            chunked(GPU_TYPES, 64)
        } else if query.contains("endpoints") {
            whole(ENDPOINTS)
        } else if query.contains("myself") {
            whole(MYSELF)
        } else {
            b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n".to_vec()
        }
    });
    let settings = serde_json::json!({ "base_url": url });
    let settings = runpod::Settings::read(0, settings.as_object().expect("an object"))
        .expect("the settings read");
    let adapter = runpod::Runpod::new(settings, Arc::new(PlainHttp::new(WAIT)));
    let listing = adapter
        .verify(
            &[Contribution::Machines],
            Some(&Secret::new(SECRET_VALUE.to_owned())),
        )
        .expect("the adapter lists the chunked GPU types");
    let ids: Vec<&str> = listing
        .machines
        .iter()
        .map(|machine| machine.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "NVIDIA A100 80GB PCIe",
            "NVIDIA GeForce RTX 4090",
            "NVIDIA H100 80GB HBM3"
        ]
    );
    let rtx = &listing.machines[1];
    assert_eq!(rtx.name, "RTX 4090");
    assert_eq!(rtx.count, Some(8));
    assert_eq!(rtx.memory_gb, Some(24));
}
