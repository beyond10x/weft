//! The chunked transfer coding of HTTP/1.1 (RFC 9112 § 7.1), read from an answer already in
//! memory: the one decoder of this crate, used by the provider HTTP client
//! ([`crate::providers::http`]) and the host-process client ([`crate::local::host_process`]).

/// The bytes of the chunks of `rest`, the body of an answer in the chunked coding: each chunk a
/// size in hex (an extension after `;` skipped), its bytes and CRLF; the chunk of size 0 ends it,
/// and the trailer lines after it are not read.
///
/// # Errors
///
/// A chunk size that is not a hex number, a chunk that does not end in CRLF, or a body that ends
/// before its last chunk.
pub(crate) fn decode(mut rest: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();
    loop {
        let end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or("the chunked body ends early")?;
        let size = size(&rest[..end]).ok_or("a chunk size that is not a hex number")?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Ok(body);
        }
        let needed = size
            .checked_add(2)
            .ok_or("a chunk size that is not a hex number")?;
        if rest.len() < needed {
            return Err("the chunked body ends inside a chunk");
        }
        if &rest[size..needed] != b"\r\n" {
            return Err("a chunk that does not end in CRLF");
        }
        body.extend_from_slice(&rest[..size]);
        rest = &rest[needed..];
    }
}

/// The size of the chunk-size line `line`: hex digits only, before an optional `;` extension and
/// the blanks around it.
fn size(line: &[u8]) -> Option<usize> {
    let digits = line.split(|&byte| byte == b';').next()?;
    let digits = std::str::from_utf8(digits)
        .ok()?
        .trim_matches(|c| c == ' ' || c == '\t');
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    usize::from_str_radix(digits, 16).ok()
}
