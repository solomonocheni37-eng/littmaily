//! Calendar agenda + contacts surfaces. Mail state is untouched while
//! these are open; switching back to a mailbox restores the list as left.
use crate::app::App;
use crate::core::dav_parse;
use crate::core::events::{Cmd, ContactView, EventView};
use crate::theme;
use crate::ui::compose::Compose;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DavMode {
    Mail,
    Calendar,
    Contacts,
}

pub(crate) struct EventEditor {
    pub(crate) event_id: Option<i64>,
    pub(crate) calendar_id: i64,
    pub(crate) calendar_url: String,
    pub(crate) uid: Option<String>,
    pub(crate) etag: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) raw: Option<String>,
    pub(crate) summary: String,
    pub(crate) date: String,
    pub(crate) start_time: String,
    pub(crate) end_date: String,
    pub(crate) end_time: String,
    pub(crate) all_day: bool,
    pub(crate) location: String,
    pub(crate) description: String,
    pub(crate) error: Option<String>,
}

impl EventEditor {
    pub(crate) fn new(calendar_id: i64, calendar_url: String) -> Self {
        let now = chrono::Utc::now().timestamp();
        let start = (now / 3600 + 1) * 3600;
        Self {
            event_id: None,
            calendar_id,
            calendar_url,
            uid: None,
            etag: None,
            url: None,
            raw: None,
            summary: String::new(),
            date: dav_parse::date_input(start),
            start_time: dav_parse::time_input(start),
            end_date: dav_parse::date_input(start + 3600),
            end_time: dav_parse::time_input(start + 3600),
            all_day: false,
            location: String::new(),
            description: String::new(),
            error: None,
        }
    }

    pub(crate) fn from_view(ev: &EventView, calendar_url: String) -> Self {
        let now = chrono::Utc::now().timestamp();
        let start = ev.start.unwrap_or(now);
        let end = ev.end.unwrap_or(start + 3600);
        let end_display = if ev.all_day && end > start {
            end - 86_400
        } else {
            end
        };
        Self {
            event_id: Some(ev.id),
            calendar_id: ev.calendar_id,
            calendar_url,
            uid: Some(ev.uid.clone()),
            etag: Some(ev.etag.clone()),
            url: Some(ev.url.clone()),
            raw: Some(ev.raw.clone()),
            summary: ev.summary.clone(),
            date: dav_parse::date_input(start),
            start_time: dav_parse::time_input(start),
            end_date: dav_parse::date_input(end_display),
            end_time: dav_parse::time_input(end),
            all_day: ev.all_day,
            location: ev.location.clone(),
            description: ev.description.clone(),
            error: None,
        }
    }
}

pub(crate) struct ContactEditor {
    pub(crate) contact_id: Option<i64>,
    pub(crate) book_id: i64,
    pub(crate) book_url: String,
    pub(crate) uid: Option<String>,
    pub(crate) etag: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) raw: Option<String>,
    pub(crate) name: String,
    pub(crate) emails: String,
    pub(crate) phones: String,
    pub(crate) org: String,
    pub(crate) note: String,
    pub(crate) error: Option<String>,
}

impl ContactEditor {
    pub(crate) fn new(book_id: i64, book_url: String) -> Self {
        Self {
            contact_id: None,
            book_id,
            book_url,
            uid: None,
            etag: None,
            url: None,
            raw: None,
            name: String::new(),
            emails: String::new(),
            phones: String::new(),
            org: String::new(),
            note: String::new(),
            error: None,
        }
    }

    pub(crate) fn from_view(c: &ContactView, book_url: String) -> Self {
        Self {
            contact_id: Some(c.id),
            book_id: c.book_id,
            book_url,
            uid: Some(c.uid.clone()),
            etag: Some(c.etag.clone()),
            url: Some(c.url.clone()),
            raw: Some(c.raw.clone()),
            name: c.name.clone(),
            emails: c.emails.join(", "),
            phones: c.phones.join(", "),
            org: c.org.clone(),
            note: c.note.clone(),
            error: None,
        }
    }
}

fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

