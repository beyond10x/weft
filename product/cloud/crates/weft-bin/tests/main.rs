//! The one integration-test binary of weft-bin. Its presence also makes a workspace test build
//! build the `weft` binary itself, which `weft-testkit`'s `ControlHost` starts.

mod arguments {
    use std::process::Command;

    const WEFT: &str = env!("CARGO_BIN_EXE_weft");

    #[test]
    fn the_binary_refuses_to_start_without_a_state_file() {
        let output = Command::new(WEFT)
            .args(["--port", "0"])
            .output()
            .expect("the binary runs");
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("--state"), "{stderr}");
    }

    /// The setting `placement` of component `weft-control` is required (cloudspec 00cddb2): a
    /// start without `--placement`, or with a word that names no placement, is refused.
    #[test]
    fn the_binary_refuses_to_start_without_a_placement_it_serves() {
        for args in [
            &["--state", "state.db"][..],
            &["--state", "state.db", "--placement", "Mars"],
        ] {
            let output = Command::new(WEFT)
                .args(args)
                .args(["--port", "0"])
                .output()
                .expect("the binary runs");
            assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("--placement"), "{args:?}: {stderr}");
        }
    }
}

/// The union the host serves at `/openapi.json` is made on its first request, not at the start
/// (`story:test-step-under-load`), so whether the two generated documents join is checked here:
/// a schema, entity or path the two declare differently fails this build's tests.
mod contract {
    use weft_bin::contract::Contract;

    #[test]
    fn the_two_generated_documents_join_into_one_union() {
        let contract = Contract::new();
        let union = contract.union().unwrap_or_else(|error| panic!("{error}"));
        let union: serde_json::Value = serde_json::from_str(union).expect("the union is JSON");
        let paths = union["paths"].as_object().expect("paths");
        for path in ["/weft/commands/CreateTenant", "/weft/commands/CreateCloud"] {
            assert!(paths.contains_key(path), "the union lacks {path}");
        }
    }
}

/// `--docs-dir <dir>` serves a built documentation site under `/docs/`
/// (`story:control-host-serves-docs-site`); the two API documents keep their markdown answers, and
/// without the option `/docs` is answered as before. The site is a fixture written here.
mod docs_site {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use weft_server::{weft_api, weft_control};

    const WEFT: &str = env!("CARGO_BIN_EXE_weft");

