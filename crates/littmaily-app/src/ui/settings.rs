//! Settings: motion, sender icons, accounts.
use crate::app::App;
use crate::core::events::Cmd;
use crate::motion::power::PowerPlan;
use crate::theme;
use std::time::Instant;

fn chip(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let fill = if selected {
        theme::SURFACE_HI
    } else {
        theme::SURFACE
    };
    let color = if selected {
        theme::GOLD
    } else {
        theme::PAPER_DIM
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(12.0).color(color))
            .fill(fill)
            .corner_radius(8.0),
    )
    .clicked()
}

fn toggle_row(ui: &mut egui::Ui, label: &str, hint: &str, on: bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(label).size(13.0).color(theme::PAPER));
            ui.label(egui::RichText::new(hint).size(11.0).color(theme::MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            clicked = chip(ui, if on { "On" } else { "Off" }, on);
        });
    });
    clicked
}

impl App {
    pub(crate) fn draw_settings(&mut self, ctx: &egui::Context, screen: egui::Rect) {
        if !self.settings_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.confirm_remove.is_some() {
                self.confirm_remove = None;
            } else {
                self.settings_open = false;
            }
            return;
        }

        let win_w = (screen.width() - 48.0).clamp(480.0, 600.0);
        let win_h = (screen.height() - 48.0).clamp(460.0, 580.0);
        let mut close = false;
        let mut add_account = false;

