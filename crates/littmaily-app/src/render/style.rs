//! CSS cascade for email: defaults + <style> rules + presentational attrs + inline.
use super::{Doc, El};
use egui::Color32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Display {
    Block,
    Inline,
    Table,
    TableRow,
    TableCell,
    Img,
    Br,
    None,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

/// Absolute or percentage length. Percentages resolve against the container.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dim {
    Px(f32),
    Pct(f32),
}

impl Dim {
    pub fn resolve(self, basis: f32) -> f32 {
        match self {
            Dim::Px(v) => v,
            Dim::Pct(p) => basis * p / 100.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Style {
    pub display: Display,
    pub color: Color32,
    pub bg: Option<Color32>,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub align: Align,
    /// Set only by the `align` ATTRIBUTE (centers the box, not the text).
    pub box_align: Align,
    pub valign: VAlign,
    pub line_height: f32,
    pub mt: f32,
    pub mb: f32,
    pub ml: f32,
    pub mr: f32,
    pub pt: f32,
    pub pb: f32,
    pub pl: f32,
    pub pr: f32,
    pub border_w: f32,
    pub border_color: Color32,
    pub radius: f32,
    pub width: Option<Dim>,
    pub height: Option<Dim>,
    pub background_image: Option<String>,
    pub max_width: Option<Dim>,
    pub max_height: Option<f32>,
    pub opacity: f32,
    pub visibility_hidden: bool,
    pub overflow_hidden: bool,
    pub cellpadding: f32,
    pub cellspacing: f32,
    pub pre: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            color: Color32::from_rgb(0x1a, 0x1a, 0x1a),
            bg: None,
            font_size: 14.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            align: Align::Left,
            box_align: Align::Left,
            valign: VAlign::Middle,
            line_height: 1.45,
            mt: 0.0,
            mb: 0.0,
            ml: 0.0,
            mr: 0.0,
            pt: 0.0,
            pb: 0.0,
            pl: 0.0,
            pr: 0.0,
            border_w: 0.0,
            border_color: Color32::from_rgb(0xcc, 0xcc, 0xcc),
            radius: 0.0,
            width: None,
            height: None,
            background_image: None,
            max_width: None,
            max_height: None,
            opacity: 1.0,
            visibility_hidden: false,
            overflow_hidden: false,
            cellpadding: 0.0,
            cellspacing: 0.0,
            pre: false,
        }
    }
}

pub fn named_color(n: &str) -> Option<Color32> {
    Some(match n.to_lowercase().as_str() {
        "black" => Color32::from_rgb(0, 0, 0),
        "white" => Color32::from_rgb(255, 255, 255),
        "red" => Color32::from_rgb(255, 0, 0),
        "green" => Color32::from_rgb(0, 128, 0),
        "blue" => Color32::from_rgb(0, 0, 255),
        "yellow" => Color32::from_rgb(255, 255, 0),
        "orange" => Color32::from_rgb(255, 165, 0),
        "purple" => Color32::from_rgb(128, 0, 128),
        "gray" | "grey" => Color32::from_rgb(128, 128, 128),
        "silver" => Color32::from_rgb(192, 192, 192),
        "navy" => Color32::from_rgb(0, 0, 128),
        "teal" => Color32::from_rgb(0, 128, 128),
        "maroon" => Color32::from_rgb(128, 0, 0),
        "olive" => Color32::from_rgb(128, 128, 0),
        "lime" => Color32::from_rgb(0, 255, 0),
        "aqua" | "cyan" => Color32::from_rgb(0, 255, 255),
        "fuchsia" | "magenta" => Color32::from_rgb(255, 0, 255),
        "transparent" => Color32::TRANSPARENT,
        _ => return None,
    })
}

pub fn parse_color(s: &str) -> Option<Color32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        return match h.len() {
            3 => {
                let r = u8::from_str_radix(&h[0..1].repeat(2), 16).ok()?;
                let g = u8::from_str_radix(&h[1..2].repeat(2), 16).ok()?;
                let b = u8::from_str_radix(&h[2..3].repeat(2), 16).ok()?;
                Some(Color32::from_rgb(r, g, b))
            }
            6 => {
                let r = u8::from_str_radix(&h[0..2], 16).ok()?;
                let g = u8::from_str_radix(&h[2..4], 16).ok()?;
                let b = u8::from_str_radix(&h[4..6], 16).ok()?;
                Some(Color32::from_rgb(r, g, b))
            }
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")) {
        let inner = inner.trim_end_matches(')');
        let p: Vec<f32> = inner
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect();
        if p.len() >= 3 {
            return Some(Color32::from_rgb(p[0] as u8, p[1] as u8, p[2] as u8));
        }
        return None;
    }
    named_color(s)
}

