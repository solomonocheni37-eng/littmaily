//! Compose: letter desk window. Send/save/attach commands unchanged.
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
    pub autofocus_done: bool,
    pub confirm_discard: bool,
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
            autofocus_done: false,
            confirm_discard: false,
        }
    }

    pub(crate) fn is_dirty(&self) -> bool {
        !self.to.trim().is_empty()
            || !self.cc.trim().is_empty()
            || !self.bcc.trim().is_empty()
            || !self.subject.trim().is_empty()
            || !self.body.trim().is_empty()
            || !self.atts.is_empty()
    }

    fn title(&self) -> &'static str {
        if self.draft_id.is_some() {
            "Edit draft"
        } else if self.subject.to_lowercase().starts_with("re:") {
            "Reply"
        } else if self.subject.to_lowercase().starts_with("fwd:") {
            "Forward"
        } else {
            "New letter"
        }
    }
}

fn has_valid_recipient(to: &str) -> bool {
    to.split(',').any(|part| {
        let p = part.trim();
        p.contains('@') && !p.starts_with('@') && !p.ends_with('@')
    })
}

fn recipient_count(to: &str) -> usize {
    to.split(',').filter(|p| !p.trim().is_empty()).count()
}

fn compose_button(
    ui: &mut egui::Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
    strong: bool,
) -> egui::Response {
    let mut text = egui::RichText::new(label).size(11.5).color(fg);
    if strong {
        text = text.strong();
    }
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .corner_radius(8.0)
            .min_size(egui::vec2(0.0, 28.0)),
    )
}

fn address_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    reserve: f32,
) -> egui::Response {
    ui.horizontal(|ui| {
        let (label_rect, _) =
            ui.allocate_exact_size(egui::vec2(64.0, 30.0), egui::Sense::hover());
        ui.painter().text(
            egui::pos2(label_rect.left(), label_rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            theme::DIM,
        );
        let input_w = (ui.available_width() - reserve).max(120.0);
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width((input_w - 16.0).max(80.0));
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY)
                        .frame(false)
                        .text_color(theme::PAPER),
                )
            })
            .inner
    })
    .inner
}

