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

pub fn split_recipients(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in input.split(|c| c == ',' || c == ';' || c == '\n' || c == '\r') {
        let mut p = part.trim().trim_matches('"').trim();
        if let (Some(a), Some(b)) = (p.find('<'), p.rfind('>')) {
            if b > a {
                p = p[a + 1..b].trim();
            }
        }
        if p.is_empty() {
            continue;
        }
        if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(p)) {
            out.push(p.to_string());
        }
    }
    out
}

pub fn normalize_recipient_list(list: &[String]) -> Vec<String> {
    split_recipients(&list.join(","))
}

pub fn envelope_recipients(to: &[String], cc: &[String], bcc: &[String]) -> Vec<String> {
    let mut all = to.to_vec();
    all.extend(cc.iter().cloned());
    all.extend(bcc.iter().cloned());
    normalize_recipient_list(&all)
}

pub fn valid_email(addr: &str) -> bool {
    let addr = addr.trim();
    if addr.is_empty() || addr.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let mut parts = addr.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || domain.is_empty()
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
    {
        return false;
    }
    if !local
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~.".contains(c))
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && labels
            .last()
            .map(|t| t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()))
            .unwrap_or(false)
}

pub fn invalid_recipients(to: &[String], cc: &[String], bcc: &[String]) -> Vec<String> {
    envelope_recipients(to, cc, bcc)
        .into_iter()
        .filter(|a| !valid_email(a))
        .collect()
}

pub fn draft_header_recipients(raw: &[u8], name: &str) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(raw);
    let mut head = text.split("\r\n\r\n").next().unwrap_or("");
    if head == text.as_ref() {
        head = text.split("\n\n").next().unwrap_or("");
    }
    let mut value: Option<String> = None;
    for line in head.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(v) = &mut value {
                v.push(' ');
                v.push_str(line.trim());
            }
            continue;
        }
        if value.is_some() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) {
                value = Some(v.trim().to_string());
            }
        }
    }
    value.map(|v| split_recipients(&v))
}

pub fn suggestion_from_sender(raw: &str) -> Option<(String, String)> {
    let email = split_recipients(raw).into_iter().next()?;
    if !valid_email(&email) {
        return None;
    }
    let name = if raw.contains('<') {
        raw.split('<')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim()
            .to_string()
    } else {
        String::new()
    };
    Some((name, email))
}

pub fn suggestions_from_vcard(raw: &str) -> Vec<(String, String)> {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            let last = lines.len() - 1;
            lines[last].push_str(line.trim());
        } else {
            lines.push(line.trim_end_matches('\r').to_string());
        }
    }
    let mut name = String::new();
    let mut emails = Vec::new();
    for line in &lines {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let prop = key
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if prop == "FN" {
            name = value.trim().to_string();
        } else if prop == "EMAIL" {
            if let Some(email) = split_recipients(value).into_iter().next() {
                if valid_email(&email) {
                    emails.push(email);
                }
            }
        }
    }
    emails
        .into_iter()
        .map(|email| (name.clone(), email))
        .collect()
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

    #[test]
    fn recipients_normalize_dedupe_and_validate() {
        assert_eq!(
            split_recipients("Alice <Alice@Example.com>; bob@example.com, alice@example.com"),
            vec![
                "Alice@Example.com".to_string(),
                "bob@example.com".to_string()
            ]
        );
        assert!(valid_email("first.last+tag@sub.example.co"));
        assert!(!valid_email("bob@"));
        assert!(!valid_email("bob@example"));
        assert!(!valid_email("bob@@example.com"));
        assert_eq!(
            envelope_recipients(
                &["a@example.com".into()],
                &["A@example.com".into(), "b@example.com".into()],
                &["b@example.com".into()],
            ),
            vec!["a@example.com".to_string(), "b@example.com".to_string()]
        );
    }

    #[test]
    fn draft_headers_restore_to_and_cc_without_bcc() {
        let raw = build_mime(
            "me@example.com",
            &["to@example.com".into()],
            &["cc@example.com".into()],
            "Hi",
            "body",
            &[],
        );
        assert_eq!(
            draft_header_recipients(&raw, "to"),
            Some(vec!["to@example.com".to_string()])
        );
        assert_eq!(
            draft_header_recipients(&raw, "cc"),
            Some(vec!["cc@example.com".to_string()])
        );
        assert_eq!(draft_header_recipients(&raw, "bcc"), None);
    }

    #[test]
    fn suggestions_parse_sender_and_vcard() {
        assert_eq!(
            suggestion_from_sender("Alice Example <alice@example.com>"),
            Some(("Alice Example".to_string(), "alice@example.com".to_string()))
        );
        assert_eq!(
            suggestions_from_vcard(
                "BEGIN:VCARD\r\nFN:Carol Example\r\nEMAIL;TYPE=WORK:carol@example.com\r\nEND:VCARD"
            ),
            vec![("Carol Example".to_string(), "carol@example.com".to_string())]
        );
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