    /// The bytes of the fixture's image: a PNG signature, which is not UTF-8.
    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0xff, 0x00];

    /// A directory of its own under cargo's temporary directory for integration tests, removed on
    /// drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
                "docs-site-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("the scratch directory is made");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A control host started with `args` on a state file in `scratch`; killed on drop.
    struct Host {
        child: Child,
        address: SocketAddr,
    }

    impl Host {
        fn start(scratch: &Scratch, args: &[&str]) -> Self {
            let mut child = Command::new(WEFT)
                .arg("--state")
                .arg(scratch.0.join("state.db"))
                .args(["--placement", "Hosts"])
                .args(["--port", "0"])
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("the binary starts");
            let mut line = String::new();
            BufReader::new(child.stdout.take().expect("stdout is piped"))
                .read_line(&mut line)
                .expect("stdout reads");
            let address = line
                .split_whitespace()
                .nth(1)
                .filter(|_| line.starts_with("listening "))
                .and_then(|address| address.parse().ok());
            let Some(address) = address else {
                let _ = child.kill();
                let output = child.wait_with_output().expect("the binary ends");
                panic!(
                    "no listening line ({line:?}): {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            };
            Self { child, address }
        }

        /// `GET path`: the status, the content type and the body.
        fn get(&self, path: &str) -> (u16, String, Vec<u8>) {
            self.get_accepting(path, None)
        }

        /// `GET path` with the header `Accept: <accept>` where one is given.
        fn get_accepting(&self, path: &str, accept: Option<&str>) -> (u16, String, Vec<u8>) {
            let accept = accept
                .map(|accept| format!("Accept: {accept}\r\n"))
                .unwrap_or_default();
            let mut stream = TcpStream::connect(self.address).expect("the host accepts");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("a read timeout");
            write!(
                stream,
                "GET {path} HTTP/1.1\r\nHost: weft\r\n{accept}Connection: close\r\n\r\n"
            )
            .expect("the request is sent");
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).expect("the answer reads");
            let end = answer
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .expect("the answer has a head");
            let head = String::from_utf8(answer[..end].to_vec()).expect("the head is text");
            let body = answer[end + 4..].to_vec();
            let status = head
                .split_whitespace()
                .nth(1)
                .and_then(|status| status.parse().ok())
                .expect("a status line");
            let content_type = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-type")
                        .then(|| value.trim().to_owned())
                })
                .unwrap_or_default();
            (status, content_type, body)
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the parent is made");
        std::fs::write(path, bytes).expect("the fixture file is written");
    }

    /// A built site as Docusaurus writes it with `trailingSlash: false`, in `<scratch>/site`,
    /// beside a `Cargo.toml` and a `secret.html` outside it that no request may reach.
    fn fixture(scratch: &Scratch) -> PathBuf {
        let site = scratch.0.join("site");
        write(
            &scratch.0.join("Cargo.toml"),
            b"[package]\nname = \"outside\"\n",
        );
        write(&scratch.0.join("secret.html"), b"<p>outside the site</p>");
        write(
            &site.join("index.html"),
            b"<html><p>fixture landing</p></html>",
        );
        write(
            &site.join("docs/getting-started.html"),
            b"<html><p>fixture getting started</p></html>",
        );
        write(
            &site.join("docs/concepts/index.html"),
            b"<html><p>fixture concepts</p></html>",
        );
        write(&site.join("assets/css/site.css"), b"body { margin: 0; }");
        write(&site.join("img/logo.png"), PNG);
        #[cfg(unix)]
        std::os::unix::fs::symlink(scratch.0.join("secret.html"), site.join("escape.html"))
            .expect("the escaping symlink is made");
        site
    }

    fn text(body: &[u8]) -> String {
        String::from_utf8_lossy(body).into_owned()
    }

    #[test]
    fn a_host_with_a_docs_dir_serves_the_site_under_docs() {
        let scratch = Scratch::new();
        let site = fixture(&scratch);
        let host = Host::start(&scratch, &["--docs-dir", site.to_str().expect("UTF-8")]);

        for path in ["/docs/", "/docs"] {
            let (status, content_type, body) = host.get(path);
            assert_eq!(status, 200, "{path}: {}", text(&body));
            assert_eq!(content_type, "text/html; charset=utf-8", "{path}");
            assert!(
                text(&body).contains("fixture landing"),
                "{path}: {}",
                text(&body)
            );
        }

        let (status, content_type, body) = host.get("/docs/docs/getting-started");
        assert_eq!(status, 200, "{}", text(&body));
        assert_eq!(content_type, "text/html; charset=utf-8");
        assert!(text(&body).contains("fixture getting started"));

        for path in ["/docs/docs/concepts", "/docs/docs/concepts/"] {
            let (status, _, body) = host.get(path);
            assert_eq!(status, 200, "{path}: {}", text(&body));
            assert!(text(&body).contains("fixture concepts"), "{path}");
        }

        let (status, content_type, body) = host.get("/docs/assets/css/site.css");
        assert_eq!(status, 200);
        assert_eq!(content_type, "text/css; charset=utf-8");
        assert_eq!(body, b"body { margin: 0; }");

        let (status, content_type, body) = host.get("/docs/img/logo.png");
        assert_eq!(status, 200);
        assert_eq!(content_type, "image/png");
        assert_eq!(body, PNG, "binary bytes arrive unchanged");

        let (status, content_type, body) = host.get("/docs/weft-api");
        assert_eq!(status, 200);
        assert_eq!(content_type, "text/markdown; charset=utf-8");
        assert_eq!(text(&body), weft_api::DOCS);
        let (status, _, body) = host.get("/docs/weft-control");
        assert_eq!(status, 200);
        assert_eq!(text(&body), weft_control::DOCS);

        for path in [
            "/docs/../Cargo.toml",
            "/docs/../secret.html",
            "/docs/%2e%2e/Cargo.toml",
            "/docs/..%2fCargo.toml",
            "/docs/docs/../../Cargo.toml",
            &format!("/docs/{}", scratch.0.join("Cargo.toml").display()),
            "/docs/escape",
            "/docs/escape.html",
            "/docs/missing",
            "/docs/img",
        ] {
            let (status, _, body) = host.get(path);
            assert_eq!(status, 404, "{path}: {}", text(&body));
            assert!(!text(&body).contains("outside"), "{path}: {}", text(&body));
        }
    }

    #[test]
    fn a_host_without_a_docs_dir_answers_docs_with_the_markdown_of_both_documents() {
        let scratch = Scratch::new();
        let host = Host::start(&scratch, &[]);
        let (status, content_type, body) = host.get("/docs");
        assert_eq!(status, 200);
        assert_eq!(content_type, "text/markdown; charset=utf-8");
        assert_eq!(
            text(&body),
            format!("{}\n\n{}", weft_api::DOCS, weft_control::DOCS)
        );
        let (status, _, body) = host.get("/docs/weft-api");
        assert_eq!(status, 200);
        assert_eq!(text(&body), weft_api::DOCS);
    }

    /// What a browser sends in `Accept`.
    const BROWSER: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";

    /// The three routes of the two documents, each with its Markdown.
    fn documents() -> [(&'static str, String); 3] {
        [
            (
                "/docs",
                format!("{}\n\n{}", weft_api::DOCS, weft_control::DOCS),
            ),
            ("/docs/weft-api", weft_api::DOCS.to_owned()),
            ("/docs/weft-control", weft_control::DOCS.to_owned()),
        ]
    }

    /// The domain pages of the generated documentation: the route each is served at and the
    /// Markdown line that names its domain (`` `weft.access` is one of weft's bounded contexts``).
    fn domain_pages() -> Vec<(String, String)> {
        weft_api::DOCS
            .lines()
            .chain(weft_control::DOCS.lines())
            .filter(|line| line.contains("` is one of weft's bounded contexts"))
            .map(|line| {
                let domain = line
                    .strip_prefix('`')
                    .and_then(|rest| rest.split('`').next())
                    .expect("the line starts with the domain");
                (
                    format!("/docs/{}", domain.replace('.', "-")),
                    line.to_owned(),
                )
            })
            .collect()
    }

    /// The value of every `href` attribute of `html`.
    fn hrefs(html: &str) -> Vec<String> {
        html.split("href=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .map(|href| href.replace("&amp;", "&"))
            .collect()
    }

    /// `GET /docs` (and each document alone) from a browser: HTML rendered from the Markdown,
    /// with every heading of it, no script or style from elsewhere, and links that each answer
    /// `200` on this host and land on an `id` of the page they name.
    #[test]
    fn a_browser_gets_the_docs_as_html_whose_every_link_answers() {
        let scratch = Scratch::new();
        let host = Host::start(&scratch, &[]);
        let mut targets = std::collections::BTreeMap::<String, Vec<String>>::new();
        let mut sources: Vec<(String, String)> = documents()
            .into_iter()
            .map(|(path, markdown)| (path.to_owned(), markdown))
            .collect();
        for (route, _) in domain_pages() {
            let (_, _, body) = host.get_accepting(&route, Some("text/markdown"));
            sources.push((route, text(&body)));
        }
        for (path, markdown) in &sources {
            let path = path.as_str();
            let (status, content_type, body) = host.get_accepting(path, Some(BROWSER));
            assert_eq!(status, 200, "{path}");
            assert_eq!(content_type, "text/html; charset=utf-8", "{path}");
            let html = text(&body);
            assert!(html.starts_with("<!DOCTYPE html>"), "{path}");
            assert!(html.contains("<h1"), "{path}: no <h1>");
            for title in markdown.lines().filter_map(|line| line.strip_prefix("# ")) {
                assert!(
                    html.contains(&format!(">{title}</h1>")),
                    "{path}: the heading `{title}` is not rendered"
                );
            }
            for outside in ["<script", "<link", "<img", "<iframe", "<object", "<embed"] {
                assert!(
                    !html.contains(outside),
                    "{path}: the page holds `{outside}`"
                );
            }
            let (head, _) = html.split_once("<body").expect("the page has a body");
            assert_eq!(html.matches("<style").count(), 1, "{path}: one stylesheet");
            for outside in ["@import", "url("] {
                assert!(
                    !head.contains(outside),
                    "{path}: the stylesheet holds `{outside}`"
                );
            }
            for href in hrefs(&html) {
                assert!(
                    !href.contains(".md"),
                    "{path}: a link to a Markdown file is left: {href}"
                );
                let (page, fragment) = match href.split_once('#') {
                    Some((page, fragment)) => (page.to_owned(), Some(fragment.to_owned())),
                    None => (href.clone(), None),
                };
                if page.is_empty() {
                    let fragment = fragment.expect("an empty link has a fragment");
                    assert!(
                        html.contains(&format!("id=\"{fragment}\"")),
                        "{path}: #{fragment} names no heading of the page"
                    );
                    continue;
                }
                assert!(
                    page == "/docs" || page.starts_with("/docs/"),
                    "{path}: {href} is not a docs route of the host"
                );
                targets.entry(page).or_default().extend(fragment);
            }
        }
        assert!(
            targets.contains_key("/docs/weft-scope") && targets.contains_key("/docs"),
            "{:?}",
            targets.keys().collect::<Vec<_>>()
        );
        for (page, fragments) in &targets {
            let (status, content_type, body) = host.get_accepting(page, Some(BROWSER));
            assert_eq!(status, 200, "{page}: {}", text(&body));
            assert_eq!(content_type, "text/html; charset=utf-8", "{page}");
            let html = text(&body);
            for fragment in fragments {
                assert!(
                    html.contains(&format!("id=\"{fragment}\"")),
                    "{page}#{fragment} names no heading of {page}"
                );
            }
        }
    }

    /// A tool that asks for Markdown, or does not ask for HTML, gets the Markdown verbatim.
    #[test]
    fn a_tool_gets_the_docs_as_markdown() {
        let scratch = Scratch::new();
        let host = Host::start(&scratch, &[]);
        for accept in [
            Some("text/markdown"),
            None,
            Some("*/*"),
            Some("application/json"),
            Some("text/markdown, text/html;q=0.5"),
            Some("text/html;q=0"),
        ] {
            for (path, markdown) in documents() {
                let (status, content_type, body) = host.get_accepting(path, accept);
                assert_eq!(status, 200, "{path} {accept:?}");
                assert_eq!(
                    content_type, "text/markdown; charset=utf-8",
                    "{path} {accept:?}"
                );
                assert!(
                    text(&body) == markdown,
                    "{path} {accept:?}: not the Markdown"
                );
            }
        }
    }

    /// Every domain page the documents link to has a route of its own, in Markdown and HTML;
    /// a host with a documentation site keeps them.
    #[test]
    fn every_domain_page_has_a_route_of_its_own() {
        let scratch = Scratch::new();
        let site = fixture(&scratch);
        let pages = domain_pages();
        assert!(pages.len() > 20, "{pages:?}");
        for args in [&[][..], &["--docs-dir", site.to_str().expect("UTF-8")]] {
            let host = Host::start(&scratch, args);
            for (route, line) in &pages {
                let (status, content_type, body) = host.get_accepting(route, Some("text/markdown"));
                assert_eq!(status, 200, "{args:?} {route}: {}", text(&body));
                assert_eq!(content_type, "text/markdown; charset=utf-8", "{route}");
                let markdown = text(&body);
                assert!(markdown.contains(line.as_str()), "{route}: not its page");
                assert_eq!(
                    markdown
                        .matches(" is one of weft's bounded contexts")
                        .count(),
                    1,
                    "{route}: more than one page"
                );
                assert!(
                    weft_api::DOCS.contains(markdown.trim())
                        || weft_control::DOCS.contains(markdown.trim()),
                    "{route}: not a part of the generated Markdown"
                );
                let (status, content_type, _) = host.get_accepting(route, Some(BROWSER));
                assert_eq!(status, 200, "{args:?} {route}");
                assert_eq!(content_type, "text/html; charset=utf-8", "{route}");
            }
            let (status, _, _) = host.get_accepting("/docs/weft-no-such-domain", Some(BROWSER));
            assert_eq!(status, 404, "{args:?}");
        }
    }

    #[test]
    fn the_binary_refuses_a_docs_dir_that_is_not_a_directory() {
        let scratch = Scratch::new();
        let missing = scratch.0.join("no-such-site");
        let output = Command::new(WEFT)
            .arg("--state")
            .arg(scratch.0.join("state.db"))
            .args(["--placement", "Hosts"])
            .arg("--docs-dir")
            .arg(&missing)
            .output()
            .expect("the binary runs");
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--docs-dir") && stderr.contains("no-such-site"),
            "{stderr}"
        );
        assert!(
            !scratch.0.join("state.db").exists(),
            "no state file is made"
        );
    }
}

/// Where the caller header is trusted, the host listens on loopback only.
mod listen {
    use weft_bin::listen_addresses;

    #[test]
    fn a_trusting_build_refuses_an_address_that_is_not_loopback() {
        let refused = listen_addresses("0.0.0.0", 0, true).expect_err("0.0.0.0 is refused");
        assert!(refused.contains("loopback only"), "{refused}");
        assert!(listen_addresses("127.0.0.1", 0, true).is_ok());
    }

    #[test]
    fn a_build_that_trusts_no_header_listens_where_it_is_told() {
        assert!(listen_addresses("0.0.0.0", 0, false).is_ok());
    }
}

/// The keys of a secret: AddSecretVersion, GrantSecret and GrantPlatformSecret on the ports, and
/// a row stored before keys (`story:container-secret-keys-spec`).
mod secret_keys;

/// `Link.from_port`: AddLink, the view FormationLinks and a link row stored before the field
/// (`story:container-network-spec`).
mod link_from_port;