impl App {
    pub(crate) fn draw_dav(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("dav-list")
            .exact_width(380.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::GLASS)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                self.draw_dav_header(ui);
                ui.add_space(8.0);
                match self.dav_mode {
                    DavMode::Calendar => self.draw_agenda(ui),
                    DavMode::Contacts => self.draw_contact_list(ui),
                    DavMode::Mail => {}
                }
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::NIGHT)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ctx, |ui| {
                if self.event_editor.is_some() {
                    self.draw_event_editor(ui);
                } else if self.contact_editor.is_some() {
                    self.draw_contact_editor(ui);
                } else {
                    match self.dav_mode {
                        DavMode::Calendar => self.draw_event_detail(ui),
                        DavMode::Contacts => self.draw_contact_detail(ui),
                        DavMode::Mail => {}
                    }
                }
            });
    }

    fn draw_dav_header(&mut self, ui: &mut egui::Ui) {
        let title = match self.dav_mode {
            DavMode::Calendar => "Calendar",
            DavMode::Contacts => "Contacts",
            DavMode::Mail => "",
        };
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(20.0)
                    .strong()
                    .color(theme::PAPER),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_new = match self.dav_mode {
                    DavMode::Calendar => !self.calendars.is_empty(),
                    DavMode::Contacts => !self.books.is_empty(),
                    DavMode::Mail => false,
                };
                if ui
                    .add_enabled(can_new, egui::Button::new("+ New"))
                    .on_disabled_hover_text("Sync first to discover a calendar or address book")
                    .clicked()
                {
                    match self.dav_mode {
                        DavMode::Calendar => {
                            if let Some(cal) = self.calendars.first().cloned() {
                                self.event_editor = Some(EventEditor::new(cal.id, cal.url.clone()));
                                self.contact_editor = None;
                            }
                        }
                        DavMode::Contacts => {
                            if let Some(book) = self.books.first().cloned() {
                                self.contact_editor =
                                    Some(ContactEditor::new(book.id, book.url.clone()));
                                self.event_editor = None;
                            }
                        }
                        DavMode::Mail => {}
                    }
                }
                let sync_label = if self.dav_busy {
                    "Syncing…"
                } else {
                    "Sync now"
                };
                if ui
                    .add_enabled(!self.dav_busy, egui::Button::new(sync_label))
                    .clicked()
                {
                    if let Some(a) = self.selected.clone() {
                        self.dav_busy = true;
                        self.dav_status = "Syncing calendar and contacts…".to_string();
                        self.core.send(Cmd::DavSync(a));
                    }
                }
            });
        });
        if !self.dav_status.is_empty() {
            ui.label(
                egui::RichText::new(&self.dav_status)
                    .size(11.5)
                    .color(theme::MUTED),
            );
        }
        let names: Vec<String> = match self.dav_mode {
            DavMode::Calendar => self.calendars.iter().map(|c| c.name.clone()).collect(),
            DavMode::Contacts => self.books.iter().map(|b| b.name.clone()).collect(),
            DavMode::Mail => vec![],
        };
        if !names.is_empty() {
            ui.label(
                egui::RichText::new(names.join(" · "))
                    .size(11.5)
                    .color(theme::DIM),
            );
        }
    }

    fn draw_event_row(&mut self, ui: &mut egui::Ui, ev: &EventView) {
        let selected = self.selected_event == Some(ev.id);
        let time = if ev.all_day {
            "All day".to_string()
        } else {
            ev.start.map(dav_parse::fmt_time).unwrap_or_default()
        };
        let mut title = format!("{time}  {}", ev.summary);
        if ev.recurring {
            title.push_str("  ↻");
        }
        if ui.selectable_label(selected, title).clicked() {
            self.selected_event = Some(ev.id);
            self.event_editor = None;
            self.confirm_delete_event = false;
        }
        let mut sub = ev.calendar_name.clone();
        if !ev.location.is_empty() {
            sub.push_str(" · ");
            sub.push_str(&ev.location);
        }
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(egui::RichText::new(sub).size(11.0).color(theme::MUTED));
        });
        ui.add_space(4.0);
    }

    fn draw_agenda(&mut self, ui: &mut egui::Ui) {
        if self.calendars.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No calendar found for this account yet. Sync now tries CalDAV discovery. Password-based providers (Fastmail, iCloud, Nextcloud) work today; Gmail calendar needs OAuth, which is not wired for DAV yet.",
                )
                .size(12.5)
                .color(theme::MUTED),
            );
            return;
        }
        if self.events.is_empty() {
            ui.label(
                egui::RichText::new("No events synced yet. Try Sync now.")
                    .size(12.5)
                    .color(theme::MUTED),
            );
            return;
        }
        let now = chrono::Utc::now().timestamp();
        let today = dav_parse::day_start(now);
        let mut events = self.events.clone();
        events.sort_by_key(|e| e.start.unwrap_or(i64::MAX));
        let (upcoming, past): (Vec<EventView>, Vec<EventView>) = events
            .into_iter()
            .partition(|e| e.recurring || e.end.unwrap_or(i64::MAX) >= today);
        egui::ScrollArea::vertical()
            .id_salt("agenda")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut last_day: Option<i64> = None;
                for ev in &upcoming {
                    let day = ev.start.map(dav_parse::day_start);
                    if day != last_day {
                        last_day = day;
                        ui.add_space(6.0);
                        theme::section_label(
                            ui,
                            &ev.start
                                .map(|s| dav_parse::fmt_day_label(s, now).to_uppercase())
                                .unwrap_or_else(|| "NO DATE".to_string()),
                        );
                    }
                    let ev = ev.clone();
                    self.draw_event_row(ui, &ev);
                }
                if !past.is_empty() {
                    ui.add_space(10.0);
                    egui::CollapsingHeader::new(format!("Past ({})", past.len()))
                        .id_salt("agenda-past")
                        .default_open(false)
                        .show(ui, |ui| {
                            for ev in past.iter().rev() {
                                let ev = ev.clone();
                                self.draw_event_row(ui, &ev);
                            }
                        });
                }
            });
    }

    fn draw_contact_list(&mut self, ui: &mut egui::Ui) {
        if self.books.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No address book found for this account yet. Sync now tries CardDAV discovery. Password-based providers (Fastmail, iCloud, Nextcloud) work today; Gmail contacts need OAuth, which is not wired for DAV yet.",
                )
                .size(12.5)
                .color(theme::MUTED),
            );
            return;
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.contact_query)
                .hint_text("Search contacts")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);
        let q = self.contact_query.trim().to_lowercase();
        let mut contacts: Vec<ContactView> = self
            .contacts
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || c.org.to_lowercase().contains(&q)
                    || c.emails.iter().any(|e| e.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        contacts.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        if contacts.is_empty() {
            ui.label(
                egui::RichText::new(if self.contacts.is_empty() {
                    "No contacts synced yet. Try Sync now."
                } else {
                    "No contacts match that search."
                })
                .size(12.5)
                .color(theme::MUTED),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("contacts")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for c in &contacts {
                    let selected = self.selected_contact == Some(c.id);
                    if ui.selectable_label(selected, &c.name).clicked() {
                        self.selected_contact = Some(c.id);
                        self.contact_editor = None;
                        self.confirm_delete_contact = false;
                    }
                    let sub = c.emails.first().cloned().unwrap_or_else(|| c.org.clone());
                    if !sub.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(18.0);
                            ui.label(egui::RichText::new(sub).size(11.0).color(theme::MUTED));
                        });
                    }
                    ui.add_space(4.0);
                }
            });
    }

    fn selected_event_view(&self) -> Option<EventView> {
        self.events
            .iter()
            .find(|e| Some(e.id) == self.selected_event)
            .cloned()
    }

    fn selected_contact_view(&self) -> Option<ContactView> {
        self.contacts
            .iter()
            .find(|c| Some(c.id) == self.selected_contact)
            .cloned()
    }

    fn draw_event_detail(&mut self, ui: &mut egui::Ui) {
        let Some(ev) = self.selected_event_view() else {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(
                    egui::RichText::new(if self.calendars.is_empty() {
                        "No calendar to show yet."
                    } else {
                        "Pick an event, or create one with + New."
                    })
                    .size(14.0)
                    .color(theme::MUTED),
                );
            });
            return;
        };
        ui.label(
            egui::RichText::new(&ev.summary)
                .size(24.0)
                .strong()
                .color(theme::PAPER),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(dav_parse::fmt_event_when(ev.start, ev.end, ev.all_day))
                .size(14.0)
                .color(theme::GOLD),
        );
        ui.label(
            egui::RichText::new(&ev.calendar_name)
                .size(12.5)
                .color(theme::MUTED),
        );
        if ev.recurring {
            ui.label(
                egui::RichText::new(
                    "↻ Recurring event — editing is disabled so the series stays intact.",
                )
                .size(12.5)
                .color(theme::AMBER),
            );
        }
        if !ev.location.is_empty() {
            ui.add_space(10.0);
            theme::section_label(ui, "LOCATION");
            ui.label(
                egui::RichText::new(&ev.location)
                    .size(13.5)
                    .color(theme::PAPER),
            );
        }
        if !ev.description.is_empty() {
            ui.add_space(10.0);
            theme::section_label(ui, "NOTES");
            ui.label(
                egui::RichText::new(&ev.description)
                    .size(13.5)
                    .color(theme::PAPER),
            );
        }
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!ev.recurring && !self.dav_busy, egui::Button::new("Edit"))
                .clicked()
            {
                let url = self
                    .calendars
                    .iter()
                    .find(|c| c.id == ev.calendar_id)
                    .map(|c| c.url.clone())
                    .unwrap_or_default();
                self.event_editor = Some(EventEditor::from_view(&ev, url));
            }
            if self.confirm_delete_event {
                ui.label(
                    egui::RichText::new("Delete this event on the server?").color(theme::CORAL),
                );
                if ui
                    .add_enabled(!self.dav_busy, egui::Button::new("Delete"))
                    .clicked()
                {
                    if let Some(a) = self.selected.clone() {
                        self.dav_busy = true;
                        self.dav_write_pending = true;
                        self.core.send(Cmd::DeleteEvent {
                            account: a,
                            calendar_id: ev.calendar_id,
                            url: ev.url.clone(),
                            etag: ev.etag.clone(),
                        });
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_delete_event = false;
                }
            } else if ui
                .add_enabled(!self.dav_busy, egui::Button::new("Delete"))
                .clicked()
            {
                self.confirm_delete_event = true;
            }
        });
    }

    fn draw_contact_detail(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.selected_contact_view() else {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(
                    egui::RichText::new(if self.books.is_empty() {
                        "No address book to show yet."
                    } else {
                        "Pick a contact, or create one with + New."
                    })
                    .size(14.0)
                    .color(theme::MUTED),
                );
            });
            return;
        };
        ui.label(
            egui::RichText::new(&c.name)
                .size(24.0)
                .strong()
                .color(theme::PAPER),
        );
        ui.label(
            egui::RichText::new(&c.book_name)
                .size(12.5)
                .color(theme::MUTED),
        );
        if !c.org.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(&c.org).size(14.0).color(theme::GOLD));
        }
        if !c.emails.is_empty() {
            ui.add_space(12.0);
            theme::section_label(ui, "EMAIL");
            for email in c.emails.clone() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&email).size(13.5).color(theme::PAPER));
                    if ui.button("Compose").clicked() {
                        let mut compose = Compose::new();
                        compose.to = if c.name.is_empty() || c.name == email {
                            email.clone()
                        } else {
                            format!("\"{}\" <{}>", c.name.replace('"', ""), email)
                        };
                        self.compose = Some(compose);
                    }
                });
            }
        }
        if !c.phones.is_empty() {
            ui.add_space(12.0);
            theme::section_label(ui, "PHONE");
            for phone in &c.phones {
                ui.label(egui::RichText::new(phone).size(13.5).color(theme::PAPER));
            }
        }
        if !c.note.is_empty() {
            ui.add_space(12.0);
            theme::section_label(ui, "NOTE");
            ui.label(egui::RichText::new(&c.note).size(13.5).color(theme::PAPER));
        }
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.dav_busy, egui::Button::new("Edit"))
                .clicked()
            {
                let url = self
                    .books
                    .iter()
                    .find(|b| b.id == c.book_id)
                    .map(|b| b.url.clone())
                    .unwrap_or_default();
                self.contact_editor = Some(ContactEditor::from_view(&c, url));
            }
            if self.confirm_delete_contact {
                ui.label(
                    egui::RichText::new("Delete this contact on the server?").color(theme::CORAL),
                );
                if ui
                    .add_enabled(!self.dav_busy, egui::Button::new("Delete"))
                    .clicked()
                {
                    if let Some(a) = self.selected.clone() {
                        self.dav_busy = true;
                        self.dav_write_pending = true;
                        self.core.send(Cmd::DeleteContact {
                            account: a,
                            book_id: c.book_id,
                            url: c.url.clone(),
                            etag: c.etag.clone(),
                        });
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_delete_contact = false;
                }
            } else if ui
                .add_enabled(!self.dav_busy, egui::Button::new("Delete"))
                .clicked()
            {
                self.confirm_delete_contact = true;
            }
        });
    }

    fn draw_event_editor(&mut self, ui: &mut egui::Ui) {
        let calendars = self.calendars.clone();
        let busy = self.dav_busy;
        let mut save = false;
        let mut cancel = false;
        if let Some(ed) = &mut self.event_editor {
            ui.label(
                egui::RichText::new(if ed.event_id.is_some() {
                    "Edit event"
                } else {
                    "New event"
                })
                .size(20.0)
                .strong()
                .color(theme::PAPER),
            );
            ui.add_space(12.0);
            egui::Grid::new("event-form")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Title");
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.summary)
                            .hint_text("Event title")
                            .desired_width(340.0),
                    );
                    ui.end_row();
                    ui.label("Calendar");
                    if ed.event_id.is_none() && calendars.len() > 1 {
                        let current = calendars
                            .iter()
                            .find(|c| c.id == ed.calendar_id)
                            .map(|c| c.name.clone())
                            .unwrap_or_default();
                        egui::ComboBox::from_id_salt("event-calendar")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for cal in &calendars {
                                    if ui
                                        .selectable_value(&mut ed.calendar_id, cal.id, &cal.name)
                                        .clicked()
                                    {
                                        ed.calendar_url = cal.url.clone();
                                    }
                                }
                            });
                    } else {
                        let name = calendars
                            .iter()
                            .find(|c| c.id == ed.calendar_id)
                            .map(|c| c.name.clone())
                            .unwrap_or_default();
                        ui.label(name);
                    }
                    ui.end_row();
                    ui.label("All day");
                    ui.checkbox(&mut ed.all_day, "");
                    ui.end_row();
                    ui.label("Starts");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut ed.date)
                                .hint_text("YYYY-MM-DD")
                                .desired_width(110.0),
                        );
                        ui.add_enabled(
                            !ed.all_day,
                            egui::TextEdit::singleline(&mut ed.start_time)
                                .hint_text("HH:MM")
                                .desired_width(64.0),
                        );
                    });
                    ui.end_row();
                    ui.label("Ends");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut ed.end_date)
                                .hint_text("YYYY-MM-DD")
                                .desired_width(110.0),
                        );
                        ui.add_enabled(
                            !ed.all_day,
                            egui::TextEdit::singleline(&mut ed.end_time)
                                .hint_text("HH:MM")
                                .desired_width(64.0),
                        );
                    });
                    ui.end_row();
                    ui.label("Location");
                    ui.add(egui::TextEdit::singleline(&mut ed.location).desired_width(340.0));
                    ui.end_row();
                    ui.label("Notes");
                    ui.add(
                        egui::TextEdit::multiline(&mut ed.description)
                            .desired_width(340.0)
                            .desired_rows(5),
                    );
                    ui.end_row();
                });
            if let Some(err) = &ed.error {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(err).color(theme::CORAL));
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Save event"))
                    .clicked()
                {
                    save = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        }
        if cancel {
            self.event_editor = None;
        }
        if save {
            self.save_event_editor();
        }
    }

    fn save_event_editor(&mut self) {
        let Some(ed) = &mut self.event_editor else {
            return;
        };
        if ed.summary.trim().is_empty() {
            ed.error = Some("Give the event a title.".to_string());
            return;
        }
        let (start, end) = if ed.all_day {
            match (
                dav_parse::timestamp_from(&ed.date, "00:00"),
                dav_parse::timestamp_from(&ed.end_date, "00:00"),
            ) {
                (Some(s), Some(e)) => (s, e + 86_400),
                _ => {
                    ed.error = Some("Dates must look like YYYY-MM-DD.".to_string());
                    return;
                }
            }
        } else {
            match (
                dav_parse::timestamp_from(&ed.date, &ed.start_time),
                dav_parse::timestamp_from(&ed.end_date, &ed.end_time),
            ) {
                (Some(s), Some(e)) => (s, e),
                _ => {
                    ed.error = Some("Dates must be YYYY-MM-DD and times HH:MM.".to_string());
                    return;
                }
            }
        };
        if end <= start {
            ed.error = Some("The event must end after it starts.".to_string());
            return;
        }
        let Some(account) = self.selected.clone() else {
            ed.error = Some("No account selected.".to_string());
            return;
        };
        ed.error = None;
        self.dav_busy = true;
        self.dav_write_pending = true;
        self.dav_status = "Saving event…".to_string();
        self.core.send(Cmd::SaveEvent {
            account,
            calendar_id: ed.calendar_id,
            calendar_url: ed.calendar_url.clone(),
            uid: ed.uid.clone(),
            etag: ed.etag.clone(),
            url: ed.url.clone(),
            raw: ed.raw.clone(),
            summary: ed.summary.clone(),
            start,
            end,
            all_day: ed.all_day,
            location: ed.location.clone(),
            description: ed.description.clone(),
        });
    }

    fn draw_contact_editor(&mut self, ui: &mut egui::Ui) {
        let books = self.books.clone();
        let busy = self.dav_busy;
        let mut save = false;
        let mut cancel = false;
        if let Some(ed) = &mut self.contact_editor {
            ui.label(
                egui::RichText::new(if ed.contact_id.is_some() {
                    "Edit contact"
                } else {
                    "New contact"
                })
                .size(20.0)
                .strong()
                .color(theme::PAPER),
            );
            ui.add_space(12.0);
            egui::Grid::new("contact-form")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.name)
                            .hint_text("Full name")
                            .desired_width(340.0),
                    );
                    ui.end_row();
                    ui.label("Address book");
                    if ed.contact_id.is_none() && books.len() > 1 {
                        let current = books
                            .iter()
                            .find(|b| b.id == ed.book_id)
                            .map(|b| b.name.clone())
                            .unwrap_or_default();
                        egui::ComboBox::from_id_salt("contact-book")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for book in &books {
                                    if ui
                                        .selectable_value(&mut ed.book_id, book.id, &book.name)
                                        .clicked()
                                    {
                                        ed.book_url = book.url.clone();
                                    }
                                }
                            });
                    } else {
                        let name = books
                            .iter()
                            .find(|b| b.id == ed.book_id)
                            .map(|b| b.name.clone())
                            .unwrap_or_default();
                        ui.label(name);
                    }
                    ui.end_row();
                    ui.label("Email");
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.emails)
                            .hint_text("name@example.com, other@example.com")
                            .desired_width(340.0),
                    );
                    ui.end_row();
                    ui.label("Phone");
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.phones)
                            .hint_text("+234 …, +1 …")
                            .desired_width(340.0),
                    );
                    ui.end_row();
                    ui.label("Organisation");
                    ui.add(egui::TextEdit::singleline(&mut ed.org).desired_width(340.0));
                    ui.end_row();
                    ui.label("Note");
                    ui.add(
                        egui::TextEdit::multiline(&mut ed.note)
                            .desired_width(340.0)
                            .desired_rows(4),
                    );
                    ui.end_row();
                });
            if let Some(err) = &ed.error {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(err).color(theme::CORAL));
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Save contact"))
                    .clicked()
                {
                    save = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        }
        if cancel {
            self.contact_editor = None;
        }
        if save {
            self.save_contact_editor();
        }
    }

    fn save_contact_editor(&mut self) {
        let Some(ed) = &mut self.contact_editor else {
            return;
        };
        let emails = split_list(&ed.emails);
        if ed.name.trim().is_empty() && emails.is_empty() {
            ed.error = Some("Give the contact a name or an email.".to_string());
            return;
        }
        if let Some(bad) = emails.iter().find(|e| !e.contains('@')) {
            ed.error = Some(format!("{bad} does not look like an email address."));
            return;
        }
        let Some(account) = self.selected.clone() else {
            ed.error = Some("No account selected.".to_string());
            return;
        };
        ed.error = None;
        self.dav_busy = true;
        self.dav_write_pending = true;
        self.dav_status = "Saving contact…".to_string();
        self.core.send(Cmd::SaveContact {
            account,
            book_id: ed.book_id,
            book_url: ed.book_url.clone(),
            uid: ed.uid.clone(),
            etag: ed.etag.clone(),
            url: ed.url.clone(),
            raw: ed.raw.clone(),
            name: ed.name.clone(),
            emails,
            phones: split_list(&ed.phones),
            org: ed.org.clone(),
            note: ed.note.clone(),
        });
    }
}
