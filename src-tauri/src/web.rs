// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

//! Reading web pages and searching the web, for the own engine's `web_fetch` and
//! `web_search` tools (direct.ts). Pages come back as plain text. Only public
//! addresses: never this computer or the home network (a page could otherwise tell
//! the AI to read the router or the NAS), checked again at every redirect, and the
//! checked address is the one connected to.

use serde::Serialize;
use serde_json::Value;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 3 * 1024 * 1024;
/// Characters of a page per call; `start` gives the next part.
const PART: usize = 20_000;
const BRAVE_ACCOUNT: &str = "web:brave";

#[derive(Serialize, Debug, PartialEq)]
pub struct Page {
    url: String,
    title: String,
    text: String,
    /// Where the next part starts, when there is more.
    next: Option<usize>,
}

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Hit {
    title: String,
    url: String,
    snippet: String,
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_documentation()
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // shared address space (CGNAT, Tailscale)
                || o[0] == 0
                || o[0] >= 224)
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return public_ip(IpAddr::V4(v4));
            }
            let s = v.segments()[0];
            !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80)
        }
    }
}

/// The address to connect to for `url`, when it is a public one.
async fn public_addr(url: &url::Url) -> Result<SocketAddr, String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("web-bad-url: only http and https addresses".into());
    }
    let host = url.host_str().ok_or("web-bad-url: no host")?.trim_matches(['[', ']']).to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = tauri::async_runtime::spawn_blocking(move || (host.as_str(), port).to_socket_addrs().map(|a| a.collect()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("network: {e}"))?;
    let first = addrs.first().copied().ok_or("network: no address")?;
    if addrs.iter().any(|a| !public_ip(a.ip())) {
        return Err("web-private: this address is on this computer or the home network".into());
    }
    Ok(first)
}

/// GET `url`, following up to 5 redirects, each to a public address.
async fn get(url: &str, headers: &[(&str, &str)]) -> Result<(url::Url, String, Vec<u8>), String> {
    let mut url = url::Url::parse(url.trim()).map_err(|e| format!("web-bad-url: {e}"))?;
    for _ in 0..6 {
        let addr = public_addr(&url).await?;
        let mut b = crate::ai::http_builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) Mindbench")
            .timeout(std::time::Duration::from_secs(25));
        if let Some(host) = url.host_str() {
            if host.parse::<IpAddr>().is_err() {
                b = b.resolve(host, addr);
            }
        }
        let client = b.build().map_err(|e| e.to_string())?;
        let mut req = client.get(url.clone());
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut res = req.send().await.map_err(|e| format!("network: {e}"))?;
        let status = res.status();
        if status.is_redirection() {
            let to = res.headers().get("location").and_then(|l| l.to_str().ok()).ok_or("web: a redirect without an address")?;
            url = url.join(to).map_err(|e| format!("web-bad-url: {e}"))?;
            continue;
        }
        if !status.is_success() {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        let kind = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|e| format!("network: {e}"))? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BYTES {
                body.truncate(MAX_BYTES);
                break;
            }
        }
        return Ok((url, kind, body));
    }
    Err("web: too many redirects".into())
}

/// Comments, and the opening and closing tags of the blocks that aren't the page's text.
static BLOCK: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<!--.*?-->|<(/?)(script|style|noscript|svg|template|iframe|head|nav|footer)\b[^>]*>").unwrap());

