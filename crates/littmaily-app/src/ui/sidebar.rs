//! Sidebar: accounts + mailboxes as post-office pigeonholes.
//! Heights and click actions match the previous egui::Button version.
use crate::app::App;
use crate::ui::dav::DavMode;
use crate::theme;

#[derive(Clone, Copy)]
enum SlotMarker {
    Inbox,
    Sent,
    Draft,
    Trash,
    Archive,
    Spam,
    Starred,
    Folder,
    Calendar,
    Contacts,
}

fn marker_for(name: &str) -> SlotMarker {
    let n = name.to_lowercase();
    if n == "__starred__" || n.contains("starred") || n.contains("flagged") {
        SlotMarker::Starred
    } else if n == "__archive__" || n.contains("archive") || n.contains("all mail") {
        SlotMarker::Archive
    } else if n == "__spam__" || n.contains("spam") || n.contains("junk") {
        SlotMarker::Spam
    } else if n == "inbox" || n.ends_with("/inbox") || n.ends_with(".inbox") {
        SlotMarker::Inbox
    } else if n.contains("sent") {
        SlotMarker::Sent
    } else if n.contains("draft") {
        SlotMarker::Draft
    } else if n.contains("trash") || n.contains("deleted") {
        SlotMarker::Trash
    } else {
        SlotMarker::Folder
    }
}

fn draw_marker(p: &egui::Painter, center: egui::Pos2, marker: SlotMarker, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.3_f32, color);
    match marker {
        SlotMarker::Inbox => {
            theme::envelope_glyph(
                p,
                egui::Rect::from_center_size(center, egui::vec2(14.0, 10.0)),
                color,
            );
        }
        SlotMarker::Sent => {
            let a = center + egui::vec2(-6.0, 5.0);
            let b = center + egui::vec2(-1.0, -6.0);
            let c = center + egui::vec2(7.0, -1.0);
            let d = center + egui::vec2(-1.0, 1.0);
            p.line_segment([a, b], stroke);
            p.line_segment([b, c], stroke);
            p.line_segment([c, d], stroke);
            p.line_segment([d, a], stroke);
        }
        SlotMarker::Draft => {
            p.line_segment(
                [
                    center + egui::vec2(-5.0, 5.0),
                    center + egui::vec2(4.0, -4.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(4.0, -4.0),
                    center + egui::vec2(6.0, -6.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(-6.0, 6.0),
                    center + egui::vec2(-3.0, 6.0),
                ],
                stroke,
            );
        }
        SlotMarker::Trash => {
            let body =
                egui::Rect::from_center_size(center + egui::vec2(0.0, 1.0), egui::vec2(10.0, 11.0));
            p.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
            p.line_segment(
                [
                    center + egui::vec2(-6.0, -5.0),
                    center + egui::vec2(6.0, -5.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(-2.0, -7.0),
                    center + egui::vec2(2.0, -7.0),
                ],
                stroke,
            );
        }
        SlotMarker::Archive => {
            let body = egui::Rect::from_center_size(center, egui::vec2(13.0, 10.0));
            p.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
            p.line_segment(
                [
                    egui::pos2(body.left() + 2.0, center.y - 1.0),
                    egui::pos2(body.right() - 2.0, center.y - 1.0),
                ],
                stroke,
            );
        }
        SlotMarker::Spam => {
            p.circle_stroke(center, 6.0, stroke);
            p.line_segment(
                [
                    center + egui::vec2(-4.0, 4.0),
                    center + egui::vec2(4.0, -4.0),
                ],
                stroke,
            );
        }
        SlotMarker::Starred => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    center + egui::vec2(0.0, -6.0),
                    center + egui::vec2(4.5, 0.0),
                    center + egui::vec2(0.0, 6.0),
                    center + egui::vec2(-4.5, 0.0),
                ],
                theme::GOLD,
                egui::Stroke::NONE,
            ));
        }
        SlotMarker::Calendar => {
            let body = egui::Rect::from_center_size(center, egui::vec2(14.0, 13.0));
            p.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
            p.line_segment(
                [
                    egui::pos2(body.left(), body.top() + 4.0),
                    egui::pos2(body.right(), body.top() + 4.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(-4.0, -8.0),
                    center + egui::vec2(-4.0, -4.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(4.0, -8.0),
                    center + egui::vec2(4.0, -4.0),
                ],
                stroke,
            );
            p.circle_filled(center + egui::vec2(0.0, 2.0), 1.4, color);
        }
        SlotMarker::Contacts => {
            p.circle_stroke(center + egui::vec2(0.0, -3.5), 3.5, stroke);
            p.line_segment(
                [
                    center + egui::vec2(-6.0, 6.5),
                    center + egui::vec2(-3.0, 2.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(-3.0, 2.0),
                    center + egui::vec2(3.0, 2.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    center + egui::vec2(3.0, 2.0),
                    center + egui::vec2(6.0, 6.5),
                ],
                stroke,
            );
        }
        SlotMarker::Folder => {
            let body =
                egui::Rect::from_center_size(center + egui::vec2(0.0, 1.0), egui::vec2(14.0, 10.0));
            p.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
            p.line_segment(
                [
                    egui::pos2(body.left() + 1.0, body.top() - 2.0),
                    egui::pos2(body.left() + 6.0, body.top() - 2.0),
                ],
                stroke,
            );
        }
    }
}

fn slot_fill(selected: bool, hovered: bool) -> egui::Color32 {
    if selected {
        theme::SURFACE_HI
    } else if hovered {
        theme::PANEL
    } else {
        egui::Color32::TRANSPARENT
    }
}

fn account_slot(
    ui: &mut egui::Ui,
    id: egui::Id,
    email: &str,
    selected: bool,
    connected: Option<bool>,
) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
    let resp = ui.interact(rect, id, egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(email);
    let p = ui.painter();
    let fill = slot_fill(selected, resp.hovered());
    theme::pigeonhole(p, rect, fill, None);
    if selected {
        theme::brass_bar(
            p,
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 2.0, rect.top() + 6.0),
                egui::vec2(3.0, rect.height() - 12.0),
            ),
        );
    }

    let stamp = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        egui::vec2(20.0, 20.0),
    );
    let hole = if fill == egui::Color32::TRANSPARENT {
        theme::GLASS
    } else {
        fill
    };
    let inner = theme::stamp_frame(p, stamp, hole);
    let initial = email
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_string());
    p.text(
        inner.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(11.0),
        if selected { theme::GOLD } else { theme::PAPER },
    );
    let dot = stamp.right_bottom() - egui::vec2(1.0, 1.0);
    p.circle_filled(
        dot,
        3.0,
        if connected == Some(true) {
            theme::MINT
        } else {
            theme::PANEL
        },
    );
    p.circle_stroke(dot, 3.0, egui::Stroke::new(1.0_f32, theme::DIM));

    let tx = rect.left() + 34.0;
    theme::fit_text(
        p,
        egui::pos2(tx, rect.center().y - 7.0),
        rect.right() - 10.0 - tx,
        email,
        egui::FontId::proportional(12.0),
        if selected { theme::PAPER } else { theme::MUTED },
    );
    resp.clicked()
}