impl App {
    pub(crate) fn draw_compose(&mut self, ctx: &egui::Context) {
        if self.compose.is_none() {
            return;
        }
        let from_email = self
            .selected
            .as_ref()
            .and_then(|id| self.accounts.iter().find(|a| &a.id == id))
            .map(|a| a.email.clone())
            .unwrap_or_default();
        let has_account = self.selected.is_some();
        let title = self
            .compose
            .as_ref()
            .map(|c| c.title().to_string())
            .unwrap_or_else(|| "New letter".to_string());
        let mut open = true;
        let mut send = false;
        let mut save = false;
        let mut pick = false;
        let mut rm: Option<usize> = None;
        let mut keep_editing = false;
        let mut discard_letter = false;
        let (esc, send_key) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.modifiers.command && i.key_pressed(egui::Key::Enter),
            )
        });
        if let Some(c) = &mut self.compose {
            if send_key && !c.confirm_discard && has_valid_recipient(&c.to) {
                send = true;
            }
            if esc {
                if c.is_dirty() && !c.confirm_discard {
                    c.confirm_discard = true;
                } else {
                    discard_letter = true;
                }
            }
        }
        if discard_letter {
            self.compose = None;
            return;
        }
        let screen = ctx.screen_rect().size();
        let win_w = (screen.x - 48.0).clamp(520.0, 700.0);
        let win_h = (screen.y - 48.0).clamp(440.0, 600.0);
        egui::Window::new(title.clone())
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(win_w)
            .default_height(win_h)
            .max_width(win_w)
            .max_height(win_h)
            .min_width(win_w.min(520.0))
            .min_height(win_h.min(420.0))
            .id(egui::Id::new(("compose-v2", title)))
            .fixed_pos(ctx.screen_rect().center() - egui::vec2(win_w, win_h) / 2.0)
            .fixed_size(egui::vec2(win_w, win_h))
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(14))
                    .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI)),
            )
            .show(ctx, |ui| {
                let Some(c) = &mut self.compose else { return };
                let (header, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 44.0),
                    egui::Sense::hover(),
                );
                {
                    let p = ui.painter();
                    let stamp =
                        egui::Rect::from_min_size(header.left_top(), egui::vec2(36.0, 36.0));
                    let inner = theme::stamp_frame(p, stamp, theme::PANEL);
                    theme::envelope_glyph(p, inner.shrink(7.0), theme::GOLD);
                    theme::postmark_ring(
                        p,
                        stamp.right_top() - egui::vec2(2.0, 2.0),
                        7.0,
                        theme::MINT,
                    );
                    let from_text = if from_email.is_empty() {
                        "No account selected".to_string()
                    } else {
                        format!("From {from_email}")
                    };
                    let state = if c.draft_id.is_some() {
                        "Local draft"
                    } else if c.is_dirty() {
                        "Unsaved"
                    } else {
                        "Ready"
                    };
                    p.text(
                        egui::pos2(header.left() + 48.0, header.top() + 3.0),
                        egui::Align2::LEFT_TOP,
                        from_text,
                        egui::FontId::proportional(12.5),
                        theme::PAPER,
                    );
                    p.text(
                        egui::pos2(header.left() + 48.0, header.top() + 22.0),
                        egui::Align2::LEFT_TOP,
                        state,
                        egui::FontId::proportional(11.0),
                        theme::DIM,
                    );
                    let count = recipient_count(&c.to);
                    if count > 0 {
                        theme::count_pill(
                            p,
                            egui::pos2(header.right() - 4.0, header.top() + 18.0),
                            &format!("{count} recipient(s)"),
                            theme::SURFACE_HI,
                            theme::PAPER,
                        );
                    }
                }
                ui.add_space(8.0);
                let to_resp = ui
                    .horizontal(|ui| {
                        let resp =
                            address_row(ui, "To", &mut c.to, "a@b.com, c@d.com", 58.0);
                        if compose_button(
                            ui,
                            if c.show_cc { "-Cc" } else { "+Cc" },
                            egui::Color32::TRANSPARENT,
                            theme::MUTED,
                            false,
                        )
                        .clicked()
                        {
                            c.show_cc = !c.show_cc;
                        }
                        resp
                    })
                    .inner;
                if !c.autofocus_done && c.to.trim().is_empty() {
                    to_resp.request_focus();
                    c.autofocus_done = true;
                }
                if c.show_cc || !c.cc.is_empty() || !c.bcc.is_empty() {
                    address_row(ui, "Cc", &mut c.cc, "cc@example.com", 0.0);
                    address_row(ui, "Bcc", &mut c.bcc, "bcc@example.com", 0.0);
                }
                address_row(ui, "Subject", &mut c.subject, "Subject", 0.0);
                ui.add_space(8.0);
                let reserve = 58.0
                    + if c.atts.is_empty() { 0.0 } else { 40.0 }
                    + if c.confirm_discard { 48.0 } else { 0.0 };
                let body_h = (ui.available_height() - reserve).clamp(140.0, 320.0);
                let body_resp = egui::Frame::new()
                    .fill(theme::PANEL)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(12))
                    .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE))
                    .show(ui, |ui| {
                        let (rule, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 3.0),
                            egui::Sense::hover(),
                        );
                        theme::brass_bar(ui.painter(), rule);
                        ui.add_space(8.0);
                        ui.add_sized(
                            [ui.available_width(), body_h],
                            egui::TextEdit::multiline(&mut c.body)
                                .hint_text("Write your message…")
                                .desired_width(ui.available_width())
                                .desired_rows(14)
                                .frame(false)
                                .text_color(theme::PAPER),
                        )
                    })
                    .inner;
                if !c.autofocus_done {
                    body_resp.request_focus();
                    c.autofocus_done = true;
                }
                if !c.atts.is_empty() {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, a) in c.atts.iter().enumerate() {
                            egui::Frame::new()
                                .fill(theme::SURFACE)
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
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
                                    });
                                });
                        }
                    });
                }
                if c.confirm_discard {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(theme::SURFACE_HI)
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(10))
                        .stroke(egui::Stroke::new(1.0_f32, theme::CORAL))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Discard this letter?")
                                        .size(12.5)
                                        .strong()
                                        .color(theme::PAPER),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if compose_button(
                                            ui,
                                            "Discard",
                                            theme::CORAL,
                                            theme::NIGHT,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            discard_letter = true;
                                        }
                                        if compose_button(
                                            ui,
                                            "Keep editing",
                                            theme::SURFACE,
                                            theme::PAPER,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            keep_editing = true;
                                        }
                                    },
                                );
                            });
                        });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if compose_button(ui, "Attach", theme::SURFACE, theme::PAPER, false)
                        .clicked()
                    {
                        pick = true;
                    }
                    if ui
                        .add_enabled(
                            has_account,
                            egui::Button::new(
                                egui::RichText::new("Save draft")
                                    .size(11.5)
                                    .color(theme::PAPER),
                            )
                            .fill(theme::SURFACE)
                            .corner_radius(8.0)
                            .min_size(egui::vec2(0.0, 28.0)),
                        )
                        .on_hover_text("Saves To, subject, and body")
                        .clicked()
                    {
                        save = true;
                    }
                    if !c.atts.is_empty() {
                        let total: usize = c.atts.iter().map(|a| a.bytes.len()).sum();
                        ui.label(
                            egui::RichText::new(theme::human_size(total))
                                .size(11.0)
                                .color(theme::DIM),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                has_account && has_valid_recipient(&c.to),
                                egui::Button::new(
                                    egui::RichText::new("Send")
                                        .size(12.5)
                                        .strong()
                                        .color(theme::NIGHT),
                                )
                                .fill(theme::MINT)
                                .corner_radius(9.0)
                                .min_size(egui::vec2(76.0, 30.0)),
                            )
                            .on_hover_text("Ctrl+Enter")
                            .clicked()
                        {
                            send = true;
                        }
                        ui.label(
                            egui::RichText::new("10s undo")
                                .size(10.5)
                                .color(theme::DIM),
                        );
                        if c.subject.trim().is_empty() && has_valid_recipient(&c.to) {
                            ui.label(
                                egui::RichText::new("No subject")
                                    .size(10.5)
                                    .color(theme::GOLD),
                            );
                        }
                    });
                });
            });
        if keep_editing {
            if let Some(c) = &mut self.compose {
                c.confirm_discard = false;
            }
        }
        if discard_letter {
            self.compose = None;
            return;
        }
        if !open {
            let mut close_now = true;
            if let Some(c) = &mut self.compose {
                if c.is_dirty() && !c.confirm_discard {
                    c.confirm_discard = true;
                    close_now = false;
                }
            }
            if close_now {
                self.compose = None;
            }
            return;
        }
        if let Some(i) = rm {
            if let Some(c) = &mut self.compose {
                if i < c.atts.len() {
                    c.atts.remove(i);
                }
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
        if send && self.selected.is_some() {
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
    }
}