/// The page without comments, scripts, styles, menus and the like, each block up to
/// its own closing tag: a menu with an icon (`<nav>…<svg>…</svg> Home…</nav>`) or a
/// menu in a menu goes as a whole. A block that is never closed loses only its tag.
fn drop_blocks(html: &str) -> String {
    let lower = html.to_ascii_lowercase(); // same byte offsets
    let (mut out, mut copied, mut pos) = (String::with_capacity(html.len()), 0, 0);
    while let Some(c) = BLOCK.captures_at(html, pos) {
        let m = c.get(0).unwrap();
        pos = m.end();
        let end = match c.get(2) {
            None => Some(m.end()), // a comment
            Some(_) if !c[1].is_empty() => None, // a stray closing tag: goes with the other tags
            Some(n) => {
                let name = n.as_str().to_ascii_lowercase();
                if matches!(name.as_str(), "script" | "style") {
                    // Their text isn't HTML: up to the first closing tag.
                    lower[m.end()..].find(&format!("</{name}")).and_then(|i| lower[m.end() + i..].find('>').map(|j| m.end() + i + j + 1))
                } else {
                    let (mut depth, mut p, mut end) = (1, m.end(), None);
                    while let Some(d) = BLOCK.captures_at(html, p) {
                        p = d.get(0).unwrap().end();
                        if d.get(2).is_some_and(|x| x.as_str().eq_ignore_ascii_case(&name)) {
                            depth += if d[1].is_empty() { 1 } else { -1 };
                            if depth == 0 {
                                end = Some(p);
                                break;
                            }
                        }
                    }
                    end
                }
            }
        };
        if let Some(end) = end {
            out.push_str(&html[copied..m.start()]);
            out.push(' ');
            (copied, pos) = (end, end);
        }
    }
    out.push_str(&html[copied..]);
    out
}
static BREAK: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)<(br|/p|p|/div|div|/li|li|/tr|tr|/h[1-6]|h[1-6]|/section|section|/article|article|/blockquote|blockquote|/pre|pre|hr|/table|table|/ul|/ol|/dd|/dt)\b[^>]*>").unwrap());
static LINK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?is)<a\b[^>]*?href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap());
static TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)<[^>]*>").unwrap());
static TITLE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>").unwrap());

/// `&amp;`, `&#39;`, `&#x27;` and the common named ones.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[..rest.len().min(12)].find(';');
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "ndash" => Some('–'),
                "mdash" => Some('—'),
                "hellip" => Some('…'),
                "copy" => Some('©'),
                _ if name.starts_with("#x") || name.starts_with("#X") => u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32),
                _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, e + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A web page as text: its title, and its text with links as `text (address)`.
fn page_text(html: &str, base: &url::Url) -> (String, String) {
    let title = TITLE.captures(html).map(|c| unescape(TAG.replace_all(&c[1], "").trim())).unwrap_or_default();
    let body = drop_blocks(html);
    let body = LINK.replace_all(&body, |c: &regex::Captures| {
        let text = TAG.replace_all(&c[2], "").trim().to_string();
        let href = unescape(&c[1]);
        match base.join(&href) {
            Ok(u) if matches!(u.scheme(), "http" | "https") && !text.is_empty() && u.as_str() != text => format!("{text} ({u})"),
            _ => text,
        }
    });
    let body = BREAK.replace_all(&body, "\n");
    let body = unescape(&TAG.replace_all(&body, ""));
    let mut lines: Vec<String> = Vec::new();
    for line in body.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    (title, lines.join("\n").trim().to_string())
}

/// Part of `text` from character `start`, cut at a line end where it can.
fn part_of(text: &str, start: usize) -> (String, Option<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let start = start.min(chars.len());
    let mut end = (start + PART).min(chars.len());
    if end < chars.len() {
        if let Some(nl) = chars[start..end].iter().rposition(|&c| c == '\n').filter(|&p| p > PART / 2) {
            end = start + nl + 1;
        }
    }
    (chars[start..end].iter().collect(), (end < chars.len()).then_some(end))
}

/// A web page (or a text file on the web) as text.
#[tauri::command]
pub async fn web_fetch(url: String, start: Option<usize>) -> Result<Page, String> {
    let start = start.unwrap_or(0);
    // A later part of a page read a moment ago: from memory, not downloaded again.
    // The first part is always fetched fresh.
    if start > 0 {
        if let Some(read) = recent_find(&RECENT, &url, Instant::now()) {
            let (text, next) = part_of(&read.text, start);
            return Ok(Page { url: read.url, title: read.title, text, next });
        }
    }
    let asked = url;
    let (url, kind, body) = get(&asked, &[("Accept", "text/html,text/plain,application/json;q=0.9,*/*;q=0.5")]).await?;
    let raw = String::from_utf8_lossy(&body);
    let (title, text) = if kind.contains("html") || (kind.is_empty() && raw.trim_start().starts_with('<')) {
        page_text(&raw, &url)
    } else if kind.starts_with("text/") || kind.contains("json") || kind.contains("xml") || kind.contains("javascript") {
        (String::new(), raw.into_owned())
    } else {
        return Err(format!("web-not-text: {kind}"));
    };
    let (part, next) = part_of(&text, start);
    if next.is_some() || start > 0 {
        recent_keep(&RECENT, Read { asked, url: url.to_string(), title: title.clone(), text, at: Instant::now() });
    }
    Ok(Page { url: url.to_string(), title, text: part, next })
}

