//! The documentation site the control host serves under `/docs/` when it is started with
//! `--docs-dir <dir>` (`story:control-host-serves-docs-site`): the files of a built site, as
//! Docusaurus writes them with `trailingSlash: false` and `baseUrl` `/docs/`.
//!
//! - `/docs` and `/docs/` answer `index.html`;
//! - `/docs/<path>` answers the file `<path>`, else `<path>.html`, else `<path>/index.html`;
//!   `/docs/<path>/` answers `<path>/index.html`;
//! - the content type follows the file's extension ([`content_type`]);
//! - a path that leaves the directory (a `..` or `.` segment, an empty segment, so no absolute
//!   path, a symbolic link to a file outside it), a file that does not exist and a directory
//!   without `index.html` are answered `404`.
//!
//! `/docs/weft-api` and `/docs/weft-control` are not the site's: they keep their markdown answers
//! ([`crate::contract`]). Without `--docs-dir` the site is not consulted and `/docs` is the
//! contract's markdown, as before.

use std::path::{Path, PathBuf};

use weft_server::http::{self, Request, Response};

use crate::Reply;

/// The path the site is served under.
pub const PREFIX: &str = "/docs";

/// The paths under [`PREFIX`] the contract answers, with or without a site.
const CONTRACT_PATHS: [&str; 2] = ["/docs/weft-api", "/docs/weft-control"];

/// A built documentation site in a directory.
#[derive(Debug)]
pub struct Site {
    /// The directory, with every symbolic link resolved.
    root: PathBuf,
}

impl Site {
    /// The site in the directory `dir`.
    ///
    /// # Errors
    ///
    /// `dir` does not exist or is not a directory.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let root = dir
            .canonicalize()
            .map_err(|error| format!("--docs-dir {}: {error}", dir.display()))?;
        if !root.is_dir() {
            return Err(format!("--docs-dir {}: not a directory", dir.display()));
        }
        Ok(Self { root })
    }

    /// The answer to `request` where its path is the site's: `/docs` or under `/docs/`, except
    /// the contract's documents.
    pub fn answer(&self, request: &Request) -> Option<Reply> {
        let rest = request.path.strip_prefix(PREFIX)?;
        if !(rest.is_empty() || rest.starts_with('/'))
            || CONTRACT_PATHS.contains(&request.path.as_str())
        {
            return None;
        }
        if request.method != "GET" {
            return Some(http::method_not_allowed("GET").into());
        }
        Some(match self.file(rest) {
            Some((path, body)) => Reply {
                status: 200,
                content_type: content_type(&path),
                body,
            },
            None => Response::refusal(
                404,
                &format!("the documentation site holds no page at `{}`", request.path),
            )
            .into(),
        })
    }

    /// The file `rest` (the request path after [`PREFIX`]) names inside the directory, and its
    /// bytes; `None` where it names none, or one outside the directory.
    fn file(&self, rest: &str) -> Option<(PathBuf, Vec<u8>)> {
        let decoded = percent_decoded(rest)?;
        let inner = decoded.strip_prefix('/').unwrap_or(&decoded);
        let (inner, directory) = match inner.strip_suffix('/') {
            Some(inner) => (inner, true),
            None => (inner, inner.is_empty()),
        };
        let safe =
            |segment: &str| !matches!(segment, "" | "." | "..") && !segment.contains(['\0', '\\']);
        if !inner.is_empty() && !inner.split('/').all(safe) {
            return None;
        }
        let candidates = if directory {
            vec![Path::new(inner).join("index.html")]
        } else {
            vec![
                PathBuf::from(inner),
                PathBuf::from(format!("{inner}.html")),
                Path::new(inner).join("index.html"),
            ]
        };
        candidates.into_iter().find_map(|candidate| {
            let real = self.root.join(candidate).canonicalize().ok()?;
            if !real.starts_with(&self.root) || !real.is_file() {
                return None;
            }
            let body = std::fs::read(&real).ok()?;
            Some((real, body))
        })
    }
}

/// The content type of the file at `path`, by its extension.
pub fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("ico") => "image/x-icon",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml",
        _ => "application/octet-stream",
    }
}

/// `text` with every `%XX` escape decoded; `None` where an escape is not two hexadecimal digits
/// or the bytes are not UTF-8.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = char::from(*bytes.get(index + 1)?).to_digit(16)?;
            let low = char::from(*bytes.get(index + 2)?).to_digit(16)?;
            out.push(u8::try_from(high * 16 + low).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}
