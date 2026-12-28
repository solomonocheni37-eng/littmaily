//! Status bar. Moved verbatim from app.rs update().
use crate::app::App;
use crate::motion::power::RunMode;
use crate::theme;
use crate::ui::compose::Compose;

impl App {
    pub(crate) fn draw_status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("status")
            .frame(egui::Frame::new().fill(theme::GLASS).inner_margin(egui::Margin::same(10)))
            .show(ctx, |ui| {
                if self.read_mode {
                    ui.horizontal(|ui| {
                        if ui.button("< Back").on_hover_text("Esc / Backspace").clicked() { self.read_mode = false; }
                        ui.separator();
                        let total = self.messages.len();
                        let pos = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)).map(|i| i + 1).unwrap_or(0);
                        ui.label(egui::RichText::new(format!("{pos} / {total}")).size(12.0).color(theme::MUTED));
                        if ui.button("<").on_hover_text("Previous (k)").clicked() {
                            if let Some(i) = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)) {
                                if i > 0 { let m = self.messages[i - 1].clone(); self.focus = i - 1; self.open_message(&m); }
                            }
                        }
                        if ui.button(">").on_hover_text("Next (j)").clicked() {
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
                            if ui.button("Exit").clicked() { self.read_mode = false; }
                            ui.label(egui::RichText::new("j / k move · Esc back").size(11.0).color(theme::DIM));
                        });
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Littmaily").size(19.0).strong().color(theme::PAPER));
                    let chip = match self.run_mode { RunMode::Calm => "calm", RunMode::Lively => "lively" };
                    let chip_col = if self.run_mode == RunMode::Calm { theme::MINT } else { theme::GOLD };
                    if ui.add(egui::Button::new(egui::RichText::new(chip).size(12.0).color(chip_col))
                        .fill(theme::SURFACE).corner_radius(10.0))
                        .on_hover_text("Ctrl+J cycles Calm / Lively / Auto").clicked() { self.cycle_plan(); }
                    let live = self.selected.as_ref().and_then(|a| self.sync.get(a)).copied().unwrap_or(false);
                    let (orb, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(orb.center(), 4.0, if live { theme::MINT } else { theme::DIM });
                    let unread: i64 = self.mailboxes.iter().map(|b| b.unread_count).sum();
                    ui.label(egui::RichText::new(format!("{unread} unread")).size(12.0).color(theme::MUTED));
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
                        let r = ui.add(egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Filter  ·  Ctrl+K").desired_width(230.0));
                        if self.focus_search { r.request_focus(); self.focus_search = false; }
                        if ui.button("Compose").on_hover_text("c").clicked() { self.compose = Some(Compose::new()); }
                    });
                });
            });
    }
}