/// Pages read in parts lately, as text.
static RECENT: Mutex<Vec<Read>> = Mutex::new(Vec::new());
/// How long and how many: enough for the AI to read on, not a cache of the web.
const RECENT_FOR: Duration = Duration::from_secs(10 * 60);
const RECENT_PAGES: usize = 4;

#[derive(Clone)]
struct Read {
    asked: String,
    url: String,
    title: String,
    text: String,
    at: Instant,
}

fn recent_find(recent: &Mutex<Vec<Read>>, asked: &str, now: Instant) -> Option<Read> {
    let mut list = recent.lock().ok()?;
    list.retain(|r| now.duration_since(r.at) < RECENT_FOR);
    list.iter().find(|r| r.asked == asked).cloned()
}

fn recent_keep(recent: &Mutex<Vec<Read>>, read: Read) {
    let Ok(mut list) = recent.lock() else { return };
    list.retain(|r| r.asked != read.asked);
    list.push(read);
    if list.len() > RECENT_PAGES {
        list.remove(0);
    }
}

/// DuckDuckGo's results page without scripts: the results' titles, addresses
/// (taken out of DuckDuckGo's redirect links) and snippets.
fn duckduckgo_hits(html: &str) -> Vec<Hit> {
    static RESULT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>(?:.*?class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</a>)?"#).unwrap()
    });
    let base = url::Url::parse("https://duckduckgo.com/").unwrap();
    let mut out = Vec::new();
    for c in RESULT.captures_iter(html) {
        let Ok(link) = base.join(&unescape(&c[1])) else { continue };
        let target = link.query_pairs().find(|(k, _)| k == "uddg").map(|(_, v)| v.into_owned()).unwrap_or_else(|| link.to_string());
        if target.contains("duckduckgo.com/y.js") || !target.starts_with("http") {
            continue; // ads
        }
        let clean = |s: &str| unescape(&TAG.replace_all(s, "")).split_whitespace().collect::<Vec<_>>().join(" ");
        out.push(Hit { title: clean(&c[2]), url: target, snippet: c.get(3).map(|s| clean(s.as_str())).unwrap_or_default() });
        if out.len() == 8 {
            break;
        }
    }
    out
}

