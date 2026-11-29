//! The documentation the control host answers under `/docs` (`story:control-host-docs-html`):
//! the generated Markdown of both surfaces, as Markdown for a tool and as HTML for a browser.
//!
//! - Routes: `/docs` (both documents, one after the other), `/docs/weft-api` and
//!   `/docs/weft-control` (each alone), and one route per domain page of the two documents,
//!   `/docs/<domain with `.` as `-`>` (`/docs/weft-access`), which is the file name the generated
//!   Markdown links to without its `.md`. A page starts at the generated comment
//!   (`<!--\ngenerated from`) and names its domain in the line `` `weft.access` is one of weft's
//!   bounded contexts``.
//! - A request whose `Accept` prefers `text/html` over `text/markdown` (and gives it a quality
//!   above 0) is answered HTML rendered from the same Markdown; any other request is answered the
//!   Markdown verbatim, typed [`http::MARKDOWN`].
//! - In the HTML, a link to a domain page (`weft-scope.md#scope`) goes to its route, or to its
//!   section where the page is part of the same answer; `../index.md` goes to `/docs`; a link to
//!   a page the host does not serve (`../interactions.md`, a domain neither surface documents)
//!   and a link with a scheme other than `http`, `https` and `mailto` keep their text and lose
//!   the link. Every heading gets the GitHub-style id the generated anchors use; where several
//!   pages make one answer, each id and each in-page link carries its page's name. Raw HTML in
//!   the Markdown is shown as text, an image as its text, and the page carries its own small
//!   stylesheet: it loads no script and no style from anywhere.

use std::collections::HashMap;
use std::sync::OnceLock;

use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};
use weft_server::http::{self, Request};
use weft_server::{weft_api, weft_control};

/// The media type of the HTML answer.
pub const HTML: &str = "text/html; charset=utf-8";

/// The route of both documents.
pub const ROOT: &str = "/docs";

/// The line that opens every generated page.
const PAGE_START: &str = "<!--\ngenerated from";

/// What a domain page's naming line ends with, after the domain in backticks.
const DOMAIN_LINE: &str = "` is one of weft's bounded contexts";

/// The stylesheet of every HTML answer.
const STYLE: &str = "\
:root{color-scheme:light dark;--fg:#1d2125;--bg:#fff;--muted:#5d6670;--line:#d8dde3;--code:#f2f4f6;--link:#0b5cad}\
@media (prefers-color-scheme:dark){:root{--fg:#e6e8eb;--bg:#16181b;--muted:#a3abb4;--line:#33383e;--code:#22262b;--link:#7cb7ff}}\
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.55 system-ui,sans-serif}\
header{border-bottom:1px solid var(--line);padding:.6rem 1rem}\
header a{margin-right:1rem}\
main{max-width:56rem;margin:0 auto;padding:1rem}\
a{color:var(--link)}\
code,pre{font-family:ui-monospace,monospace;font-size:.9em;background:var(--code);border-radius:3px}\
code{padding:.1em .3em}\
pre{padding:.75rem;overflow-x:auto}\
pre code{padding:0;background:none}\
table{border-collapse:collapse;display:block;overflow-x:auto}\
th,td{border:1px solid var(--line);padding:.3rem .5rem;text-align:left;vertical-align:top}\
h1{border-bottom:1px solid var(--line);padding-bottom:.3rem}\
section+section{margin-top:3rem}\
nav.pages ul{columns:14rem;padding-left:1.2rem}\
.muted{color:var(--muted)}";

/// One domain page of the generated Markdown.
#[derive(Debug)]
pub struct Page {
    /// The route: `/docs/weft-access`.
    pub route: String,
    /// The page's name, the route after `/docs/`: `weft-access`.
    pub name: String,
    /// Its `# ` heading.
    pub title: String,
    /// Its Markdown, verbatim.
    pub markdown: &'static str,
}

/// What one route answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    Both,
    Api,
    Control,
    Page(usize),
}

