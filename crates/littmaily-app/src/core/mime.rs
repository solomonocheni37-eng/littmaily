//! MIME assembly, real snippet extraction, HTML flattening. No webview assumptions.
use base64::Engine;

/// IMAP header-only fetches leak raw SMTP headers into `snippet`. Detect and drop.
pub fn clean_snippet(s: Option<&str>) -> Option<String> {
    let s = s?.trim();
    if s.is_empty() {
        return None;
    }
    let l = s.to_lowercase();
    const MARKERS: [&str; 14] = [
        "delivered-to:",
        "received:",
        "return-path:",
        "x-received:",
        "arc-seal:",
        "arc-message-signature:",
        "dkim-signature:",
        "received-spf:",
        "authentication-results:",
        "x-google-smtp-source:",
        "mime-version:",
        "content-type:",
        "message-id:",
        "x-gm-message-state:",
    ];
    if MARKERS.iter().any(|m| l.starts_with(m)) {
        return None;
    }
    if l.contains("with smtp id") && l.contains("received") {
        return None;
    }
    Some(s.to_string())
}

/// Extract a readable preview from a partial `BODY.PEEK[]<0.N>` payload.
pub fn snippet_from_partial(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let mut body = text
        .split("\r\n\r\n")
        .nth(1)
        .or_else(|| text.split("\n\n").nth(1))?;
    // Step past MIME part headers / boundary preamble.
    for _ in 0..3 {
        let t = body.trim_start();
        let low = t.to_lowercase();
        if low.starts_with("content-") || low.starts_with("--") || low.starts_with("mime-version") {
            if let Some(i) = body.find("\r\n\r\n") {
                body = &body[i + 4..];
            } else if let Some(i) = body.find("\n\n") {
                body = &body[i + 2..];
            } else {
                break;
            }
        } else {
            break;
        }
    }
    let mut out = String::new();
    for line in body.lines() {
        let t = line.trim();
        let low = t.to_lowercase();
        if t.starts_with("--") || low.starts_with("content-") || low.starts_with("charset=") {
            continue;
        }
        out.push_str(t);
        out.push(' ');
        if out.len() > 900 {
            break;
        }
    }
    let out = decode_qp(&out);
    let out = strip_tags(&out);
    let collapsed: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(180).collect())
}

fn decode_qp(s: &str) -> String {
    let s = s.replace("=\r\n", "").replace("=\n", "");
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' && i + 2 < b.len() {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(h, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth = depth.saturating_sub(1);
                out.push(' ');
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// HTML → readable text + links + remote-image count. Scripts/styles dropped.
pub fn html_to_text(html: &str) -> (String, Vec<String>, usize) {
    let mut out = String::new();
    let mut links: Vec<String> = vec![];
    let mut remote = 0usize;
    let mut skip = 0u32;
    let mut chars = html.chars();
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            for t in chars.by_ref() {
                if t == '>' {
                    break;
                }
                tag.push(t);
            }
            let tl = tag.to_lowercase();
            let name = tl
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('/')
                .to_string();
            if name == "script" || name == "style" {
                if tl.starts_with('/') {
                    skip = skip.saturating_sub(1);
                } else {
                    skip += 1;
                }
                continue;
            }
            if skip > 0 {
                continue;
            }
            if tl.starts_with('/')
                && matches!(
                    name.as_str(),
                    "span" | "a" | "strong" | "b" | "em" | "i" | "u" | "font" | "small" | "label"
                )
            {
                out.push(' ');
            }
            match name.as_str() {
                "td" | "th" => out.push('\n'),
                "br" | "p" | "div" | "tr" | "h1" | "h2" | "h3" | "h4" | "blockquote" | "table" => {
                    out.push('\n')
                }
                "li" => out.push_str("\n• "),
                "a" => {
                    if let Some(i) = tl.find("href=\"") {
                        let rest = &tag[i + 6..];
                        if let Some(j) = rest.find('"') {
                            let u = rest[..j].to_string();
                            if u.starts_with("http") && !links.contains(&u) && links.len() < 30 {
                                links.push(u);
                            }
                        }
                    }
                }
                "img" => {
                    if tl.contains("src=\"http") || tl.contains("src='http") {
                        remote += 1;
                    }
                }
                _ => {}
            }
            continue;
        }
        if skip > 0 {
            continue;
        }
        if c == '&' {
            let mut e = String::new();
            for t in chars.by_ref() {
                if t == ';' {
                    break;
                }
                e.push(t);
                if e.len() > 8 {
                    break;
                }
            }
            out.push_str(match e.as_str() {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "#39" | "apos" => "'",
                "nbsp" => " ",
                _ => " ",
            });
            continue;
        }
        out.push(c);
    }
    let mut cleaned = String::new();
    let mut blank = 0;
    for line in out.lines() {
        let t = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            blank += 1;
            if blank <= 1 {
                cleaned.push('\n');
            }
        } else {
            blank = 0;
            cleaned.push_str(&t);
            cleaned.push('\n');
        }
    }
    (cleaned.trim().to_string(), links, remote)
}

