//! Message list: virtualized rows (show_rows, 74px), keyboard nav lives in
//! app.rs update(). Moved verbatim from app.rs; restyle here, not there.
use crate::app::App;
use crate::core::events::{Cmd, DraftView, MailAction};
use crate::theme;
use crate::ui::compose::Compose;
use std::time::Instant;
use storage::models::Message;

fn list_button(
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
            .min_size(egui::vec2(0.0, 26.0)),
    )
}

fn list_empty_state(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(180.0, 104.0), egui::Sense::hover());
        let p = ui.painter();
        theme::pigeonhole(p, rect, theme::PANEL, Some(theme::SURFACE));
        let stamp = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 40.0),
            egui::vec2(52.0, 52.0),
        );
        let inner = theme::stamp_frame(p, stamp, theme::PANEL);
        theme::envelope_glyph(p, inner.shrink(10.0), theme::GOLD);
        theme::postmark_ring(
            p,
            stamp.right_top() - egui::vec2(2.0, 2.0),
            8.0,
            theme::MINT,
        );
        theme::brass_bar(
            p,
            egui::Rect::from_center_size(
                egui::pos2(rect.center().x, rect.bottom() - 16.0),
                egui::vec2(32.0, 3.0),
            ),
        );
        ui.add_space(14.0);
        ui.label(
            egui::RichText::new(title)
                .size(15.0)
                .strong()
                .color(theme::PAPER),
        );
        ui.add_space(5.0);
        ui.label(egui::RichText::new(subtitle).size(12.0).color(theme::DIM));
    });
}