/// The routes under `/docs` and their answers, each HTML answer rendered once.
pub struct Docs {
    both: String,
    api: Vec<usize>,
    control: Vec<usize>,
    pages: Vec<Page>,
    /// Pages by name.
    names: HashMap<String, usize>,
    /// The parts of each document that precede its first page, if any.
    preludes: [&'static str; 2],
    html: HashMap<View, OnceLock<String>>,
}

/// The documentation of this build, split once.
pub fn docs() -> &'static Docs {
    static DOCS: OnceLock<Docs> = OnceLock::new();
    DOCS.get_or_init(Docs::new)
}

impl Docs {
    fn new() -> Self {
        let mut pages = Vec::new();
        let (api_prelude, api_pages) = split(weft_api::DOCS);
        let (control_prelude, control_pages) = split(weft_control::DOCS);
        let mut api = Vec::new();
        let mut control = Vec::new();
        for (into, found) in [(&mut api, api_pages), (&mut control, control_pages)] {
            for page in found {
                into.push(pages.len());
                pages.push(page);
            }
        }
        let names = pages
            .iter()
            .enumerate()
            .map(|(index, page)| (page.name.clone(), index))
            .collect();
        let mut html = HashMap::new();
        for view in [View::Both, View::Api, View::Control]
            .into_iter()
            .chain((0..pages.len()).map(View::Page))
        {
            html.insert(view, OnceLock::new());
        }
        Self {
            both: format!("{}\n\n{}", weft_api::DOCS, weft_control::DOCS),
            api,
            control,
            pages,
            names,
            preludes: [api_prelude, control_prelude],
            html,
        }
    }

    /// The domain pages, the pages of `weft-api` first.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// Whether `path` is one of the routes.
    pub fn serves(&self, path: &str) -> bool {
        self.view(path).is_some()
    }

    fn view(&self, path: &str) -> Option<View> {
        match path {
            ROOT => Some(View::Both),
            "/docs/weft-api" => Some(View::Api),
            "/docs/weft-control" => Some(View::Control),
            _ => path
                .strip_prefix("/docs/")
                .and_then(|name| self.names.get(name))
                .map(|index| View::Page(*index)),
        }
    }

    /// The answer to `GET path`, by what `request` accepts: its content type and body. `None`
    /// where `path` is not a route.
    pub fn answer(&self, path: &str, request: &Request) -> Option<(&'static str, &str)> {
        let view = self.view(path)?;
        Some(if wants_html(request) {
            let html = self.html[&view].get_or_init(|| self.render(view));
            (HTML, html.as_str())
        } else {
            (http::MARKDOWN, self.markdown(view))
        })
    }

    fn markdown(&self, view: View) -> &str {
        match view {
            View::Both => &self.both,
            View::Api => weft_api::DOCS,
            View::Control => weft_control::DOCS,
            View::Page(index) => self.pages[index].markdown,
        }
    }

    /// The HTML page of `view`.
    fn render(&self, view: View) -> String {
        let (title, preludes, pages): (&str, Vec<&str>, Vec<usize>) = match view {
            View::Both => (
                "weft control host",
                self.preludes.to_vec(),
                self.api.iter().chain(&self.control).copied().collect(),
            ),
            View::Api => ("weft-api", vec![self.preludes[0]], self.api.clone()),
            View::Control => ("weft-control", vec![self.preludes[1]], self.control.clone()),
            View::Page(index) => (&self.pages[index].title, Vec::new(), vec![index]),
        };
        let combined = !matches!(view, View::Page(_));
        let mut body = String::new();
        if combined {
            body.push_str("<nav class=\"pages\"><p class=\"muted\">Domains of this page; each alone at its own route.</p><ul>");
            for index in &pages {
                let page = &self.pages[*index];
                body.push_str(&format!(
                    "<li><a href=\"#{name}\">{title}</a> (<a href=\"{route}\">alone</a>)</li>",
                    name = escape(&page.name),
                    title = escape(&page.title),
                    route = escape(&page.route),
                ));
            }
            body.push_str("</ul></nav>");
        }
        for prelude in preludes.into_iter().filter(|text| !text.trim().is_empty()) {
            body.push_str(&self.html_of(prelude, None, &pages));
        }
        for index in &pages {
            let page = &self.pages[*index];
            if combined {
                body.push_str(&format!("<section id=\"{}\">", escape(&page.name)));
                body.push_str(&self.html_of(page.markdown, Some(&page.name), &pages));
                body.push_str("</section>");
            } else {
                body.push_str(&self.html_of(page.markdown, None, &pages));
            }
        }
        format!(
            "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
             <title>{title} · documentation</title><style>{STYLE}</style></head>\
             <body><header><a href=\"{ROOT}\">All</a><a href=\"/docs/weft-api\">weft-api</a>\
             <a href=\"/docs/weft-control\">weft-control</a></header><main>{body}</main></body></html>\n",
            title = escape(title),
        )
    }

