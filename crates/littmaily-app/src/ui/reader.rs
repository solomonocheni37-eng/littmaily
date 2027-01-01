//! Reading pane: letter-on-desk chrome around the native HTML renderer.
//! Remote images stay blocked until Load Images. Renderer layout, cache,
//! scroll ids, and link hit-testing are preserved from the previous reader.
use crate::app::{App, BodyState};
use crate::core::events::{AttView, Cmd, MailAction};
use crate::motion::policy::timing;
use crate::render::{self, layout as rl};
use crate::theme;
use crate::ui::inbox::{is_starred, is_unread};
use std::time::Instant;

fn action_button(
    ui: &mut egui::Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
    strong: bool,
) -> egui::Response {
    let mut text = egui::RichText::new(label).size(12.5).color(fg);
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

fn small_button(
    ui: &mut egui::Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(11.5).color(fg))
            .fill(fill)
            .corner_radius(8.0)
            .min_size(egui::vec2(0.0, 24.0)),
    )
}


fn draw_stamp_envelope(ui: &mut egui::Ui, size: f32, hole: egui::Color32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    let inner = theme::stamp_frame(p, rect, hole);
    theme::envelope_glyph(p, inner.shrink(size * 0.22), color);
    theme::postmark_ring(
        p,
        rect.right_top() - egui::vec2(2.0, 2.0),
        size * 0.16,
        theme::MINT,
    );
}

fn draw_shortcut_chips(ui: &mut egui::Ui, items: &[(&str, &str)]) {
    let font = egui::FontId::proportional(11.5);
    let p = ui.painter().clone();
    let mut chips: Vec<(&str, &str, f32, f32, f32)> = Vec::new();
    for (key, label) in items {
        let key_w = p
            .layout_no_wrap((*key).to_string(), font.clone(), theme::MINT)
            .size()
            .x;
        let label_w = p
            .layout_no_wrap((*label).to_string(), font.clone(), theme::MUTED)
            .size()
            .x;
        chips.push((key, label, key_w, label_w, key_w + label_w + 24.0));
    }

    let max_w = ui.available_width().max(120.0);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut row_w = 0.0;
    for (idx, chip) in chips.iter().enumerate() {
        let add = if rows.last().map(|r| r.is_empty()).unwrap_or(true) {
            chip.4
        } else {
            chip.4 + 8.0
        };
        if row_w + add > max_w && !rows.last().map(|r| r.is_empty()).unwrap_or(true) {
            rows.push(vec![idx]);
            row_w = chip.4;
        } else {
            rows.last_mut().unwrap().push(idx);
            row_w += add;
        }
    }

    let height = rows.len() as f32 * 28.0 + (rows.len().saturating_sub(1) as f32 * 8.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(max_w, height), egui::Sense::hover());
    let p = ui.painter();
    let mut y = rect.top();
    for row in rows {
        let total: f32 = row.iter().map(|idx| chips[*idx].4).sum::<f32>()
            + (row.len().saturating_sub(1) as f32 * 8.0);
        let mut x = rect.center().x - total / 2.0;
        for idx in row {
            let (key, label, key_w, _, chip_w) = chips[idx];
            let chip = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(chip_w, 28.0));
            p.rect_filled(chip, 8.0, theme::SURFACE);
            p.rect_stroke(
                chip,
                8.0,
                egui::Stroke::new(1.0_f32, theme::SURFACE_HI),
                egui::StrokeKind::Inside,
            );
            p.text(
                egui::pos2(chip.left() + 8.0, chip.center().y),
                egui::Align2::LEFT_CENTER,
                key,
                font.clone(),
                theme::MINT,
            );
            p.text(
                egui::pos2(chip.left() + 16.0 + key_w, chip.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                font.clone(),
                theme::MUTED,
            );
            x += chip_w + 8.0;
        }
        y += 36.0;
    }
}

fn draw_empty_reader(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.24).max(48.0));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(240.0, 140.0), egui::Sense::hover());
        let p = ui.painter();
        theme::pigeonhole(p, rect, theme::PANEL, Some(theme::SURFACE));
        let stamp = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 48.0),
            egui::vec2(58.0, 58.0),
        );
        let inner = theme::stamp_frame(p, stamp, theme::PANEL);
        theme::envelope_glyph(p, inner.shrink(11.0), theme::GOLD);
        theme::postmark_ring(
            p,
            stamp.right_top() - egui::vec2(2.0, 2.0),
            9.0,
            theme::MINT,
        );
        theme::brass_bar(
            p,
            egui::Rect::from_center_size(
                egui::pos2(rect.center().x, rect.bottom() - 20.0),
                egui::vec2(36.0, 3.0),
            ),
        );
        ui.add_space(18.0);
        ui.label(
            egui::RichText::new("Select a message")
                .size(19.0)
                .strong()
                .color(theme::PAPER),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("No letter open yet")
                .size(12.0)
                .color(theme::DIM),
        );
        ui.add_space(16.0);
        draw_shortcut_chips(
            ui,
            &[
                ("j/k", "move"),
                ("Enter", "open"),
                ("e", "archive"),
                ("x", "delete"),
                ("c", "compose"),
            ],
        );
    });
}

