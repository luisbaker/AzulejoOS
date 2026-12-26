// SPDX-License-Identifier: MIT
//! Pure-Rust HTML-to-blocks parser and pluggable `WebEngine` trait.

use std::{collections::HashMap, process::Command};

/// A single rendered content block extracted from an HTML document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageBlock {
    Heading { level: u8, text: String },
    Paragraph { text: String },
    ListItem { text: String },
    Link { text: String, href: String },
}

impl PageBlock {
    pub fn text(&self) -> &str {
        match self {
            Self::Heading { text, .. }
            | Self::Paragraph { text }
            | Self::ListItem { text }
            | Self::Link { text, .. } => text,
        }
    }
}

/// Parsed representation of an HTML page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedPage {
    pub title: String,
    pub blocks: Vec<PageBlock>,
}

/// Successful HTTP/HTTPS fetch response from a `WebEngine`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchResult {
    pub final_url: String,
    pub status_code: u16,
    pub content_type: String,
    pub body: String,
}

/// Structured page-load errors that the UI can present cleanly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    Offline(String),
    Certificate(String),
    Network(String),
    HttpStatus(u16, String),
    TooLarge,
}

/// Pluggable web-fetching engine.
///
/// `CurlEngine` provides lightweight HTTPS fetching today; future engines such
/// as Servo or Gecko can implement this same boundary.
pub trait WebEngine: Send + Sync {
    fn fetch(&self, url: &str) -> Result<FetchResult, FetchError>;
}

/// Lightweight HTTPS engine backed by `curl` with strict TLS verification.
#[derive(Default)]
pub struct CurlEngine;

const CURL_META_MARKER: &str = "\n__AZULEJO_META__\n";

impl WebEngine for CurlEngine {
    fn fetch(&self, url: &str) -> Result<FetchResult, FetchError> {
        let output = Command::new("curl")
            .args([
                "-sSL",
                // A page must never reach the phone's own files.
                "--proto",
                "=http,https",
                "--max-time",
                "15",
                "--max-filesize",
                "2097152",
                "-A",
                "AzulejoBrowser/0.2",
                "-w",
                "\n__AZULEJO_META__\n%{http_code}\n%{url_effective}\n%{content_type}",
                "--",
                url,
            ])
            .output()
            .map_err(|e| FetchError::Network(e.to_string()))?;

        if !output.status.success() {
            let code = output.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(match code {
                6 | 7 => FetchError::Offline(stderr),
                35 | 51 | 58 | 60 | 77 | 83 => FetchError::Certificate(stderr),
                63 => FetchError::TooLarge,
                _ => FetchError::Network(if stderr.is_empty() {
                    format!("exit code {code}")
                } else {
                    stderr
                }),
            });
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let (body, meta) = raw
            .rsplit_once(CURL_META_MARKER)
            .ok_or_else(|| FetchError::Network("incomplete response".into()))?;
        let mut lines = meta.lines();
        let status_code = lines
            .next()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(200);
        let final_url = lines
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(url)
            .to_string();
        let content_type = lines.next().map(str::trim).unwrap_or("text/html").to_string();

        if status_code >= 400 {
            return Err(FetchError::HttpStatus(status_code, final_url));
        }

        Ok(FetchResult {
            final_url,
            status_code,
            content_type,
            body: body.to_string(),
        })
    }
}

/// Deterministic in-memory engine for offline unit and UI tests.
#[derive(Default)]
pub struct MockEngine {
    responses: HashMap<String, Result<FetchResult, FetchError>>,
}

impl MockEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_page(&mut self, url: impl Into<String>, html: impl Into<String>) -> &mut Self {
        let u = url.into();
        self.responses.insert(
            u.clone(),
            Ok(FetchResult {
                final_url: u,
                status_code: 200,
                content_type: "text/html; charset=utf-8".into(),
                body: html.into(),
            }),
        );
        self
    }

    pub fn add_error(&mut self, url: impl Into<String>, err: FetchError) -> &mut Self {
        self.responses.insert(url.into(), Err(err));
        self
    }
}

impl WebEngine for MockEngine {
    fn fetch(&self, url: &str) -> Result<FetchResult, FetchError> {
        self.responses
            .get(url)
            .cloned()
            .unwrap_or_else(|| Err(FetchError::Offline(format!("no mock entry for {url}"))))
    }
}

