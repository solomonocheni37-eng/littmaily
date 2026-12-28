//! Cozy post-office palette: indigo desk, warm paper, coral/mint/gold accents.
use egui::{Color32, Context, FontId, Pos2, Stroke};

pub const NIGHT: Color32 = Color32::from_rgb(0x1A, 0x1B, 0x2E);
pub const PANEL: Color32 = Color32::from_rgb(0x23, 0x24, 0x42);
pub const SURFACE: Color32 = Color32::from_rgb(0x2E, 0x30, 0x52);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x3A, 0x3D, 0x66);
pub const CORAL: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
pub const MINT: Color32 = Color32::from_rgb(0x4E, 0xCD, 0xC4);
pub const GOLD: Color32 = Color32::from_rgb(0xFF, 0xD1, 0x66);
pub const AMBER: Color32 = Color32::from_rgb(0xE8, 0xA3, 0x3D);
pub const PAPER: Color32 = Color32::from_rgb(0xEF, 0xEA, 0xE4);
pub const MUTED: Color32 = Color32::from_rgb(0x8B, 0x87, 0xA3);
pub const DIM: Color32 = Color32::from_rgb(0x60, 0x5C, 0x7A);
/// Panel fill: translucent so the ambient desk scene reads through.
pub const GLASS: Color32 = Color32::from_rgba_premultiplied(0x20, 0x21, 0x3C, 0xCC);
/// Rendered email sits on white paper, exactly like a browser, so the
/// message's own (usually dark) CSS text stays readable on our dark chrome.
pub const EMAIL_PAPER: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);

pub fn apply(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    let v = &mut style.visuals;
    v.dark_mode = true;
    v.panel_fill = NIGHT;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x14, 0x15, 0x26);
    v.faint_bg_color = Color32::from_rgb(0x20, 0x21, 0x3C);
    v.override_text_color = Some(PAPER);
    v.hyperlink_color = MINT;
    v.warn_fg_color = AMBER;
    v.error_fg_color = CORAL;
    v.selection.bg_fill = Color32::from_rgb(0x40, 0x43, 0x74);
    v.selection.stroke = Stroke::new(1.0_f32, MINT);
    v.window_stroke = Stroke::new(1.0_f32, SURFACE_HI);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, SURFACE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, SURFACE_HI);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, PAPER);
    v.widgets.hovered.weak_bg_fill = SURFACE_HI;
    v.widgets.hovered.bg_fill = SURFACE_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, MINT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, PAPER);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x4A, 0x4E, 0x82);
    v.widgets.active.bg_fill = Color32::from_rgb(0x4A, 0x4E, 0x82);
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, GOLD);
    v.widgets.open.weak_bg_fill = SURFACE_HI;
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.scroll.bar_width = 8.0;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    ctx.set_style(style);
}

fn font_files(dir: &std::path::Path, depth: u8, out: &mut Vec<std::path::PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            font_files(&p, depth - 1, out);
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
            if ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf") {
                out.push(p);
            }
        }
    }
}

/// Load a system font with broad Unicode coverage (egui's built-ins emit tofu).
/// Handles Debian's layout (/usr/share/fonts/opentype/inter/*.otf) as well as
/// truetype/ and user-local dirs. Preference: Inter Regular > any Inter >
/// DejaVuSans > NotoSans Regular. Falls back silently to egui defaults.
pub fn install_fonts(ctx: &Context) {
    let mut files = Vec::new();
    for root in ["/usr/share/fonts", "/usr/local/share/fonts"] {
        font_files(std::path::Path::new(root), 4, &mut files);
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = std::path::PathBuf::from(home).join(".local/share/fonts");
        font_files(&p, 3, &mut files);
    }
    let name = |p: &std::path::PathBuf| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let pick = files
        .iter()
        .find(|p| {
            let n = name(p);
            n == "Inter-Regular.otf" || n == "Inter-Regular.ttf"
        })
        .or_else(|| {
            files.iter().find(|p| {
                let n = name(p);
                n.contains("Inter") && n.contains("Regular") && !n.contains("Display")
            })
        })
        .or_else(|| {
            files.iter().find(|p| {
                let n = name(p);
                n.contains("Inter") && !n.contains("Display")
            })
        })
        .or_else(|| files.iter().find(|p| name(p) == "DejaVuSans.ttf"))
        .or_else(|| {
            files.iter().find(|p| {
                let n = name(p);
                n.contains("NotoSans") && n.contains("Regular")
            })
        });
    let Some(path) = pick else {
        tracing::warn!("No suitable system font found; egui defaults may show tofu");
        return;
    };
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("body".to_owned(), egui::FontData::from_owned(bytes).into());
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "body".to_owned());
    ctx.set_fonts(fonts);
    tracing::info!("Loaded font: {}", path.display());
}

