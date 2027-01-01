//! Email layout engine: min/max-content sizing, the HTML table auto algorithm,
//! inline word wrapping, replaced images. Layout runs in CSS pixels; zoom is
//! applied once at emit time so measurement and painting agree exactly.
//!
//! Output is a flat display list of absolute-positioned commands. `paint` culls
//! to the clip rect, so scrolling a 5000px email only repaints what's visible.
use super::style::{Align, Display, VAlign};
use super::{Doc, El, Node};
use egui::{Color32, FontId, Pos2, Rect};
use std::cell::RefCell;
use std::collections::HashMap;

pub enum Cmd {
    Rect {
        rect: Rect,
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
        radius: f32,
    },
    Text {
        pos: Pos2,
        text: String,
        size: f32,
        color: Color32,
        bold: bool,
        w: f32,
    },
    Line {
        a: Pos2,
        b: Pos2,
        w: f32,
        color: Color32,
    },
    Image {
        rect: Rect,
        key: String,
        radius: f32,
    },
    Link {
        rect: Rect,
        url: String,
    },
}

pub struct ImageInfo {
    pub w: f32,
    pub h: f32,
}

pub struct Out {
    pub cmds: Vec<Cmd>,
    pub height: f32,
    pub tables: Vec<String>,
}

#[derive(Clone, Copy, Default)]
struct W {
    min: f32,
    max: f32,
}

struct Cell {
    idx: usize,
    colspan: usize,
}

fn is_block(d: Display) -> bool {
    matches!(
        d,
        Display::Block | Display::Table | Display::TableRow | Display::TableCell
    )
}

fn font(size: f32) -> FontId {
    FontId::proportional(size.max(1.0))
}

fn img_key(el: &El) -> String {
    let src = el.attrs.get("src").cloned().unwrap_or_default();
    if let Some(cid) = src.strip_prefix("cid:") {
        format!("cid:{}", cid.trim_matches(|c| c == '<' || c == '>'))
    } else {
        src
    }
}

fn sp(p: Pos2, z: f32) -> Pos2 {
    egui::pos2(p.x * z, p.y * z)
}

fn shift(c: &mut Cmd, d: egui::Vec2) {
    match c {
        Cmd::Rect { rect, .. } => *rect = rect.translate(d),
        Cmd::Text { pos, .. } => *pos = egui::pos2(pos.x + d.x, pos.y + d.y),
        Cmd::Line { a, b, .. } => {
            *a = egui::pos2(a.x + d.x, a.y + d.y);
            *b = egui::pos2(b.x + d.x, b.y + d.y);
        }
        Cmd::Image { rect, .. } => *rect = rect.translate(d),
        Cmd::Link { rect, .. } => *rect = rect.translate(d),
    }
}

fn scale(c: &mut Cmd, z: f32) {
    match c {
        Cmd::Rect {
            rect,
            stroke,
            radius,
            ..
        } => {
            *rect = Rect::from_min_size(
                sp(rect.min, z),
                egui::vec2(rect.width() * z, rect.height() * z),
            );
            if let Some((w, _)) = stroke {
                *w *= z;
            }
            *radius *= z;
        }
        Cmd::Text { pos, size, w, .. } => {
            *pos = sp(*pos, z);
            *size *= z;
            *w *= z;
        }
        Cmd::Line { a, b, w, .. } => {
            *a = sp(*a, z);
            *b = sp(*b, z);
            *w *= z;
        }
        Cmd::Image { rect, radius, .. } => {
            *rect = Rect::from_min_size(
                sp(rect.min, z),
                egui::vec2(rect.width() * z, rect.height() * z),
            );
            *radius *= z;
        }
        Cmd::Link { rect, .. } => {
            *rect = Rect::from_min_size(
                sp(rect.min, z),
                egui::vec2(rect.width() * z, rect.height() * z),
            );
        }
    }
}

struct M<'a> {
    doc: &'a Doc,
    ctx: &'a egui::Context,
    imgs: &'a HashMap<String, ImageInfo>,
    z: f32,
    cache: RefCell<HashMap<(usize, u32), W>>,
    tables: RefCell<Vec<String>>,
}