/// Collapses runs of whitespace into single ASCII spaces and trims ends.
pub fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for c in s.chars() {
        if c.is_whitespace() || c == '\u{00A0}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Decodes common named and numeric HTML entities.
pub fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';') {
            if semi <= 12 {
                let entity = &rest[1..semi];
                if let Some(decoded) = decode_one_entity(entity) {
                    out.push_str(&decoded);
                    rest = &rest[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn decode_one_entity(entity: &str) -> Option<String> {
    if let Some(num) = entity.strip_prefix('#') {
        let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        return char::from_u32(code).map(|c| c.to_string());
    }
    let s = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "copy" => "©",
        "euro" => "€",
        "laquo" => "«",
        "raquo" => "»",
        "bull" => "•",
        "middot" => "·",
        _ => return None,
    };
    Some(s.to_string())
}

/// Resolves a link `href` against `base_url`. Returns `None` for non-HTTP(S)
/// schemes (such as `javascript:`, `mailto:`, `data:`) or fragment-only links.
pub fn resolve_url(base_url: &str, href: &str) -> Option<String> {
    let href = decode_entities(href).trim().to_string();
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(href);
    }
    // Reject other explicit schemes (javascript:, mailto:, tel:, data:, etc.).
    if let Some(colon) = href.find(':') {
        let before = &href[..colon];
        if !before.is_empty()
            && !before.contains('/')
            && !before.contains('?')
            && !before.contains('#')
            && before
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return None;
        }
    }

    let (scheme, rest) = base_url.split_once("://")?;
    let (authority, base_path_and_query) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };

    if let Some(proto_rel) = href.strip_prefix("//") {
        return Some(format!("{scheme}://{proto_rel}"));
    }
    if href.starts_with('/') {
        let (path, suffix) = split_path_suffix(&href);
        return Some(format!("{scheme}://{authority}{}{suffix}", normalize_path(path)));
    }
    if href.starts_with('?') {
        let base_path = base_path_and_query
            .split(['?', '#'])
            .next()
            .unwrap_or("/");
        return Some(format!("{scheme}://{authority}{base_path}{href}"));
    }

    let base_path = base_path_and_query
        .split(['?', '#'])
        .next()
        .unwrap_or("/");
    let base_dir = match base_path.rfind('/') {
        Some(i) => &base_path[..=i],
        None => "/",
    };
    let (rel_path, suffix) = split_path_suffix(&href);
    let combined = format!("{base_dir}{rel_path}");
    Some(format!(
        "{scheme}://{authority}{}{suffix}",
        normalize_path(&combined)
    ))
}

fn split_path_suffix(s: &str) -> (&str, &str) {
    match s.find(['?', '#']) {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    }
}

fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let trailing_slash = path.ends_with('/') && path.len() > 1;
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        "/".to_string()
    } else if trailing_slash {
        format!("/{}/", parts.join("/"))
    } else {
        format!("/{}", parts.join("/"))
    }
}