pub fn desk_tint(warmth: f32) -> Color32 {
    let w = warmth.clamp(0.0, 1.0);
    let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * w) as u8;
    Color32::from_rgb(l(0x1A, 0x3A), l(0x1B, 0x2C), l(0x2E, 0x2A))
}

pub fn fit_text(
    p: &egui::Painter,
    pos: Pos2,
    max_w: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    if max_w <= 4.0 || text.is_empty() {
        return 0.0;
    }
    let g = p.layout_no_wrap(text.to_owned(), font.clone(), color);
    if g.size().x <= max_w {
        let w = g.size().x;
        p.galley(pos, g, color);
        return w;
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if p.layout_no_wrap(s, font.clone(), color).size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let s: String = chars[..lo].iter().collect::<String>() + "…";
    let g = p.layout_no_wrap(s, font, color);
    let w = g.size().x;
    p.galley(pos, g, color);
    w
}

pub fn right_text(p: &egui::Painter, right: f32, y: f32, text: &str, font: FontId, color: Color32) {
    let g = p.layout_no_wrap(text.to_owned(), font, color);
    p.galley(egui::pos2(right - g.size().x, y), g, color);
}

pub fn sender_name(from: &str) -> String {
    let n = from
        .split('<')
        .next()
        .unwrap_or(from)
        .trim()
        .trim_matches('"')
        .trim();
    if n.is_empty() {
        sender_addr(from)
    } else {
        n.to_string()
    }
}

pub fn sender_addr(from: &str) -> String {
    if let (Some(a), Some(b)) = (from.find('<'), from.find('>')) {
        if b > a + 1 {
            return from[a + 1..b].trim().to_string();
        }
    }
    from.trim().to_string()
}

pub fn initials(name: &str) -> String {
    let mut out = String::new();
    for w in name.split_whitespace().take(2) {
        if let Some(c) = w.chars().next() {
            out.extend(c.to_uppercase());
        }
    }
    if out.is_empty() {
        out.push('?');
    }
    out
}

pub fn avatar_color(name: &str) -> Color32 {
    const C: [Color32; 6] = [
        CORAL,
        MINT,
        GOLD,
        Color32::from_rgb(0x9B, 0x8C, 0xFF),
        Color32::from_rgb(0x7F, 0xD4, 0x8A),
        Color32::from_rgb(0xFF, 0x9E, 0x6B),
    ];
    let h = name
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    C[(h % 6) as usize]
}

pub fn rel_time(date: &Option<String>) -> String {
    let Some(d) = date else { return String::new() };
    match chrono::DateTime::parse_from_rfc2822(d) {
        Ok(dt) => {
            let s = (chrono::Utc::now() - dt.with_timezone(&chrono::Utc)).num_seconds();
            if s < 60 {
                "now".into()
            } else if s < 3600 {
                format!("{}m", s / 60)
            } else if s < 86400 {
                format!("{}h", s / 3600)
            } else if s < 86400 * 30 {
                format!("{}d", s / 86400)
            } else {
                dt.format("%b %d").to_string()
            }
        }
        Err(_) => d.chars().take(10).collect(),
    }
}

pub fn human_size(n: usize) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f32 / 1024.0)
    } else {
        format!("{:.1} MB", n as f32 / (1024.0 * 1024.0))
    }
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [
        ((r + m) * 255.0).clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).clamp(0.0, 255.0) as u8,
    ]
}

/// Deterministic identicon for any seed. Guarantees every sender has an image
/// avatar with no network and no per-domain special cases.
pub fn identicon(seed: &str) -> egui::ColorImage {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let hue = ((h >> 40) % 360) as f32;
    let fg = hsl_to_rgb(hue, 0.65, 0.62);
    let bg = hsl_to_rgb(hue, 0.45, 0.16);

    const N: usize = 5;
    const CELL: usize = 8;
    const SIZE: usize = N * CELL;
    const R: f32 = 10.0;
    let edge = SIZE as f32 - 1.0 - R;

    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (fx, fy) = (x as f32, y as f32);
            let dx = (R - fx).max(fx - edge).max(0.0);
            let dy = (R - fy).max(fy - edge).max(0.0);
            let inside = dx * dx + dy * dy <= R * R;
            let gx = x / CELL;
            let gy = y / CELL;
            let cx = if gx >= 3 { 4 - gx } else { gx };
            let c = if (h >> (cx * 5 + gy)) & 1 == 1 {
                fg
            } else {
                bg
            };
            rgba.extend_from_slice(&[c[0], c[1], c[2], if inside { 255 } else { 0 }]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba)
}
