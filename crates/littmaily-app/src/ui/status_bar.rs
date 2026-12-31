//! Status bar. Moved verbatim from app.rs update().
use crate::app::App;
use crate::motion::power::{PowerPlan, RunMode};
use crate::theme;
use crate::ui::compose::Compose;

impl App {
    pub(crate) fn draw_status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("status")
            .frame(egui::Frame::new().fill(theme::GLASS).inner_margin(egui::Margin::same(10)))
            .show(ctx, |ui| {
                if self.read_mode {
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new("< Back").fill(theme::SURFACE).corner_radius(8.0)).on_hover_text("Esc / Backspace").clicked() { self.read_mode = false; }
                        ui.separator();
                        let total = self.messages.len();
                        let pos = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)).map(|i| i + 1).unwrap_or(0);
                        ui.label(egui::RichText::new(format!("{pos} / {total}")).size(12.0).color(theme::MUTED));
                        if ui.add(egui::Button::new("<").fill(theme::SURFACE).corner_radius(8.0)).on_hover_text("Previous (k)").clicked() {
                            if let Some(i) = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)) {
                                if i > 0 { let m = self.messages[i - 1].clone(); self.focus = i - 1; self.open_message(&m); }
                            }
                        }
                        if ui.add(egui::Button::new(">").fill(theme::SURFACE).corner_radius(8.0)).on_hover_text("Next (j)").clicked() {
                            if let Some(i) = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)) {
                                if i + 1 < self.messages.len() { let m = self.messages[i + 1].clone(); self.focus = i + 1; self.open_message(&m); }
                            }
                        }
                        ui.separator();
                        if let Some(k) = &self.open_key {
                            if let Some(m) = self.messages.iter().find(|m| m.uid == k.2 && m.account_id == k.0) {
                                ui.label(egui::RichText::new(m.subject.as_deref().unwrap_or("(no subject)")).size(14.0).strong().color(theme::PAPER));
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new("Exit").fill(theme::SURFACE).corner_radius(8.0)).clicked() { self.read_mode = false; }
                            ui.label(egui::RichText::new("j / k move · Esc back").size(11.0).color(theme::DIM));
                        });
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    let (brand, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                    let inner = theme::stamp_frame(ui.painter(), brand, theme::GLASS);
                    theme::envelope_glyph(ui.painter(), inner.shrink(3.0), theme::GOLD);
                    theme::postmark_ring(
                        ui.painter(),
                        brand.right_top() - egui::vec2(2.0, 2.0),
                        6.0,
                        theme::MINT,
                    );
                    ui.label(egui::RichText::new("Littmaily").size(19.0).strong().color(theme::PAPER));
                    let mode = match self.run_mode { RunMode::Calm => "Calm", RunMode::Lively => "Lively" };
                    let chip = match self.plan {
                        PowerPlan::Auto => format!("Auto \u{b7} {mode}"),
                        PowerPlan::Calm => "Calm".to_string(),
                        PowerPlan::Lively => "Lively".to_string(),
                    };
                    let chip_col = if self.run_mode == RunMode::Calm { theme::MINT } else { theme::GOLD };
                    if ui.add(egui::Button::new(egui::RichText::new(chip).size(12.0).color(chip_col))
                        .fill(theme::SURFACE).corner_radius(10.0))
                        .on_hover_text("Ctrl+J cycles Calm / Lively / Auto").clicked() { self.cycle_plan(); }
                    let connected = self.selected.as_ref().and_then(|a| self.sync.get(a)).copied();
                    let live = connected == Some(true);
                    let (orb, orb_resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                    theme::postmark_ring(
                        ui.painter(),
                        orb.center(),
                        7.0,
                        if live { theme::MINT } else { theme::DIM },
                    );
                    ui.painter().circle_filled(orb.center(), 2.5, if live { theme::MINT } else { theme::DIM });
                    orb_resp.on_hover_text(match connected {
                        Some(true) => "Connected",
                        Some(false) => "Not connected",
                        None => "Connection unknown",
                    });
                    let unread: i64 = self.mailboxes.iter().map(|b| b.unread_count).sum();
                    let unread_text = format!("{unread} unread");
                    let unread_w = ui.painter()
                        .layout_no_wrap(unread_text.clone(), egui::FontId::proportional(10.5), theme::PAPER)
                        .size()
                        .x
                        + 16.0;
                    let (pill_rect, _) = ui.allocate_exact_size(egui::vec2(unread_w, 18.0), egui::Sense::hover());
                    theme::count_pill(
                        ui.painter(),
                        pill_rect.right_center(),
                        &unread_text,
                        if unread > 0 { theme::CORAL } else { theme::SURFACE },
                        if unread > 0 { theme::NIGHT } else { theme::MUTED },
                    );
                    let icons = self.cfg.sender_icons;
                    if ui.add(egui::Button::new(egui::RichText::new(if icons { "Icons" } else { "Initials" }).size(11.5)
                        .color(if icons { theme::MINT } else { theme::MUTED }))
                        .fill(theme::SURFACE).corner_radius(10.0))
                        .on_hover_text("Sender icons are fetched from the sender's own domain and cached encrypted")
                        .clicked()
                    {
                        self.cfg.sender_icons = !icons;
                        self.avatar_asked.clear();
                        self.avatar_svc_asked.clear();
                        self.avatar_failed.clear();
                        self.save_cfg();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                    .fill(theme::SURFACE)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (mag, _) = ui.allocate_exact_size(
                                egui::vec2(18.0, 18.0),
                                egui::Sense::hover(),
                            );
                            let mp = ui.painter();
                            mp.circle_stroke(
                                mag.center() + egui::vec2(-2.0, -2.0),
                                5.0,
                                egui::Stroke::new(1.5_f32, theme::MUTED),
                            );
                            mp.line_segment(
                                [
                                    mag.center() + egui::vec2(2.0, 2.0),
                                    mag.center() + egui::vec2(6.0, 6.0),
                                ],
                                egui::Stroke::new(1.5_f32, theme::MUTED),
                            );
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.search)
                                    .hint_text("Filter · Enter = server")
                                    .frame(false)
                                    .desired_width(190.0),
                            )
                            .on_hover_text("Enter searches the server in this mailbox");
                            if self.focus_search {
                                r.request_focus();
                                self.focus_search = false;
                            }
                            if (r.has_focus() || r.lost_focus())
                                && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                self.search_server();
                                self.focus_search = true;
                            }
                            if r.has_focus()
                                && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                if self.search.is_empty() && self.server_query.is_none() && !self.searching {
                                    r.surrender_focus();
                                } else {
                                    self.clear_search();
                                }
                            }
                            if !self.search.trim().is_empty() {
                                if !self.drafts_mode && !self.outbox_mode {
                                    ui.label(
                                        egui::RichText::new(if self.searching { "...".to_string() } else { format!("{}", self.rows().len()) })
                                            .size(11.0)
                                            .strong()
                                            .color(theme::MINT),
                                    )
                                    .on_hover_text("Matches in this mailbox");
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("x")
                                                .size(11.0)
                                                .color(theme::MUTED),
                                        )
                                        .fill(egui::Color32::TRANSPARENT)
                                        .corner_radius(6.0)
                                        .min_size(egui::vec2(20.0, 20.0)),
                                    )
                                    .on_hover_text("Clear filter (Esc)")
                                    .clicked()
                                {
                                    self.clear_search();
                                    self.focus_search = true;
                                }
                            }
                        });
                    });
                        if ui.add(
                            egui::Button::new(
                                egui::RichText::new("Compose").size(13.0).strong().color(theme::NIGHT),
                            )
                            .fill(theme::MINT)
                            .corner_radius(9.0),
                        )
                        .on_hover_text("c")
                        .clicked() { self.compose = Some(Compose::new()); }
                    });
                });
            });
    }
}