/// Extracts an attribute value (case-insensitive) from an HTML opening tag's
/// attribute substring.
fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'/' {
            i += 1;
        }
        let key = &attrs[start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                ""
            } else if bytes[i] == b'"' || bytes[i] == b'\'' {
                let quote = bytes[i];
                i += 1;
                let vstart = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let v = &attrs[vstart..i];
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let vstart = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                &attrs[vstart..i]
            }
        } else {
            ""
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(value.to_string());
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveBlock {
    H1,
    H2,
    H3,
    P,
    Li,
}

/// Parses an HTML document into a title and a flat list of clean content blocks.
///
/// Strips `<script>`, `<style>`, `<noscript>`, and HTML comments cleanly,
/// decodes common HTML entities, and resolves relative `<a href>` links against
/// `base_url`.
pub fn parse_html(html: &str, base_url: &str) -> ParsedPage {
    let mut title = String::new();
    let mut blocks: Vec<PageBlock> = Vec::new();
    let mut fallback_text = String::new();

    let mut in_title = false;
    let mut in_head = false;
    let mut skip_tag: Option<&'static str> = None;

    let mut active_block: Option<ActiveBlock> = None;
    let mut block_buf = String::new();
    let mut pending_links: Vec<(String, String)> = Vec::new();

    let mut active_link_href: Option<String> = None;
    let mut link_buf = String::new();

    let flush_block = |active: &mut Option<ActiveBlock>,
                       buf: &mut String,
                       links: &mut Vec<(String, String)>,
                       out: &mut Vec<PageBlock>| {
        if let Some(kind) = active.take() {
            let text = collapse_ws(&decode_entities(buf));
            buf.clear();
            if !text.is_empty() {
                match kind {
                    ActiveBlock::H1 => out.push(PageBlock::Heading { level: 1, text }),
                    ActiveBlock::H2 => out.push(PageBlock::Heading { level: 2, text }),
                    ActiveBlock::H3 => out.push(PageBlock::Heading { level: 3, text }),
                    ActiveBlock::P => out.push(PageBlock::Paragraph { text }),
                    ActiveBlock::Li => out.push(PageBlock::ListItem { text }),
                }
            }
            for (ltext, lhref) in links.drain(..) {
                out.push(PageBlock::Link {
                    text: ltext,
                    href: lhref,
                });
            }
        }
    };

    let mut pos = 0;
    let bytes = html.as_bytes();
    while pos < bytes.len() {
        if bytes[pos] == b'<' {
            // HTML comment: <!-- ... -->
            if html[pos..].starts_with("<!--") {
                if let Some(end) = html[pos + 4..].find("-->") {
                    pos = pos + 4 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            let Some(rel_end) = html[pos + 1..].find('>') else {
                break;
            };
            let tag_raw = &html[pos + 1..pos + 1 + rel_end];
            pos = pos + 1 + rel_end + 1;

            let tag_trimmed = tag_raw.trim();
            if tag_trimmed.is_empty() || tag_trimmed.starts_with('!') || tag_trimmed.starts_with('?') {
                continue;
            }
            let is_closing = tag_trimmed.starts_with('/');
            let after_slash = if is_closing {
                tag_trimmed[1..].trim_start()
            } else {
                tag_trimmed
            };
            let name_end = after_slash
                .find(|c: char| c.is_ascii_whitespace() || c == '/')
                .unwrap_or(after_slash.len());
            let tag_name = after_slash[..name_end].to_ascii_lowercase();
            let attrs = &after_slash[name_end..];

            if let Some(skip) = skip_tag {
                if is_closing && tag_name == skip {
                    skip_tag = None;
                }
                continue;
            }

            if !is_closing {
                match tag_name.as_str() {
                    "script" => {
                        skip_tag = Some("script");
                        continue;
                    }
                    "style" => {
                        skip_tag = Some("style");
                        continue;
                    }
                    "noscript" => {
                        skip_tag = Some("noscript");
                        continue;
                    }
                    "head" => {
                        in_head = true;
                        continue;
                    }
                    "body" => {
                        in_head = false;
                        continue;
                    }
                    "title" => {
                        in_title = true;
                        continue;
                    }
                    "br" => {
                        if active_block.is_some() {
                            block_buf.push(' ');
                        }
                        if active_link_href.is_some() {
                            link_buf.push(' ');
                        }
                        continue;
                    }
                    "h1" | "h2" | "h3" | "p" | "li" => {
                        flush_block(&mut active_block, &mut block_buf, &mut pending_links, &mut blocks);
                        active_block = Some(match tag_name.as_str() {
                            "h1" => ActiveBlock::H1,
                            "h2" => ActiveBlock::H2,
                            "h3" => ActiveBlock::H3,
                            "p" => ActiveBlock::P,
                            _ => ActiveBlock::Li,
                        });
                        continue;
                    }
                    "a" => {
                        if let Some(href) = extract_attr(attrs, "href") {
                            if let Some(resolved) = resolve_url(base_url, &href) {
                                active_link_href = Some(resolved);
                                link_buf.clear();
                            }
                        }
                        continue;
                    }
                    _ => {}
                }
            } else {
                match tag_name.as_str() {
                    "head" => in_head = false,
                    "title" => in_title = false,
                    "h1" | "h2" | "h3" | "p" | "li" => {
                        flush_block(&mut active_block, &mut block_buf, &mut pending_links, &mut blocks);
                    }
                    "a" => {
                        if let Some(href) = active_link_href.take() {
                            let ltext = collapse_ws(&decode_entities(&link_buf));
                            link_buf.clear();
                            if !ltext.is_empty() {
                                if active_block.is_some() {
                                    pending_links.push((ltext, href));
                                } else {
                                    blocks.push(PageBlock::Link { text: ltext, href });
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else {
            let next_lt = html[pos..].find('<').map_or(bytes.len(), |i| pos + i);
            let text = &html[pos..next_lt];
            pos = next_lt;

            if skip_tag.is_some() {
                continue;
            }
            if in_title {
                title.push_str(text);
                continue;
            }
            if in_head {
                continue;
            }
            if active_link_href.is_some() {
                link_buf.push_str(text);
            }
            if active_block.is_some() {
                block_buf.push_str(text);
            } else if active_link_href.is_none() {
                fallback_text.push_str(text);
                fallback_text.push(' ');
            }
        }
    }

    flush_block(&mut active_block, &mut block_buf, &mut pending_links, &mut blocks);

    if blocks.is_empty() {
        let plain = collapse_ws(&decode_entities(&fallback_text));
        if !plain.is_empty() {
            blocks.push(PageBlock::Paragraph { text: plain });
        }
    }

    ParsedPage {
        title: collapse_ws(&decode_entities(&title)),
        blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_absolute_links() {
        let base = "https://example.org/docs/guide/index.html";
        assert_eq!(
            resolve_url(base, "https://other.org/a").as_deref(),
            Some("https://other.org/a")
        );
        assert_eq!(
            resolve_url(base, "//cdn.example.org/app.html").as_deref(),
            Some("https://cdn.example.org/app.html")
        );
        assert_eq!(
            resolve_url(base, "/about").as_deref(),
            Some("https://example.org/about")
        );
        assert_eq!(
            resolve_url(base, "next.html").as_deref(),
            Some("https://example.org/docs/guide/next.html")
        );
        assert_eq!(
            resolve_url(base, "../intro.html?lang=pt").as_deref(),
            Some("https://example.org/docs/intro.html?lang=pt")
        );
        assert_eq!(
            resolve_url(base, "?page=2").as_deref(),
            Some("https://example.org/docs/guide/index.html?page=2")
        );
        assert_eq!(resolve_url(base, "#top"), None);
        assert_eq!(resolve_url(base, "javascript:alert(1)"), None);
        assert_eq!(resolve_url(base, "mailto:hi@example.org"), None);
    }

    #[test]
    fn decodes_named_and_numeric_entities() {
        assert_eq!(
            decode_entities("Caf&eacute; &amp; P&atilde;o &lt;1&gt; &quot;ok&quot; &#39;hi&#39; &#x20AC;10 &mdash; done"),
            "Caf&eacute; & P&atilde;o <1> \"ok\" 'hi' €10 — done"
        );
        assert_eq!(decode_entities("&#65;&#x42;&nbsp;&hellip;"), "AB …");
    }

    #[test]
    fn strips_scripts_styles_noscript_and_comments() {
        let html = r#"<!doctype html>
        <html>
          <head>
            <title>Azulejo &amp; Web</title>
            <style>body { color: red; }</style>
            <script>var secret = "should never appear";</script>
          </head>
          <body>
            <!-- hidden comment -->
            <noscript>Turn on scripts</noscript>
            <h1>Welcome</h1>
            <p>Read the <a href="/docs/start.html">getting started</a> guide.</p>
            <ul>
              <li>Fast &amp; clean</li>
            </ul>
            <a href="next">Next page</a>
          </body>
        </html>"#;

        let parsed = parse_html(html, "https://azulejo.example/home/index.html");
        assert_eq!(parsed.title, "Azulejo & Web");
        assert_eq!(
            parsed.blocks,
            vec![
                PageBlock::Heading {
                    level: 1,
                    text: "Welcome".into()
                },
                PageBlock::Paragraph {
                    text: "Read the getting started guide.".into()
                },
                PageBlock::Link {
                    text: "getting started".into(),
                    href: "https://azulejo.example/docs/start.html".into()
                },
                PageBlock::ListItem {
                    text: "Fast & clean".into()
                },
                PageBlock::Link {
                    text: "Next page".into(),
                    href: "https://azulejo.example/home/next".into()
                },
            ]
        );
    }

    #[test]
    fn fallback_plain_body_text() {
        let html = "<html><body>Just plain text inside body.</body></html>";
        let parsed = parse_html(html, "https://example.org/");
        assert_eq!(
            parsed.blocks,
            vec![PageBlock::Paragraph {
                text: "Just plain text inside body.".into()
            }]
        );
    }
}