fn draw_clip(p: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.3_f32, color);
    let outer = egui::Rect::from_center_size(center, egui::vec2(9.0, 14.0));
    p.rect_stroke(outer, 4.0, stroke, egui::StrokeKind::Inside);
    p.line_segment(
        [
            center + egui::vec2(0.0, -4.0),
            center + egui::vec2(0.0, 4.0),
        ],
        stroke,
    );
}

fn attachment_section(
    ui: &mut egui::Ui,
    atts: &[AttView],
    width: f32,
    save: &mut Vec<(String, String)>,
) {
    let total: usize = atts.iter().map(|a| a.size).sum();
    let state_id = egui::Id::new((
        "atts-expanded",
        atts.first().map(|a| a.hash.as_str()).unwrap_or(""),
        atts.len(),
    ));
    let mut expanded = ui.ctx().data_mut(|d| {
        *d.get_temp_mut_or_insert_with(state_id, || atts.len() <= 3)
    });
    if atts.len() <= 3 {
        expanded = true;
    }
    let short_name = |name: &str| -> String {
        if name.chars().count() > 30 {
            format!("{}…", name.chars().take(29).collect::<String>())
        } else {
            name.to_string()
        }
    };
    egui::Frame::new()
        .fill(theme::PANEL)
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(12))
        .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(180.0));
            ui.horizontal(|ui| {
                let (clip, _) =
                    ui.allocate_exact_size(egui::vec2(18.0, 24.0), egui::Sense::hover());
                draw_clip(ui.painter(), clip.center(), theme::GOLD);
                ui.label(
                    egui::RichText::new("Attachments")
                        .size(12.5)
                        .strong()
                        .color(theme::PAPER),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {}",
                        atts.len(),
                        theme::human_size(total)
                    ))
                    .size(11.0)
                    .color(theme::DIM),
                );
                if atts.len() > 3 {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if small_button(
                                ui,
                                if expanded { "Hide" } else { "Show all" },
                                theme::SURFACE,
                                theme::MUTED,
                            )
                            .clicked()
                            {
                                expanded = !expanded;
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(state_id, expanded);
                                });
                            }
                        },
                    );
                }
            });
            ui.add_space(8.0);
            if expanded {
                for a in atts {
                    egui::Frame::new()
                        .fill(theme::SURFACE)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (clip, _) = ui.allocate_exact_size(
                                    egui::vec2(18.0, 24.0),
                                    egui::Sense::hover(),
                                );
                                draw_clip(ui.painter(), clip.center(), theme::MUTED);
                                ui.vertical(|ui| {
                                    ui.set_width((ui.available_width() - 86.0).max(120.0));
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&a.name)
                                                .size(12.5)
                                                .color(theme::PAPER),
                                        )
                                        .selectable(true),
                                    );
                                    let detail = if a.mime.is_empty() {
                                        theme::human_size(a.size)
                                    } else {
                                        format!("{} · {}", theme::human_size(a.size), a.mime)
                                    };
                                    ui.label(
                                        egui::RichText::new(detail)
                                            .size(11.0)
                                            .color(theme::DIM),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if small_button(
                                            ui,
                                            "Save",
                                            theme::SURFACE_HI,
                                            theme::PAPER,
                                        )
                                        .clicked()
                                        {
                                            save.push((a.hash.clone(), a.name.clone()));
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(6.0);
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    for a in atts.iter().take(3) {
                        egui::Frame::new()
                            .fill(theme::SURFACE)
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (clip, _) = ui.allocate_exact_size(
                                        egui::vec2(14.0, 20.0),
                                        egui::Sense::hover(),
                                    );
                                    draw_clip(ui.painter(), clip.center(), theme::MUTED);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(short_name(&a.name))
                                                .size(11.5)
                                                .color(theme::PAPER),
                                        )
                                        .on_hover_text(&a.name);
                                        ui.label(
                                            egui::RichText::new(theme::human_size(a.size))
                                                .size(10.5)
                                                .color(theme::DIM),
                                        );
                                    });
                                    if small_button(
                                        ui,
                                        "Save",
                                        theme::SURFACE_HI,
                                        theme::PAPER,
                                    )
                                    .clicked()
                                    {
                                        save.push((a.hash.clone(), a.name.clone()));
                                    }
                                });
                            });
                    }
                    if small_button(
                        ui,
                        &format!("+{} more", atts.len() - 3),
                        theme::SURFACE,
                        theme::GOLD,
                    )
                    .clicked()
                    {
                        expanded = true;
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(state_id, expanded);
                        });
                    }
                });
            }
        });
}

