//! Layout inspector. Writes the source HTML, the computed style tree, and the
//! paint display list to disk, plus an anomaly report. Rendering bugs become
//! readable text instead of guesses from pixels.
use super::layout::{Cmd, Out};
use super::{Doc, Node};
use std::fmt::Write as _;
use std::path::PathBuf;

pub struct Report {
    pub dir: PathBuf,
    pub anomalies: Vec<String>,
}

fn hex(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn clip(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        format!("{t}…")
    } else {
        t
    }
}

fn walk(doc: &Doc, idx: usize, depth: usize, out: &mut String) {
    let el = doc.el(idx);
    let st = &el.style;
    let pad = "  ".repeat(depth);
    let _ = writeln!(
        out,
        "{pad}[{idx}] <{}> disp={:?} w={:?} h={:?} fs={:.1} bold={} align={:?} valign={:?} \
         color={} bg={} pad=({:.0} {:.0} {:.0} {:.0}) margin=({:.0} {:.0} {:.0} {:.0}) border={:.0}",
        el.tag,
        st.display,
        st.width,
        st.height,
        st.font_size,
        st.bold,
        st.align,
        st.valign,
        hex(st.color),
        st.bg.map(hex).unwrap_or_else(|| "-".into()),
        st.pt,
        st.pr,
        st.pb,
        st.pl,
        st.mt,
        st.mr,
        st.mb,
        st.ml,
        st.border_w,
    );
    for k in [
        "width",
        "height",
        "colspan",
        "cellpadding",
        "cellspacing",
        "align",
        "bgcolor",
        "background",
    ] {
        if let Some(v) = el.attrs.get(k) {
            let _ = writeln!(out, "{pad}    @{k}=\"{}\"", clip(v, 80));
        }
    }
    if let Some(v) = el.attrs.get("style") {
        let _ = writeln!(out, "{pad}    @style=\"{}\"", clip(v, 200));
    }
    if el.tag == "img" {
        let _ = writeln!(
            out,
            "{pad}    @src=\"{}\"",
            clip(el.attrs.get("src").map(|s| s.as_str()).unwrap_or(""), 160)
        );
    }
    for c in &el.children {
        match c {
            Node::Text(t) => {
                let _ = writeln!(out, "{pad}  TEXT \"{}\"", clip(t, 90));
            }
            Node::El(i) => walk(doc, *i, depth + 1, out),
        }
    }
}

fn paint_list(out: &Out) -> String {
    let mut s = String::new();
    for (i, c) in out.cmds.iter().enumerate() {
        match c {
            Cmd::Rect {
                rect,
                fill,
                stroke,
                radius,
            } => {
                let _ = writeln!(
                    s,
                    "{i:04} RECT  x={:7.1} y={:7.1} w={:7.1} h={:7.1} fill={} stroke={} r={:.0}",
                    rect.left(),
                    rect.top(),
                    rect.width(),
                    rect.height(),
                    fill.map(hex).unwrap_or_else(|| "-".into()),
                    stroke
                        .map(|(w, c)| format!("{:.1} {}", w, hex(c)))
                        .unwrap_or_else(|| "-".into()),
                    radius,
                );
            }
            Cmd::Text {
                pos,
                text,
                size,
                color,
                bold,
            } => {
                let _ = writeln!(
                    s,
                    "{i:04} TEXT  x={:7.1} y={:7.1} size={:5.1} bold={} color={} \"{}\"",
                    pos.x,
                    pos.y,
                    size,
                    bold,
                    hex(*color),
                    clip(text, 90),
                );
            }
            Cmd::Line { a, b, w, color } => {
                let _ = writeln!(
                    s,
                    "{i:04} LINE  ({:.1},{:.1})->({:.1},{:.1}) w={:.1} {}",
                    a.x,
                    a.y,
                    b.x,
                    b.y,
                    w,
                    hex(*color)
                );
            }
            Cmd::Image { rect, key, .. } => {
                let _ = writeln!(
                    s,
                    "{i:04} IMAGE x={:7.1} y={:7.1} w={:7.1} h={:7.1} key=\"{}\"",
                    rect.left(),
                    rect.top(),
                    rect.width(),
                    rect.height(),
                    clip(key, 140),
                );
            }
            Cmd::Link { rect, url } => {
                let _ = writeln!(
                    s,
                    "{i:04} LINK  x={:7.1} y={:7.1} w={:7.1} h={:7.1} url=\"{}\"",
                    rect.left(),
                    rect.top(),
                    rect.width(),
                    rect.height(),
                    clip(url, 140),
                );
            }
        }
    }
    s
}

/// Right edge of a command, for overflow detection.
fn right_edge(c: &Cmd) -> f32 {
    match c {
        Cmd::Rect { rect, .. } | Cmd::Image { rect, .. } | Cmd::Link { rect, .. } => rect.right(),
        Cmd::Text {
            pos, text, size, ..
        } => pos.x + text.chars().count() as f32 * size * 0.52,
        Cmd::Line { a, b, .. } => a.x.max(b.x),
    }
}

