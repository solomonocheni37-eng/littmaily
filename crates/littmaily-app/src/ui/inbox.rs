//! Message list: virtualized rows (show_rows, 74px), keyboard nav lives in
//! app.rs update(). Moved verbatim from app.rs; restyle here, not there.
use crate::app::App;
use crate::core::events::{Cmd, DraftView, MailAction};
use crate::theme;
use crate::ui::compose::Compose;
use std::time::Instant;
use storage::models::Message;

impl App {
    pub(crate) fn rows(&self) -> Vec<usize> {
        let q = self.search.to_lowercase();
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
        p.rect_filled(r, 8.0, bg);
        if focused {
            p.rect_stroke(
                r,
                8.0,
                egui::Stroke::new(1.5_f32, theme::MINT),
                egui::StrokeKind::Inside,
            );
        }
        if unread {
            p.rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(r.left() + 2.0, r.top() + 12.0),
                    egui::vec2(3.0, r.height() - 24.0),
                ),
                2.0,
                theme::CORAL,
            );
        }

        let name = theme::sender_name(m.sender.as_deref().unwrap_or("Unknown"));
        let av = egui::pos2(r.left() + 30.0, r.center().y);
        let domain =
            crate::core::avatars::domain_of(&theme::sender_addr(m.sender.as_deref().unwrap_or("")));
        let icon = domain.as_ref().and_then(|d| self.avatars.get(d));
        if let Some(tex) = icon {
            let r2 = egui::Rect::from_center_size(av, egui::vec2(30.0, 30.0));
            p.rect_filled(r2, 15.0, egui::Color32::WHITE);
            p.image(
                tex.id(),
                r2.shrink(3.0),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            p.rect_stroke(
                r2,
                15.0,
                egui::Stroke::new(1.0_f32, theme::SURFACE_HI),
                egui::StrokeKind::Inside,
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
            let r2 = egui::Rect::from_center_size(av, egui::vec2(30.0, 30.0));
            p.image(
                tex.id(),
                r2,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }

        let tx = r.left() + 54.0;
        let time = theme::rel_time(&m.date);
        let tw = p
            .layout_no_wrap(time.clone(), egui::FontId::proportional(10.5), theme::DIM)
            .size()
            .x;
        theme::right_text(
            p,
            r.right() - 10.0,
            r.top() + 9.0,
            &time,
            egui::FontId::proportional(10.5),
            theme::DIM,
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
            let c = egui::pos2(bx - 6.0, r.top() + 50.0);
            let pill = egui::Rect::from_center_size(c, egui::vec2(22.0, 14.0));
            p.rect_filled(pill, 7.0, theme::SURFACE_HI);
            p.text(
                c,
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
            ui.horizontal(|ui| {
                let title = if self.drafts_mode {
                    "Local drafts".to_string()
                } else {
                    self.mailbox.clone()
                };
                ui.label(
                    egui::RichText::new(title)
                        .size(15.0)
                        .strong()
                        .color(theme::PAPER),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("Sync").size(11.5))
                                .fill(theme::SURFACE)
                                .corner_radius(8.0),
                        )
                        .clicked()
                    {
                        if self.drafts_mode {
                            self.open_drafts();
                        } else {
                            self.sync_now();
                        }
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(if self.oldest_first {
                                    "Oldest"
                                } else {
                                    "Newest"
                                })
                                .size(11.5),
                            )
                            .fill(theme::SURFACE)
                            .corner_radius(8.0),
                        )
                        .clicked()
                    {
                        self.oldest_first = !self.oldest_first;
                    }
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("Unread").size(11.5))
                                .fill(if self.unread_only {
                                    theme::SURFACE_HI
                                } else {
                                    theme::SURFACE
                                })
                                .corner_radius(8.0),
                        )
                        .clicked()
                    {
                        self.unread_only = !self.unread_only;
                    }
                    if self.loading {
                        ui.label(egui::RichText::new("…").color(theme::MINT));
                    }
                });
            });

            if !self.picked.is_empty() {
                egui::Frame::new()
                    .fill(theme::SURFACE_HI)
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{} selected", self.picked.len()))
                                    .size(12.0)
                                    .color(theme::MINT),
                            );
                            let ids: Vec<i64> = self.picked.iter().copied().collect();
                            if ui.button("Archive").clicked() {
                                self.triage(ids.clone(), MailAction::Archive, now, None);
                            }
                            if ui.button("Delete").clicked() {
                                self.triage(ids.clone(), MailAction::Delete, now, None);
                            }
                            if ui.button("Read").clicked() {
                                self.triage(ids, MailAction::Read, now, None);
                            }
                            if ui.button("Clear").clicked() {
                                self.picked.clear();
                            }
                        });
                    });
            }
            ui.separator();

            if self.drafts_mode {
                let drafts = self.drafts.clone();
                let mut open_d: Option<DraftView> = None;
                let mut del_d: Option<i64> = None;
                egui::ScrollArea::vertical()
                    .id_salt("drafts")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if drafts.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(50.0);
                                ui.label(
                                    egui::RichText::new("No local drafts")
                                        .size(13.0)
                                        .color(theme::MUTED),
                                );
                            });
                        }
                        for d in &drafts {
                            egui::Frame::new()
                                .fill(theme::GLASS)
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(if d.subject.is_empty() {
                                                    "(no subject)"
                                                } else {
                                                    &d.subject
                                                })
                                                .size(13.0)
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
                                                if ui.button("Delete").clicked() {
                                                    del_d = Some(d.id);
                                                }
                                                if ui.button("Edit").clicked() {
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
                    c.subject = d.subject;
                    c.body = d.body;
                    c.draft_id = Some(d.id);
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
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.label(
                        egui::RichText::new(if self.loading {
                            "Loading…"
                        } else {
                            "Nothing here"
                        })
                        .size(14.0)
                        .color(theme::MUTED),
                    );
                    if !self.loading && self.selected.is_some() && !self.mailbox.starts_with("__") {
                        ui.add_space(8.0);
                        if ui.button("Fetch older from server").clicked() {
                            self.backfill();
                        }
                    }
                });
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
                ui.vertical_centered(|ui| {
                    if ui.button("Load older").clicked() {
                        self.load_page(false);
                    }
                });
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