impl App {
    pub(crate) fn draw_reader(&mut self, ctx: &egui::Context, now: Instant) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::NIGHT))
            .show(ctx, |ui| {
                if self.read_mode {
                    self.read_view = ui.available_height();
                    let avail = ui.available_width();
                    let prog = if self.read_content > self.read_view + 1.0 {
                        (self.read_offset / (self.read_content - self.read_view)).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let r = ui.available_rect_before_wrap();
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(r.min, egui::vec2(avail, 3.0)),
                        1.5,
                        theme::SURFACE,
                    );
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(r.min, egui::vec2(avail * prog, 3.0)),
                        1.5,
                        theme::MINT,
                    );
                    ui.add_space(8.0);
                }

                let Some(key) = self.open_key.clone() else {
                    draw_empty_reader(ui);
                    return;
                };

                let msg = self
                    .messages
                    .iter()
                    .find(|m| m.uid == key.2 && m.account_id == key.0)
                    .cloned();

                let sender_raw = msg
                    .as_ref()
                    .and_then(|m| m.sender.clone())
                    .unwrap_or_else(|| "Unknown".to_string());
                let sender_name = theme::sender_name(&sender_raw);
                let sender_addr = theme::sender_addr(&sender_raw);
                let domain = crate::core::avatars::domain_of(&sender_addr);
                let sender_tex: Option<(egui::TextureHandle, bool)> = if msg.is_some() {
                    let fetched = if self.cfg.sender_icons {
                        domain
                            .as_ref()
                            .and_then(|d| self.avatars.get(d))
                            .cloned()
                    } else {
                        None
                    };
                    if let Some(tex) = fetched {
                        Some((tex, true))
                    } else {
                        let ident_key = sender_addr.to_lowercase();
                        let tex = self
                            .identicons
                            .borrow_mut()
                            .entry(ident_key.clone())
                            .or_insert_with(|| {
                                ctx.load_texture(
                                    format!("id-{ident_key}"),
                                    theme::identicon(&ident_key),
                                    egui::TextureOptions::LINEAR,
                                )
                            })
                            .clone();
                        Some((tex, false))
                    }
                } else {
                    None
                };
                let account_email = if self.accounts.len() > 1 {
                    self.accounts
                        .iter()
                        .find(|a| a.id == key.0)
                        .map(|a| a.email.clone())
                } else {
                    None
                };
                let context_label = match account_email {
                    Some(email) => format!("{} · {}", theme::mailbox_display(&key.1), email),
                    None => theme::mailbox_display(&key.1),
                };

                let mut acts: Vec<MailAction> = vec![];
                let mut do_reply = None;
                let mut load_images = false;
                let mut open_link: Option<String> = None;
                let mut zoom_delta = 0.0f32;
                let mut toggle_mode = false;
                let mut dump_layout = false;
                let mut set_focus: Option<bool> = None;
                let mut reload_body = false;
                let mut save_atts: Vec<(String, String)> = vec![];

                // Envelope-front header.
                let header = egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        if let Some(m) = &msg {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(
                                        m.subject.as_deref().unwrap_or("(no subject)"),
                                    )
                                    .size(20.0)
                                    .strong()
                                    .color(theme::PAPER),
                                )
                                .selectable(true),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let (stamp, _) = ui.allocate_exact_size(
                                    egui::vec2(42.0, 42.0),
                                    egui::Sense::hover(),
                                );
                                let inner = theme::stamp_frame(ui.painter(), stamp, theme::PANEL);
                                if let Some((tex, is_icon)) = &sender_tex {
                                    if *is_icon {
                                        ui.painter().rect_filled(
                                            inner,
                                            2.0,
                                            egui::Color32::WHITE,
                                        );
                                        ui.painter().image(
                                            tex.id(),
                                            inner.shrink(2.0),
                                            egui::Rect::from_min_max(
                                                egui::Pos2::ZERO,
                                                egui::Pos2::new(1.0, 1.0),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                    } else {
                                        ui.painter().image(
                                            tex.id(),
                                            inner,
                                            egui::Rect::from_min_max(
                                                egui::Pos2::ZERO,
                                                egui::Pos2::new(1.0, 1.0),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                    }
                                }
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(&sender_name)
                                            .size(13.5)
                                            .strong()
                                            .color(theme::PAPER),
                                    );
                                    if sender_addr != sender_name {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&sender_addr)
                                                    .size(11.5)
                                                    .color(theme::MUTED),
                                            )
                                            .selectable(true),
                                        );
                                    }
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (ring, _) = ui.allocate_exact_size(
                                            egui::vec2(30.0, 30.0),
                                            egui::Sense::hover(),
                                        );
                                        let ring_col = if is_unread(&m.flags) {
                                            theme::MINT
                                        } else {
                                            theme::DIM
                                        };
                                        theme::postmark_ring(
                                            ui.painter(),
                                            ring.center(),
                                            11.0,
                                            ring_col,
                                        );
                                        ui.painter().circle_filled(
                                            ring.center(),
                                            2.5,
                                            ring_col,
                                        );
                                        ui.vertical(|ui| {
                                            let rel = theme::rel_time(&m.date);
                                            let date_label = if rel.is_empty() {
                                                "No date".to_string()
                                            } else {
                                                rel
                                            };
                                            let resp = ui.label(
                                                egui::RichText::new(date_label)
                                                    .size(12.0)
                                                    .color(theme::MUTED),
                                            );
                                            if let Some(raw) = &m.date {
                                                if !raw.is_empty() {
                                                    resp.on_hover_text(raw);
                                                }
                                            }
                                            ui.label(
                                                egui::RichText::new(&context_label)
                                                    .size(11.0)
                                                    .color(theme::DIM),
                                            );
                                        });
                                    },
                                );
                            });
                            ui.add_space(12.0);
                            let action_w = ui.available_width();
                            let compact = action_w < 840.0;
                            let very_compact = action_w < 620.0;
                            let starred = is_starred(&m.flags);
                            ui.horizontal(|ui| {
                                if action_button(ui, "Reply", theme::MINT, theme::NIGHT, true)
                                    .on_hover_text("R")
                                    .clicked()
                                {
                                    do_reply = Some(false);
                                }
                                if action_button(
                                    ui,
                                    "Forward",
                                    theme::SURFACE_HI,
                                    theme::PAPER,
                                    false,
                                )
                                .on_hover_text("Shift+F")
                                .clicked()
                                {
                                    do_reply = Some(true);
                                }
                                ui.separator();
                                if !compact {
                                    if action_button(
                                        ui,
                                        "Archive",
                                        theme::SURFACE,
                                        theme::MUTED,
                                        false,
                                    )
                                    .on_hover_text("E")
                                    .clicked()
                                    {
                                        acts.push(MailAction::Archive);
                                    }
                                    if action_button(
                                        ui,
                                        if starred { "Unstar" } else { "Star" },
                                        theme::SURFACE,
                                        if starred { theme::GOLD } else { theme::MUTED },
                                        false,
                                    )
                                    .on_hover_text("S")
                                    .clicked()
                                    {
                                        acts.push(if starred {
                                            MailAction::Unstar
                                        } else {
                                            MailAction::Star
                                        });
                                    }
                                    if action_button(
                                        ui,
                                        "Unread",
                                        theme::SURFACE,
                                        theme::MUTED,
                                        false,
                                    )
                                    .on_hover_text("U")
                                    .clicked()
                                    {
                                        acts.push(MailAction::Unread);
                                    }
                                }
                                if action_button(
                                    ui,
                                    "Delete",
                                    theme::SURFACE,
                                    theme::CORAL,
                                    false,
                                )
                                .on_hover_text("X")
                                .clicked()
                                {
                                    acts.push(MailAction::Delete);
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.menu_button("More", |ui| {
                                            ui.set_min_width(176.0);
                                            if compact {
                                                if ui.button("Archive  ·  E").clicked() {
                                                    acts.push(MailAction::Archive);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(if starred {
                                                        "Unstar  ·  S"
                                                    } else {
                                                        "Star  ·  S"
                                                    })
                                                    .clicked()
                                                {
                                                    acts.push(if starred {
                                                        MailAction::Unstar
                                                    } else {
                                                        MailAction::Star
                                                    });
                                                    ui.close_menu();
                                                }
                                                if ui.button("Unread  ·  U").clicked() {
                                                    acts.push(MailAction::Unread);
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                            }
                                            if very_compact {
                                                if ui
                                                    .button(if self.read_mode {
                                                        "Collapse  ·  F"
                                                    } else {
                                                        "Expand  ·  F"
                                                    })
                                                    .clicked()
                                                {
                                                    set_focus = Some(!self.read_mode);
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                            }
                                            if ui
                                                .button("Reload body")
                                                .on_hover_text(
                                                    "Drop cached body and refetch from server",
                                                )
                                                .clicked()
                                            {
                                                reload_body = true;
                                                ui.close_menu();
                                            }
                                            if ui
                                                .button("Dump layout")
                                                .on_hover_text("Write layout inspector files")
                                                .clicked()
                                            {
                                                dump_layout = true;
                                                ui.close_menu();
                                            }
                                        });
                                        if action_button(
                                            ui,
                                            "+",
                                            theme::SURFACE,
                                            theme::MUTED,
                                            false,
                                        )
                                        .on_hover_text("Zoom in")
                                        .clicked()
                                        {
                                            zoom_delta = 0.1;
                                        }
                                        if !very_compact
                                            && small_button(
                                                ui,
                                                &format!("{}%", (self.zoom * 100.0) as i32),
                                                egui::Color32::TRANSPARENT,
                                                theme::MUTED,
                                            )
                                            .on_hover_text("Reset zoom")
                                            .clicked()
                                        {
                                            zoom_delta = 1.0 - self.zoom;
                                        }
                                        if action_button(
                                            ui,
                                            "−",
                                            theme::SURFACE,
                                            theme::MUTED,
                                            false,
                                        )
                                        .on_hover_text("Zoom out")
                                        .clicked()
                                        {
                                            zoom_delta = -0.1;
                                        }
                                        let has_html = self.doc.is_some();
                                        egui::Frame::new()
                                            .fill(theme::SURFACE)
                                            .corner_radius(9.0)
                                            .inner_margin(egui::Margin::same(2))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                    let html_active =
                                                        self.html_mode && has_html;
                                                    if ui
                                                        .add_enabled(
                                                            has_html,
                                                            egui::Button::new(
                                                                egui::RichText::new("HTML")
                                                                    .size(11.5)
                                                                    .color(if html_active {
                                                                        theme::MINT
                                                                    } else {
                                                                        theme::MUTED
                                                                    }),
                                                            )
                                                            .fill(if html_active {
                                                                theme::SURFACE_HI
                                                            } else {
                                                                egui::Color32::TRANSPARENT
                                                            })
                                                            .corner_radius(7.0)
                                                            .min_size(egui::vec2(0.0, 24.0)),
                                                        )
                                                        .on_hover_text(if has_html {
                                                            "Rendered HTML"
                                                        } else {
                                                            "This message has no HTML part"
                                                        })
                                                        .clicked()
                                                        && !html_active
                                                    {
                                                        toggle_mode = true;
                                                    }
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new("Text")
                                                                    .size(11.5)
                                                                    .color(if html_active {
                                                                        theme::MUTED
                                                                    } else {
                                                                        theme::MINT
                                                                    }),
                                                            )
                                                            .fill(if html_active {
                                                                egui::Color32::TRANSPARENT
                                                            } else {
                                                                theme::SURFACE_HI
                                                            })
                                                            .corner_radius(7.0)
                                                            .min_size(egui::vec2(0.0, 24.0)),
                                                        )
                                                        .on_hover_text("Plain text")
                                                        .clicked()
                                                        && html_active
                                                    {
                                                        toggle_mode = true;
                                                    }
                                                });
                                            });
                                        if !very_compact {
                                            let expand_label = if self.read_mode {
                                                "Collapse"
                                            } else {
                                                "Expand"
                                            };
                                            if action_button(
                                                ui,
                                                expand_label,
                                                theme::SURFACE,
                                                theme::MUTED,
                                                false,
                                            )
                                            .on_hover_text(
                                                "Full-window reading (F) · Esc to return",
                                            )
                                            .clicked()
                                            {
                                                set_focus = Some(!self.read_mode);
                                            }
                                        }
                                    },
                                );
                            });
                        }
                    });
                let header_rect = header.response.rect;
                ui.painter().line_segment(
                    [
                        egui::pos2(header_rect.left(), header_rect.bottom() - 1.0),
                        egui::pos2(header_rect.right(), header_rect.bottom() - 1.0),
                    ],
                    egui::Stroke::new(1.0_f32, theme::SURFACE),
                );
                theme::brass_bar(
                    ui.painter(),
                    egui::Rect::from_min_size(
                        egui::pos2(header_rect.left() + 16.0, header_rect.bottom() - 3.0),
                        egui::vec2(48.0, 3.0),
                    ),
                );

                if zoom_delta != 0.0 {
                    self.zoom = (self.zoom + zoom_delta).clamp(0.6, 2.0);
                    self.layout_cache = None;
                }

                // Body states.
                match &self.body {
                    BodyState::Loading => {
                        ui.vertical_centered(|ui| {
                            ui.add_space((ui.available_height() * 0.28).max(48.0));
                            draw_stamp_envelope(ui, 64.0, theme::NIGHT, theme::GOLD);
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("Fetching letter…")
                                    .size(15.0)
                                    .strong()
                                    .color(theme::PAPER),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("Opening the envelope")
                                    .size(12.0)
                                    .color(theme::DIM),
                            );
                        });
                    }
                    BodyState::Err(e) => {
                        let err = e.clone();
                        ui.add_space(16.0);
                        egui::Frame::new()
                            .fill(theme::PANEL)
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::same(16))
                            .stroke(egui::Stroke::new(1.0_f32, theme::CORAL))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (bar, _) = ui.allocate_exact_size(
                                        egui::vec2(4.0, 52.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(bar, 2.0, theme::CORAL);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new("Failed to load")
                                                .size(15.0)
                                                .strong()
                                                .color(theme::PAPER),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(err)
                                                    .size(12.0)
                                                    .color(theme::CORAL),
                                            )
                                            .selectable(true),
                                        );
                                        ui.add_space(8.0);
                                        if action_button(
                                            ui,
                                            "Reload",
                                            theme::SURFACE_HI,
                                            theme::PAPER,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            reload_body = true;
                                        }
                                    });
                                });
                            });
                    }
                    BodyState::Ready(b) => {
                        if b.remote_images > 0 && (!self.img_requested || self.img_failed > 0) {
                        egui::Frame::new()
                            .fill(theme::PANEL)
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::same(12))
                            .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (bar, _) = ui.allocate_exact_size(
                                        egui::vec2(4.0, 38.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(bar, 2.0, theme::AMBER);
                                    let (stamp, _) = ui.allocate_exact_size(
                                        egui::vec2(34.0, 34.0),
                                        egui::Sense::hover(),
                                    );
                                    let inner =
                                        theme::stamp_frame(ui.painter(), stamp, theme::PANEL);
                                    theme::envelope_glyph(
                                        ui.painter(),
                                        inner.shrink(7.0),
                                        theme::AMBER,
                                    );
                                    ui.vertical(|ui| {
                                        let title = if self.img_requested {
                                            "Some remote images failed"
                                        } else {
                                            "Remote images blocked"
                                        };
                                        ui.label(
                                            egui::RichText::new(title)
                                                .size(12.5)
                                                .strong()
                                                .color(theme::PAPER),
                                        );
                                        let detail = if self.img_failed > 0 {
                                            format!(
                                                "{} remote image(s) · {} failed",
                                                b.remote_images, self.img_failed
                                            )
                                        } else {
                                            format!(
                                                "{} image(s) held back for privacy",
                                                b.remote_images
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(detail)
                                                .size(11.5)
                                                .color(theme::AMBER),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let (label, fill, fg) = if self.img_requested {
                                                ("Retry images", theme::SURFACE_HI, theme::PAPER)
                                            } else {
                                                ("Load images", theme::MINT, theme::NIGHT)
                                            };
                                            if action_button(ui, label, fill, fg, !self.img_requested)
                                                .clicked()
                                            {
                                                load_images = true;
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(12.0);
                    }

                    let width = (ui.available_width() - 32.0).max(200.0);
                        if let Some(doc) = self.doc.clone().filter(|_| self.html_mode) {
                            let cache_hit = matches!(
                                &self.layout_cache,
                                Some((w, z, _)) if (*w - width).abs() < 1.0 && (*z - self.zoom).abs() < 0.01
                            );
                            if !cache_hit {
                                // Run indices belong to the old layout.
                                self.html_sel = None;
                                let out = std::sync::Arc::new(rl::layout(
                                    &doc,
                                    ctx,
                                    &self.image_info,
                                    self.zoom,
                                    width,
                                ));
                                {
                                    let slots = out
                                        .cmds
                                        .iter()
                                        .filter(|c| matches!(c, rl::Cmd::Image { .. }))
                                        .count();
                                    let hits = out
                                        .cmds
                                        .iter()
                                        .filter(|c| match c {
                                            rl::Cmd::Image { key, .. } => {
                                                self.images.contains_key(key)
                                            }
                                            _ => false,
                                        })
                                        .count();
                                    tracing::info!(
                                        "layout: {} cmds, {slots} image slots, {hits} textured",
                                        out.cmds.len()
                                    );
                                }
                                self.layout_cache = Some((width, self.zoom, out));
                            }
                            let out = self.layout_cache.as_ref().unwrap().2.clone();
                            let height = out.height;
                            let typing = ctx.memory(|m| m.focused().is_some());
                            if !typing
                                && self.compose.is_none()
                                && !self.settings_open
                                && self.setup.is_none()
                            {
                                let (copy, select_all_key) = ctx.input(|i| {
                                    (
                                        // egui turns Ctrl+C into Event::Copy and
                                        // swallows the key event.
                                        i.events
                                            .iter()
                                            .any(|e| matches!(e, egui::Event::Copy))
                                            || (i.modifiers.command
                                                && i.key_pressed(egui::Key::C)),
                                        i.modifiers.command
                                            && i.key_pressed(egui::Key::A),
                                    )
                                });
                                if select_all_key {
                                    self.html_sel = rl::select_all(&out);
                                }
                                if copy {
                                    if let Some(sel) = self.html_sel {
                                        let text = rl::selected_text(&out, sel);
                                        if !text.trim().is_empty() {
                                            ctx.copy_text(text);
                                        }
                                    }
                                }
                            }
                            let mut html_sel = self.html_sel;
                            let so = egui::ScrollArea::vertical()
                                .id_salt(format!(
                                    "reader-html:{}:{}:{}:{}",
                                    self.open_seq, key.0, key.1, key.2
                                ))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add_space(12.0);
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(width, height),
                                        egui::Sense::click_and_drag(),
                                    );
                                    let clip = ui.clip_rect();
                                    let painter = ui.painter().with_clip_rect(clip);
                                    rl::paint(
                                        &out,
                                        &painter,
                                        rect.min,
                                        clip,
                                        &self.images,
                                        html_sel,
                                    );
                                    painter.rect_stroke(
                                        rect,
                                        2.0,
                                        egui::Stroke::new(1.0_f32, theme::SURFACE_HI),
                                        egui::StrokeKind::Inside,
                                    );
                                    if resp.drag_started_by(egui::PointerButton::Primary) {
                                        ui.ctx().memory_mut(|m| {
                                            if let Some(id) = m.focused() {
                                                m.surrender_focus(id);
                                            }
                                        });
                                        let start = ui
                                            .ctx()
                                            .input(|i| i.pointer.press_origin())
                                            .or_else(|| resp.interact_pointer_pos());
                                        if let Some(p) = start {
                                            html_sel = rl::text_pos_at(
                                                &out,
                                                rect.min,
                                                p,
                                                ui.ctx(),
                                            )
                                            .map(|a| rl::Selection {
                                                anchor: a,
                                                focus: a,
                                            });
                                        }
                                    }
                                    if resp.dragged_by(egui::PointerButton::Primary) {
                                        if let (Some(sel), Some(p)) =
                                            (html_sel.as_mut(), resp.interact_pointer_pos())
                                        {
                                            if let Some(f) = rl::text_pos_at(
                                                &out,
                                                rect.min,
                                                p,
                                                ui.ctx(),
                                            ) {
                                                sel.focus = f;
                                            }
                                        }
                                    }
                                    if resp.double_clicked() {
                                        if let Some(p) = resp.interact_pointer_pos() {
                                            if rl::link_at(&out, rect.min, p).is_none() {
                                                html_sel = rl::word_selection(
                                                    &out,
                                                    rect.min,
                                                    p,
                                                    ui.ctx(),
                                                );
                                            }
                                        }
                                    } else if resp.clicked() {
                                        html_sel = None;
                                        if let Some(p) = resp.interact_pointer_pos() {
                                            if let Some(url) = rl::link_at(&out, rect.min, p) {
                                                open_link = Some(url);
                                            }
                                        }
                                    }
                                    if resp.hovered() {
                                        if let Some(p) = resp.hover_pos() {
                                            let icon =
                                                if rl::link_at(&out, rect.min, p).is_some() {
                                                    egui::CursorIcon::PointingHand
                                                } else {
                                                    egui::CursorIcon::Text
                                                };
                                            ui.ctx().set_cursor_icon(icon);
                                        }
                                    }
                                    if !b.atts.is_empty() {
                                        ui.add_space(16.0);
                                        attachment_section(ui, &b.atts, width, &mut save_atts);
                                    }
                                    ui.add_space(16.0);
                                });
                            self.html_sel = html_sel;
                            self.read_offset = so.state.offset.y;
                            self.read_content = so.content_size.y;
                        } else {
                            let so = egui::ScrollArea::vertical()
                                .id_salt(format!(
                                    "reader-text:{}:{}:{}:{}",
                                    self.open_seq, key.0, key.1, key.2
                                ))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add_space(16.0);
                                    let text_w =
                                        (ui.available_width() - 32.0).max(200.0).min(880.0);
                                    ui.horizontal(|ui| {
                                        let pad =
                                            ((ui.available_width() - text_w) / 2.0).max(0.0);
                                        ui.add_space(pad);
                                        ui.vertical(|ui| {
                                            ui.set_width(text_w);
                                            egui::Frame::new()
                                                .fill(theme::PANEL)
                                                .corner_radius(10.0)
                                                .inner_margin(egui::Margin::same(18))
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    theme::SURFACE,
                                                ))
                                                .show(ui, |ui| {
                                                    ui.set_width(
                                                        (text_w - 36.0).max(160.0),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(
                                                                if b.text.is_empty() {
                                                                    "(empty)"
                                                                } else {
                                                                    &b.text
                                                                },
                                                            )
                                                            .size(14.0)
                                                            .color(theme::PAPER),
                                                        )
                                                        .selectable(true),
                                                    );
                                                });
                                            if !b.atts.is_empty() {
                                                ui.add_space(16.0);
                                                attachment_section(
                                                    ui,
                                                    &b.atts,
                                                    text_w,
                                                    &mut save_atts,
                                                );
                                            }
                                        });
                                    });
                                    ui.add_space(16.0);
                                });
                            self.read_offset = so.state.offset.y;
                            self.read_content = so.content_size.y;
                        }
                    }
                }

                for (hash, name) in save_atts {
                    self.core.send(Cmd::SaveAtt { hash, name });
                }
                if toggle_mode {
                    self.html_mode = !self.html_mode;
                    self.layout_cache = None;
                }
                if let Some(f) = set_focus {
                    self.read_mode = f;
                    if f && self.open_key.is_none() {
                        if let Some(m) = self.messages.get(self.focus).cloned() {
                            self.open_message(&m);
                        }
                    }
                }
                if reload_body {
                    if let Some(k) = self.open_key.clone() {
                        self.body = BodyState::Loading;
                        self.doc = None;
                        self.layout_cache = None;
                        self.img_requested = false;
                        self.img_failed = 0;
                        self.core.send(Cmd::Refetch {
                            account: k.0,
                            mailbox: k.1,
                            uid: k.2,
                        });
                    }
                }
                if dump_layout {
                    let payload = match (&self.body, &self.doc, &self.layout_cache) {
                        (BodyState::Ready(b), Some(d), Some((w, z, o))) => Some((
                            d.clone(),
                            o.clone(),
                            *w,
                            *z,
                            b.html.clone().unwrap_or_else(|| b.text.clone()),
                        )),
                        _ => None,
                    };
                    if let Some((d, o, w, z, html)) = payload {
                        let slots = o
                            .cmds
                            .iter()
                            .filter(|c| matches!(c, rl::Cmd::Image { .. }))
                            .count();
                        let textured = o
                            .cmds
                            .iter()
                            .filter(|c| match c {
                                rl::Cmd::Image { key, .. } => self.images.contains_key(key),
                                _ => false,
                            })
                            .count();
                        match crate::render::debug::dump(&d, &o, &html, w, z, slots, textured) {
                            Ok(rep) => {
                                tracing::info!("layout dump -> {}", rep.dir.display());
                                for a in rep.anomalies.iter().take(8) {
                                    tracing::warn!("  {a}");
                                }
                                self.toasts.push(
                                    format!("Dump: {} issues", rep.anomalies.len()),
                                    timing::UNDO_WINDOW,
                                    None,
                                );
                            }
                            Err(e) => {
                                self.toasts.push(
                                    format!("Dump failed: {e}"),
                                    timing::UNDO_WINDOW,
                                    None,
                                );
                            }
                        }
                    }
                }
                if let Some(f) = do_reply {
                    self.reply(f);
                }
                if let Some(id) = msg.as_ref().map(|m| m.id) {
                    for a in acts {
                        self.triage(vec![id], a, now, None);
                    }
                }
                if load_images {
                    self.img_requested = true;
                    self.img_failed = 0;
                    if let Some(doc) = &self.doc {
                        self.core.send(Cmd::LoadImages(render::remote_urls(doc)));
                    }
                }
                if let Some(url) = open_link {
                    self.confirm_url = Some(url);
                }
            });
    }
}
