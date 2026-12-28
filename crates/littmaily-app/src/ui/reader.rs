//! Reading pane: native HTML renderer output + text fallback.
//! Remote images stay blocked until Load Images. Moved verbatim from app.rs.
use crate::app::{App, BodyState};
use crate::core::events::{Cmd, MailAction};
use crate::motion::policy::timing;
use crate::render::{self, layout as rl};
use crate::theme;
use crate::ui::inbox::is_starred;
use std::time::Instant;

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
                    } else { 1.0 };
                    let r = ui.available_rect_before_wrap();
                    ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(avail, 3.0)), 1.5, theme::SURFACE);
                    ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(avail * prog, 3.0)), 1.5, theme::MINT);
                    ui.add_space(8.0);
                }
                let Some(key) = self.open_key.clone() else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(140.0);
                        ui.label(egui::RichText::new("Select a message").size(19.0).color(theme::MUTED));
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("j / k move · enter open · e archive · x delete").size(12.0).color(theme::DIM));
                    });
                    return;
                };
                let msg = self.messages.iter().find(|m| m.uid == key.2 && m.account_id == key.0).cloned();
                let mut acts: Vec<MailAction> = vec![];
                let mut do_reply = None;
                let mut load_images = false;
                let mut open_link: Option<String> = None;
                let mut zoom_delta = 0.0f32;
                let mut toggle_mode = false;
                let mut dump_layout = false;
                let mut set_focus: Option<bool> = None;
                let mut reload_body = false;

                // fixed header
                egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                    if let Some(m) = &msg {
                        ui.label(egui::RichText::new(m.subject.as_deref().unwrap_or("(no subject)")).size(20.0).strong().color(theme::PAPER));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let name = theme::sender_name(m.sender.as_deref().unwrap_or("Unknown"));
                            let (av, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                            ui.painter().circle_filled(av.center(), 14.0, theme::avatar_color(&name));
                            ui.painter().text(av.center(), egui::Align2::CENTER_CENTER, theme::initials(&name), egui::FontId::proportional(12.0), theme::NIGHT);
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(name).size(13.0).strong().color(theme::PAPER));
                                ui.label(egui::RichText::new(m.date.as_deref().unwrap_or("")).size(11.0).color(theme::DIM));
                            });
                        });
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Reply").clicked() { do_reply = Some(false); }
                            if ui.button("Forward").clicked() { do_reply = Some(true); }
                            if ui.button("Archive").clicked() { acts.push(MailAction::Archive); }
                            if ui.button(if is_starred(&m.flags) { "Unstar" } else { "Star" }).clicked() { acts.push(if is_starred(&m.flags) { MailAction::Unstar } else { MailAction::Star }); }
                            if ui.button("Unread").clicked() { acts.push(MailAction::Unread); }
                            if ui.add(egui::Button::new(egui::RichText::new("Delete").color(theme::CORAL))).clicked() { acts.push(MailAction::Delete); }
                            if ui.button("Dump").on_hover_text("Write layout inspector files").clicked() { dump_layout = true; }
                            if ui.button("Expand").on_hover_text("Full-window reading (F) · Esc to return").clicked() { set_focus = Some(true); }
                            if ui.button("Reload").on_hover_text("Drop cached body and refetch from server").clicked() { reload_body = true; }
                            ui.separator();
                            if ui.button("−").on_hover_text("Zoom out").clicked() { zoom_delta = -0.1; }
                            ui.label(egui::RichText::new(format!("{}%", (self.zoom * 100.0) as i32)).size(11.0).color(theme::MUTED));
                            if ui.button("+").on_hover_text("Zoom in").clicked() { zoom_delta = 0.1; }
                            ui.separator();
                            let has_html = self.doc.is_some();
                            let label = if self.html_mode && has_html { "HTML" } else { "Text" };
                            if ui.add_enabled(has_html,
                                egui::Button::new(egui::RichText::new(label).size(11.5).color(theme::MINT))
                                    .fill(theme::SURFACE).corner_radius(8.0))
                                .on_hover_text(if has_html { "Switch rendered HTML / plain text" } else { "This message has no HTML part" })
                                .clicked() { toggle_mode = true; }
                        });
                    }
                });

                if zoom_delta != 0.0 { self.zoom = (self.zoom + zoom_delta).clamp(0.6, 2.0); self.layout_cache = None; }

                // body
                match &self.body {
                    BodyState::Loading => { ui.centered_and_justified(|ui| { ui.label(egui::RichText::new("Loading…").color(theme::MUTED)); }); }
                    BodyState::Err(e) => { ui.add_space(20.0); ui.label(egui::RichText::new(format!("Failed to load: {e}")).color(theme::CORAL)); }
                    BodyState::Ready(b) => {
                        if b.remote_images > 0 && (!self.img_requested || self.img_failed > 0) {
                            egui::Frame::new().fill(theme::SURFACE).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format!("{} remote image(s) · {} failed", b.remote_images, self.img_failed)).size(11.5).color(theme::AMBER));
                                    if ui.button(if self.img_requested { "Retry images" } else { "Load images" }).clicked() { load_images = true; }
                                });
                            });
                        }
                        let width = (ui.available_width() - 32.0).max(200.0);
                        if let Some(doc) = self.doc.clone().filter(|_| self.html_mode) {
                            let cache_hit = matches!(&self.layout_cache, Some((w, z, _)) if (*w - width).abs() < 1.0 && (*z - self.zoom).abs() < 0.01);
                            if !cache_hit {
                                let out = std::sync::Arc::new(rl::layout(&doc, ctx, &self.image_info, self.zoom, width));
                                {
                                let slots = out.cmds.iter().filter(|c| matches!(c, rl::Cmd::Image { .. })).count();
                                let hits = out.cmds.iter().filter(|c| match c {
                                    rl::Cmd::Image { key, .. } => self.images.contains_key(key),
                                    _ => false,
                                }).count();
                                tracing::info!("layout: {} cmds, {slots} image slots, {hits} textured", out.cmds.len());
                            }
                            self.layout_cache = Some((width, self.zoom, out));
                            }
                            let out = self.layout_cache.as_ref().unwrap().2.clone();
                            let height = out.height;
                            let so = egui::ScrollArea::vertical().id_salt(format!("reader-html:{}:{}:{}:{}", self.open_seq, key.0, key.1, key.2)).auto_shrink([false, false]).show(ui, |ui| {
                                let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
                                let clip = ui.clip_rect();
                                let painter = ui.painter().with_clip_rect(clip);
                                rl::paint(&out, &painter, rect.min, clip, &self.images);
                                if resp.clicked() {
                                    if let Some(p) = resp.interact_pointer_pos() {
                                        if let Some(url) = rl::link_at(&out, rect.min, p) { open_link = Some(url); }
                                    }
                                }
                                if resp.hovered() {
                                    if let Some(p) = resp.hover_pos() {
                                        if rl::link_at(&out, rect.min, p).is_some() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                                    }
                                }
                            });
                            self.read_offset = so.state.offset.y;
                            self.read_content = so.content_size.y;
                        } else {
                            egui::ScrollArea::vertical().id_salt(format!("reader-text:{}:{}:{}:{}", self.open_seq, key.0, key.1, key.2)).auto_shrink([false, false]).show(ui, |ui| {
                                ui.add_space(12.0);
                                ui.add(egui::Label::new(egui::RichText::new(if b.text.is_empty() { "(empty)" } else { &b.text }).size(14.0).color(theme::PAPER)).selectable(true));
                            });
                        }
                        if !b.atts.is_empty() {
                            egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                                ui.label(egui::RichText::new(format!("Attachments ({})", b.atts.len())).size(11.0).color(theme::DIM).strong());
                                for a in &b.atts {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(&a.name).size(12.5).color(theme::PAPER));
                                        ui.label(egui::RichText::new(theme::human_size(a.size)).size(11.0).color(theme::DIM));
                                        if ui.button("Save").clicked() { self.core.send(Cmd::SaveAtt { hash: a.hash.clone(), name: a.name.clone() }); }
                                    });
                                }
                            });
                        }
                    }
                }

                if toggle_mode { self.html_mode = !self.html_mode; self.layout_cache = None; }
                if let Some(f) = set_focus {
                    self.read_mode = f;
                    if f && self.open_key.is_none() {
                        if let Some(m) = self.messages.get(self.focus).cloned() { self.open_message(&m); }
                    }
                }
                if reload_body {
                    if let Some(k) = self.open_key.clone() {
                        self.body = BodyState::Loading;
                        self.doc = None;
                        self.layout_cache = None;
                        self.img_requested = false;
                        self.img_failed = 0;
                        self.core.send(Cmd::Refetch { account: k.0, mailbox: k.1, uid: k.2 });
                    }
                }
                if dump_layout {
                    let payload = match (&self.body, &self.doc, &self.layout_cache) {
                        (BodyState::Ready(b), Some(d), Some((w, z, o))) => Some((
                            d.clone(), o.clone(), *w, *z,
                            b.html.clone().unwrap_or_else(|| b.text.clone()),
                        )),
                        _ => None,
                    };
                    if let Some((d, o, w, z, html)) = payload {
                        let slots = o.cmds.iter().filter(|c| matches!(c, rl::Cmd::Image { .. })).count();
                        let textured = o.cmds.iter().filter(|c| match c {
                            rl::Cmd::Image { key, .. } => self.images.contains_key(key),
                            _ => false,
                        }).count();
                        match crate::render::debug::dump(&d, &o, &html, w, z, slots, textured) {
                            Ok(rep) => {
                                tracing::info!("layout dump -> {}", rep.dir.display());
                                for a in rep.anomalies.iter().take(8) { tracing::warn!("  {a}"); }
                                self.toasts.push(format!("Dump: {} issues", rep.anomalies.len()), timing::UNDO_WINDOW, None);
                            }
                            Err(e) => { self.toasts.push(format!("Dump failed: {e}"), timing::UNDO_WINDOW, None); }
                        }
                    }
                }
                if let Some(f) = do_reply { self.reply(f); }
                if let Some(id) = msg.as_ref().map(|m| m.id) { for a in acts { self.triage(vec![id], a, now, None); } }
                if load_images {
                    self.img_requested = true;
                    self.img_failed = 0; if let Some(doc) = &self.doc { self.core.send(Cmd::LoadImages(render::remote_urls(doc))); } }
                if let Some(url) = open_link { self.confirm_url = Some(url); }
            });
    }
}