impl<'a> M<'a> {
    /// Measured at the final device size, reported back in CSS px, so wrapping
    /// decisions match the galley that `paint` will actually rasterise.
    fn tw(&self, s: &str, size_css: f32) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let px = size_css * self.z;
        self.ctx
            .fonts(|f| f.layout_no_wrap(s.to_string(), font(px), Color32::BLACK))
            .size()
            .x
            / self.z
    }

    fn longest_word(&self, s: &str, size: f32, breakable: bool) -> f32 {
        // Cap one token's min-content claim. A 300-char URL would otherwise
        // demand its full width as a column minimum and crush siblings in
        // the squeeze branch, even though the inline breaker can split it.
        // Preformatted text is exempt: there, splitting is not allowed.
        let cap = if breakable {
            (size * 18.0).clamp(160.0, 360.0)
        } else {
            f32::MAX
        };
        s.split_whitespace()
            .map(|w| self.tw(w, size).min(cap))
            .fold(0.0, f32::max)
    }

    fn img_size(&self, el: &El, basis: f32) -> (f32, f32) {
        let dw = el.style.width.map(|d| d.resolve(basis));
        let dh = el.style.height.map(|d| d.resolve(basis));
        if let Some(info) = self.imgs.get(&img_key(el)) {
            let ar = if info.w > 0.0 { info.h / info.w } else { 1.0 };
            // Derive the missing dimension from the texture's aspect. Using the
            // full texture width when only `height` was declared stretched
            // @2x icons horizontally (96x96 source drawn into 96x24).
            let (natural_w, natural_h) = match (dw, dh) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, w * ar),
                (None, Some(h)) => (if ar > 0.0 { h / ar } else { h }, h),
                (None, None) => (info.w, info.h),
            };
            // Emulate `img { max-width: 100% }`: never exceed the column.
            let fit = if natural_w > basis && basis > 0.0 {
                basis / natural_w
            } else {
                1.0
            };
            ((natural_w * fit).max(1.0), (natural_h * fit).max(1.0))
        } else {
            // Not loaded / blocked: reserve plausible space so layout doesn't
            // collapse. The reserve must fit the column too: a blocked
            // 1200px banner otherwise paints at full width inside its cell,
            // even though the loaded texture would have been scaled down.
            let cap = basis.max(16.0);
            match (dw, dh) {
                (Some(w), Some(h)) => {
                    let k = if w > cap { cap / w } else { 1.0 };
                    ((w * k).max(1.0), (h * k).max(1.0))
                }
                // Guessing a tall aspect reserved huge blank bands before load.
                // Reserve a modest strip; the real aspect arrives with the texture.
                (Some(w), None) => (w.min(cap).max(1.0), 24.0),
                (None, Some(h)) => ((h * 2.0).clamp(16.0, cap), h.max(1.0)),
                (None, None) => (24.0, 24.0),
            }
        }
    }

    // ---------------- measurement ----------------

    fn measure(&self, idx: usize, basis: f32) -> W {
        let key = (idx, (basis * 4.0).max(0.0) as u32);
        if let Some(w) = self.cache.borrow().get(&key) {
            return *w;
        }
        let w = self.measure_uncached(idx, basis);
        self.cache.borrow_mut().insert(key, w);
        w
    }

    fn measure_uncached(&self, idx: usize, basis: f32) -> W {
        let el = self.doc.el(idx);
        let st = &el.style;
        if st.display == Display::None {
            return W::default();
        }
        let pad = st.pl + st.pr + 2.0 * st.border_w;

        if st.display == Display::Img {
            // Images are shrinkable replaced elements: a small min lets the
            // table size columns from text, then the image fits the result.
            let (_, _) = self.img_size(el, basis);
            let natural = el
                .style
                .width
                .map(|d| d.resolve(basis))
                .or_else(|| self.imgs.get(&img_key(el)).map(|i| i.w))
                .unwrap_or(40.0);
            return W {
                min: 16.0,
                max: natural.min(basis.max(16.0)),
            };
        }
        if st.display == Display::Br {
            return W::default();
        }
        // A fixed width on a table cell is a floor, not a cap: auto table
        // layout grows the column to the cell min-content when that is
        // larger. GitHub declares width:24px on its Status header with
        // 16px left padding; capping at 40 split the word mid-way.
        // Remember the floor and apply it after measuring content below.
        let mut fixed_cell = None;
        if let Some(d) = st.width {
            match d {
                super::style::Dim::Px(v) => {
                    let t = v + pad;
                    if st.display == Display::TableCell {
                        fixed_cell = Some(t);
                    } else {
                        // A fixed width is a real minimum.
                        return W {
                            min: t.min(basis.max(1.0)),
                            max: t,
                        };
                    }
                }
                // CSS treats percentage widths as `auto` for intrinsic sizing.
                // Resolving them here made a nested 100%-width table demand the
                // whole container as its MINIMUM, which crushed sibling columns.
                super::style::Dim::Pct(_) => {}
            }
        }
        if st.display == Display::Table {
            return self.measure_table(idx, basis);
        }

        let mut acc = W::default();
        let mut line = 0.0f32;
        for c in &el.children {
            match c {
                Node::Text(t) => {
                    acc.min = acc.min.max(self.longest_word(t, st.font_size, !st.pre));
                    line += self.tw(t, st.font_size);
                }
                Node::El(ci) => {
                    let cst = &self.doc.el(*ci).style;
                    if cst.display == Display::None {
                        continue;
                    }
                    let cw = self.measure(*ci, basis);
                    if is_block(cst.display) {
                        acc.max = acc.max.max(line);
                        line = 0.0;
                        acc.min = acc.min.max(cw.min);
                        acc.max = acc.max.max(cw.max);
                    } else {
                        acc.min = acc.min.max(cw.min);
                        line += cw.max;
                    }
                }
            }
        }
        acc.max = acc.max.max(line);
        let mut w = W {
            min: acc.min + pad,
            max: acc.max + pad,
        };
        if let Some(t) = fixed_cell {
            // Specified width floors both bounds, but preferred width does
            // not grow past it for wrappable content: max is the larger of
            // the floor and min-content, not max-content.
            w.min = w.min.max(t.min(basis.max(1.0)));
            w.max = w.min.max(t);
        }
        w
    }

    fn gather_rows(&self, idx: usize) -> Vec<Vec<Cell>> {
        let mut rows = Vec::new();
        let mut loose = Vec::new();
        self.walk_rows(idx, &mut rows, &mut loose);
        if !loose.is_empty() {
            rows.push(loose);
        }
        rows
    }

    /// Only descend into row-group elements. NEVER into a nested `table`,
    /// which owns its own rows — descending was the nested-table corruption bug.
    fn walk_rows(&self, idx: usize, rows: &mut Vec<Vec<Cell>>, loose: &mut Vec<Cell>) {
        for c in &self.doc.el(idx).children {
            let Node::El(ci) = c else { continue };
            let child = self.doc.el(*ci);
            match child.tag.as_str() {
                "tr" => {
                    let cells: Vec<Cell> = child
                        .children
                        .iter()
                        .filter_map(|n| match n {
                            Node::El(k) => {
                                let e = self.doc.el(*k);
                                if e.tag == "td" || e.tag == "th" {
                                    Some(Cell {
                                        idx: *k,
                                        colspan: e
                                            .attrs
                                            .get("colspan")
                                            .and_then(|v| v.trim().parse::<usize>().ok())
                                            .unwrap_or(1)
                                            .clamp(1, 64),
                                    })
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        })
                        .collect();
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
                "thead" | "tbody" | "tfoot" => self.walk_rows(*ci, rows, loose),
                "td" | "th" => loose.push(Cell {
                    idx: *ci,
                    colspan: child
                        .attrs
                        .get("colspan")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(1)
                        .clamp(1, 64),
                }),
                _ => {}
            }
        }
    }

    fn col_count(&self, rows: &[Vec<Cell>]) -> usize {
        rows.iter()
            .map(|r| r.iter().map(|c| c.colspan).sum::<usize>())
            .max()
            .unwrap_or(1)
            .max(1)
    }

    fn col_bounds(
        &self,
        rows: &[Vec<Cell>],
        ncols: usize,
        basis: f32,
        cellpadding: f32,
    ) -> (Vec<f32>, Vec<f32>) {
        let mut cmin = vec![0.0f32; ncols];
        let mut cmax = vec![0.0f32; ncols];
        for row in rows {
            let mut col = 0usize;
            for cell in row {
                if col >= ncols {
                    break;
                }
                let span = cell.colspan.min(ncols - col);
                let mut w = self.measure(cell.idx, basis);
                // measure() only counted CSS padding. table() also subtracts
                // the cellpadding fallback at layout time, so a column granted
                // exactly its min-content still had cellpadding stolen from
                // the text box. Count it here so min means min.
                let cst = &self.doc.el(cell.idx).style;
                let extra = (if cst.pl > 0.0 { 0.0 } else { cellpadding })
                    + (if cst.pr > 0.0 { 0.0 } else { cellpadding });
                w.min += extra;
                w.max += extra;
                if span == 1 {
                    cmin[col] = cmin[col].max(w.min);
                    cmax[col] = cmax[col].max(w.max);
                } else {
                    let have_min: f32 = cmin[col..col + span].iter().sum();
                    if w.min > have_min {
                        let add = (w.min - have_min) / span as f32;
                        for k in col..col + span {
                            cmin[k] += add;
                        }
                    }
                    let have_max: f32 = cmax[col..col + span].iter().sum();
                    if w.max > have_max {
                        let add = (w.max - have_max) / span as f32;
                        for k in col..col + span {
                            cmax[k] += add;
                        }
                    }
                }
                col += span;
            }
        }
        for i in 0..ncols {
            cmax[i] = cmax[i].max(cmin[i]);
        }
        (cmin, cmax)
    }

    fn measure_table(&self, idx: usize, basis: f32) -> W {
        let st = &self.doc.el(idx).style;
        let rows = self.gather_rows(idx);
        let n = self.col_count(&rows);
        let (cmin, cmax) = self.col_bounds(&rows, n, basis, st.cellpadding);
        let chrome = st.cellspacing * (n + 1) as f32 + 2.0 * st.border_w;
        W {
            min: cmin.iter().sum::<f32>() + chrome,
            max: cmax.iter().sum::<f32>() + chrome,
        }
    }

    // ---------------- layout ----------------

    fn children(&self, idx: usize, x: f32, y: f32, w: f32, out: &mut Vec<Cmd>) -> f32 {
        let el = self.doc.el(idx);
        let mut cy = y;
        let mut i = 0usize;
        while i < el.children.len() {
            let mut run = Vec::new();
            while i < el.children.len() {
                match &el.children[i] {
                    Node::Text(_) => {
                        run.push(i);
                        i += 1;
                    }
                    Node::El(ci) => {
                        let d = self.doc.el(*ci).style.display;
                        if d == Display::None {
                            i += 1;
                            continue;
                        }
                        if is_block(d) {
                            break;
                        }
                        run.push(i);
                        i += 1;
                    }
                }
            }
            if !run.is_empty() {
                cy = self.inline_run(el, &run, x, cy, w, out);
            }
            if i < el.children.len() {
                match &el.children[i] {
                    Node::El(ci) => {
                        let ci = *ci;
                        cy = self.block(ci, x, cy, w, out);
                        i += 1;
                    }
                    _ => {
                        i += 1;
                    }
                }
            }
        }
        cy
    }

    fn block(&self, idx: usize, x: f32, y: f32, avail: f32, out: &mut Vec<Cmd>) -> f32 {
        let el = self.doc.el(idx);
        let st = &el.style;
        if st.display == Display::None {
            return y;
        }

        let bw = st.border_w;
        let declared = st.width.map(|d| d.resolve(avail));
        let outer = declared
            .unwrap_or(avail - st.ml - st.mr)
            .min(avail - st.ml - st.mr)
            .max(8.0);
        let free = (avail - st.ml - st.mr - outer).max(0.0);
        let bx = x
            + st.ml
            + match st.box_align {
                Align::Center => free / 2.0,
                Align::Right => free,
                Align::Left => 0.0,
            };
        let top = y + st.mt;

        if st.display == Display::Table {
            let h = self.table(idx, bx, top, outer, out);
            return top + h + st.mb;
        }

        if el.tag == "hr" {
            let ly = top + 6.0;
            out.push(Cmd::Line {
                a: Pos2::new(bx, ly),
                b: Pos2::new(bx + outer, ly),
                w: bw.max(1.0),
                color: st.border_color,
            });
            return ly + 6.0 + st.mb;
        }

        // list marker
        if el.tag == "li" {
            let parent = &self.doc.el(el.parent).style;
            let marker = if self.doc.el(el.parent).tag == "ol" {
                let n = self
                    .doc
                    .el(el.parent)
                    .children
                    .iter()
                    .take_while(|c| !matches!(c, Node::El(k) if *k == idx))
                    .filter(|c| matches!(c, Node::El(k) if self.doc.el(*k).tag == "li"))
                    .count()
                    + 1;
                format!("{n}.")
            } else {
                "•".to_string()
            };
            out.push(Cmd::Text {
                pos: Pos2::new(bx - 16.0, top),
                text: marker,
                size: parent.font_size,
                color: st.color,
                bold: false,
                w: 0.0,
            });
        }

        let pl = st.pl + bw;
        let pr = st.pr + bw;
        let pt = st.pt + bw;
        let pb = st.pb + bw;
        let inner_x = bx + pl;
        let inner_w = (outer - pl - pr).max(4.0);
        if inner_w < 24.0 {
            self.tables.borrow_mut().push(format!(
                "NARROW-BLOCK idx={idx} tag={} avail={avail:.1} ml={:.1} mr={:.1} outer={outer:.1} inner_w={inner_w:.1}",
                el.tag, st.ml, st.mr
            ));
        }
        let need_box = st.bg.is_some() || bw > 0.0;
        let box_idx = out.len();
        if need_box {
            out.push(Cmd::Rect {
                rect: Rect::ZERO,
                fill: st.bg,
                stroke: None,
                radius: st.radius,
            });
        }
        let inner_end = self.children(idx, inner_x, top + pt, inner_w, out);
        let content_h = (inner_end - (top + pt)).max(0.0);
        let declared_h = st.height.map(|d| d.resolve(avail));
        let box_h = declared_h
            .unwrap_or(content_h + pt + pb)
            .max(content_h + pt + pb);
        if need_box {
            out[box_idx] = Cmd::Rect {
                rect: Rect::from_min_size(Pos2::new(bx, top), egui::vec2(outer, box_h.max(1.0))),
                fill: st.bg,
                stroke: if bw > 0.0 {
                    Some((bw, st.border_color))
                } else {
                    None
                },
                radius: st.radius,
            };
        }
        // CSS/attribute background images fill their box (stretched, like
        // `background-size: 100% 100%`), painted under the content.
        if let Some(url) = st.background_image.as_ref() {
            if self.imgs.contains_key(url) {
                let at = if need_box { box_idx + 1 } else { box_idx };
                out.insert(
                    at,
                    Cmd::Image {
                        rect: Rect::from_min_size(
                            Pos2::new(bx, top),
                            egui::vec2(outer, box_h.max(1.0)),
                        ),
                        key: url.clone(),
                        radius: 0.0,
                    },
                );
            }
        }
        top + box_h + st.mb
    }

    fn inline_run(
        &self,
        parent: &El,
        run: &[usize],
        x: f32,
        y: f32,
        w: f32,
        out: &mut Vec<Cmd>,
    ) -> f32 {
        #[derive(Clone)]
        struct Item {
            text: String,
            size: f32,
            lh: f32,
            color: Color32,
            bold: bool,
            underline: bool,
            strike: bool,
            link: Option<String>,
            img: Option<(String, f32, f32)>,
            w: f32,
            br: bool,
        }
        let mut items: Vec<Item> = Vec::new();

        fn collect(m: &M, idx: usize, link: &Option<String>, basis: f32, items: &mut Vec<Item>) {
            let el = m.doc.el(idx);
            let st = &el.style;
            if st.display == Display::None {
                return;
            }
            let link = if el.tag == "a" {
                el.attrs.get("href").cloned().or_else(|| link.clone())
            } else {
                link.clone()
            };
            if st.display == Display::Br {
                items.push(Item {
                    text: String::new(),
                    size: st.font_size,
                    lh: st.line_height,
                    color: st.color,
                    bold: st.bold,
                    underline: false,
                    strike: false,
                    link: link.clone(),
                    img: None,
                    w: 0.0,
                    br: true,
                });
                return;
            }
            if st.display == Display::Img {
                let (iw, ih) = m.img_size(el, basis);
                items.push(Item {
                    text: String::new(),
                    size: st.font_size,
                    lh: st.line_height,
                    color: st.color,
                    bold: st.bold,
                    underline: false,
                    strike: false,
                    link: link.clone(),
                    img: Some((img_key(el), iw, ih)),
                    w: iw,
                    br: false,
                });
                return;
            }
            for c in &el.children {
                match c {
                    Node::Text(t) => {
                        for word in t.split_inclusive(' ') {
                            if word.is_empty() {
                                continue;
                            }
                            items.push(Item {
                                text: word.to_string(),
                                size: st.font_size,
                                lh: st.line_height,
                                color: st.color,
                                bold: st.bold,
                                underline: st.underline,
                                strike: st.strike,
                                link: link.clone(),
                                img: None,
                                w: m.tw(word, st.font_size),
                                br: false,
                            });
                        }
                    }
                    Node::El(ci) => collect(m, *ci, &link, basis, items),
                }
            }
        }

        for &i in run {
            match &parent.children[i] {
                Node::Text(t) => {
                    let st = &parent.style;
                    for word in t.split_inclusive(' ') {
                        if word.is_empty() {
                            continue;
                        }
                        items.push(Item {
                            text: word.to_string(),
                            size: st.font_size,
                            lh: st.line_height,
                            color: st.color,
                            bold: st.bold,
                            underline: st.underline,
                            strike: st.strike,
                            link: None,
                            img: None,
                            w: self.tw(word, st.font_size),
                            br: false,
                        });
                    }
                }
                Node::El(ci) => collect(self, *ci, &None, w, &mut items),
            }
        }

        // Browsers collapse whitespace-only runs between blocks to nothing.
        let has_visual = items
            .iter()
            .any(|it| it.img.is_some() || it.br || !it.text.trim().is_empty());
        if !has_visual {
            return y;
        }

        // Break tokens wider than the line — a 300-char URL has no space to
        // wrap at, so without this it overflows the paper horizontally.
        let mut measured: Vec<Item> = Vec::with_capacity(items.len());
        for it in items {
            let nch = it.text.chars().count().max(1) as f32;
            let avg = it.w / nch;
            // Only break when the line can hold a meaningful chunk. Breaking in
            // a narrow box produces one character per line, which is never what
            // a browser does with `overflow-wrap: normal`.
            let can_break = w >= avg * 4.0;
            if it.img.is_none() && !it.br && it.w > w && nch > 1.0 && !can_break {
                self.tables.borrow_mut().push(format!(
                    "OVERFLOW-TOKEN line_w={w:.1} natural={:.1} text=\"{}\"",
                    it.w,
                    it.text.chars().take(40).collect::<String>()
                ));
            }
            if it.img.is_none() && !it.br && it.w > w && nch > 1.0 && can_break {
                let mut chunk = String::new();
                let mut cw = 0.0f32;
                for ch in it.text.chars() {
                    let chw = self.tw(&ch.to_string(), it.size);
                    if cw + chw > w && !chunk.is_empty() {
                        let mut piece = it.clone();
                        piece.text = std::mem::take(&mut chunk);
                        piece.w = cw;
                        measured.push(piece);
                        cw = 0.0;
                    }
                    chunk.push(ch);
                    cw += chw;
                }
                if !chunk.is_empty() {
                    let mut piece = it.clone();
                    piece.text = chunk;
                    piece.w = cw;
                    measured.push(piece);
                }
            } else {
                measured.push(it);
            }
        }
        let items = measured;

        let mut lines: Vec<Vec<Item>> = vec![Vec::new()];
        let mut lw = 0.0f32;
        for it in items {
            if it.br {
                lines.push(Vec::new());
                lw = 0.0;
                continue;
            }
            let is_space = it.img.is_none() && !it.br && it.text.trim().is_empty();
            // Whitespace never needs to render at either line edge.
            if is_space && (lw == 0.0 || lw + it.w > w) {
                continue;
            }
            // Images have empty text; the old guard excluded them from wrapping,
            // so a row of icons marched straight past the line width.
            if !parent.style.pre && lw + it.w > w && lw > 0.0 && !is_space {
                lines.push(Vec::new());
                lw = 0.0;
            }
            lw += it.w;
            lines.last_mut().unwrap().push(it);
        }

        let mut cy = y;
        for line in lines {
            if line.is_empty() {
                cy += parent.style.font_size * parent.style.line_height;
                continue;
            }
            let max_size = line.iter().map(|i| i.size).fold(0.0f32, f32::max);
            let lh_mul = line.iter().map(|i| i.lh).fold(1.0f32, f32::max);
            // A line's box must be tall enough for its tallest image, or the
            // image overflows upward and the following lines print over it.
            let max_img = line
                .iter()
                .filter_map(|i| i.img.as_ref().map(|(_, _, h)| *h))
                .fold(0.0f32, f32::max);
            let lh = (max_size * lh_mul).max(max_size).max(max_img);
            let total: f32 = line.iter().map(|i| i.w).sum();
            let mut cx = match parent.style.align {
                Align::Center => x + (w - total).max(0.0) / 2.0,
                Align::Right => x + (w - total).max(0.0),
                Align::Left => x,
            };
            for it in line {
                if let Some((key, iw, ih)) = it.img {
                    let r = Rect::from_min_size(
                        Pos2::new(cx, cy + (lh - ih).max(0.0) / 2.0),
                        egui::vec2(iw, ih),
                    );
                    out.push(Cmd::Image {
                        rect: r,
                        key,
                        radius: 2.0,
                    });
                    if let Some(url) = it.link {
                        out.push(Cmd::Link { rect: r, url });
                    }
                    cx += iw;
                    continue;
                }
                let ty = cy + (lh - it.size).max(0.0) / 2.0;
                out.push(Cmd::Text {
                    pos: Pos2::new(cx, ty),
                    text: it.text.clone(),
                    size: it.size,
                    color: it.color,
                    bold: it.bold,
                    w: it.w,
                });
                if it.underline {
                    let uy = ty + it.size * 1.08;
                    out.push(Cmd::Line {
                        a: Pos2::new(cx, uy),
                        b: Pos2::new(cx + it.w, uy),
                        w: 0.8,
                        color: it.color,
                    });
                }
                if it.strike {
                    let sy = ty + it.size * 0.55;
                    out.push(Cmd::Line {
                        a: Pos2::new(cx, sy),
                        b: Pos2::new(cx + it.w, sy),
                        w: 0.8,
                        color: it.color,
                    });
                }
                if let Some(url) = it.link {
                    out.push(Cmd::Link {
                        rect: Rect::from_min_size(
                            Pos2::new(cx, ty),
                            egui::vec2(it.w, it.size * 1.2),
                        ),
                        url,
                    });
                }
                cx += it.w;
            }
            cy += lh;
        }
        cy
    }

    fn table(&self, idx: usize, x: f32, y: f32, outer: f32, out: &mut Vec<Cmd>) -> f32 {
        let st = &self.doc.el(idx).style;
        let rows = self.gather_rows(idx);
        if rows.is_empty() {
            return 0.0;
        }
        let n = self.col_count(&rows);
        let sp = st.cellspacing;
        let bw = st.border_w;
        let chrome = sp * (n + 1) as f32 + 2.0 * bw;
        let inner_avail = (outer - chrome).max(4.0);
        let (cmin, cmax) = self.col_bounds(&rows, n, inner_avail, st.cellpadding);
        let cols = distribute(&cmin, &cmax, inner_avail);
        self.tables.borrow_mut().push(format!(
            "table idx={idx} outer={outer:.1} chrome={chrome:.1} avail={inner_avail:.1} n={n}\n  min={cmin:?}\n  max={cmax:?}\n  cols={cols:?}"
        ));

        let mut col_x = vec![0.0f32; n + 1];
        let mut acc = x + bw + sp;
        for i in 0..n {
            col_x[i] = acc;
            acc += cols[i] + sp;
        }
        col_x[n] = acc;

        let need_box = st.bg.is_some() || bw > 0.0;
        let box_idx = out.len();
        if need_box {
            out.push(Cmd::Rect {
                rect: Rect::ZERO,
                fill: st.bg,
                stroke: None,
                radius: st.radius,
            });
        }

        let mut cy = y + bw + sp;
        for row in &rows {
            struct Placed {
                cx: f32,
                cw: f32,
                cmds: Vec<Cmd>,
                pad_l: f32,
                pad_t: f32,
                content_h: f32,
                cell_h: f32,
                bg: Option<Color32>,
                bwid: f32,
                bcol: Color32,
                valign: VAlign,
            }
            let mut placed: Vec<Placed> = Vec::new();
            let mut row_h = 0.0f32;
            let mut col = 0usize;
            for cell in row {
                if col >= n {
                    break;
                }
                let span = cell.colspan.min(n - col);
                let cw = cols[col..col + span].iter().sum::<f32>() + sp * (span - 1) as f32;
                let cst = &self.doc.el(cell.idx).style;
                let pad_l = if cst.pl > 0.0 { cst.pl } else { st.cellpadding };
                let pad_r = if cst.pr > 0.0 { cst.pr } else { st.cellpadding };
                let pad_t = if cst.pt > 0.0 { cst.pt } else { st.cellpadding };
                let pad_b = if cst.pb > 0.0 { cst.pb } else { st.cellpadding };
                let cbw = cst.border_w;
                let inner_w = (cw - pad_l - pad_r - 2.0 * cbw).max(4.0);
                let mut cmds = Vec::new();
                let end = self.children(cell.idx, 0.0, 0.0, inner_w, &mut cmds);
                let content_h = end.max(0.0);
                let declared_h = cst.height.map(|d| d.resolve(cw));
                let cell_h = declared_h
                    .unwrap_or(content_h + pad_t + pad_b + 2.0 * cbw)
                    .max(content_h + pad_t + pad_b + 2.0 * cbw);
                row_h = row_h.max(cell_h);
                placed.push(Placed {
                    cx: col_x[col],
                    cw,
                    cmds,
                    pad_l,
                    pad_t,
                    content_h,
                    cell_h,
                    bg: cst.bg,
                    bwid: cbw,
                    bcol: cst.border_color,
                    valign: cst.valign,
                });
                col += span;
            }

            for p in placed {
                let r = Rect::from_min_size(Pos2::new(p.cx, cy), egui::vec2(p.cw, row_h));
                if p.bg.is_some() || p.bwid > 0.0 {
                    out.push(Cmd::Rect {
                        rect: r,
                        fill: p.bg,
                        stroke: if p.bwid > 0.0 {
                            Some((p.bwid, p.bcol))
                        } else {
                            None
                        },
                        radius: 0.0,
                    });
                }
                let slack = (row_h - p.cell_h).max(0.0);
                let vo = match p.valign {
                    VAlign::Top => 0.0,
                    VAlign::Middle => slack / 2.0,
                    VAlign::Bottom => slack,
                };
                let dx = p.cx + p.pad_l + p.bwid;
                let dy = cy + vo + p.pad_t + p.bwid;
                for mut c in p.cmds {
                    shift(&mut c, egui::vec2(dx, dy));
                    out.push(c);
                }
            }
            cy += row_h + sp;
        }
        let total = cy + bw - y;
        if need_box {
            out[box_idx] = Cmd::Rect {
                rect: Rect::from_min_size(Pos2::new(x, y), egui::vec2(outer, total.max(1.0))),
                fill: st.bg,
                stroke: if bw > 0.0 {
                    Some((bw, st.border_color))
                } else {
                    None
                },
                radius: st.radius,
            };
        }
        total
    }
}

/// HTML table auto-layout: honour minimums, grow toward max-content, then
/// distribute any surplus. Image-only columns get real width instead of zero.
fn distribute(min: &[f32], max: &[f32], avail: f32) -> Vec<f32> {
    let n = min.len();
    if n == 0 {
        return vec![];
    }
    let sum_min: f32 = min.iter().sum();
    let sum_max: f32 = max.iter().sum();
    if avail <= sum_min {
        if sum_min <= 0.0 {
            return vec![avail / n as f32; n];
        }
        // Short-word columns (a Status header, a date, an amount) keep
        // their full min-content. Breaking "Status" into Stat/us to feed
        // a column whose longest token is a 200px email address is the
        // wrong trade: long tokens absorb the whole deficit, floored at
        // 28px, because URLs and addresses break acceptably.
        let short: Vec<bool> = min.iter().map(|m| *m <= 96.0).collect();
        let short_sum: f32 = min
            .iter()
            .zip(&short)
            .filter(|(_, s)| **s)
            .map(|(m, _)| *m)
            .sum();
        let large: Vec<f32> = min
            .iter()
            .zip(&short)
            .filter(|(_, s)| !**s)
            .map(|(m, _)| *m)
            .collect();
        if !large.is_empty() && short_sum + 28.0 * large.len() as f32 <= avail {
            let left = avail - short_sum;
            let large_sum: f32 = large.iter().sum();
            let base = 28.0 * large.len() as f32;
            return min
                .iter()
                .zip(&short)
                .map(|(m, s)| {
                    if *s {
                        *m
                    } else {
                        28.0 + (left - base) * (m - 28.0) / (large_sum - base)
                    }
                })
                .collect();
        }
        // Reserve a readable floor per column FIRST, then share what's left
        // proportionally. Guarantees sum == avail (no horizontal overflow)
        // while keeping every column legible.
        let floors: Vec<f32> = min.iter().map(|m| m.min(28.0).max(1.0)).collect();
        let sum_floor: f32 = floors.iter().sum();
        if sum_floor >= avail {
            let k = avail / sum_floor;
            return floors.iter().map(|f| f * k).collect();
        }
        let gaps: Vec<f32> = min
            .iter()
            .zip(&floors)
            .map(|(m, f)| (m - f).max(0.0))
            .collect();
        let gap_sum: f32 = gaps.iter().sum();
        let left = avail - sum_floor;
        if gap_sum <= 0.0 {
            let e = left / n as f32;
            return floors.iter().map(|f| f + e).collect();
        }
        return floors
            .iter()
            .zip(&gaps)
            .map(|(f, g)| f + left * (g / gap_sum))
            .collect();
    }
    if avail >= sum_max {
        let base: Vec<f32> = if sum_max > 0.0 {
            max.to_vec()
        } else {
            vec![1.0; n]
        };
        let tot: f32 = base.iter().sum();
        let extra = avail - sum_max;
        return base.iter().map(|b| b + extra * (b / tot)).collect();
    }
    let gaps: Vec<f32> = max.iter().zip(min).map(|(a, b)| (a - b).max(0.0)).collect();
    let gap_sum: f32 = gaps.iter().sum();
    let need = avail - sum_min;
    if gap_sum <= 0.0 {
        let e = need / n as f32;
        return min.iter().map(|m| m + e).collect();
    }
    min.iter()
        .zip(&gaps)
        .map(|(m, g)| m + need * (g / gap_sum))
        .collect()
}

pub fn layout(
    doc: &Doc,
    ctx: &egui::Context,
    images: &HashMap<String, ImageInfo>,
    zoom: f32,
    width: f32,
) -> Out {
    let z = zoom.clamp(0.4, 3.0);
    let css_w = (width / z).max(160.0);
    let m = M {
        doc,
        ctx,
        imgs: images,
        z,
        cache: RefCell::new(HashMap::new()),
        tables: RefCell::new(Vec::new()),
    };
    let pad = 16.0;
    let mut cmds = Vec::new();
    m.tables.borrow_mut().push(format!(
        "ROOT width_px={width:.1} zoom={z:.2} css_w={css_w:.1} root_avail={:.1}",
        css_w - 2.0 * pad
    ));
    let end = m.block(doc.root, pad, pad, css_w - 2.0 * pad, &mut cmds);
    let total = end + pad;
    // Email HTML assumes a white canvas.
    cmds.insert(
        0,
        Cmd::Rect {
            rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(css_w, total)),
            fill: Some(Color32::WHITE),
            stroke: None,
            radius: 0.0,
        },
    );
    for c in &mut cmds {
        scale(c, z);
    }
    Out {
        cmds,
        height: total * z,
        tables: m.tables.into_inner(),
    }
}

pub fn paint(
    out: &Out,
    painter: &egui::Painter,
    origin: Pos2,
    clip: Rect,
    images: &HashMap<String, egui::TextureHandle>,
    selection: Option<Selection>,
) {
    let off = origin.to_vec2();
    for (cmd_idx, cmd) in out.cmds.iter().enumerate() {
        match cmd {
            Cmd::Rect {
                rect,
                fill,
                stroke,
                radius,
            } => {
                let r = rect.translate(off);
                if !r.intersects(clip) {
                    continue;
                }
                if let Some(f) = fill {
                    painter.rect_filled(r, *radius, *f);
                }
                if let Some((w, c)) = stroke {
                    painter.rect_stroke(
                        r,
                        *radius,
                        egui::Stroke::new(*w, *c),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            Cmd::Text {
                pos,
                text,
                size,
                color,
                bold,
                w,
            } => {
                let p = *pos + off;
                if p.y + *size < clip.top() || p.y > clip.bottom() {
                    continue;
                }
                if let Some(sel) = selection {
                    if let Some(r) =
                        selection_rect(sel, cmd_idx, *pos, text, *size, *w, painter.ctx())
                    {
                        painter.rect_filled(
                            r.translate(off),
                            2.0,
                            Color32::from_rgba_unmultiplied(64, 128, 255, 90),
                        );
                    }
                }
                let g = painter.layout_no_wrap(text.clone(), font(*size), *color);
                // Faux bold: egui has no bold face loaded; a sub-pixel second
                // pass reads as weight without a second font file.
                if *bold {
                    let g2 = painter.layout_no_wrap(text.clone(), font(*size), *color);
                    painter.galley(p + egui::vec2(0.45, 0.0), g2, *color);
                }
                painter.galley(p, g, *color);
            }
            Cmd::Line { a, b, w, color } => {
                let a = *a + off;
                let b = *b + off;
                if a.y < clip.top() || a.y > clip.bottom() {
                    continue;
                }
                painter.line_segment([a, b], egui::Stroke::new(*w, *color));
            }
            Cmd::Image {
                rect,
                key,
                radius: _,
            } => {
                let r = rect.translate(off);
                if !r.intersects(clip) {
                    continue;
                }
                if let Some(tex) = images.get(key) {
                    painter.image(
                        tex.id(),
                        r,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    // A blocked image must not interrupt reading with a gray slab.
                    // Dashed hairline + centre dot: present, quiet, palette-neutral.
                    let ink = Color32::from_rgb(0xc4, 0xc8, 0xd6);
                    let stroke = egui::Stroke::new(0.8_f32, ink);
                    let dash = 4.0;
                    let mut x = r.left();
                    while x < r.right() {
                        let x2 = (x + dash).min(r.right());
                        painter.line_segment(
                            [egui::pos2(x, r.top()), egui::pos2(x2, r.top())],
                            stroke,
                        );
                        painter.line_segment(
                            [egui::pos2(x, r.bottom()), egui::pos2(x2, r.bottom())],
                            stroke,
                        );
                        x += dash * 2.0;
                    }
                    let mut y = r.top();
                    while y < r.bottom() {
                        let y2 = (y + dash).min(r.bottom());
                        painter.line_segment(
                            [egui::pos2(r.left(), y), egui::pos2(r.left(), y2)],
                            stroke,
                        );
                        painter.line_segment(
                            [egui::pos2(r.right(), y), egui::pos2(r.right(), y2)],
                            stroke,
                        );
                        y += dash * 2.0;
                    }
                    if r.width() > 28.0 && r.height() > 14.0 {
                        painter.circle_filled(r.center(), 2.0, ink);
                    }
                }
            }
            Cmd::Link { .. } => {}
        }
    }
}

pub fn link_at(out: &Out, origin: Pos2, p: Pos2) -> Option<String> {
    for cmd in out.cmds.iter().rev() {
        if let Cmd::Link { rect, url } = cmd {
            if rect.translate(origin.to_vec2()).contains(p) {
                return Some(url.clone());
            }
        }
    }
    None
}

// ---------------- text selection over the display list ----------------

/// A caret position inside one text run. Reading order is display-list
/// order, which is row-major across table cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextPos {
    pub cmd: usize,
    pub byte: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub anchor: TextPos,
    pub focus: TextPos,
}

impl Selection {
    pub fn ordered(&self) -> (TextPos, TextPos) {
        if (self.anchor.cmd, self.anchor.byte) <= (self.focus.cmd, self.focus.byte) {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }
}

fn selectable(text: &str, w: f32) -> bool {
    w > 0.0 && !text.trim().is_empty()
}

fn clamp_byte(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

fn selected_range(sel: Selection, cmd: usize, text: &str) -> Option<(usize, usize)> {
    let (a, b) = sel.ordered();
    if cmd < a.cmd || cmd > b.cmd {
        return None;
    }
    let start = if cmd == a.cmd { a.byte } else { 0 };
    let end = if cmd == b.cmd { b.byte } else { text.len() };
    let start = clamp_byte(text, start);
    let end = clamp_byte(text, end);
    if start >= end {
        None
    } else {
        Some((start, end))
    }
}

fn run_width(ctx: &egui::Context, text: &str, size: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    ctx.fonts(|f| f.layout_no_wrap(text.to_string(), font(size), Color32::BLACK))
        .size()
        .x
}

/// Nearest caret position to a screen point. Vertical distance dominates,
/// so dragging into a cell gap or margin still lands on the intended line.
pub fn text_pos_at(out: &Out, origin: Pos2, p: Pos2, ctx: &egui::Context) -> Option<TextPos> {
    let local = p - origin.to_vec2();
    let mut best: Option<(f32, usize)> = None;
    for (i, cmd) in out.cmds.iter().enumerate() {
        let Cmd::Text {
            pos, text, size, w, ..
        } = cmd
        else {
            continue;
        };
        if !selectable(text, *w) {
            continue;
        }
        let dy = if local.y < pos.y {
            pos.y - local.y
        } else if local.y > pos.y + size * 1.25 {
            local.y - (pos.y + size * 1.25)
        } else {
            0.0
        };
        let dx = if local.x < pos.x {
            pos.x - local.x
        } else if local.x > pos.x + w {
            local.x - (pos.x + w)
        } else {
            0.0
        };
        let score = dy * 10_000.0 + dx;
        if best.map(|(s, _)| score < s).unwrap_or(true) {
            best = Some((score, i));
        }
    }
    let (_, idx) = best?;
    let Cmd::Text {
        pos, text, size, ..
    } = &out.cmds[idx]
    else {
        return None;
    };
    let mut best_byte = 0usize;
    let mut best_dist = f32::MAX;
    for (byte, _) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        let x = pos.x + run_width(ctx, &text[..byte], *size);
        let d = (x - local.x).abs();
        if d < best_dist {
            best_dist = d;
            best_byte = byte;
        }
    }
    Some(TextPos {
        cmd: idx,
        byte: best_byte,
    })
}

pub fn word_selection(
    out: &Out,
    origin: Pos2,
    p: Pos2,
    ctx: &egui::Context,
) -> Option<Selection> {
    let at = text_pos_at(out, origin, p, ctx)?;
    let Cmd::Text { text, .. } = &out.cmds[at.cmd] else {
        return None;
    };
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut start = at.byte;
    while start > 0 {
        let prev = text[..start].chars().next_back()?;
        if !is_word(prev) {
            break;
        }
        start -= prev.len_utf8();
    }
    let mut end = at.byte;
    while end < text.len() {
        let next = text[end..].chars().next()?;
        if !is_word(next) {
            break;
        }
        end += next.len_utf8();
    }
    if start >= end {
        None
    } else {
        Some(Selection {
            anchor: TextPos {
                cmd: at.cmd,
                byte: start,
            },
            focus: TextPos {
                cmd: at.cmd,
                byte: end,
            },
        })
    }
}

pub fn select_all(out: &Out) -> Option<Selection> {
    let mut first: Option<TextPos> = None;
    let mut last: Option<TextPos> = None;
    for (i, cmd) in out.cmds.iter().enumerate() {
        if let Cmd::Text { text, w, .. } = cmd {
            if selectable(text, *w) {
                if first.is_none() {
                    first = Some(TextPos { cmd: i, byte: 0 });
                }
                last = Some(TextPos {
                    cmd: i,
                    byte: text.len(),
                });
            }
        }
    }
    Some(Selection {
        anchor: first?,
        focus: last?,
    })
}

/// Copy text in reading order. Same-row cell gaps become tabs, row and
/// line breaks become newlines, matching browser table copy.
pub fn selected_text(out: &Out, sel: Selection) -> String {
    let mut text_out = String::new();
    let mut prev: Option<(Pos2, f32, f32)> = None;
    for (i, cmd) in out.cmds.iter().enumerate() {
        let Cmd::Text {
            pos,
            text,
            size,
            w,
            ..
        } = cmd
        else {
            continue;
        };
        if *w <= 0.0 {
            continue;
        }
        let Some((s, e)) = selected_range(sel, i, text) else {
            continue;
        };
        let seg = &text[s..e];
        if seg.is_empty() {
            continue;
        }
        let seg_x = pos.x + w * (s as f32 / text.len().max(1) as f32);
        let seg_right = pos.x + w * (e as f32 / text.len().max(1) as f32);
        if !text_out.is_empty()
            && !text_out.ends_with(char::is_whitespace)
            && !seg.starts_with(char::is_whitespace)
        {
            if let Some((ppos, psize, pright)) = prev {
                if (pos.y - ppos.y).abs() > psize * 0.6 || seg_x < pright - 1.0 {
                    text_out.push('\n');
                } else if seg_x > pright + psize * 0.8 {
                    text_out.push('\t');
                } else {
                    text_out.push(' ');
                }
            }
        }
        text_out.push_str(seg);
        prev = Some((*pos, *size, seg_right));
    }
    text_out
}

fn selection_rect(
    sel: Selection,
    cmd_idx: usize,
    pos: Pos2,
    text: &str,
    size: f32,
    w: f32,
    ctx: &egui::Context,
) -> Option<Rect> {
    if w <= 0.0 {
        return None;
    }
    let (s, e) = selected_range(sel, cmd_idx, text)?;
    let x0 = if s == 0 {
        pos.x
    } else {
        pos.x + run_width(ctx, &text[..s], size)
    };
    let x1 = if e == text.len() {
        pos.x + w
    } else {
        pos.x + run_width(ctx, &text[..e], size)
    };
    if x1 <= x0 {
        return None;
    }
    Some(Rect::from_min_size(
        Pos2::new(x0, pos.y - size * 0.08),
        egui::vec2(x1 - x0, size * 1.28),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::parse;

    fn lay(html: &str, w: f32) -> Out {
        let doc = parse(html);
        let ctx = egui::Context::default();
        let mut out = None;
        // Fonts are only installed during a pass; Context::run is the
        // supported headless entry point.
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            out = Some(layout(&doc, ctx, &HashMap::new(), 1.0, w));
        });
        out.expect("layout produced output")
    }

    fn texts(o: &Out) -> String {
        o.cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn image_aspect_preserved_when_only_height_declared() {
        let doc = parse("<img src=\"x\" height=\"24\">");
        let ctx = egui::Context::default();
        let mut imgs = HashMap::new();
        imgs.insert("x".to_string(), ImageInfo { w: 96.0, h: 96.0 });
        let mut out = None;
        let _ = ctx.run(egui::RawInput::default(), |c| {
            out = Some(layout(&doc, c, &imgs, 1.0, 600.0));
        });
        let o = out.expect("layout");
        let (w, h) = o
            .cmds
            .iter()
            .find_map(|c| match c {
                Cmd::Image { rect, .. } => Some((rect.width(), rect.height())),
                _ => None,
            })
            .expect("image command");
        assert!(
            (w - 24.0).abs() < 1.0 && (h - 24.0).abs() < 1.0,
            "stretched to {w}x{h}"
        );
    }

    #[test]
    fn oversized_table_fits_container() {
        let o = lay(
            "<table width=\"900\"><tr><td width=\"600\">aaaa</td>\
             <td width=\"600\">bbbb</td></tr></table>",
            400.0,
        );
        let right = o
            .cmds
            .iter()
            .map(|c| match c {
                Cmd::Rect { rect, .. } => rect.right(),
                Cmd::Image { rect, .. } => rect.right(),
                _ => 0.0,
            })
            .fold(0.0f32, f32::max);
        assert!(right <= 401.0, "content overflowed to {right}");
    }

    #[test]
    fn white_paper_is_first_command() {
        let o = lay("<p>Hi</p>", 600.0);
        assert!(matches!(
            o.cmds.first(),
            Some(Cmd::Rect {
                fill: Some(Color32::WHITE),
                ..
            })
        ));
    }

    #[test]
    fn image_only_cells_get_real_width() {
        // Regression: summing text widths gave these columns 0px.
        let o = lay(
            "<table width=\"600\"><tr><td><img src=\"a\"></td><td><img src=\"b\"></td></tr></table>",
            600.0,
        );
        let widths: Vec<f32> = o
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Image { rect, .. } => Some(rect.width()),
                _ => None,
            })
            .collect();
        assert_eq!(widths.len(), 2);
        assert!(
            widths.iter().all(|w| *w > 20.0),
            "columns collapsed: {widths:?}"
        );
    }

    #[test]
    fn nested_table_keeps_its_own_rows() {
        // Regression: gather_rows descended into nested tables.
        let o = lay(
            "<table><tr><td>OUTER<table><tr><td>INNER</td></tr></table></td></tr></table>",
            600.0,
        );
        let t = texts(&o);
        assert!(t.contains("OUTER"), "{t}");
        assert!(t.contains("INNER"), "{t}");
    }

    #[test]
    fn colspan_spans_two_columns() {
        let o = lay(
            "<table width=\"400\"><tr><td colspan=\"2\">WIDE</td></tr>\
             <tr><td>L</td><td>R</td></tr></table>",
            400.0,
        );
        let t = texts(&o);
        assert!(
            t.contains("WIDE") && t.contains('L') && t.contains('R'),
            "{t}"
        );
    }

    #[test]
    fn percentage_width_fills_container() {
        let o = lay(
            "<table width=\"100%\" bgcolor=\"#ff0000\"><tr><td>x</td></tr></table>",
            500.0,
        );
        let widest = o
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Rect {
                    rect,
                    fill: Some(f),
                    ..
                } if *f == Color32::from_rgb(255, 0, 0) => Some(rect.width()),
                _ => None,
            })
            .fold(0.0f32, f32::max);
        assert!(widest > 400.0, "table did not expand: {widest}");
    }

    #[test]
    fn short_header_column_keeps_min_content() {
        // Regression: the 28px floor cap squeezed the Status column below
        // its longest word while long-token columns kept the width.
        let cols = distribute(&[58.0, 210.0, 180.0], &[58.0, 420.0, 360.0], 320.0);
        assert!((cols[0] - 58.0).abs() < 0.01, "status col {cols:?}");
        assert!((cols.iter().sum::<f32>() - 320.0).abs() < 0.01, "{cols:?}");
        assert!(cols[1] >= 28.0 && cols[2] >= 28.0, "{cols:?}");
    }

    #[test]
    fn status_header_not_split_mid_word() {
        let o = lay(
            "<table cellpadding=\"8\"><tr><th>Status</th><th>Sender</th><th>Subject</th></tr>\
             <tr><td>OK</td><td>someone.with.a.long.address@example-domain.com</td>\
             <td>averylongunbreakablesubjecttokenhere</td></tr></table>",
            340.0,
        );
        let whole = o
            .cmds
            .iter()
            .any(|c| matches!(c, Cmd::Text { text, .. } if text.trim() == "Status"));
        assert!(whole, "Status split: {}", texts(&o));
    }

    #[test]
    fn fixed_width_cell_grows_to_min_content() {
        // Regression: GitHub declares width:24px on the Status header;
        // treating that as a cap split the word into Stat/us.
        let o = lay(
            "<table width=\"598\"><tr>\
             <th style=\"width:24px;padding:16px 0 16px 16px;font-size:14px\">Status</th>\
             <th style=\"width:100%;padding:16px;font-size:14px\">Job</th>\
             <th style=\"padding:16px;font-size:14px\">Annotations</th></tr>\
             <tr><td style=\"padding:16px\">x</td>\
             <td style=\"padding:16px\">Release build windows-x86_64 succeeded in five minutes</td>\
             <td style=\"padding:16px\">1</td></tr></table>",
            630.0,
        );
        assert!(
            o.cmds.iter().any(|c| matches!(
                c,
                Cmd::Text { text, .. } if text.contains("Status")
            )),
            "Status header split: {:?}",
            texts(&o)
        );
    }

    #[test]
    fn long_link_does_not_crush_sibling_columns() {
        // Regression: one unbroken URL claimed its full width as
        // min-content and squeezed the Job column below its minimum.
        let link = "a".repeat(240);
        let html = format!(
            "<table width=\"598\"><tr>\
             <th style=\"width:24px;padding:16px 0 16px 16px;font-size:14px\">Status</th>\
             <th style=\"padding:16px;font-size:14px\">Job</th>\
             <th style=\"padding:16px;font-size:14px\">Link</th>\
             <th style=\"padding:16px;font-size:14px\">Annotations</th></tr>\
             <tr><td style=\"padding:16px\">x</td>\
             <td style=\"padding:16px;font-size:14px\">Release build windows-x86_64</td>\
             <td style=\"padding:16px;font-size:14px\"><a href=\"https://example.com\">https://example.com/{link}</a></td>\
             <td style=\"padding:16px\">1</td></tr></table>"
        );
        let o = lay(&html, 630.0);
        let entry = o
            .tables
            .iter()
            .find(|t| t.contains("n=4"))
            .expect("four-column table in dump");
        let cols: Vec<f32> = entry
            .split("cols=[")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .expect("cols in dump")
            .split(',')
            .map(|v| v.trim().parse().expect("column width"))
            .collect();
        assert_eq!(cols.len(), 4, "{entry}");
        assert!(cols[1] >= 135.0, "Job column crushed: {cols:?}");
        assert!(cols[2] <= 340.0, "link column hogging: {cols:?}");
        assert!(cols[3] >= 85.0, "Annotations crushed: {cols:?}");
    }

    #[test]
    fn wide_blocked_image_fits_its_column() {
        // Regression: a blocked 1200px banner reserved its full declared
        // width inside the cell, overflowing the table.
        let o = lay(
            "<table width=\"598\"><tr>\
             <th style=\"width:24px;padding:16px 0 16px 16px;font-size:14px\">Status</th>\
             <th style=\"padding:16px;font-size:14px\">Job</th>\
             <th style=\"padding:16px;font-size:14px\">Banner</th>\
             <th style=\"padding:16px;font-size:14px\">Annotations</th></tr>\
             <tr><td style=\"padding:16px\">x</td>\
             <td style=\"padding:16px;font-size:14px\">Release build windows-x86_64</td>\
             <td style=\"padding:16px\"><img src=\"banner\" width=\"1200\" height=\"200\"></td>\
             <td style=\"padding:16px\">1</td></tr></table>",
            630.0,
        );
        let entry = o
            .tables
            .iter()
            .find(|t| t.contains("n=4"))
            .expect("four-column table in dump");
        let cols: Vec<f32> = entry
            .split("cols=[")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .expect("cols in dump")
            .split(',')
            .map(|v| v.trim().parse().expect("column width"))
            .collect();
        assert!(cols[1] >= 135.0, "Job column crushed: {cols:?}");
        assert!(cols[3] >= 85.0, "Annotations crushed: {cols:?}");
        let img_w = o
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Image { rect, .. } => Some(rect.width()),
                _ => None,
            })
            .fold(0.0f32, f32::max);
        assert!(img_w <= cols[2], "banner {img_w} wider than its column {cols:?}");
    }

    #[test]
    fn selection_copies_across_table_cells_in_reading_order() {
        let o = lay(
            "<table width=\"598\"><tr>\
             <th style=\"padding:16px;font-size:14px\">Status</th>\
             <th style=\"padding:16px;font-size:14px\">Annotations</th></tr>\
             <tr><td style=\"padding:16px\">x</td>\
             <td style=\"padding:16px\">1</td></tr></table>",
            630.0,
        );
        let sel = select_all(&o).expect("selection");
        assert_eq!(selected_text(&o, sel), "Status\tAnnotations\nx\t1");
    }

    #[test]
    fn text_pos_at_and_partial_selection_hit_the_right_run() {
        let o = lay(
            "<table width=\"598\"><tr>\
             <th style=\"padding:16px;font-size:14px\">Status</th>\
             <th style=\"padding:16px;font-size:14px\">Annotations</th></tr></table>",
            630.0,
        );
        let find = |want: &str| {
            o.cmds
                .iter()
                .enumerate()
                .find_map(|(i, c)| match c {
                    Cmd::Text { pos, text, .. } if text == want => Some((i, *pos)),
                    _ => None,
                })
                .expect("run")
        };
        let (status_i, _) = find("Status");
        let (ann_i, ann_pos) = find("Annotations");
        // Fonts only exist inside a pass, same as lay() above.
        let ctx = egui::Context::default();
        let mut hit = None;
        let mut word = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            hit = text_pos_at(&o, Pos2::ZERO, ann_pos + egui::vec2(2.0, 2.0), ctx);
            word = word_selection(&o, Pos2::ZERO, ann_pos + egui::vec2(20.0, 2.0), ctx);
        });
        let at = hit.expect("hit");
        assert_eq!(at.cmd, ann_i);
        assert!(at.byte <= 2, "byte {}", at.byte);
        let sel = Selection {
            anchor: TextPos {
                cmd: status_i,
                byte: 2,
            },
            focus: TextPos {
                cmd: ann_i,
                byte: 4,
            },
        };
        assert_eq!(selected_text(&o, sel), "atus\tAnno");
        let word = word.expect("word");
        assert_eq!(selected_text(&o, word), "Annotations");
    }

    #[test]
    fn whitespace_between_blocks_adds_no_phantom_lines() {
        let tight = lay("<div>a</div><div>b</div>", 400.0);
        let loose = lay("<div>a</div>\n   \n<div>b</div>", 400.0);
        assert!(
            (tight.height - loose.height).abs() < 2.0,
            "{} vs {}",
            tight.height,
            loose.height
        );
    }
}