fn anomalies(doc: &Doc, out: &Out, width: f32, slots: usize, textured: usize) -> Vec<String> {
    let mut a = Vec::new();

    for (i, c) in out.cmds.iter().enumerate() {
        let r = right_edge(c);
        if r > width + 1.0 {
            a.push(format!(
                "OVERFLOW  cmd#{i} right={r:.1} > width={width:.1}  {}",
                match c {
                    Cmd::Text { text, .. } => format!("TEXT \"{}\"", clip(text, 60)),
                    Cmd::Image { key, .. } => format!("IMAGE {}", clip(key, 60)),
                    Cmd::Rect { rect, .. } => format!("RECT w={:.1}", rect.width()),
                    _ => "other".into(),
                }
            ));
        }
    }

    // Crushed boxes: very narrow but tall — the collapsed-table-column signature.
    for (i, c) in out.cmds.iter().enumerate() {
        if let Cmd::Rect {
            rect,
            fill: Some(_),
            ..
        } = c
        {
            if rect.width() < 8.0 && rect.height() > 20.0 {
                a.push(format!(
                    "NARROW-BOX cmd#{i} w={:.1} h={:.1}",
                    rect.width(),
                    rect.height()
                ));
            }
        }
    }

    // Vertical text stacking: many short TEXT cmds sharing an x, one char each.
    let mut singles = 0;
    for c in &out.cmds {
        if let Cmd::Text { text, .. } = c {
            if text.trim().chars().count() == 1 {
                singles += 1;
            }
        }
    }
    if singles > 12 {
        a.push(format!(
            "VERTICAL-TEXT {singles} single-character text runs (column too narrow)"
        ));
    }

    if slots > textured {
        a.push(format!(
            "IMAGES-MISSING {} of {} image slots have no texture",
            slots - textured,
            slots
        ));
    }

    // Images hidden by a display:none ancestor.
    fn hidden_imgs(doc: &Doc, idx: usize, hidden: bool, acc: &mut Vec<String>) {
        let el = doc.el(idx);
        let h = hidden || el.style.display == super::style::Display::None;
        if h && el.tag == "img" {
            acc.push(format!(
                "HIDDEN-IMAGE idx={idx} src={}",
                clip(el.attrs.get("src").map(|s| s.as_str()).unwrap_or(""), 80)
            ));
        }
        for c in &el.children {
            if let Node::El(i) = c {
                hidden_imgs(doc, *i, h, acc);
            }
        }
    }
    hidden_imgs(doc, doc.root, false, &mut a);

    a.truncate(60);
    a
}

pub fn dump(
    doc: &Doc,
    out: &Out,
    html: &str,
    width: f32,
    zoom: f32,
    slots: usize,
    textured: usize,
) -> std::io::Result<Report> {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("littmaily")
        .join("debug")
        .join(stamp);
    std::fs::create_dir_all(&dir)?;

    std::fs::write(dir.join("source.html"), html)?;

    let mut tree = String::new();
    walk(doc, doc.root, 0, &mut tree);
    std::fs::write(dir.join("tree.txt"), tree)?;

    std::fs::write(dir.join("paint.txt"), paint_list(out))?;
    std::fs::write(dir.join("tables.txt"), out.tables.join("\n\n"))?;

    let issues = anomalies(doc, out, width, slots, textured);
    let mut summary = String::new();
    let _ = writeln!(
        summary,
        "width={width:.1} zoom={zoom:.2} height={:.1}",
        out.height
    );
    let _ = writeln!(
        summary,
        "elements={} commands={}",
        doc.els.len(),
        out.cmds.len()
    );
    let _ = writeln!(summary, "image slots={slots} textured={textured}");
    let (mut nr, mut nt, mut ni, mut nl, mut nk) = (0, 0, 0, 0, 0);
    for c in &out.cmds {
        match c {
            Cmd::Rect { .. } => nr += 1,
            Cmd::Text { .. } => nt += 1,
            Cmd::Image { .. } => ni += 1,
            Cmd::Line { .. } => nl += 1,
            Cmd::Link { .. } => nk += 1,
        }
    }
    let _ = writeln!(
        summary,
        "rect={nr} text={nt} image={ni} line={nl} link={nk}"
    );
    let narrow = out.tables.iter().filter(|t| t.contains("cols=[")).count();
    let _ = writeln!(summary, "tables laid out={narrow}");
    let _ = writeln!(summary, "\nANOMALIES ({}):", issues.len());
    for i in &issues {
        let _ = writeln!(summary, "  {i}");
    }
    std::fs::write(dir.join("summary.txt"), summary)?;

    Ok(Report {
        dir,
        anomalies: issues,
    })
}
