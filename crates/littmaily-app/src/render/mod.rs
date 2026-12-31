//! Native HTML email renderer: parse -> cascade -> layout -> egui paint.
//! Self-contained tag-soup parser (no external HTML crate) so the API surface
//! is fully under our control. Only visible shapes are painted each frame.
pub mod debug;
pub mod layout;
pub mod style;

use std::collections::HashMap;
use style::Style;

#[derive(Clone, Debug, Default)]
pub struct El {
    pub tag: String,
    pub attrs: HashMap<String, String>,
    pub children: Vec<Node>,
    pub parent: usize,
    pub style: Style,
}

#[derive(Clone, Debug)]
pub enum Node {
    Text(String),
    El(usize),
}

pub struct Doc {
    pub els: Vec<El>,
    pub root: usize,
}

impl Doc {
    pub fn el(&self, i: usize) -> &El {
        &self.els[i]
    }
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let mut ent = String::new();
        for t in chars.by_ref() {
            if t == ';' {
                break;
            }
            ent.push(t);
            if ent.len() > 10 {
                break;
            }
        }
        match ent.as_str() {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" | "#39" => out.push('\''),
            "nbsp" => out.push('\u{00A0}'),
            "copy" => out.push('\u{00A9}'),
            "reg" => out.push('\u{00AE}'),
            "trade" => out.push('\u{2122}'),
            "mdash" => out.push('\u{2014}'),
            "ndash" => out.push('\u{2013}'),
            "hellip" => out.push('\u{2026}'),
            "bull" => out.push('\u{2022}'),
            "lsquo" => out.push('\u{2018}'),
            "rsquo" => out.push('\u{2019}'),
            "ldquo" => out.push('\u{201C}'),
            "rdquo" => out.push('\u{201D}'),
            "middot" => out.push('\u{00B7}'),
            "deg" => out.push('\u{00B0}'),
            "plusmn" => out.push('\u{00B1}'),
            "times" => out.push('\u{00D7}'),
            "divide" => out.push('\u{00F7}'),
            "laquo" => out.push('\u{00AB}'),
            "raquo" => out.push('\u{00BB}'),
            "eacute" => out.push('\u{00E9}'),
            "egrave" => out.push('\u{00E8}'),
            "agrave" => out.push('\u{00E0}'),
            "ccedil" => out.push('\u{00E7}'),
            "uuml" => out.push('\u{00FC}'),
            "ouml" => out.push('\u{00F6}'),
            "auml" => out.push('\u{00E4}'),
            "ntilde" => out.push('\u{00F1}'),
            "szlig" => out.push('\u{00DF}'),
            "euro" => out.push('\u{20AC}'),
            "pound" => out.push('\u{00A3}'),
            "yen" => out.push('\u{00A5}'),
            "cent" => out.push('\u{00A2}'),
            "sect" => out.push('\u{00A7}'),
            "para" => out.push('\u{00B6}'),
            "dagger" => out.push('\u{2020}'),
            "larr" => out.push('\u{2190}'),
            "rarr" => out.push('\u{2192}'),
            "uarr" => out.push('\u{2191}'),
            "darr" => out.push('\u{2193}'),
            "harr" => out.push('\u{2194}'),
            "ensp" => out.push('\u{2002}'),
            "emsp" => out.push('\u{2003}'),
            "thinsp" => out.push('\u{2009}'),
            "zwnj" => {}
            "zwj" => {}
            "shy" => {}
            _ => {
                if let Some(n) = ent.strip_prefix('#') {
                    let code = if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X'))
                    {
                        u32::from_str_radix(h, 16).ok()
                    } else {
                        n.parse::<u32>().ok()
                    };
                    if let Some(ch) = code.and_then(char::from_u32) {
                        out.push(ch);
                    }
                } else {
                    out.push(' ');
                }
            }
        }
    }
    out
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut sp = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !sp {
                out.push(' ');
                sp = true;
            }
        } else {
            out.push(c);
            sp = false;
        }
    }
    out
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Find `>` closing a tag, ignoring `>` inside quoted attribute values.
fn scan_tag(src: &str, lt: usize) -> Option<usize> {
    let b = src.as_bytes();
    let mut i = lt + 1;
    let mut quote: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b'>' {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Byte-wise case-insensitive search for `</name`, returning (content_end, after_tag).
fn find_close(src: &str, from: usize, name: &str) -> Option<(usize, usize)> {
    let b = src.as_bytes();
    let nb = name.as_bytes();
    let mut i = from;
    while i + 2 + nb.len() <= b.len() {
        if b[i] == b'<' && b[i + 1] == b'/' && b[i + 2..i + 2 + nb.len()].eq_ignore_ascii_case(nb) {
            let after = i + 2 + nb.len();
            if after >= b.len() || b[after] == b'>' || (b[after] as char).is_whitespace() {
                let gt = src[i..].find('>')? + i;
                return Some((i, gt + 1));
            }
        }
        i += 1;
    }
    None
}

fn parse_attrs(src: &str) -> HashMap<String, String> {
    let b = src.as_bytes();
    let mut i = 0usize;
    let mut out = HashMap::new();
    while i < b.len() {
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let start = i;
        while i < b.len() && !matches!(b[i], b'=' | b' ' | b'\t' | b'\n' | b'\r' | b'/') {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let name = src[start..i].to_lowercase();
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        let mut val = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && (b[i] as char).is_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                i += 1;
                let vs = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                val = src[vs..i].to_string();
                if i < b.len() {
                    i += 1;
                }
            } else {
                let vs = i;
                while i < b.len() && !(b[i] as char).is_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                val = src[vs..i].to_string();
            }
        }
        if !name.is_empty() {
            out.insert(name, decode_entities(&val));
        }
    }
    out
}

fn push_text(els: &mut Vec<El>, parent: usize, raw: &str) {
    let t = collapse_ws(&decode_entities(raw));
    if t.is_empty() {
        return;
    }
    if let Some(Node::Text(prev)) = els[parent].children.last_mut() {
        prev.push_str(&t);
        return;
    }
    els[parent].children.push(Node::Text(t));
}

/// Pop only consecutive matching tops (safe implicit close for p/li/td/tr).
fn close_top(stack: &mut Vec<usize>, els: &[El], tags: &[&str]) {
    while stack.len() > 1 {
        let top = *stack.last().unwrap();
        if tags.contains(&els[top].tag.as_str()) {
            stack.pop();
        } else {
            break;
        }
    }
}

pub fn parse(html: &str) -> Doc {
    let mut els: Vec<El> = vec![El {
        tag: "body".into(),
        attrs: HashMap::new(),
        children: Vec::new(),
        parent: 0,
        style: Style::default(),
    }];
    let mut stack: Vec<usize> = vec![0];
    let mut css = String::new();
    let src = html;
    let mut pos = 0usize;

    while pos < src.len() {
        let Some(rel) = src[pos..].find('<') else {
            push_text(&mut els, *stack.last().unwrap(), &src[pos..]);
            break;
        };
        let lt = pos + rel;
        if lt > pos {
            push_text(&mut els, *stack.last().unwrap(), &src[pos..lt]);
        }

        if src[lt..].starts_with("<!--") {
            match src[lt + 4..].find("-->") {
                Some(e) => {
                    pos = lt + 4 + e + 3;
                    continue;
                }
                None => break,
            }
        }
        if src[lt..].starts_with("<!") || src[lt..].starts_with("<?") {
            match src[lt..].find('>') {
                Some(e) => {
                    pos = lt + e + 1;
                    continue;
                }
                None => break,
            }
        }
        let Some(gt) = scan_tag(src, lt) else {
            push_text(&mut els, *stack.last().unwrap(), &src[lt..]);
            break;
        };
        let inner = &src[lt + 1..gt];
        pos = gt + 1;
        if inner.trim().is_empty() {
            continue;
        }

        if let Some(close) = inner.strip_prefix('/') {
            let name = close.trim().to_lowercase();
            if let Some(idx) = stack.iter().rposition(|&i| els[i].tag == name) {
                stack.truncate(idx.max(1));
            }
            continue;
        }

        let self_closing = inner.trim_end().ends_with('/');
        let body = inner.trim_end().trim_end_matches('/');
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let name = body[..name_end].to_lowercase();
        if name.is_empty() {
            continue;
        }
        let attrs = parse_attrs(&body[name_end..]);

        if name == "style" {
            if let Some((ce, after)) = find_close(src, pos, "style") {
                css.push_str(&src[pos..ce]);
                pos = after;
            }
            continue;
        }
        if name == "script" || name == "noscript" {
            if let Some((_, after)) = find_close(src, pos, &name) {
                pos = after;
            }
            continue;
        }

        match name.as_str() {
            "p" => close_top(&mut stack, &els, &["p"]),
            "li" => close_top(&mut stack, &els, &["li"]),
            "td" | "th" => close_top(&mut stack, &els, &["td", "th"]),
            "tr" => close_top(&mut stack, &els, &["td", "th", "tr"]),
            "thead" | "tbody" | "tfoot" => close_top(
                &mut stack,
                &els,
                &["td", "th", "tr", "thead", "tbody", "tfoot"],
            ),
            _ => {}
        }

        let parent = *stack.last().unwrap();
        let idx = els.len();
        els.push(El {
            tag: name.clone(),
            attrs,
            children: Vec::new(),
            parent,
            style: Style::default(),
        });
        els[parent].children.push(Node::El(idx));
        if !self_closing && !is_void(&name) {
            stack.push(idx);
        }
    }

    if els[0].children.is_empty() {
        let t = collapse_ws(&decode_entities(html));
        if !t.is_empty() {
            els[0].children.push(Node::Text(t));
        }
    }

    let rules = style::parse_stylesheet(&css);
    let mut doc = Doc { els, root: 0 };
    style::cascade(&mut doc, &rules);
    doc
}

/// Remote http(s) image URLs referenced by the document (for opt-in loading).
pub fn remote_urls(doc: &Doc) -> Vec<String> {
    let mut out = Vec::new();
    for el in &doc.els {
        if el.tag == "img" {
            if let Some(src) = el.attrs.get("src") {
                if (src.starts_with("http://") || src.starts_with("https://")) && !out.contains(src)
                {
                    out.push(src.clone());
                }
            }
        }
        if let Some(bg) = el.attrs.get("background") {
            if bg.starts_with("http") && !out.contains(bg) {
                out.push(bg.clone());
            }
        }
        if let Some(u) = &el.style.background_image {
            if u.starts_with("http") && !out.contains(u) {
                out.push(u.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_table_and_text() {
        let d =
            parse("<html><body><table><tr><td>Hi</td><td>There</td></tr></table></body></html>");
        let tags: Vec<&str> = d.els.iter().map(|e| e.tag.as_str()).collect();
        assert!(tags.contains(&"table"));
        assert!(tags.contains(&"td"));
        assert_eq!(tags.iter().filter(|t| **t == "td").count(), 2);
    }

    #[test]
    fn implicit_close_and_void() {
        let d = parse("<p>one<p>two<br>three<img src=\"x\">");
        assert_eq!(d.els.iter().filter(|e| e.tag == "p").count(), 2);
        assert_eq!(d.els.iter().filter(|e| e.tag == "br").count(), 1);
        assert_eq!(d.els.iter().filter(|e| e.tag == "img").count(), 1);
    }

    #[test]
    fn scripts_dropped_styles_captured() {
        let d = parse("<style>p{color:#ff0000}</style><script>evil()</script><p>Safe</p>");
        assert!(d.els.iter().all(|e| e.tag != "script"));
        let p = d.els.iter().find(|e| e.tag == "p").unwrap();
        assert_eq!(p.style.color, egui::Color32::from_rgb(255, 0, 0));
    }

    #[test]
    fn entities_and_quotes_in_attrs() {
        let d = parse("<a href=\"https://x.com/?a=1&amp;b=2\" title=\"a > b\">Caf&eacute;</a>");
        let a = d.els.iter().find(|e| e.tag == "a").unwrap();
        assert_eq!(a.attrs.get("href").unwrap(), "https://x.com/?a=1&b=2");
        assert_eq!(a.attrs.get("title").unwrap(), "a > b");
    }

    #[test]
    fn media_rules_do_not_apply_unconditionally() {
        let d = parse(
            "<style>@media only screen and (max-width:600px){table,tbody,td{display:table !important;width:100% !important}} td{color:#ff0000}</style><table><tr><td>Hi</td></tr></table>",
        );
        let td = d.els.iter().find(|e| e.tag == "td").unwrap();
        assert!(matches!(td.style.display, style::Display::TableCell));
        assert!(matches!(td.style.width, None));
        assert_eq!(td.style.color, egui::Color32::from_rgb(255, 0, 0));
    }
}