pub fn build_mime(
    from: &str,
    to: &[String],
    cc: &[String],
    subject: &str,
    body: &str,
    atts: &[super::events::OutAttach],
) -> Vec<u8> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let subj = if subject.is_ascii() {
        subject.to_string()
    } else {
        format!("=?UTF-8?B?{}?=", b64.encode(subject.as_bytes()))
    };
    let mut m = format!("From: {from}\r\nTo: {}\r\n", to.join(", "));
    if !cc.is_empty() {
        m += &format!("Cc: {}\r\n", cc.join(", "));
    }
    m += &format!(
        "Subject: {subj}\r\nDate: {}\r\nMessage-ID: <{}.{}@littmaily.app>\r\nMIME-Version: 1.0\r\n",
        chrono::Local::now().to_rfc2822(),
        chrono::Utc::now().timestamp_millis(),
        rand::random::<u32>()
    );
    if atts.is_empty() {
        m += "Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n";
        m += body;
    } else {
        let b = format!("----=_LM_{:x}", rand::random::<u64>());
        m += &format!("Content-Type: multipart/mixed; boundary=\"{b}\"\r\n\r\n");
        m += &format!(
            "--{b}\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{body}\r\n\r\n"
        );
        for a in atts {
            let enc = b64.encode(&a.bytes);
            let wrapped = enc
                .as_bytes()
                .chunks(76)
                .map(|c| std::str::from_utf8(c).unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\r\n");
            m += &format!(
                "--{b}\r\nContent-Type: {}; name=\"{}\"\r\nContent-Disposition: attachment; filename=\"{}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{wrapped}\r\n\r\n",
                a.mime, a.name, a.name
            );
        }
        m += &format!("--{b}--\r\n");
    }
    m.into_bytes()
}

pub fn quote_reply(from: &str, date: &str, text: &str) -> String {
    let quoted: String = text
        .lines()
        .map(|l| format!("> {l}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("\n\nOn {date}, {from} wrote:\n{quoted}")
}

pub fn mime_for(name: &str) -> String {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "zip" => "application/zip",
        "html" => "text/html",
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
    .to_string()
}

pub fn safe_filename(name: &str, hash: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| {
            !c.is_control()
                && !"\u{202A}\u{202B}\u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069}"
                    .contains(*c)
        })
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        format!("attachment_{}", &hash[..6.min(hash.len())])
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_pollution_is_dropped() {
        let raw = "Delivered-To: a@b.com Received: by 2002:a05 with SMTP id kn11csp775349nwb; Wed, 11 Nov 2026 11:29:34 -0800";
        assert!(clean_snippet(Some(raw)).is_none());
        assert_eq!(
            clean_snippet(Some("  Hey, are we still on?  ")).as_deref(),
            Some("Hey, are we still on?")
        );
        assert!(clean_snippet(Some("")).is_none());
    }

    #[test]
    fn partial_body_yields_real_preview() {
        let raw = b"Delivered-To: a@b.com\r\nReceived: by x with SMTP id y\r\nSubject: Hi\r\n\r\nHello there, this is the body.\r\n";
        assert_eq!(
            snippet_from_partial(raw).as_deref(),
            Some("Hello there, this is the body.")
        );
    }

    #[test]
    fn mime_has_boundary_and_encoded_subject() {
        let a = super::super::events::OutAttach {
            name: "x.png".into(),
            mime: "image/png".into(),
            bytes: vec![1, 2, 3],
        };
        let m = String::from_utf8(build_mime(
            "me@x.com",
            &["you@x.com".into()],
            &[],
            "Héllo",
            "body",
            &[a],
        ))
        .unwrap();
        assert!(m.contains("multipart/mixed"));
        assert!(m.contains("=?UTF-8?B?"));
        assert!(m.contains("filename=\"x.png\""));
        assert!(m.contains("AQID"));
    }
}

/// Drop inline `[ http… ]` annotations and collapse blank-line runs.
pub fn tidy_body(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut look = String::new();
            let mut closed = false;
            for t in chars.by_ref() {
                if t == ']' {
                    closed = true;
                    break;
                }
                look.push(t);
                if look.len() > 800 {
                    break;
                }
            }
            if closed && look.trim().starts_with("http") {
                continue;
            }
            out.push('[');
            out.push_str(&look);
            if closed {
                out.push(']');
            }
            continue;
        }
        out.push(c);
    }
    let mut res = String::new();
    let mut blank = 0;
    for line in out.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() {
            blank += 1;
            if blank <= 1 {
                res.push('\n');
            }
        } else {
            blank = 0;
            if t.split_whitespace()
                .any(|w| w.starts_with("http") && w.chars().count() > 76)
            {
                let capped: Vec<String> = t.split_whitespace().map(cap_token).collect();
                res.push_str(&capped.join(" "));
            } else {
                res.push_str(t);
            }
            res.push('\n');
        }
    }
    res.trim().to_string()
}

fn cap_token(t: &str) -> String {
    if t.starts_with("http") && t.chars().count() > 76 {
        let mut s: String = t.chars().take(76).collect();
        s.push('\u{2026}');
        s
    } else {
        t.to_string()
    }
}
