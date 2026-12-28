//! Hand-rolled toasts. NOT egui-notify: its internal animation loop would keep
//! the repaint loop awake behind the governor's back. Lifetimes register
//! deadlines with the governor; motion style comes from FxPolicy.

use crate::motion::policy::{FxPolicy, timing};
use crate::theme;
use std::time::{Duration, Instant};

pub struct Toast {
    pub id: u64,
    pub msg: String,
    pub action: Option<(String, u64)>, // (label, token returned to the app)
    pub born: Instant,
    pub ttl: Duration,
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
}

impl Toasts {
    pub fn push(
        &mut self,
        msg: impl Into<String>,
        ttl: Duration,
        action: Option<(String, u64)>,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.items.push(Toast {
            id,
            msg: msg.into(),
            action,
            born: Instant::now(),
            ttl,
        });
        if self.items.len() > 4 {
            self.items.remove(0);
        }
        id
    }

    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|t| t.id != id);
    }
    pub fn tick(&mut self, now: Instant) {
        self.items.retain(|t| now - t.born < t.ttl);
    }
    pub fn next_deadline(&self) -> Option<Instant> {
        self.items.iter().map(|t| t.born + t.ttl).min()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns the action token of a clicked toast button.
    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        policy: &FxPolicy,
        now: Instant,
    ) -> Option<(u64, u64)> {
        if self.items.is_empty() {
            return None;
        }
        let mut fired = None;
        let mut clicked_toast = None;
        egui::Area::new(egui::Id::new("toasts"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -18.0))
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                    for t in &self.items {
                        let age = (now - t.born).as_secs_f32();
                        let ttl = t.ttl.as_secs_f32();
                        let fade_in = if policy.toast_motion {
                            (age / 0.12).min(1.0)
                        } else {
                            1.0
                        };
                        let fade_out = ((ttl - age) / 0.25).clamp(0.0, 1.0);
                        let a = fade_in.min(fade_out);
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(330.0, 46.0), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(rect, 0.0, theme::PANEL.gamma_multiply(a));
                        p.rect_stroke(
                            rect,
                            0.0,
                            egui::Stroke::new(1.0_f32, theme::MINT.gamma_multiply(a)),
                            egui::StrokeKind::Inside,
                        );
                        p.text(
                            rect.left_center() + egui::vec2(12.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            &t.msg,
                            egui::FontId::proportional(13.0),
                            theme::PAPER.gamma_multiply(a),
                        );
                        // life bar
                        let frac = (1.0 - age / ttl).clamp(0.0, 1.0);
                        let bar = egui::Rect::from_min_size(
                            rect.left_bottom() + egui::vec2(0.0, -3.0),
                            egui::vec2(rect.width() * frac, 3.0),
                        );
                        p.rect_filled(bar, 0.0, theme::MINT.gamma_multiply(a * 0.8));

                        if let Some((label, token)) = &t.action {
                            let br = egui::Rect::from_center_size(
                                rect.right_center() - egui::vec2(42.0, 0.0),
                                egui::vec2(64.0, 26.0),
                            );
                            let resp = ui.interact(
                                br,
                                ui.id().with(("toast", t.id)),
                                egui::Sense::click(),
                            );
                            ui.painter().rect_filled(
                                br,
                                0.0,
                                if resp.hovered() {
                                    theme::MINT.gamma_multiply(0.35 * a)
                                } else {
                                    theme::NIGHT.gamma_multiply(a)
                                },
                            );
                            ui.painter().text(
                                br.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(12.5),
                                theme::MINT.gamma_multiply(a),
                            );
                            if resp.clicked() {
                                fired = Some((t.id, *token));
                                clicked_toast = Some(t.id);
                            }
                        }
                        ui.add_space(8.0);
                    }
                });
            });
        if let Some(id) = clicked_toast {
            self.dismiss(id);
        }
        fired
    }
}

pub fn undo_ttl() -> Duration {
    timing::UNDO_WINDOW
}
