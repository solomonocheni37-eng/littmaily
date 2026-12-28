//! Ambient desk scene: procedural shader → persistent offscreen texture → composite.
//! Calm mode skips the scene pass and composites the last frame ("a still from the same film").
pub mod callback;

use crate::motion::power::RunMode;
use crate::theme;

pub fn register(cc: &eframe::CreationContext<'_>) {
    if let Some(rs) = &cc.wgpu_render_state {
        rs.renderer
            .write()
            .callback_resources
            .insert(callback::DeskResources::new(&rs.device, rs.target_format));
    }
}

/// Solid tint first (fallback if wgpu unavailable), then the scene callback on top.
pub fn paint_background(
    ctx: &egui::Context,
    screen: egui::Rect,
    time: f32,
    warmth: f32,
    mode: RunMode,
) {
    ctx.layer_painter(egui::LayerId::background()).rect_filled(
        screen,
        0.0,
        theme::desk_tint(warmth),
    );
    let ppp = ctx.pixels_per_point();
    let cb = callback::DeskCallback {
        time,
        warmth,
        frozen: mode == RunMode::Calm,
        px_w: (screen.width() * ppp) as u32,
        px_h: (screen.height() * ppp) as u32,
    };
    ctx.layer_painter(egui::LayerId::background())
        .add(eframe::egui_wgpu::Callback::new_paint_callback(screen, cb));
}