impl App {
    pub(crate) fn rows(&self) -> Vec<usize> {
        let trimmed = self.search.trim();
        let server_mode = !trimmed.is_empty()
            && self
                .server_query
                .as_deref()
                .is_some_and(|sq| sq.eq_ignore_ascii_case(trimmed));
        let q = if server_mode {
            String::new()
        } else {
            self.search.to_lowercase()
        };
        let mut v: Vec<usize> = self
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                if self.unread_only && !is_unread(&m.flags) {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                m.subject
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&q)
                    || m.sender
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&q)
                    || m.snippet
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        if self.oldest_first {
            v.reverse();
        }
        v
    }

    // ---------- message row (painter-drawn, fixed height, ellipsized) ----------
    pub(crate) fn draw_row(
        &self,
        ui: &mut egui::Ui,
        m: &Message,
        idx: usize,
        row: usize,
        av_req: Option<&mut Vec<String>>,
    ) -> (
        Option<usize>,
        Option<(i64, MailAction, egui::Pos2)>,
        Option<i64>,
    ) {
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 74.0), egui::Sense::click());
        let p = ui.painter();
        let open = self
            .open_key
            .as_ref()
            .map(|k| k.2 == m.uid && k.0 == m.account_id)
            .unwrap_or(false);
        let focused = self.focus == idx;
        let checked = self.picked.contains(&m.id);
        let unread = is_unread(&m.flags);
        let starred = is_starred(&m.flags);
        let r = rect.shrink2(egui::vec2(3.0, 2.0));

        let bg = if checked {
            theme::SURFACE_HI
        } else if open {
            theme::SURFACE
        } else if resp.hovered() {
            theme::PANEL
        } else {
            egui::Color32::TRANSPARENT
        };
        let border = if resp.hovered() && !checked && !open {
            Some(theme::SURFACE)
        } else {
            None
        };
        theme::pigeonhole(p, r, bg, border);
        if open {
            theme::brass_bar(
                p,
                egui::Rect::from_min_size(
                    egui::pos2(r.left() + 14.0, r.bottom() - 5.0),
                    egui::vec2(10.0, 3.0),
                ),
            );
        }
        if focused {
            p.rect_stroke(
                r,
                8.0,
                egui::Stroke::new(1.5_f32, theme::MINT),
                egui::StrokeKind::Inside,
            );
        }
        if unread {
            theme::airmail_edge(
                p,
                egui::Rect::from_min_size(
                    egui::pos2(r.left() + 2.0, r.top() + 12.0),
                    egui::vec2(4.0, r.height() - 24.0),
                ),
            );
        }

        let name = theme::sender_name(m.sender.as_deref().unwrap_or("Unknown"));
        let av = egui::pos2(r.left() + 30.0, r.center().y);
        let domain =
            crate::core::avatars::domain_of(&theme::sender_addr(m.sender.as_deref().unwrap_or("")));
        let icon = if self.cfg.sender_icons {
            domain.as_ref().and_then(|d| self.avatars.get(d))
        } else {
            None
        };
        let stamp = egui::Rect::from_center_size(av, egui::vec2(34.0, 34.0));
        let hole = if bg == egui::Color32::TRANSPARENT {
            theme::GLASS
        } else {
            bg
        };
        let inner = theme::stamp_frame(p, stamp, hole);
        if let Some(tex) = icon {
            p.rect_filled(inner, 2.0, egui::Color32::WHITE);
            p.image(
                tex.id(),
                inner.shrink(2.0),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            if let (Some(d), Some(req)) = (domain.as_ref(), av_req) {
                if !self.avatar_failed.contains(d) && !self.avatar_asked.contains(d) {
                    req.push(d.clone());
                }
            }
            let key = theme::sender_addr(m.sender.as_deref().unwrap_or("")).to_lowercase();
            let tex = self
                .identicons
                .borrow_mut()
                .entry(key.clone())
                .or_insert_with(|| {
                    ui.ctx().load_texture(
                        format!("id-{key}"),
                        theme::identicon(&key),
                        egui::TextureOptions::LINEAR,
                    )
                })
                .clone();
            p.image(
                tex.id(),
                inner,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        if checked {
            theme::check_badge(p, stamp.right_bottom() - egui::vec2(2.0, 2.0));
        }

        let tx = r.left() + 54.0;
        let time = theme::rel_time(&m.date);
        let time_col = if unread { theme::MUTED } else { theme::DIM };
        let tw = p
            .layout_no_wrap(time.clone(), egui::FontId::proportional(10.5), time_col)
            .size()
            .x;
        theme::right_text(
            p,
            r.right() - 10.0,
            r.top() + 9.0,
            &time,
            egui::FontId::proportional(10.5),
            time_col,
        );
        let name_w = (r.right() - 18.0 - tw - 10.0) - tx;
        theme::fit_text(
            p,
            egui::pos2(tx, r.top() + 7.0),
            name_w,
            &name,
            egui::FontId::proportional(13.0),
            if unread { theme::PAPER } else { theme::MUTED },
        );

        let subj = m.subject.as_deref().unwrap_or("(no subject)");
        theme::fit_text(
            p,
            egui::pos2(tx, r.top() + 26.0),
            r.right() - 14.0 - tx,
            subj,
            egui::FontId::proportional(12.5),
            if unread { theme::PAPER } else { theme::MUTED },
        );

        let snip = crate::core::mime::clean_snippet(m.snippet.as_deref()).unwrap_or_default();
        theme::fit_text(
            p,
            egui::pos2(tx, r.top() + 45.0),
            r.right() - 76.0 - tx,
            &snip,
            egui::FontId::proportional(11.0),
            theme::DIM,
        );

        // badges: thread pill, attachment clip, star diamond
        let mut bx = r.right() - 16.0;
        if starred {
            let c = egui::pos2(bx, r.top() + 50.0);
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(0.0, -5.0),
                    c + egui::vec2(4.0, 0.0),
                    c + egui::vec2(0.0, 5.0),
                    c + egui::vec2(-4.0, 0.0),
                ],
                theme::GOLD,
                egui::Stroke::NONE,
            ));
            bx -= 16.0;
        }
        if m.has_attachments {
            let c = egui::pos2(bx, r.top() + 50.0);
            p.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(7.0, 10.0)),
                3.0,
                egui::Stroke::new(1.2_f32, theme::MUTED),
                egui::StrokeKind::Inside,
            );
            bx -= 16.0;
        }
        if m.thread_count.unwrap_or(1) > 1 {
            let c = egui::pos2(bx - 7.0, r.top() + 50.0);
            let pill = egui::Rect::from_center_size(c, egui::vec2(24.0, 14.0));
            p.rect_filled(pill, 7.0, theme::SURFACE_HI);
            p.circle_filled(
                egui::pos2(pill.left() + 4.0, pill.center().y),
                1.5,
                theme::NIGHT,
            );
            p.text(
                c + egui::vec2(2.0, 0.0),
                egui::Align2::CENTER_CENTER,
                format!("{}", m.thread_count.unwrap()),
                egui::FontId::proportional(9.5),
                theme::MINT,
            );
        }

        // hover action buttons (drawn last → win hit-test)
        let mut act = None;
        if resp.hovered() || checked {
            let specs: [(MailAction, &str); 3] = [
                (
                    if starred {
                        MailAction::Unstar
                    } else {
                        MailAction::Star
                    },
                    "star",
                ),
                (MailAction::Archive, "archive"),
                (MailAction::Delete, "delete"),
            ];
            for (i, (a, kind)) in specs.iter().enumerate() {
                let br = egui::Rect::from_min_size(
                    egui::pos2(r.right() - 96.0 + i as f32 * 31.0, r.bottom() - 26.0),
                    egui::vec2(28.0, 22.0),
                );
                let id = ui.id().with(("rowbtn", m.id, i));
                let br_resp = ui.interact(br, id, egui::Sense::click());
                ui.painter().rect_filled(
                    br,
                    6.0,
                    if br_resp.hovered() {
                        theme::SURFACE_HI
                    } else {
                        theme::PANEL
                    },
                );
                ui.painter().rect_stroke(
                    br,
                    6.0,
                    egui::Stroke::new(
                        1.0_f32,
                        if br_resp.hovered() {
                            theme::MINT
                        } else {
                            theme::SURFACE_HI
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let c = br.center();
                let col = if br_resp.hovered() {
                    theme::PAPER
                } else {
                    theme::MUTED
                };
                match *kind {
                    "star" => {
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                c + egui::vec2(0.0, -5.0),
                                c + egui::vec2(4.0, 0.0),
                                c + egui::vec2(0.0, 5.0),
                                c + egui::vec2(-4.0, 0.0),
                            ],
                            col,
                            egui::Stroke::NONE,
                        ));
                    }
                    "archive" => {
                        let box_r = egui::Rect::from_center_size(c, egui::vec2(12.0, 9.0));
                        ui.painter().rect_stroke(
                            box_r,
                            2.0,
                            egui::Stroke::new(1.3_f32, col),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().line_segment(
                            [
                                egui::pos2(box_r.left() + 2.0, c.y - 1.0),
                                egui::pos2(box_r.right() - 2.0, c.y - 1.0),
                            ],
                            egui::Stroke::new(1.3_f32, col),
                        );
                    }
                    _ => {
                        ui.painter().line_segment(
                            [c + egui::vec2(-4.5, -4.5), c + egui::vec2(4.5, 4.5)],
                            egui::Stroke::new(1.5_f32, theme::CORAL),
                        );
                        ui.painter().line_segment(
                            [c + egui::vec2(4.5, -4.5), c + egui::vec2(-4.5, 4.5)],
                            egui::Stroke::new(1.5_f32, theme::CORAL),
                        );
                    }
                }
                if br_resp.clicked() {
                    act = Some((m.id, *a, br.center()));
                }
            }
        }

        let mut open_it = None;
        let mut toggle = None;
        if resp.clicked() {
            if ui.ctx().input(|i| i.modifiers.command) {
                toggle = Some(m.id);
            } else {
                open_it = Some(idx);
            }
        }
        let _ = row;
        (open_it, act, toggle)
    }

    pub(crate) fn draw_list(&mut self, ctx: &egui::Context, now: Instant) {
        let list_focus = self.focus_t > 0.001;
        let list_w = (400.0 * (1.0 - self.focus_t)).max(1.0);
        let list_id = if list_focus {
            "list-focus"
        } else {
            "list-normal-v2"
        };
        let list_panel = egui::SidePanel::left(list_id).frame(
            egui::Frame::new()
                .fill(theme::GLASS)
                .inner_margin(egui::Margin::same(8)),
        );
        let list_panel = if list_focus {
            list_panel.exact_width(list_w).resizable(false)
        } else {
            list_panel
                .default_width(400.0)
                .width_range(220.0..=560.0)
                .resizable(true)
        };
        list_panel.show(ctx, |ui| {
            if self.focus_t > 0.995 {
                return;
            }
            let title = if self.outbox_mode {
                "Outbox".to_string()
            } else if self.drafts_mode {
                "Local drafts".to_string()
            } else {
                theme::mailbox_display(&self.mailbox)
            };
            let unread = if self.drafts_mode || self.outbox_mode {
                0
            } else {
                self.mailboxes
                    .iter()
                    .find(|b| b.name == self.mailbox)
                    .map(|b| b.unread_count)
                    .unwrap_or(0)
            };
            let mut parts: Vec<String> = Vec::new();
            if self.outbox_mode {
                parts.push(format!("{} queued or failed", self.outbox.len()));
            } else if self.drafts_mode {
                parts.push(format!("{} draft(s)", self.drafts.len()));
            } else if self.mailbox.starts_with("__") {
                parts.push("Smart view".to_string());
            }
            if self.unread_only && !self.drafts_mode && !self.outbox_mode {
                parts.push("Unread only".to_string());
            }
            if self.loading {
                parts.push("Loading…".to_string());
            }
            let subtitle = if parts.is_empty() {
                "Mailbox".to_string()
            } else {
                parts.join(" · ")
            };
            let title_text = if title.chars().count() > 30 {
                format!("{}…", title.chars().take(29).collect::<String>())
            } else {
                title.clone()
            };
            let subtitle_text = if subtitle.chars().count() > 44 {
                format!("{}…", subtitle.chars().take(43).collect::<String>())
            } else {
                subtitle.clone()
            };
            let (header_rect, header_resp) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::hover());
            if !self.drafts_mode && !self.outbox_mode && title != self.mailbox {
                header_resp.on_hover_text(&self.mailbox);
            }
            {
                let p = ui.painter();
                theme::brass_bar(
                    p,
                    egui::Rect::from_min_size(
                        egui::pos2(header_rect.left(), header_rect.top() + 3.0),
                        egui::vec2(3.0, 34.0),
                    ),
                );
                p.text(
                    egui::pos2(header_rect.left() + 12.0, header_rect.top() + 2.0),
                    egui::Align2::LEFT_TOP,
                    title_text,
                    egui::FontId::proportional(16.0),
                    theme::PAPER,
                );
                p.text(
                    egui::pos2(header_rect.left() + 12.0, header_rect.top() + 22.0),
                    egui::Align2::LEFT_TOP,
                    subtitle_text,
                    egui::FontId::proportional(11.0),
                    theme::DIM,
                );
                if unread > 0 {
                    theme::count_pill(
                        p,
                        egui::pos2(header_rect.right() - 4.0, header_rect.center().y),
                        &format!("{unread} unread"),
                        theme::CORAL,
                        theme::NIGHT,
                    );
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if list_button(
                    ui,
                    "Unread",
                    if self.unread_only {
                        theme::MINT
                    } else {
                        theme::SURFACE
                    },
                    if self.unread_only {
                        theme::NIGHT
                    } else {
                        theme::MUTED
                    },
                    self.unread_only,
                )
                .on_hover_text("Show unread only")
                .clicked()
                {
                    self.unread_only = !self.unread_only;
                }
                if list_button(
                    ui,
                    if self.oldest_first {
                        "Oldest"
                    } else {
                        "Newest"
                    },
                    theme::SURFACE,
                    theme::MUTED,
                    false,
                )
                .on_hover_text("Toggle sort order")
                .clicked()
                {
                    self.oldest_first = !self.oldest_first;
                }
                if self.loading {
                    let (ring, _) =
                        ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                    theme::postmark_ring(ui.painter(), ring.center(), 7.0, theme::MINT);
                }
                if !self.drafts_mode && !self.outbox_mode {
                    let visible_ids: Vec<i64> = self
                        .rows()
                        .iter()
                        .filter_map(|&i| self.messages.get(i).map(|m| m.id))
                        .collect();
                    if !visible_ids.is_empty() {
                        let all_picked = visible_ids.iter().all(|id| self.picked.contains(id));
                        if list_button(
                            ui,
                            if all_picked { "Clear" } else { "Select" },
                            theme::SURFACE,
                            theme::MUTED,
                            false,
                        )
                        .on_hover_text(if all_picked {
                            "Clear visible selection"
                        } else {
                            "Select visible messages"
                        })
                        .clicked()
                        {
                            if all_picked {
                                for id in visible_ids {
                                    self.picked.remove(&id);
                                }
                            } else {
                                for id in visible_ids {
                                    self.picked.insert(id);
                                }
                            }
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if list_button(ui, "Sync", theme::SURFACE_HI, theme::PAPER, false)
                        .on_hover_text(if self.outbox_mode {
                            "Refresh outbox"
                        } else if self.drafts_mode {
                            "Refresh local drafts"
                        } else {
                            "Sync this mailbox"
                        })
                        .clicked()
                    {
                        if self.outbox_mode {
                            self.open_outbox();
                        } else if self.drafts_mode {
                            self.open_drafts();
                        } else {
                            self.sync_now();
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            let banner_text = if let Some(sq) = self.server_query.clone() {
                let shown_q = if sq.chars().count() > 28 {
                    format!("{}…", sq.chars().take(27).collect::<String>())
                } else {
                    sq
                };
                Some(format!(
                    "Server results for \"{shown_q}\" · {} of {}",
                    self.messages.len(),
                    self.server_total
                ))
            } else if self.searching {
                Some(format!(
                    "Searching server for \"{}\"…",
                    self.search_pending
                        .clone()
                        .unwrap_or_else(|| self.search.trim().to_string())
                ))
            } else {
                None
            };
            if !self.drafts_mode {
                if let Some(text) = banner_text {
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (bar, _) = ui.allocate_exact_size(
                                    egui::vec2(4.0, 28.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(bar, 2.0, theme::MINT);
                                ui.label(
                                    egui::RichText::new(text)
                                        .size(12.5)
                                        .strong()
                                        .color(theme::PAPER),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if list_button(
                                            ui,
                                            "Clear",
                                            theme::SURFACE,
                                            theme::MUTED,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            self.clear_search();
                                            self.focus_search = true;
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(8.0);
                }
            }
            if !self.drafts_mode && !self.outbox_mode && !self.picked.is_empty() {
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (bar, _) =
                                ui.allocate_exact_size(egui::vec2(4.0, 28.0), egui::Sense::hover());
                            ui.painter().rect_filled(bar, 2.0, theme::GOLD);
                            ui.label(
                                egui::RichText::new(format!("{} selected", self.picked.len()))
                                    .size(12.5)
                                    .strong()
                                    .color(theme::PAPER),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if list_button(ui, "Clear", theme::SURFACE, theme::MUTED, false)
                                        .clicked()
                                    {
                                        self.picked.clear();
                                    }
                                    if list_button(
                                        ui,
                                        "Delete",
                                        theme::SURFACE,
                                        theme::CORAL,
                                        false,
                                    )
                                    .on_hover_text("X")
                                    .clicked()
                                    {
                                        let ids: Vec<i64> = self.picked.iter().copied().collect();
                                        self.triage(ids, MailAction::Delete, now, None);
                                    }
                                    if list_button(
                                        ui,
                                        "Unread",
                                        theme::SURFACE,
                                        theme::MUTED,
                                        false,
                                    )
                                    .on_hover_text("U")
                                    .clicked()
                                    {
                                        let ids: Vec<i64> = self.picked.iter().copied().collect();
                                        self.triage(ids, MailAction::Unread, now, None);
                                    }
                                    if list_button(ui, "Archive", theme::MINT, theme::NIGHT, true)
                                        .on_hover_text("E")
                                        .clicked()
                                    {
                                        let ids: Vec<i64> = self.picked.iter().copied().collect();
                                        self.triage(ids, MailAction::Archive, now, None);
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            }
            if self.outbox_mode {
                let items = self.outbox.clone();
                let mut retry_id: Option<i64> = None;
                let mut cancel_id: Option<i64> = None;
                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                egui::ScrollArea::vertical()
                    .id_salt("outbox")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if items.is_empty() {
                            list_empty_state(
                                ui,
                                "Outbox clear",
                                "Queued and failed sends will wait here",
                            );
                        }
                        for item in &items {
                            let accent = match item.status.as_str() {
                                "failed" => theme::CORAL,
                                "sending" => theme::GOLD,
                                _ => theme::MINT,
                            };
                            egui::Frame::new()
                                .fill(theme::PANEL)
                                .corner_radius(10.0)
                                .inner_margin(egui::Margin::same(10))
                                .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (stamp, _) = ui.allocate_exact_size(
                                            egui::vec2(34.0, 34.0),
                                            egui::Sense::hover(),
                                        );
                                        let inner =
                                            theme::stamp_frame(ui.painter(), stamp, theme::PANEL);
                                        theme::envelope_glyph(
                                            ui.painter(),
                                            inner.shrink(7.0),
                                            accent,
                                        );
                                        ui.vertical(|ui| {
                                            ui.set_width((ui.available_width() - 170.0).max(110.0));
                                            ui.label(
                                                egui::RichText::new(if item.subject.is_empty() {
                                                    "(no subject)"
                                                } else {
                                                    &item.subject
                                                })
                                                .size(13.0)
                                                .strong()
                                                .color(theme::PAPER),
                                            );
                                            ui.label(
                                                egui::RichText::new(if item.to.is_empty() {
                                                    "no recipient"
                                                } else {
                                                    &item.to
                                                })
                                                .size(11.0)
                                                .color(theme::MUTED),
                                            );
                                            ui.label(
                                                egui::RichText::new(item.status_label(now_secs))
                                                    .size(11.0)
                                                    .strong()
                                                    .color(accent),
                                            );
                                            if let Some(err) = &item.last_error {
                                                let short: String = err.chars().take(90).collect();
                                                ui.label(
                                                    egui::RichText::new(short)
                                                        .size(10.5)
                                                        .color(theme::DIM),
                                                )
                                                .on_hover_text(err);
                                            }
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if item.status == "pending"
                                                    || item.status == "failed"
                                                {
                                                    if list_button(
                                                        ui,
                                                        "Cancel",
                                                        egui::Color32::TRANSPARENT,
                                                        theme::CORAL,
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        cancel_id = Some(item.id);
                                                    }
                                                }
                                                if item.status == "failed"
                                                    && list_button(
                                                        ui,
                                                        "Retry",
                                                        theme::MINT,
                                                        theme::NIGHT,
                                                        true,
                                                    )
                                                    .clicked()
                                                {
                                                    retry_id = Some(item.id);
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    });
                if let Some(id) = retry_id {
                    if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::RetryOutbox { account: a, id });
                    }
                }
                if let Some(id) = cancel_id {
                    if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::CancelOutbox { account: a, id });
                    }
                }
                return;
            }

            if self.drafts_mode {
                let drafts = &self.drafts;
                let mut open_d: Option<DraftView> = None;
                let mut del_d: Option<i64> = None;
                egui::ScrollArea::vertical()
                    .id_salt("drafts")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if drafts.is_empty() {
                            list_empty_state(ui, "No local drafts", "Saved drafts will wait here");
                        }
                        for d in drafts {
                            egui::Frame::new()
                                .fill(theme::PANEL)
                                .corner_radius(10.0)
                                .inner_margin(egui::Margin::same(10))
                                .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (stamp, _) = ui.allocate_exact_size(
                                            egui::vec2(34.0, 34.0),
                                            egui::Sense::hover(),
                                        );
                                        let inner =
                                            theme::stamp_frame(ui.painter(), stamp, theme::PANEL);
                                        theme::envelope_glyph(
                                            ui.painter(),
                                            inner.shrink(7.0),
                                            theme::GOLD,
                                        );
                                        ui.vertical(|ui| {
                                            ui.set_width((ui.available_width() - 150.0).max(110.0));
                                            ui.label(
                                                egui::RichText::new(if d.subject.is_empty() {
                                                    "(no subject)"
                                                } else {
                                                    &d.subject
                                                })
                                                .size(13.0)
                                                .strong()
                                                .color(theme::PAPER),
                                            );
                                            ui.label(
                                                egui::RichText::new(if d.to.is_empty() {
                                                    "no recipient"
                                                } else {
                                                    &d.to
                                                })
                                                .size(11.0)
                                                .color(theme::MUTED),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if list_button(
                                                    ui,
                                                    "Delete",
                                                    egui::Color32::TRANSPARENT,
                                                    theme::CORAL,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    del_d = Some(d.id);
                                                }
                                                if list_button(
                                                    ui,
                                                    "Edit",
                                                    theme::MINT,
                                                    theme::NIGHT,
                                                    true,
                                                )
                                                .clicked()
                                                {
                                                    open_d = Some(d.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    });
                if let Some(d) = open_d {
                    let mut c = Compose::new();
                    c.to = d.to;
                    c.cc = d.cc;
                    c.bcc = d.bcc;
                    c.atts = d.atts;
                    c.show_cc = !c.cc.is_empty() || !c.bcc.is_empty();
                    c.subject = d.subject;
                    c.body = d.body;
                    c.draft_id = Some(d.id);
                    c.saved_snapshot = Some(c.snapshot());
                    self.compose = Some(c);
                }
                if let Some(id) = del_d {
                    self.core.send(Cmd::DeleteDraft(id));
                    self.drafts.retain(|d| d.id != id);
                }
                return;
            }

            let rows = self.rows();
            if rows.is_empty() {
                let (title, subtitle) = if self.searching {
                    (
                        "Searching server…".to_string(),
                        format!("Looking for \"{}\" in this mailbox", self.search.trim()),
                    )
                } else if self.server_query.is_some() && !self.search.trim().is_empty() {
                    (
                        "No server matches".to_string(),
                        if self.unread_only {
                            "Server matches are hidden by unread-only".to_string()
                        } else {
                            format!("The server found nothing for \"{}\"", self.search.trim())
                        },
                    )
                } else if self.loading {
                    (
                        "Loading letters…".to_string(),
                        "Fetching the latest mail".to_string(),
                    )
                } else if !self.search.trim().is_empty() {
                    (
                        "No matches".to_string(),
                        format!("No letters match \"{}\"", self.search.trim()),
                    )
                } else if self.unread_only {
                    (
                        "No unread letters".to_string(),
                        "All caught up in this mailbox".to_string(),
                    )
                } else {
                    (
                        "Nothing here".to_string(),
                        "This mailbox is empty".to_string(),
                    )
                };
                list_empty_state(ui, &title, &subtitle);
                if !self.loading && !self.search.trim().is_empty() {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        let q = self.search.trim().to_string();
                        let already = self
                            .server_query
                            .as_deref()
                            .is_some_and(|sq| sq.eq_ignore_ascii_case(&q));
                        if !already {
                            let shown_q = if q.chars().count() > 24 {
                                format!("{}…", q.chars().take(23).collect::<String>())
                            } else {
                                q.clone()
                            };
                            let label = format!("Search server for \"{shown_q}\"");
                            if list_button(ui, &label, theme::MINT, theme::NIGHT, true).clicked() {
                                self.search_server();
                            }
                            ui.add_space(8.0);
                        }
                        if list_button(
                            ui,
                            "Clear filter",
                            if already {
                                theme::MINT
                            } else {
                                theme::SURFACE_HI
                            },
                            if already { theme::NIGHT } else { theme::PAPER },
                            already,
                        )
                        .clicked()
                        {
                            self.clear_search();
                            self.focus_search = true;
                        }
                    });
                } else if !self.loading && self.unread_only {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        if list_button(ui, "Show all", theme::SURFACE_HI, theme::PAPER, false)
                            .clicked()
                        {
                            self.unread_only = false;
                        }
                    });
                }
                if !self.loading
                    && self.search.trim().is_empty()
                    && self.selected.is_some()
                    && !self.mailbox.starts_with("__")
                {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        if list_button(
                            ui,
                            "Fetch older from server",
                            theme::SURFACE_HI,
                            theme::PAPER,
                            false,
                        )
                        .clicked()
                        {
                            self.backfill();
                        }
                    });
                }
                return;
            }

            let mut open_idx = None;
            let mut act = None;
            let mut toggle = None;
            let mut need_snips: Vec<i32> = vec![];
            let mut av_req: Vec<String> = Vec::new();
            let mut focus_rect = None;
            egui::ScrollArea::vertical()
                .id_salt("rows")
                .auto_shrink([false, false])
                .show_rows(ui, 74.0, rows.len(), |ui, range| {
                    for row in range.start..range.end {
                        let idx = rows[row];
                        let m = self.messages[idx].clone();
                        if crate::core::mime::clean_snippet(m.snippet.as_deref()).is_none()
                            && !self.snippet_asked.contains(&m.uid)
                        {
                            need_snips.push(m.uid);
                        }
                        let (o, a, t) = self.draw_row(ui, &m, idx, row, Some(&mut av_req));
                        self.row_rects.insert(m.id, ui.min_rect());
                        if self.focus == idx {
                            focus_rect = Some(ui.min_rect());
                        }
                        if o.is_some() {
                            open_idx = o;
                        }
                        if a.is_some() {
                            act = a;
                        }
                        if t.is_some() {
                            toggle = t;
                        }
                    }
                });

            if let Some(r) = focus_rect {
                if self.scroll_focus {
                    ui.scroll_to_rect(r.expand(60.0), Some(egui::Align::Center));
                    self.scroll_focus = false;
                }
            }
            if !need_snips.is_empty() {
                for u in &need_snips {
                    self.snippet_asked.insert(*u);
                }
                if let Some(a) = self.selected.clone() {
                    self.core.send(Cmd::Snippets {
                        account: a,
                        mailbox: self.mailbox.clone(),
                        uids: need_snips,
                    });
                }
            }
            if self.cfg.sender_icons {
                for d in av_req {
                    if self.avatar_asked.insert(d.clone()) {
                        self.core.send(Cmd::Avatar(d));
                    }
                }
            }
            if let Some(id) = toggle {
                if !self.picked.insert(id) {
                    self.picked.remove(&id);
                }
            }
            if let Some(idx) = open_idx {
                self.focus = idx;
                if let Some(m) = self.messages.get(idx).cloned() {
                    self.open_message(&m);
                }
            }
            if let Some((id, a, at)) = act {
                self.triage(vec![id], a, now, Some(at));
            }
            if self.has_more && !self.loading {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    if list_button(ui, "Load older", theme::SURFACE, theme::MUTED, false).clicked()
                    {
                        self.load_page(false);
                    }
                });
                ui.add_space(8.0);
            }
        });
    }
}

pub(crate) fn is_unread(flags: &str) -> bool {
    !serde_json::from_str::<Vec<String>>(flags)
        .map(|f| f.iter().any(|x| x == "Seen"))
        .unwrap_or(flags.contains("Seen"))
}
pub(crate) fn is_starred(flags: &str) -> bool {
    serde_json::from_str::<Vec<String>>(flags)
        .map(|f| f.iter().any(|x| x == "Flagged"))
        .unwrap_or(flags.contains("Flagged"))
}
pub(crate) fn add_flag(flags: &str, f: &str) -> String {
    let mut v: Vec<String> = serde_json::from_str(flags).unwrap_or_default();
    if !v.iter().any(|x| x == f) {
        v.push(f.into());
    }
    serde_json::to_string(&v).unwrap_or_default()
}
pub(crate) fn del_flag(flags: &str, f: &str) -> String {
    let mut v: Vec<String> = serde_json::from_str(flags).unwrap_or_default();
    v.retain(|x| x != f);
    serde_json::to_string(&v).unwrap_or_default()
}
