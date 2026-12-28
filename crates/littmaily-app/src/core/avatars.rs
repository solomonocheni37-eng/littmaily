//! Sender icons: favicon fetched from the sender's own domain (no third-party
//! favicon service, so no extra party learns who mails you). SSRF-guarded on
//! every hop, decoded once, cached encrypted, and reused across launches.
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) Littmaily/0.2";

pub fn domain_of(addr: &str) -> Option<String> {
    let d = addr
        .rsplit('@')
        .next()?
        .trim()
        .trim_end_matches('.')
        .to_lowercase();
    if d.is_empty() || !d.contains('.') || d.contains(' ') {
        return None;
    }
    Some(d)
}

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .user_agent(UA)
        .build()
        .ok()
}

async fn get_bytes(c: &reqwest::Client, mut url: reqwest::Url, cap: usize) -> Option<Vec<u8>> {
    for _ in 0..4 {
        super::remote::validate(&url).await.ok()?;
        let r = c.get(url.clone()).send().await.ok()?;
        if r.status().is_redirection() {
            let loc = r.headers().get(reqwest::header::LOCATION)?.to_str().ok()?;
            url = url.join(loc).ok()?;
            continue;
        }
        if !r.status().is_success() {
            return None;
        }
        let mut r = r;
        let mut out = Vec::new();
        loop {
            match r.chunk().await {
                Ok(Some(b)) => {
                    out.extend_from_slice(&b);
                    if out.len() > cap {
                        return None;
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    if out.is_empty() {
                        return None;
                    }
                    break;
                }
            }
        }
        return if out.is_empty() { None } else { Some(out) };
    }
    None
}

fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    if img.width() == 0 || img.height() == 0 || img.width() > 4096 || img.height() > 4096 {
        return None;
    }
    let rgba = img.thumbnail(64, 64).to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

fn icon_links(html: &str, base: &reqwest::Url) -> Vec<String> {
    let mut out = Vec::new();
    let lower = html.to_lowercase();
    let mut i = 0usize;
    while let Some(p) = lower[i..].find("<link") {
        let st = i + p;
        let Some(e) = lower[st..].find('>') else {
            break;
        };
        let tag = &html[st..st + e];
        let tl = tag.to_lowercase();
        i = st + e + 1;
        if !(tl.contains("rel=\"icon\"")
            || tl.contains("rel='icon'")
            || tl.contains("shortcut icon")
            || tl.contains("apple-touch-icon"))
        {
            continue;
        }
        if let Some(hp) = tl.find("href=") {
            let rest = &tag[hp + 5..];
            let rest = rest.trim_start();
            let (q, body) = match rest.chars().next() {
                Some(c @ ('"' | '\'')) => (c, &rest[1..]),
                _ => (' ', rest),
            };
            let end = if q == ' ' {
                body.find(char::is_whitespace).unwrap_or(body.len())
            } else {
                body.find(q).unwrap_or(body.len())
            };
            let href = body[..end].trim();
            if href.is_empty() || href.starts_with("data:") {
                continue;
            }
            if let Ok(u) = base.join(href) {
                let s = u.to_string();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        if out.len() >= 4 {
            break;
        }
    }
    out
}

/// Returns `[w:u32le][h:u32le][rgba…]`, or None when the domain has no usable icon.
pub async fn fetch(domain: &str) -> Option<Vec<u8>> {
    let c = client()?;
    let base = reqwest::Url::parse(&format!("https://{domain}/")).ok()?;

    let mut candidates: Vec<reqwest::Url> = Vec::new();
    if let Ok(u) = base.join("/favicon.ico") {
        candidates.push(u);
    }

    if let Some(bytes) = get_bytes(&c, base.clone(), 256 * 1024).await {
        let html = String::from_utf8_lossy(&bytes);
        for link in icon_links(&html, &base) {
            if let Ok(u) = reqwest::Url::parse(&link) {
                candidates.push(u);
            }
        }
    }

    for u in candidates.into_iter().take(5) {
        if let Some(bytes) = get_bytes(&c, u, 512 * 1024).await {
            if let Some((w, h, rgba)) = decode(&bytes) {
                let mut out = Vec::with_capacity(8 + rgba.len());
                out.extend_from_slice(&w.to_le_bytes());
                out.extend_from_slice(&h.to_le_bytes());
                out.extend_from_slice(&rgba);
                return Some(out);
            }
        }
    }
    None
}

/// Fallback via public favicon indices when the sender's own site has no
/// usable icon. Reveals only the sender domain (never you) to the index, and
/// is gated behind `avatar_services` in config.
pub async fn fetch_favicon_service(domain: &str) -> Option<Vec<u8>> {
    let c = client()?;
    let urls = [
        format!("https://icons.duckduckgo.com/ip3/{domain}.ico"),
        format!("https://www.google.com/s2/favicons?domain={domain}&sz=64"),
    ];
    for u in urls {
        let Ok(url) = reqwest::Url::parse(&u) else {
            continue;
        };
        if super::remote::validate(&url).await.is_err() {
            continue;
        }
        let Some(bytes) = get_bytes(&c, url, 512 * 1024).await else {
            continue;
        };
        if let Some((w, h, rgba)) = decode(&bytes) {
            let mut out = Vec::with_capacity(8 + rgba.len());
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&rgba);
            return Some(out);
        }
    }
    None
}