fn brave_hits(v: &Value) -> Vec<Hit> {
    v.pointer("/web/results")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(8)
                .map(|r| Hit {
                    title: r["title"].as_str().unwrap_or("").to_string(),
                    url: r["url"].as_str().unwrap_or("").to_string(),
                    snippet: unescape(&TAG.replace_all(r["description"].as_str().unwrap_or(""), "")),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Searches the web: with Brave's search API when a key is set (Settings), else
/// DuckDuckGo's page without scripts (no key; it may refuse after many searches).
#[tauri::command]
pub async fn web_search(query: String) -> Result<Vec<Hit>, String> {
    search_with(&query, crate::secrets::get(BRAVE_ACCOUNT)).await
}

/// The same with this Brave key, or none (the dev tools: no keyring).
pub async fn search_with(query: &str, brave: Option<String>) -> Result<Vec<Hit>, String> {
    let q: String = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    if let Some(key) = brave {
        let (_, _, body) = get(&format!("https://api.search.brave.com/res/v1/web/search?q={q}&count=8"), &[("Accept", "application/json"), ("X-Subscription-Token", key.as_str())]).await?;
        return Ok(brave_hits(&serde_json::from_slice(&body).map_err(|e| e.to_string())?));
    }
    let (_, _, body) = get(&format!("https://html.duckduckgo.com/html/?q={q}"), &[("Accept", "text/html")]).await?;
    let html = String::from_utf8_lossy(&body);
    let hits = duckduckgo_hits(&html);
    if hits.is_empty() && (html.contains("anomaly") || html.contains("challenge")) {
        return Err("web-search-refused: DuckDuckGo asks for a check that only a person can do; try again later, or set a Brave Search key".into());
    }
    Ok(hits)
}

/// Whether a Brave Search key is set; `key`: a new one ("" removes it).
#[tauri::command]
pub fn web_search_key(key: Option<String>) -> Result<bool, String> {
    if let Some(k) = key {
        let k = k.trim();
        if k.is_empty() {
            crate::secrets::delete(BRAVE_ACCOUNT)?;
        } else {
            crate::secrets::set(BRAVE_ACCOUNT, k)?;
        }
    }
    Ok(crate::secrets::get(BRAVE_ACCOUNT).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses() {
        for ip in ["127.0.0.1", "192.168.1.10", "10.0.0.1", "172.16.5.5", "169.254.1.1", "100.100.1.1", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:192.168.1.1"] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "142.250.1.1", "2606:4700::1111"] {
            assert!(public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn menus_go_as_a_whole() {
        let html = r#"<HTML><Head><title>T</title></HEAD><body>
            <nav><a href="/"><svg><path d="M0"/></svg> Home</a><nav><a>Sub</a></nav> Contact</nav>
            <script>let s = "</nav><p>niet dit</p>";</script>
            <!-- <nav> --> <p>De tekst.</p>
            <footer>Voet <footer>meer</footer> nog</footer><nav>nooit dicht <p>Blijft.</p></body></html>"#;
        let (_, text) = page_text(html, &url::Url::parse("https://example.org/").unwrap());
        assert_eq!(text, "De tekst.\n\nnooit dicht\nBlijft.");
    }

    #[test]
    fn reads_on_from_memory() {
        let recent = Mutex::new(Vec::new());
        let t0 = Instant::now();
        let read = |n: usize| Read { asked: format!("https://example.org/{n}"), url: format!("https://example.org/{n}"), title: String::new(), text: "x".repeat(PART * 2), at: t0 };
        for n in 0..5 {
            recent_keep(&recent, read(n));
        }
        // At most four: the oldest went.
        assert!(recent_find(&recent, "https://example.org/0", t0).is_none());
        assert!(recent_find(&recent, "https://example.org/4", t0).is_some());
        // After ten minutes all are gone.
        assert!(recent_find(&recent, "https://example.org/4", t0 + RECENT_FOR).is_none());
        assert!(recent.lock().unwrap().is_empty());
    }

    #[test]
    fn pages_as_text() {
        let base = url::Url::parse("https://example.org/a/").unwrap();
        let html = r#"<html><head><title>Tom &amp; Jerry</title><style>p{}</style></head><body><nav>menu</nav>
            <h1>Hello</h1><p>One&nbsp;two <a href="b.html">next page</a></p><script>alert(1)</script><p>&#233;&#x20AC;</p></body></html>"#;
        let (title, text) = page_text(html, &base);
        assert_eq!(title, "Tom & Jerry");
        assert_eq!(text, "Hello\n\nOne two next page (https://example.org/a/b.html)\n\né€");
        let long = "line\n".repeat(10_000);
        let (first, next) = part_of(&long, 0);
        assert!(first.ends_with('\n') && first.chars().count() <= PART);
        assert_eq!(next, Some(first.chars().count()));
        assert_eq!(part_of("short", 0), ("short".to_string(), None));
    }

    #[test]
    fn search_results() {
        let html = r#"<div class="result"><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.rust-lang.org%2F&amp;rut=x">The <b>Rust</b> Language</a>
            <a class="result__snippet" href="x">A language <b>empowering</b> everyone.</a></div>
            <div class="result"><a class="result__a" href="https://duckduckgo.com/y.js?ad=1">Ad</a></div>"#;
        assert_eq!(
            duckduckgo_hits(html),
            vec![Hit { title: "The Rust Language".into(), url: "https://www.rust-lang.org/".into(), snippet: "A language empowering everyone.".into() }]
        );
        let brave = serde_json::json!({ "web": { "results": [{ "title": "T", "url": "https://t.example", "description": "<strong>d</strong>" }] } });
        assert_eq!(brave_hits(&brave), vec![Hit { title: "T".into(), url: "https://t.example".into(), snippet: "d".into() }]);
    }

    #[test]
    fn refuses_the_home_network() {
        let rt = tauri::async_runtime::block_on(async {
            (
                web_fetch("http://127.0.0.1:8123/api/states".into(), None).await,
                web_fetch("file:///etc/passwd".into(), None).await,
                web_fetch("http://localhost/".into(), None).await,
            )
        });
        assert!(rt.0.unwrap_err().starts_with("web-private"));
        assert!(rt.1.unwrap_err().starts_with("web-bad-url"));
        assert!(rt.2.unwrap_err().starts_with("web-private"));
    }
}
