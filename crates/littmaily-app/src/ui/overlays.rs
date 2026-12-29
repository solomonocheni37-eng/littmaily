//! Link-confirm dialog, toasts, fx layer, perf readout.
use crate::app::App;
use crate::core::events::Cmd;
use crate::motion::policy::FxPolicy;
use crate::theme;
use std::time::Instant;

fn link_parts(url: &str) -> (String, String) {
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (s.to_lowercase(), r),
        None => ("link".to_string(), url),
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .rsplit('@')
        .next()
        .unwrap_or(rest)
        .split(':')
        .next()
        .unwrap_or(rest)
        .trim_matches(['[', ']'])
        .to_lowercase();
    let domain = if host.is_empty() {
        "external site".to_string()
    } else {
        host
    };
    (scheme, domain)
}

fn truncate_middle(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max / 2).collect();
    let tail: String = text
        .chars()
        .rev()
        .take(max / 2 - 1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}…{tail}")
}

impl App {
    pub(crate) fn draw_overlays(
        &mut self,
        ctx: &egui::Context,
        policy: FxPolicy,
        now: Instant,
        screen: egui::Rect,
    ) {
        if let Some(url) = self.confirm_url.clone() {
            let (scheme, domain) = link_parts(&url);
            let mut go = ctx.input(|i| i.key_pressed(egui::Key::Enter));
            let mut no = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let win_w = (screen.width() - 48.0).clamp(360.0, 460.0);
            let win_h = 238.0;
            egui::Window::new("Open external link?")
                .id(egui::Id::new("link-confirm-v2"))
                .collapsible(false)
                .resizable(false)
                .fixed_pos(screen.center() - egui::vec2(win_w, win_h) / 2.0)
                .fixed_size(egui::vec2(win_w, win_h))
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .corner_radius(14.0)
                        .inner_margin(egui::Margin::same(14))
                        .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI)),
                )
                .show(ctx, |ui| {
                    let (header, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 42.0),
                        egui::Sense::hover(),
                    );
                    {
                        let p = ui.painter();
                        let stamp = egui::Rect::from_min_size(
                            header.left_top(),
                            egui::vec2(34.0, 34.0),
                        );
                        let inner = theme::stamp_frame(p, stamp, theme::PANEL);
                        theme::envelope_glyph(p, inner.shrink(7.0), theme::GOLD);
                        let domain_text = truncate_middle(&domain, 34);
                        p.text(
                            egui::pos2(header.left() + 46.0, header.top() + 2.0),
                            egui::Align2::LEFT_TOP,
                            domain_text,
                            egui::FontId::proportional(15.0),
                            theme::PAPER,
                        );
                        p.text(
                            egui::pos2(header.left() + 46.0, header.top() + 22.0),
                            egui::Align2::LEFT_TOP,
                            "This opens in your default browser",
                            egui::FontId::proportional(11.0),
                            theme::DIM,
                        );
                        let chip_color = if scheme == "https" {
                            theme::MINT
                        } else {
                            theme::GOLD
                        };
                        theme::count_pill(
                            p,
                            egui::pos2(header.right() - 4.0, header.top() + 16.0),
                            &scheme,
                            theme::SURFACE_HI,
                            chip_color,
                        );
                    }
                    ui.add_space(10.0);
                    egui::Frame::new()
                        .fill(theme::SURFACE)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new(truncate_middle(&url, 180))
                                    .size(11.5)
                                    .monospace()
                                    .color(theme::MUTED),
                            );
                        });
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Cancel")
                                        .size(12.0)
                                        .color(theme::PAPER),
                                )
                                .fill(theme::SURFACE)
                                .corner_radius(8.0)
                                .min_size(egui::vec2(84.0, 30.0)),
                            )
                            .on_hover_text("Esc")
                            .clicked()
                        {
                            no = true;
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Open")
                                                .size(12.5)
                                                .strong()
                                                .color(theme::NIGHT),
                                        )
                                        .fill(theme::MINT)
                                        .corner_radius(8.0)
                                        .min_size(egui::vec2(92.0, 30.0)),
                                    )
                                    .on_hover_text("Enter")
                                    .clicked()
                                {
                                    go = true;
                                }
                            },
                        );
                    });
                });
            if go {
                let _ = open::that(&url);
                self.confirm_url = None;
            } else if no {
                self.confirm_url = None;
            }
        }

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
            egui::Area::new(egui::Id::new("perf-v2"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(
                                    egui::vec2(8.0, 8.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(dot.center(), 3.0, theme::GOLD);
                                ui.label(
                                    egui::RichText::new(line)
                                        .size(11.0)
                                        .color(theme::MUTED)
                                        .monospace(),
                                );
                            });
                        });
                });
        }
    }
}