fn mailbox_slot(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    tooltip: &str,
    selected: bool,
    marker: SlotMarker,
    unread: i64,
) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
    let resp = ui.interact(rect, id, egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let p = ui.painter();
    let fill = slot_fill(selected, resp.hovered());
    theme::pigeonhole(p, rect, fill, None);
    if selected {
        theme::brass_bar(
            p,
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 2.0, rect.top() + 5.0),
                egui::vec2(3.0, rect.height() - 10.0),
            ),
        );
    }

    let marker_col = if selected || resp.hovered() {
        theme::PAPER
    } else {
        theme::MUTED
    };
    draw_marker(
        p,
        egui::pos2(rect.left() + 16.0, rect.center().y),
        marker,
        marker_col,
    );

    let count_text = if unread > 0 {
        Some(unread.to_string())
    } else {
        None
    };
    let reserve = if let Some(text) = &count_text {
        p.layout_no_wrap(text.clone(), egui::FontId::proportional(10.5), theme::NIGHT)
            .size()
            .x
            + 24.0
    } else {
        10.0
    };
    let tx = rect.left() + 30.0;
    theme::fit_text(
        p,
        egui::pos2(tx, rect.center().y - 7.0),
        rect.right() - reserve - tx,
        label,
        egui::FontId::proportional(12.0),
        if selected { theme::PAPER } else { theme::MUTED },
    );
    if let Some(text) = count_text {
        theme::count_pill(
            p,
            egui::pos2(rect.right() - 8.0, rect.center().y),
            &text,
            theme::CORAL,
            theme::NIGHT,
        );
    }
    resp.clicked()
}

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
                        theme::section_label(ui, "ACCOUNTS");
                        for acc in self.accounts.clone() {
                            let sel = self.selected.as_deref() == Some(&acc.id);
                            let connected = self.sync.get(&acc.id).copied();
                            if account_slot(
                                ui,
                                ui.id().with(("account", acc.id.clone())),
                                &acc.email,
                                sel,
                                connected,
                            ) {
                                self.select_account(acc.id.clone());
                            }
                        }
                        if mailbox_slot(
                            ui,
                            ui.id().with("add-account"),
                            "+ Add account",
                            "Add account",
                            self.setup.is_some(),
                            SlotMarker::Inbox,
                            0,
                        ) && self.setup.is_none()
                        {
                            self.setup = Some(crate::app::SetupForm::new());
                        }
                        if mailbox_slot(
                            ui,
                            ui.id().with("settings"),
                            "Settings",
                            "Settings (Ctrl+,)",
                            self.settings_open,
                            SlotMarker::Folder,
                            0,
                        ) && self.setup.is_none()
                        {
                            self.settings_open = !self.settings_open;
                            if !self.settings_open {
                                self.confirm_remove = None;
                            }
                        }
                        ui.add_space(10.0);
                        theme::section_label(ui, "MAILBOXES");
                        let has_gmail_children = self
                            .mailboxes
                            .iter()
                            .any(|mb| mb.name.starts_with("[Gmail]/"));
                        let mut boxes: Vec<_> = self
                            .mailboxes
                            .iter()
                            .filter(|mb| {
                                !theme::mailbox_is_noselect(&mb.attributes)
                                    && !(has_gmail_children && mb.name == "[Gmail]")
                            })
                            .cloned()
                            .collect();
                        boxes.sort_by(|a, b| {
                            theme::mailbox_rank(&a.name)
                                .cmp(&theme::mailbox_rank(&b.name))
                                .then_with(|| {
                                    theme::mailbox_display(&a.name)
                                        .to_lowercase()
                                        .cmp(&theme::mailbox_display(&b.name).to_lowercase())
                                })
                        });
                        for mb in boxes {
                            let sel =
                                self.dav_mode == DavMode::Mail && !self.drafts_mode && !self.outbox_mode && self.mailbox == mb.name;
                            let display = theme::mailbox_display(&mb.name);
                            if mailbox_slot(
                                ui,
                                ui.id().with(("mailbox", mb.name.clone())),
                                &display,
                                &mb.name,
                                sel,
                                marker_for(&mb.name),
                                mb.unread_count,
                            ) {
                                self.select_mailbox(mb.name.clone());
                            }
                        }
                        if mailbox_slot(
                            ui,
                            ui.id().with("local-drafts"),
                            "Local drafts",
                            "Local drafts",
                            self.dav_mode == DavMode::Mail && self.drafts_mode,
                            SlotMarker::Draft,
                            0,
                        ) {
                            self.open_drafts();
                        }
                        if mailbox_slot(
                            ui,
                            ui.id().with("local-outbox"),
                            "Outbox",
                            "Queued and failed sends",
                            self.dav_mode == DavMode::Mail && self.outbox_mode,
                            SlotMarker::Sent,
                            self.outbox.len() as i64,
                        ) {
                            self.open_outbox();
                        }
                        ui.add_space(10.0);
                        theme::section_label(ui, "SMART VIEWS");
                        for (id, label) in [
                            ("__STARRED__", "Starred"),
                            ("__ARCHIVE__", "Archive"),
                            ("__SPAM__", "Spam"),
                        ] {
                            let sel = self.dav_mode == DavMode::Mail && !self.drafts_mode && !self.outbox_mode && self.mailbox == id;
                            let tooltip = format!("Smart view · {id}");
                            if mailbox_slot(
                                ui,
                                ui.id().with(("smart", id)),
                                label,
                                &tooltip,
                                sel,
                                marker_for(id),
                                0,
                            ) {
                                self.select_mailbox(id.to_string());
                            }
                        }
                        ui.add_space(10.0);
                        theme::section_label(ui, "CALENDAR & CONTACTS");
                        if mailbox_slot(
                            ui,
                            ui.id().with("dav-calendar"),
                            "Calendar",
                            "Calendar agenda",
                            self.dav_mode == DavMode::Calendar,
                            SlotMarker::Calendar,
                            self.events.len() as i64,
                        ) {
                            self.open_calendar();
                        }
                        if mailbox_slot(
                            ui,
                            ui.id().with("dav-contacts"),
                            "Contacts",
                            "Contacts",
                            self.dav_mode == DavMode::Contacts,
                            SlotMarker::Contacts,
                            self.contacts.len() as i64,
                        ) {
                            self.open_contacts();
                        }
                        ui.add_space(14.0);
                    });
            });
    }
}
