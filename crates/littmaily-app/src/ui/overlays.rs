//! Link-confirm dialog, toasts, fx layer, perf readout. Moved verbatim from app.rs.
use crate::app::App;
use crate::core::events::Cmd;
use crate::motion::policy::FxPolicy;
use crate::theme;
use std::time::Instant;

impl App {
    pub(crate) fn draw_overlays(&mut self, ctx: &egui::Context, policy: FxPolicy, now: Instant, screen: egui::Rect) {
        // ---------- link confirm ----------
        if let Some(url) = self.confirm_url.clone() {
            let mut go = false;
            let mut no = false;
            egui::Window::new("Open external link?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .frame(
                    egui::Frame::new()
                        .fill(theme::GLASS)
                        .corner_radius(12.0)
                        .inner_margin(egui::Margin::same(14)),
                )
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(egui::RichText::new(&url).size(12.5).color(theme::PAPER));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Open").clicked() {
                            go = true;
                        }
                        if ui.button("Cancel").clicked() {
                            no = true;
                        }
                    });
                });
            if go {
                let _ = open::that(&url);
                self.confirm_url = None;
            }
            if no {
                self.confirm_url = None;
            }
        }

        // ---------- overlays ----------
        if let Some((_, tok)) = self.toasts.draw(ctx, &policy, now) {
            if let Some(id) = self.send_tokens.remove(&tok) {
                self.core.send(Cmd::CancelSend(id));
            } else {
                self.undo(tok);
            }
        }
        let fg = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("fx"),
        ));
        self.fx.draw(&fg, now, screen);
        if self.governor.show_debug {
            let line = self.governor.debug_line(self.run_mode, self.fx.len());
            egui::Area::new(egui::Id::new("perf"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::NIGHT)
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(line)
                                    .size(11.0)
                                    .color(theme::MUTED)
                                    .monospace(),
                            );
                        });
                });
        }
    }
}