        egui::Window::new("Settings")
            .id(egui::Id::new("settings-v1"))
            .title_bar(false)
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
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Settings")
                            .size(18.0)
                            .color(theme::PAPER),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if chip(ui, "Close", false) {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .id_salt("settings-scroll")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        theme::section_label(ui, "MOTION");
                        ui.horizontal(|ui| {
                            if chip(ui, "Calm", self.plan == PowerPlan::Calm) {
                                self.plan = PowerPlan::Calm;
                                self.request_mode(crate::motion::power::resolve(self.plan, self.power));
                                self.save_cfg();
                            }
                            if chip(ui, "Lively", self.plan == PowerPlan::Lively) {
                                self.plan = PowerPlan::Lively;
                                self.request_mode(crate::motion::power::resolve(self.plan, self.power));
                                self.save_cfg();
                            }
                            if chip(ui, "Auto", self.plan == PowerPlan::Auto) {
                                self.plan = PowerPlan::Auto;
                                self.request_mode(crate::motion::power::resolve(self.plan, self.power));
                                self.save_cfg();
                            }
                        });
                        ui.label(
                            egui::RichText::new("Calm idles at zero frames. Auto follows battery and power state.")
                                .size(11.0)
                                .color(theme::MUTED),
                        );
                        ui.add_space(6.0);
                        if toggle_row(
                            ui,
                            "Reduced motion",
                            "Settles springs and flashes immediately.",
                            self.cfg.reduced_motion,
                        ) {
                            self.cfg.reduced_motion = !self.cfg.reduced_motion;
                            if self.cfg.reduced_motion {
                                self.fx.settle(Instant::now());
                            }
                            self.save_cfg();
                        }
                        if toggle_row(
                            ui,
                            "Perf overlay",
                            "Frame timing and repaint governor state.",
                            self.governor.show_debug,
                        ) {
                            self.governor.show_debug = !self.governor.show_debug;
                            self.save_cfg();
                        }

                        ui.add_space(12.0);
                        theme::section_label(ui, "SENDER ICONS");
                        if toggle_row(
                            ui,
                            "Sender icons",
                            "Off shows generated identicons for every sender.",
                            self.cfg.sender_icons,
                        ) {
                            self.cfg.sender_icons = !self.cfg.sender_icons;
                            self.avatar_asked.clear();
                            self.avatar_svc_asked.clear();
                            self.save_cfg();
                        }
                        if toggle_row(
                            ui,
                            "Avatar services",
                            "Fetches missing sender icons from avatar services. Off keeps cached icons only.",
                            self.cfg.avatar_services,
                        ) {
                            self.cfg.avatar_services = !self.cfg.avatar_services;
                            if self.cfg.avatar_services {
                                self.avatar_svc_asked.clear();
                                self.avatar_failed.clear();
                            }
                            self.save_cfg();
                        }

                        ui.add_space(12.0);
                        theme::section_label(ui, "UPDATES");
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Littmaily {}",
                                crate::core::update::CURRENT_VERSION
                            ))
                            .size(13.0)
                            .color(theme::PAPER),
                        );
                        let label = if self.update_busy {
                            "Checking..."
                        } else {
                            "Check for updates"
                        };
                        if chip(ui, label, false) && !self.update_busy {
                            self.update_busy = true;
                            self.update_status.clear();
                            self.update_info = None;
                            self.core.send(Cmd::CheckUpdate);
                        }
                    });
                    if !self.update_status.is_empty() {
                        ui.label(
                            egui::RichText::new(&self.update_status)
                                .size(11.0)
                                .color(theme::MUTED),
                        );
                    }
                    if let Some(info) = self.update_info.clone() {
                        if info.newer {
                            ui.horizontal(|ui| {
                                if let Some(url) = &info.asset_url {
                                    if chip(ui, "Download", true) {
                                        let _ = open::that(url.clone());
                                    }
                                }
                                if chip(ui, "Release notes", false) {
                                    let _ = open::that(info.page_url.clone());
                                }
                            });
                        }
                    }
                    ui.add_space(12.0);
                    theme::section_label(ui, "ACCOUNTS");
                        for acc in self.accounts.clone() {
                            let card_w = ui.available_width();
                            egui::Frame::new()
                                .fill(theme::SURFACE)
                                .corner_radius(10.0)
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_width(card_w - 20.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&acc.email)
                                                .size(13.0)
                                                .color(theme::PAPER),
                                        );
                                        if self.selected.as_deref() == Some(&acc.id) {
                                            ui.label(
                                                egui::RichText::new("current")
                                                    .size(11.0)
                                                    .color(theme::GOLD),
                                            );
                                        }
                                    });
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} - {}:{}",
                                            acc.provider, acc.imap_host, acc.imap_port
                                        ))
                                        .size(11.0)
                                        .color(theme::MUTED),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new("Sync window")
                                            .size(11.0)
                                            .color(theme::DIM),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        for (value, label) in [
                                            ("LAST_100_MESSAGES", "Last 100"),
                                            ("LAST_30_DAYS", "Last 30 days"),
                                            ("LAST_6_MONTHS", "Last 6 months"),
                                            ("EVERYTHING", "Everything"),
                                        ] {
                                            if chip(ui, label, acc.sync_window == value)
                                                && acc.sync_window != value
                                            {
                                                if let Some(a) = self
                                                    .accounts
                                                    .iter_mut()
                                                    .find(|a| a.id == acc.id)
                                                {
                                                    a.sync_window = value.to_string();
                                                }
                                                self.core.send(Cmd::SetSyncWindow {
                                                    account: acc.id.clone(),
                                                    window: value.to_string(),
                                                });
                                            }
                                        }
                                    });
                                    ui.add_space(6.0);
                                    if self.confirm_remove.as_deref() == Some(&acc.id) {
                                        ui.label(
                                            egui::RichText::new(
                                                "Remove local mail, drafts, and the keyring password? Server mail stays.",
                                            )
                                            .size(11.0)
                                            .color(theme::CORAL),
                                        );
                                        ui.horizontal(|ui| {
                                            if chip(ui, "Cancel", false) {
                                                self.confirm_remove = None;
                                            }
                                            if chip(ui, "Remove account", true) {
                                                self.confirm_remove = None;
                                                self.core
                                                    .send(Cmd::RemoveAccount(acc.id.clone()));
                                            }
                                        });
                                    } else if chip(ui, "Remove", false) {
                                        self.confirm_remove = Some(acc.id.clone());
                                    }
                                });
                            ui.add_space(8.0);
                        }
                        if chip(ui, "+ Add account", false) {
                            add_account = true;
                        }
                    });
            });

        if close {
            self.settings_open = false;
            self.confirm_remove = None;
        }
        if add_account {
            self.settings_open = false;
            self.confirm_remove = None;
            self.setup = Some(crate::app::SetupForm::new());
        }
    }
}
