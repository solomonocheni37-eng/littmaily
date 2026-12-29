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
        let mut dismissed_toast = None;
        let toast_w = (ctx.screen_rect().width() - 32.0).clamp(280.0, 420.0);
        egui::Area::new(egui::Id::new("toasts-v2"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -18.0))
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                    for t in &self.items {
                        let age = (now - t.born).as_secs_f32();
                        let ttl = t.ttl.as_secs_f32().max(0.001);
                        let fade_in = if policy.toast_motion {
                            (age / 0.12).min(1.0)
                        } else {
                            1.0
                        };
                        let fade_out = ((ttl - age) / 0.25).clamp(0.0, 1.0);
                        let a = fade_in.min(fade_out);
                        let lower = t.msg.to_lowercase();
                        let tone = if lower.contains("failed") || lower.contains("error") {
                            theme::CORAL
                        } else if t.action.is_some() {
                            theme::GOLD
                        } else if lower.contains("sent")
                            || lower.contains("saved")
                            || lower.contains("restored")
                            || lower.contains("synced")
                            || lower.contains("new")
                            || lower.contains("inbox zero")
                        {
                            theme::MINT
                        } else {
                            theme::GOLD
                        };
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(toast_w, 52.0),
                            egui::Sense::hover(),
                        );
                        let p = ui.painter();
                        p.rect_filled(rect, 10.0, theme::PANEL.gamma_multiply(a));
                        p.rect_stroke(
                            rect,
                            10.0,
                            egui::Stroke::new(1.0_f32, theme::SURFACE_HI.gamma_multiply(a)),
                            egui::StrokeKind::Inside,
                        );
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                rect.left_top() + egui::vec2(0.0, 9.0),
                                egui::vec2(4.0, 34.0),
                            ),
                            2.0,
                            tone.gamma_multiply(a),
                        );
                        let mark = rect.left_center() + egui::vec2(19.0, 0.0);
                        theme::postmark_ring(p, mark, 7.0, tone.gamma_multiply(a));
                        p.circle_filled(mark, 2.0, tone.gamma_multiply(a));
                        let max_chars = if t.action.is_some() { 34 } else { 46 };
                        let msg = if t.msg.chars().count() > max_chars {
                            format!("{}…", t.msg.chars().take(max_chars - 1).collect::<String>())
                        } else {
                            t.msg.clone()
                        };
                        p.text(
                            rect.left_center() + egui::vec2(36.0, -2.0),
                            egui::Align2::LEFT_CENTER,
                            msg,
                            egui::FontId::proportional(13.0),
                            theme::PAPER.gamma_multiply(a),
                        );
                        let frac = (1.0 - age / ttl).clamp(0.0, 1.0);
                        let bar = egui::Rect::from_min_size(
                            rect.left_bottom() + egui::vec2(10.0, -5.0),
                            egui::vec2((rect.width() - 20.0) * frac, 3.0),
                        );
                        p.rect_filled(bar, 2.0, tone.gamma_multiply(a * 0.85));
                        if let Some((label, token)) = &t.action {
                            let br = egui::Rect::from_center_size(
                                rect.right_center() - egui::vec2(58.0, 0.0),
                                egui::vec2(68.0, 28.0),
                            );
                            let resp = ui.interact(
                                br,
                                ui.id().with(("toast-action", t.id)),
                                egui::Sense::click(),
                            );
                            ui.painter().rect_filled(
                                br,
                                8.0,
                                if resp.hovered() {
                                    tone.gamma_multiply(0.32 * a)
                                } else {
                                    theme::SURFACE_HI.gamma_multiply(a)
                                },
                            );
                            ui.painter().text(
                                br.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(12.5),
                                tone.gamma_multiply(a),
                            );
                            if resp.clicked() {
                                fired = Some((t.id, *token));
                                clicked_toast = Some(t.id);
                            }
                        }
                        let xr = egui::Rect::from_center_size(
                            rect.right_top() + egui::vec2(-14.0, 14.0),
                            egui::vec2(20.0, 20.0),
                        );
                        let xresp = ui.interact(
                            xr,
                            ui.id().with(("toast-dismiss", t.id)),
                            egui::Sense::click(),
                        );
                        if xresp.hovered() {
                            ui.painter().rect_filled(
                                xr,
                                6.0,
                                theme::SURFACE_HI.gamma_multiply(a),
                            );
                        }
                        ui.painter().text(
                            xr.center(),
                            egui::Align2::CENTER_CENTER,
                            "x",
                            egui::FontId::proportional(11.0),
                            theme::MUTED.gamma_multiply(a),
                        );
                        if xresp.clicked() {
                            dismissed_toast = Some(t.id);
                        }
                        ui.add_space(8.0);
                    }
                });
            });
        if let Some(id) = clicked_toast {
            self.dismiss(id);
        }
        if let Some(id) = dismissed_toast {
            self.dismiss(id);
        }
        fired
    }
}

pub fn undo_ttl() -> Duration {
    timing::UNDO_WINDOW
}
