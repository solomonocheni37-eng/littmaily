//! Sidebar: accounts + mailboxes. Moved verbatim from app.rs update().
use crate::app::App;
use crate::theme;

impl App {
    pub(crate) fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let side_w = 224.0 * (1.0 - self.focus_t);
        egui::SidePanel::left("sidebar")
            .exact_width(side_w)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::GLASS)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                if self.focus_t > 0.995 {
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("side")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("ACCOUNTS")
                                .size(10.0)
                                .color(theme::DIM)
                                .strong(),
                        );
                        for acc in self.accounts.clone() {
                            let sel = self.selected.as_deref() == Some(&acc.id);
                            if ui
                                .add_sized(
                                    [ui.available_width(), 28.0],
                                    egui::Button::new(
                                        egui::RichText::new(&acc.email).size(12.0).color(if sel {
                                            theme::PAPER
                                        } else {
                                            theme::MUTED
                                        }),
                                    )
                                    .fill(if sel {
                                        theme::SURFACE_HI
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .corner_radius(8.0),
                                )
                                .clicked()
                            {
                                self.select_account(acc.id.clone());
                            }
                        }
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("MAILBOXES")
                                .size(10.0)
                                .color(theme::DIM)
                                .strong(),
                        );
                        let mut boxes = self.mailboxes.clone();
                        boxes.sort_by_key(|b| {
                            let n = b.name.to_lowercase();
                            if n == "inbox" {
                                0
                            } else if n.contains("sent") {
                                1
                            } else if n.contains("draft") {
                                2
                            } else if n.contains("trash") || n.contains("deleted") {
                                5
                            } else {
                                3
                            }
                        });
                        for mb in boxes {
                            let sel = !self.drafts_mode && self.mailbox == mb.name;
                            let label = if mb.unread_count > 0 {
                                format!("{}  ({})", mb.name, mb.unread_count)
                            } else {
                                mb.name.clone()
                            };
                            if ui
                                .add_sized(
                                    [ui.available_width(), 26.0],
                                    egui::Button::new(
                                        egui::RichText::new(label).size(12.0).color(if sel {
                                            theme::PAPER
                                        } else {
                                            theme::MUTED
                                        }),
                                    )
                                    .fill(if sel {
                                        theme::SURFACE_HI
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .corner_radius(8.0),
                                )
                                .clicked()
                            {
                                self.select_mailbox(mb.name.clone());
                            }
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 26.0],
                                egui::Button::new(
                                    egui::RichText::new("Local drafts").size(12.0).color(
                                        if self.drafts_mode {
                                            theme::PAPER
                                        } else {
                                            theme::MUTED
                                        },
                                    ),
                                )
                                .fill(if self.drafts_mode {
                                    theme::SURFACE_HI
                                } else {
                                    egui::Color32::TRANSPARENT
                                })
                                .corner_radius(8.0),
                            )
                            .clicked()
                        {
                            self.open_drafts();
                        }
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("SMART")
                                .size(10.0)
                                .color(theme::DIM)
                                .strong(),
                        );
                        for (id, label) in [
                            ("__STARRED__", "Starred"),
                            ("__ARCHIVE__", "Archive"),
                            ("__SPAM__", "Spam"),
                        ] {
                            let sel = !self.drafts_mode && self.mailbox == id;
                            if ui
                                .add_sized(
                                    [ui.available_width(), 26.0],
                                    egui::Button::new(
                                        egui::RichText::new(label).size(12.0).color(if sel {
                                            theme::PAPER
                                        } else {
                                            theme::MUTED
                                        }),
                                    )
                                    .fill(if sel {
                                        theme::SURFACE_HI
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .corner_radius(8.0),
                                )
                                .clicked()
                            {
                                self.select_mailbox(id.to_string());
                            }
                        }
                        ui.add_space(14.0);
                    });
            });
    }
}