    /// The HTML of `markdown`. `prefix` is the page's name where several pages make one answer:
    /// every id and in-page link then starts with it. `shown` are the pages of the answer.
    fn html_of(&self, markdown: &str, prefix: Option<&str>, shown: &[usize]) -> String {
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
        let mut events: Vec<Event<'_>> = Vec::new();
        let mut ids: HashMap<String, usize> = HashMap::new();
        let mut heading: Option<(Tag<'_>, Vec<Event<'_>>)> = None;
        let mut html_block: Option<String> = None;
        let mut dropped_links = Vec::new();
        for event in Parser::new_ext(markdown, options) {
            if let Some(block) = html_block.as_mut() {
                match event {
                    Event::Html(text) | Event::Text(text) => block.push_str(&text),
                    Event::End(TagEnd::HtmlBlock) => {
                        let block = html_block.take().unwrap_or_default();
                        if !block.trim_start().starts_with("<!--") {
                            events.push(Event::Start(Tag::CodeBlock(
                                pulldown_cmark::CodeBlockKind::Indented,
                            )));
                            events.push(Event::Text(block.into()));
                            events.push(Event::End(TagEnd::CodeBlock));
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let event = match event {
                Event::Start(Tag::HtmlBlock) => {
                    html_block = Some(String::new());
                    continue;
                }
                Event::Html(text) | Event::InlineHtml(text) => {
                    if text.trim_start().starts_with("<!--") {
                        continue;
                    }
                    Event::Text(text)
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => match self.target(&dest_url, prefix, shown) {
                    Some(dest) => {
                        dropped_links.push(false);
                        Event::Start(Tag::Link {
                            link_type: if matches!(link_type, LinkType::Autolink) {
                                LinkType::Autolink
                            } else {
                                LinkType::Inline
                            },
                            dest_url: dest.into(),
                            title,
                            id,
                        })
                    }
                    None => {
                        dropped_links.push(true);
                        continue;
                    }
                },
                Event::End(TagEnd::Link) => {
                    if dropped_links.pop().unwrap_or(false) {
                        continue;
                    }
                    Event::End(TagEnd::Link)
                }
                Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => continue,
                other => other,
            };
            match (&mut heading, event) {
                (None, Event::Start(tag @ Tag::Heading { .. })) => {
                    heading = Some((tag, Vec::new()))
                }
                (Some(_), Event::End(TagEnd::Heading(level))) => {
                    let (tag, inner) = heading.take().expect("a heading is open");
                    let text: String = inner
                        .iter()
                        .filter_map(|event| match event {
                            Event::Text(text) | Event::Code(text) => Some(text.as_ref()),
                            _ => None,
                        })
                        .collect();
                    let slug = slug(&text);
                    let seen = ids.entry(slug.clone()).or_insert(0);
                    let unique = if *seen == 0 {
                        slug
                    } else {
                        format!("{slug}-{seen}")
                    };
                    *seen += 1;
                    let id = match prefix {
                        Some(prefix) => format!("{prefix}-{unique}"),
                        None => unique,
                    };
                    let Tag::Heading {
                        level: open,
                        classes,
                        attrs,
                        ..
                    } = tag
                    else {
                        unreachable!("only a heading is held")
                    };
                    events.push(Event::Start(Tag::Heading {
                        level: open,
                        id: Some(CowStr::from(id)),
                        classes,
                        attrs,
                    }));
                    events.extend(inner);
                    events.push(Event::End(TagEnd::Heading(level)));
                }
                (Some((_, inner)), event) => inner.push(event),
                (None, event) => events.push(event),
            }
        }
        let mut out = String::with_capacity(markdown.len() * 3 / 2);
        pulldown_cmark::html::push_html(&mut out, events.into_iter());
        out
    }

    /// Where a link to `dest` in a page goes on this host; `None` where it goes nowhere the host
    /// serves, so the link keeps only its text. `prefix` and `shown` as in [`Docs::html_of`].
    fn target(&self, dest: &str, prefix: Option<&str>, shown: &[usize]) -> Option<String> {
        if let Some(fragment) = dest.strip_prefix('#') {
            return Some(match prefix {
                Some(prefix) => format!("#{prefix}-{fragment}"),
                None => dest.to_owned(),
            });
        }
        if let Some((scheme, _)) = dest.split_once(':') {
            if !scheme.contains(['/', '#', '?']) {
                let scheme = scheme.to_ascii_lowercase();
                return matches!(scheme.as_str(), "http" | "https" | "mailto")
                    .then(|| dest.to_owned());
            }
        }
        let (path, fragment) = match dest.split_once('#') {
            Some((path, fragment)) => (path, Some(fragment)),
            None => (dest, None),
        };
        let path = path.strip_prefix("./").unwrap_or(path);
        if matches!(path, "../index.md" | "index.md") {
            return Some(ROOT.to_owned());
        }
        let name = path
            .strip_suffix(".md")
            .filter(|name| !name.contains('/'))?;
        let index = *self.names.get(name)?;
        let page = &self.pages[index];
        if prefix.is_some() && shown.contains(&index) {
            return Some(match fragment {
                Some(fragment) => format!("#{name}-{fragment}"),
                None => format!("#{name}"),
            });
        }
        Some(match fragment {
            Some(fragment) => format!("{}#{fragment}", page.route),
            None => page.route.clone(),
        })
    }
}

/// The text of `docs` before its first page, and its pages that name a domain; a page that
/// names none stays out of the routes.
fn split(docs: &'static str) -> (&'static str, Vec<Page>) {
    let mut starts: Vec<usize> = docs
        .match_indices(PAGE_START)
        .map(|(at, _)| at)
        .filter(|at| *at == 0 || docs.as_bytes()[at - 1] == b'\n')
        .collect();
    let prelude = &docs[..starts.first().copied().unwrap_or(docs.len())];
    starts.push(docs.len());
    let pages = starts
        .windows(2)
        .filter_map(|window| {
            let markdown = &docs[window[0]..window[1]];
            let domain = markdown.lines().find_map(|line| {
                let (domain, _) = line.strip_prefix('`')?.split_once(DOMAIN_LINE)?;
                (!domain.is_empty() && !domain.contains('`')).then_some(domain)
            })?;
            let title = markdown
                .lines()
                .find_map(|line| line.strip_prefix("# "))
                .unwrap_or(domain)
                .trim()
                .to_owned();
            let name = domain.replace('.', "-");
            Some(Page {
                route: format!("/docs/{name}"),
                name,
                title,
                markdown,
            })
        })
        .collect();
    (prelude, pages)
}

/// Whether `request` prefers HTML: the quality its `Accept` gives `text/html` is above 0 and
/// above the one it gives `text/markdown`. A wildcard counts for neither.
pub fn wants_html(request: &Request) -> bool {
    let mut html = 0.0_f32;
    let mut markdown = 0.0_f32;
    let ranges = request
        .headers
        .iter()
        .filter(|(name, _)| name == "accept")
        .flat_map(|(_, value)| value.split(','));
    for range in ranges {
        let mut parts = range.split(';');
        let media = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let quality = parts
            .filter_map(|parameter| {
                let (name, value) = parameter.split_once('=')?;
                name.trim()
                    .eq_ignore_ascii_case("q")
                    .then(|| value.trim().parse::<f32>().ok())?
            })
            .next()
            .unwrap_or(1.0);
        match media.as_str() {
            "text/html" => html = html.max(quality),
            "text/markdown" => markdown = markdown.max(quality),
            _ => {}
        }
    }
    html > 0.0 && html > markdown
}

/// The GitHub-style anchor of a heading's text: lower case, letters, digits, `-` and `_` kept,
/// each space a `-`, everything else dropped.
fn slug(text: &str) -> String {
    text.trim()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// `text` safe inside an HTML element or a quoted attribute.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}