fn num(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("px") {
        return v.trim().parse().ok();
    }
    if let Some(v) = s.strip_suffix("pt") {
        return v.trim().parse::<f32>().ok().map(|x| x * 1.333);
    }
    if s.ends_with('%') || s.ends_with("em") || s.ends_with("rem") || s == "auto" {
        return None;
    }
    s.parse().ok()
}

pub fn dim(s: &str) -> Option<Dim> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix('%') {
        return v.trim().parse().ok().map(Dim::Pct);
    }
    num(s).map(Dim::Px)
}

/// Pulls the first http(s) url out of a CSS `url(...)` token.
fn extract_url(val: &str) -> Option<String> {
    let i = val.find("url(")?;
    let rest = val[i + 4..].trim_start_matches(|c| c == '\'' || c == '"');
    let end = rest.find([')', '\'', '"'])?;
    let u = rest[..end].trim();
    if u.starts_with("http://") || u.starts_with("https://") {
        Some(u.to_string())
    } else {
        None
    }
}

fn apply_decl(st: &mut Style, prop: &str, val: &str) {
    let val = val.trim().trim_end_matches("!important").trim();
    match prop {
        "color" => {
            if let Some(c) = parse_color(val) {
                st.color = c;
            }
        }
        "background" | "background-color" => {
            let first = val.split_whitespace().next().unwrap_or(val);
            if let Some(c) = parse_color(first) {
                st.bg = Some(c);
            }
            if let Some(u) = extract_url(val) {
                st.background_image = Some(u);
            }
        }
        "font-size" => {
            if let Some(v) = num(val) {
                st.font_size = v.clamp(6.0, 72.0);
            }
        }
        "font-weight" => {
            st.bold = val == "bold"
                || val == "bolder"
                || val.parse::<i32>().map(|n| n >= 600).unwrap_or(false)
        }
        "font-style" => st.italic = val == "italic" || val == "oblique",
        "text-decoration" | "text-decoration-line" => {
            st.underline = val.contains("underline");
            st.strike = val.contains("line-through");
        }
        "text-align" => {
            st.align = match val {
                "center" => Align::Center,
                "right" => Align::Right,
                _ => Align::Left,
            }
        }
        "vertical-align" => {
            st.valign = match val {
                "top" => VAlign::Top,
                "bottom" => VAlign::Bottom,
                _ => VAlign::Middle,
            }
        }
        "line-height" => {
            if let Ok(v) = val.trim_end_matches("px").parse::<f32>() {
                st.line_height = if val.ends_with("px") {
                    v / st.font_size.max(1.0)
                } else {
                    v.clamp(0.8, 3.0)
                };
            }
        }
        "margin" => {
            let parts: Vec<f32> = val.split_whitespace().filter_map(num).collect();
            match parts.len() {
                1 => {
                    st.mt = parts[0];
                    st.mb = parts[0];
                    st.ml = parts[0];
                    st.mr = parts[0];
                }
                2 => {
                    st.mt = parts[0];
                    st.mb = parts[0];
                    st.ml = parts[1];
                    st.mr = parts[1];
                }
                4 => {
                    st.mt = parts[0];
                    st.mr = parts[1];
                    st.mb = parts[2];
                    st.ml = parts[3];
                }
                _ => {}
            }
        }
        "margin-top" => {
            if let Some(v) = num(val) {
                st.mt = v;
            }
        }
        "margin-bottom" => {
            if let Some(v) = num(val) {
                st.mb = v;
            }
        }
        "margin-left" => {
            if let Some(v) = num(val) {
                st.ml = v;
            }
        }
        "margin-right" => {
            if let Some(v) = num(val) {
                st.mr = v;
            }
        }
        "padding" => {
            let parts: Vec<f32> = val.split_whitespace().filter_map(num).collect();
            match parts.len() {
                1 => {
                    st.pt = parts[0];
                    st.pb = parts[0];
                    st.pl = parts[0];
                    st.pr = parts[0];
                }
                2 => {
                    st.pt = parts[0];
                    st.pb = parts[0];
                    st.pl = parts[1];
                    st.pr = parts[1];
                }
                4 => {
                    st.pt = parts[0];
                    st.pr = parts[1];
                    st.pb = parts[2];
                    st.pl = parts[3];
                }
                _ => {}
            }
        }
        "padding-top" => {
            if let Some(v) = num(val) {
                st.pt = v;
            }
        }
        "padding-bottom" => {
            if let Some(v) = num(val) {
                st.pb = v;
            }
        }
        "padding-left" => {
            if let Some(v) = num(val) {
                st.pl = v;
            }
        }
        "padding-right" => {
            if let Some(v) = num(val) {
                st.pr = v;
            }
        }
        "border" => {
            st.border_w = val.split_whitespace().find_map(num).unwrap_or(1.0).max(0.0);
            if let Some(c) = val.split_whitespace().find_map(parse_color) {
                st.border_color = c;
            }
            if val.contains("none") {
                st.border_w = 0.0;
            }
        }
        "border-width" => {
            if let Some(v) = num(val) {
                st.border_w = v;
            }
        }
        "border-color" => {
            if let Some(c) = parse_color(val) {
                st.border_color = c;
            }
        }
        "border-radius" => {
            if let Some(v) = num(val) {
                st.radius = v;
            }
        }
        "width" => st.width = dim(val),
        "max-width" => st.max_width = dim(val),
        "max-height" => st.max_height = num(val),
        "opacity" => {
            if let Ok(v) = val.parse::<f32>() {
                st.opacity = v.clamp(0.0, 1.0);
            }
        }
        "visibility" => st.visibility_hidden = val == "hidden" || val == "collapse",
        "overflow" | "overflow-x" | "overflow-y" => st.overflow_hidden = val.contains("hidden"),
        "height" => st.height = dim(val),
        "display" => {
            st.display = match val {
                "none" => Display::None,
                "block" => Display::Block,
                "inline" | "inline-block" => Display::Inline,
                "table" => Display::Table,
                "table-row" => Display::TableRow,
                "table-cell" => Display::TableCell,
                _ => st.display,
            }
        }
        "white-space" => st.pre = val == "pre" || val == "pre-wrap",
        _ => {}
    }
}

