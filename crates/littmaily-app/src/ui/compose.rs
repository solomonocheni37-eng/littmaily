//! Compose state + window. Moved verbatim from app.rs.
use crate::app::App;
use crate::core::events::{Cmd, OutAttach};
use crate::theme;

pub struct Compose {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub atts: Vec<OutAttach>,
    pub draft_id: Option<i64>,
    pub show_cc: bool,
}

impl Compose {
    pub(crate) fn new() -> Self {
        Self {
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: String::new(),
            body: String::new(),
            atts: vec![],
            draft_id: None,
            show_cc: false,
        }
    }
}


impl App {
    pub(crate) fn draw_compose(&mut self, ctx: &egui::Context) {
        if self.compose.is_some() {
            let mut open = true;
            let mut send = false;
            let mut save = false;
            let mut pick = false;
            let mut rm: Option<usize> = None;
            egui::Window::new("Compose")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(620.0)
                .default_height(520.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .frame(
                    egui::Frame::new()
                        .fill(theme::GLASS)
                        .corner_radius(12.0)
                        .inner_margin(egui::Margin::same(14))
                        .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI)),
                )
                .show(ctx, |ui| {
                    let Some(c) = &mut self.compose else { return };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("To").size(12.0).color(theme::DIM));
                        ui.add(
                            egui::TextEdit::singleline(&mut c.to)
                                .hint_text("a@b.com, c@d.com")
                                .desired_width(f32::INFINITY),
                        );
                        if ui.button(if c.show_cc { "-Cc" } else { "+Cc" }).clicked() {
                            c.show_cc = !c.show_cc;
                        }
                    });
                    if c.show_cc || !c.cc.is_empty() || !c.bcc.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Cc").size(12.0).color(theme::DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut c.cc).desired_width(f32::INFINITY),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Bcc").size(12.0).color(theme::DIM));
                            ui.add(
                                egui::TextEdit::singleline(&mut c.bcc).desired_width(f32::INFINITY),
                            );
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Subj").size(12.0).color(theme::DIM));
                        ui.add(
                            egui::TextEdit::singleline(&mut c.subject).desired_width(f32::INFINITY),
                        );
                    });
                    ui.add_space(6.0);
                    let h = (ui.available_height() - 76.0).max(150.0);
                    ui.add_sized(
                        [ui.available_width(), h],
                        egui::TextEdit::multiline(&mut c.body)
                            .hint_text("Write your message…")
                            .desired_width(f32::INFINITY),
                    );
                    if !c.atts.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for (i, a) in c.atts.iter().enumerate() {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} ({})",
                                        a.name,
                                        theme::human_size(a.bytes.len())
                                    ))
                                    .size(11.0)
                                    .color(theme::MUTED),
                                );
                                if ui.small_button("x").clicked() {
                                    rm = Some(i);
                                }
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Attach").clicked() {
                            pick = true;
                        }
                        if ui.button("Save draft").clicked() {
                            save = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !c.to.trim().is_empty(),
                                    egui::Button::new(
                                        egui::RichText::new("Send").strong().color(theme::NIGHT),
                                    )
                                    .fill(theme::MINT)
                                    .corner_radius(8.0),
                                )
                                .clicked()
                            {
                                send = true;
                            }
                            ui.label(egui::RichText::new("10s undo").size(10.5).color(theme::DIM));
                        });
                    });
                });
            if let Some(i) = rm {
                if let Some(c) = &mut self.compose {
                    c.atts.remove(i);
                }
            }
            if pick {
                self.core.send(Cmd::PickFiles);
            }
            if save {
                if let (Some(c), Some(a)) = (&self.compose, self.selected.clone()) {
                    self.core.send(Cmd::SaveDraft {
                        account: a,
                        to: c.to.clone(),
                        subject: c.subject.clone(),
                        body: c.body.clone(),
                        id: c.draft_id,
                    });
                }
            }
            if send {
                if let (Some(c), Some(a)) = (self.compose.take(), self.selected.clone()) {
                    let sp = |s: &str| {
                        s.split(',')
                            .map(|x| x.trim().to_string())
                            .filter(|x| !x.is_empty())
                            .collect::<Vec<_>>()
                    };
                    self.core.send(Cmd::Send {
                        account: a,
                        to: sp(&c.to),
                        cc: sp(&c.cc),
                        bcc: sp(&c.bcc),
                        subject: c.subject,
                        body: c.body,
                        atts: c.atts,
                        draft_id: c.draft_id,
                    });
                }
            }
            if !open {
                self.compose = None;
            }
        }
    }
}