fn apply_inline(st: &mut Style, css: &str) {
    for decl in css.split(';') {
        if let Some((p, v)) = decl.split_once(':') {
            apply_decl(st, p.trim().to_lowercase().as_str(), v);
        }
    }
}

#[derive(Clone)]
struct SelPart {
    tag: Option<String>,
    class: Option<String>,
    id: Option<String>,
}

#[derive(Clone)]
pub struct Rule {
    chain: Vec<SelPart>,
    decls: Vec<(String, String)>,
    spec: u32,
}

pub fn parse_stylesheet(css: &str) -> Vec<Rule> {
    let mut rules = Vec::new();
    let mut i = 0usize;
    while i < css.len() {
        let Some(o) = css[i..].find('{') else { break };
        let open = i + o;
        let sel = css[i..open].trim();
        let sel = sel.rsplit(';').next().unwrap_or(sel).trim();
        // At-rules (@media, @font-face, ...) wrap nested rules. The cascade
        // has no viewport width, so skip the whole block: applying mobile
        // media rules unconditionally turned every td into display:table
        // with width:100% and blanked the email.
        if sel.starts_with('@') {
            let mut depth = 0usize;
            let mut j = open;
            while j < css.len() {
                match css.as_bytes()[j] {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        let Some(c) = css[open..].find('}') else { break };
        let close = open + c;
        let body = &css[open + 1..close];
        if !sel.is_empty() {
            let decls: Vec<(String, String)> = body
                .split(';')
                .filter_map(|d| {
                    d.split_once(':')
                        .map(|(p, v)| (p.trim().to_lowercase(), v.trim().to_string()))
                })
                .collect();
            for one in sel.split(',') {
                let chain: Vec<SelPart> = one
                    .split_whitespace()
                    .map(|tok| {
                        let mut p = SelPart {
                            tag: None,
                            class: None,
                            id: None,
                        };
                        if let Some(c) = tok.strip_prefix('.') {
                            p.class = Some(c.to_string());
                        } else if let Some(h) = tok.strip_prefix('#') {
                            p.id = Some(h.to_string());
                        } else {
                            p.tag = Some(tok.to_lowercase());
                        }
                        p
                    })
                    .collect();
                let spec = chain
                    .iter()
                    .map(|p| {
                        if p.id.is_some() {
                            100
                        } else if p.class.is_some() {
                            10
                        } else {
                            1
                        }
                    })
                    .sum();
                if !chain.is_empty() {
                    rules.push(Rule {
                        chain,
                        decls: decls.clone(),
                        spec,
                    });
                }
            }
        }
        i = close + 1;
    }
    rules
}

fn matches_part(el: &El, p: &SelPart) -> bool {
    if let Some(t) = &p.tag {
        if &el.tag != t {
            return false;
        }
    }
    if let Some(id) = &p.id {
        if el.attrs.get("id").map(|s| s != id).unwrap_or(true) {
            return false;
        }
    }
    if let Some(c) = &p.class {
        let cls = el.attrs.get("class").cloned().unwrap_or_default();
        if !cls.split_whitespace().any(|x| x == c) {
            return false;
        }
    }
    true
}

fn matches(doc: &Doc, idx: usize, rule: &Rule) -> bool {
    let chain = &rule.chain;
    let Some(last) = chain.last() else {
        return false;
    };
    if !matches_part(&doc.els[idx], last) {
        return false;
    }
    let mut ci = chain.len() as i32 - 2;
    let mut cur = doc.els[idx].parent;
    while ci >= 0 {
        if matches_part(&doc.els[cur], &chain[ci as usize]) {
            ci -= 1;
        }
        if cur == 0 {
            break;
        }
        cur = doc.els[cur].parent;
    }
    ci < 0
}

fn default_style(tag: &str) -> Style {
    let mut s = Style::default();
    match tag {
        "html" | "body" | "div" | "section" | "article" | "header" | "footer" | "center"
        | "form" => {
            s.display = Display::Block;
        }
        "p" => {
            s.display = Display::Block;
            s.mt = 8.0;
            s.mb = 8.0;
        }
        "h1" => {
            s.display = Display::Block;
            s.font_size = 26.0;
            s.bold = true;
            s.mt = 12.0;
            s.mb = 8.0;
        }
        "h2" => {
            s.display = Display::Block;
            s.font_size = 22.0;
            s.bold = true;
            s.mt = 10.0;
            s.mb = 6.0;
        }
        "h3" => {
            s.display = Display::Block;
            s.font_size = 18.0;
            s.bold = true;
            s.mt = 8.0;
            s.mb = 4.0;
        }
        "h4" | "h5" | "h6" => {
            s.display = Display::Block;
            s.font_size = 15.0;
            s.bold = true;
            s.mt = 6.0;
            s.mb = 4.0;
        }
        "b" | "strong" => {
            s.bold = true;
        }
        "i" | "em" | "cite" | "var" => {
            s.italic = true;
        }
        "u" | "ins" => {
            s.underline = true;
        }
        "s" | "strike" | "del" => {
            s.strike = true;
        }
        "a" => {
            s.color = Color32::from_rgb(0x1a, 0x6f, 0xd0);
            s.underline = true;
        }
        "small" => {
            s.font_size = 11.0;
        }
        "big" => {
            s.font_size = 18.0;
        }
        "code" | "tt" | "kbd" | "samp" => {
            s.font_size = 13.0;
        }
        "pre" => {
            s.display = Display::Block;
            s.pre = true;
            s.font_size = 13.0;
            s.mt = 8.0;
            s.mb = 8.0;
        }
        "blockquote" => {
            s.display = Display::Block;
            s.ml = 16.0;
            s.pl = 10.0;
            s.border_w = 3.0;
            s.border_color = Color32::from_rgb(0xcc, 0xcc, 0xcc);
            s.mt = 8.0;
            s.mb = 8.0;
            s.color = Color32::from_rgb(0x55, 0x55, 0x55);
        }
        "ul" | "ol" | "dl" => {
            s.display = Display::Block;
            s.pl = 24.0;
            s.mt = 6.0;
            s.mb = 6.0;
        }
        "li" | "dd" | "dt" => {
            s.display = Display::Block;
        }
        "hr" => {
            s.display = Display::Block;
            s.border_w = 1.0;
            s.mt = 10.0;
            s.mb = 10.0;
        }
        "br" => {
            s.display = Display::Br;
        }
        "img" => {
            s.display = Display::Img;
        }
        "table" => {
            s.display = Display::Table;
        }
        "tr" => {
            s.display = Display::TableRow;
        }
        // Browser default td padding is 0; emails set cellpadding or CSS padding.
        "td" => {
            s.display = Display::TableCell;
            s.valign = VAlign::Middle;
        }
        "th" => {
            s.display = Display::TableCell;
            s.valign = VAlign::Middle;
            s.bold = true;
            s.align = Align::Center;
        }
        "head" | "title" | "meta" | "link" | "base" | "style" => {
            s.display = Display::None;
        }
        _ => {}
    }
    s
}

fn inherit(child: &mut Style, parent: &Style) {
    child.color = parent.color;
    child.font_size = parent.font_size;
    child.bold = parent.bold;
    child.italic = parent.italic;
    child.underline = parent.underline;
    child.strike = parent.strike;
    child.align = parent.align;
    child.line_height = parent.line_height;
    child.pre = parent.pre;
}

pub fn cascade(doc: &mut Doc, rules: &[Rule]) {
    for idx in 0..doc.els.len() {
        let tag = doc.els[idx].tag.clone();
        let parent = doc.els[idx].parent;
        let parent_style = if idx == 0 {
            Style {
                display: Display::Block,
                ..Style::default()
            }
        } else {
            doc.els[parent].style.clone()
        };
        let mut st = default_style(&tag);
        if idx != 0 {
            inherit(&mut st, &parent_style);
        }

        let attrs = doc.els[idx].attrs.clone();
        if let Some(c) = attrs.get("bgcolor").and_then(|v| parse_color(v)) {
            st.bg = Some(c);
        }
        if let Some(bg) = attrs.get("background") {
            if bg.starts_with("http://") || bg.starts_with("https://") {
                st.background_image = Some(bg.clone());
            }
        }
        if let Some(c) = attrs.get("color").and_then(|v| parse_color(v)) {
            st.color = c;
        }
        if let Some(w) = attrs.get("width").and_then(|v| dim(v)) {
            st.width = Some(w);
        }
        if let Some(h) = attrs.get("height").and_then(|v| dim(v)) {
            st.height = Some(h);
        }
        if let Some(a) = attrs.get("align") {
            let al = match a.to_lowercase().as_str() {
                "center" => Align::Center,
                "right" => Align::Right,
                _ => Align::Left,
            };
            st.box_align = al;
            if tag == "td"
                || tag == "th"
                || tag == "tr"
                || tag == "table"
                || tag == "div"
                || tag == "p"
            {
                st.align = al;
            }
        }
        if let Some(v) = attrs.get("valign") {
            st.valign = match v.to_lowercase().as_str() {
                "top" => VAlign::Top,
                "bottom" => VAlign::Bottom,
                _ => VAlign::Middle,
            };
        }
        if let Some(b) = attrs.get("border").and_then(|v| num(v)) {
            if b > 0.0 {
                st.border_w = b;
            }
        }
        if tag == "table" {
            if let Some(v) = attrs.get("cellpadding").and_then(|v| num(v)) {
                st.cellpadding = v;
            }
            if let Some(v) = attrs.get("cellspacing").and_then(|v| num(v)) {
                st.cellspacing = v;
            }
        }
        if tag == "font" {
            if let Some(c) = attrs.get("color").and_then(|v| parse_color(v)) {
                st.color = c;
            }
            if let Some(sz) = attrs.get("size").and_then(|v| v.parse::<i32>().ok()) {
                st.font_size = match sz {
                    1 => 10.0,
                    2 => 13.0,
                    3 => 16.0,
                    4 => 18.0,
                    5 => 24.0,
                    6 => 32.0,
                    _ => 16.0,
                };
            }
        }

        let mut applicable: Vec<&Rule> = rules.iter().filter(|r| matches(doc, idx, r)).collect();
        applicable.sort_by_key(|r| r.spec);
        for r in applicable {
            for (p, v) in &r.decls {
                apply_decl(&mut st, p, v);
            }
        }
        if let Some(css) = attrs.get("style") {
            apply_inline(&mut st, css);
        }
        // Replaced elements stay replaced no matter what the stylesheet says.
        // Email CSS routinely declares `img { display: block }`; honouring that
        // turned every image into an empty box with no texture lookup.
        // Email preheaders and spacer hacks hide content with zero max-size +
        // overflow:hidden, or opacity:0 / visibility:hidden. Honour all of them
        // so preview text never renders inside the body.
        let zero_box = st.overflow_hidden
            && (st.max_height == Some(0.0)
                || matches!(st.max_width, Some(Dim::Px(v)) if v <= 0.0)
                || matches!(st.max_width, Some(Dim::Pct(v)) if v <= 0.0));
        if zero_box || st.opacity <= 0.01 || st.visibility_hidden {
            st.display = Display::None;
        }
        if st.display != Display::None {
            if tag == "img" {
                st.display = Display::Img;
            } else if tag == "br" {
                st.display = Display::Br;
            }
        }
        // Table structure stays structural, like img/br above: email CSS
        // that restyles td/tr/table display breaks row/cell layout.
        if st.display != Display::None {
            match tag.as_str() {
                "td" | "th" => st.display = Display::TableCell,
                "tr" => st.display = Display::TableRow,
                "table" => st.display = Display::Table,
                _ => {}
            }
        }
        doc.els[idx].style = st;
    }
}
