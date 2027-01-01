//! Littmaily — cozy post-office mail. Battery governor + sacred read/write path.
use crate::config::{self, Config};
use crate::core::{
    self, Core,
    events::{BodyView, CalendarView, Cmd, ContactBookView, ContactView, DraftView, Ev, EventView, MailAction, OutboxView},
};
use crate::motion::fx::Fx;
use crate::motion::governor::RepaintGovernor;
use crate::motion::policy::{FxPolicy, Springs, timing};
use crate::motion::power::{self, PowerPlan, PowerState, RunMode};
use crate::motion::spring::Spring;
use crate::motion::{Theater, TheaterKind};
use crate::render::{
    self,
    layout::{self as rl, ImageInfo},
};
use crate::theme;
use crate::ui::compose::Compose;
use crate::ui::dav::{ContactEditor, DavMode, EventEditor};
use crate::ui::inbox::{add_flag, del_flag, is_starred, is_unread};
use crate::ui::toasts::{self, Toasts};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use storage::models::{Account, Mailbox, Message};

pub enum BodyState {
    Loading,
    Ready(BodyView),
    Err(String),
}

pub(crate) struct Pending {
    toast: u64,
    due: Instant,
    items: Vec<(usize, Message)>,
    action: MailAction,
}

pub(crate) struct SetupForm {
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) show_password: bool,
    pub(crate) imap_host: String,
    pub(crate) imap_port: String,
    pub(crate) smtp_host: String,
    pub(crate) smtp_port: String,
    pub(crate) busy: bool,
    pub(crate) status: Option<String>,
}

impl SetupForm {
    pub(crate) fn new() -> Self {
        Self {
            email: String::new(),
            password: String::new(),
            show_password: false,
            imap_host: String::new(),
            imap_port: "993".into(),
            smtp_host: String::new(),
            smtp_port: "465".into(),
            busy: false,
            status: None,
        }
    }
}

pub struct App {
    pub plan: PowerPlan,
    pub power: PowerState,
    pub(crate) power_rx: std::sync::mpsc::Receiver<PowerState>,
    pub run_mode: RunMode,
    pub(crate) pending_mode: Option<RunMode>,
    pub(crate) theater: Option<Theater>,
    pub governor: RepaintGovernor,
    pub fx: Fx,
    pub toasts: Toasts,
    pub(crate) cfg: Config,
    pub(crate) chip: Spring,
    pub(crate) warmth: f32,
    pub(crate) warmth_target: f32,
    pub(crate) last_input: Instant,
    pub(crate) flourish_ends: Option<Instant>,
    pub(crate) next_token: u64,
    pub(crate) open_seq: u64,
    pub(crate) send_tokens: HashMap<u64, i64>,
    pub(crate) core: Core,
    pub(crate) accounts: Vec<Account>,
    pub(crate) selected: Option<String>,
    pub(crate) mailboxes: Vec<Mailbox>,
    pub(crate) mailbox: String,
    pub(crate) messages: Vec<Message>,
    pub(crate) cursor: Option<i64>,
    pub(crate) has_more: bool,
    pub(crate) loading: bool,
    pub(crate) focus: usize,
    pub(crate) scroll_focus: bool,
    pub(crate) open_key: Option<(String, String, i32)>,
    pub(crate) body: BodyState,
    pub(crate) search: String,
    pub(crate) focus_search: bool,
    pub(crate) searching: bool,
    pub(crate) search_pending: Option<String>,
    pub(crate) server_query: Option<String>,
    pub(crate) server_total: usize,
    pub(crate) unread_only: bool,
    pub(crate) oldest_first: bool,
    pub(crate) picked: HashSet<i64>,
    pub(crate) row_rects: HashMap<i64, egui::Rect>,
    pub(crate) snippet_asked: HashSet<i32>,
    pub(crate) pending: Vec<Pending>,
    pub(crate) drafts: Vec<DraftView>,
    pub(crate) drafts_mode: bool,
    pub(crate) outbox: Vec<OutboxView>,
    pub(crate) outbox_mode: bool,
    pub(crate) dav_mode: DavMode,
    pub(crate) calendars: Vec<CalendarView>,
    pub(crate) events: Vec<EventView>,
    pub(crate) books: Vec<ContactBookView>,
    pub(crate) contacts: Vec<ContactView>,
    pub(crate) dav_status: String,
    pub(crate) dav_busy: bool,
    pub(crate) dav_write_pending: bool,
    pub(crate) contact_query: String,
    pub(crate) selected_event: Option<i64>,
    pub(crate) selected_contact: Option<i64>,
    pub(crate) event_editor: Option<EventEditor>,
    pub(crate) contact_editor: Option<ContactEditor>,
    pub(crate) confirm_delete_event: bool,
    pub(crate) confirm_delete_contact: bool,
    pub(crate) compose: Option<Compose>,
    pub(crate) textures: HashMap<String, egui::TextureHandle>,
    pub(crate) images: HashMap<String, egui::TextureHandle>,
    pub(crate) image_info: HashMap<String, ImageInfo>,
    pub(crate) avatars: HashMap<String, egui::TextureHandle>,
    pub(crate) identicons: std::cell::RefCell<HashMap<String, egui::TextureHandle>>,
    pub(crate) doc: Option<std::sync::Arc<render::Doc>>,
    pub(crate) layout_cache: Option<(f32, f32, std::sync::Arc<rl::Out>)>,
    pub(crate) html_sel: Option<rl::Selection>,
    pub(crate) zoom: f32,
    pub(crate) html_mode: bool,
    pub(crate) read_mode: bool,
    pub(crate) focus_t: f32,
    pub(crate) read_offset: f32,
    pub(crate) read_content: f32,
    pub(crate) read_view: f32,
    pub(crate) img_requested: bool,
    pub(crate) img_failed: usize,
    pub(crate) img_retried: HashSet<String>,
    pub(crate) avatar_failed: HashSet<String>,
    pub(crate) avatar_asked: HashSet<String>,
    pub(crate) avatar_svc_asked: HashSet<String>,
    pub(crate) preview: HashSet<String>,
    pub(crate) sync: HashMap<String, bool>,
    pub(crate) confirm_url: Option<String>,
    pub(crate) setup: Option<SetupForm>,
    pub(crate) settings_open: bool,
    pub(crate) confirm_remove: Option<String>,
    pub(crate) update_busy: bool,
    pub(crate) update_status: String,
    pub(crate) update_info: Option<crate::core::update::UpdateInfo>,
    pub(crate) core_ready: bool,
    pub(crate) fatal: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        crate::scene::register(cc);
        theme::install_fonts(&cc.egui_ctx);
        let mut cfg = config::load();
        let plan = cfg.power_plan;
        let power_rx = power::spawn_poller(cc.egui_ctx.clone());
        let power = PowerState::NoBattery;
        let run_mode = power::resolve(plan, power);
        let mut toasts = Toasts::default();
        let mut flourish_ends = None;
        if !cfg.first_run_done {
            if !cfg.reduced_motion {
                flourish_ends = Some(Instant::now() + timing::FIRST_RUN_FLOURISH);
            }
            cfg.first_run_done = true;
            config::save(&cfg);
        }
        if !cfg.nudge_shown && run_mode == RunMode::Calm {
            toasts.push(
                "There's a livelier side — Ctrl+J",
                timing::UNDO_WINDOW,
                None,
            );
            cfg.nudge_shown = true;
            config::save(&cfg);
        }
        let mut governor = RepaintGovernor::default();
        governor.show_debug = cfg.show_debug;
        Self {
            plan,
            power,
            power_rx,
            run_mode,
            pending_mode: None,
            theater: None,
            governor,
            fx: Fx::default(),
            toasts,
            cfg,
            chip: Spring::new(1.0, 0.25),
            warmth: 0.0,
            warmth_target: 0.0,
            last_input: Instant::now(),
            flourish_ends,
            next_token: 0,
            open_seq: 0,
            send_tokens: HashMap::new(),
            core: core::spawn(cc.egui_ctx.clone()),
            accounts: vec![],
            selected: None,
            mailboxes: vec![],
            mailbox: "INBOX".into(),
            messages: vec![],
            cursor: None,
            has_more: true,
            loading: false,
            focus: 0,
            scroll_focus: false,
            open_key: None,
            body: BodyState::Loading,
            search: String::new(),
            focus_search: false,
            searching: false,
            search_pending: None,
            server_query: None,
            server_total: 0,
            unread_only: false,
            oldest_first: false,
            picked: HashSet::new(),
            row_rects: HashMap::new(),
            snippet_asked: HashSet::new(),
            pending: vec![],
            drafts: vec![],
            drafts_mode: false,
            outbox: vec![],
            outbox_mode: false,
            dav_mode: DavMode::Mail,
            calendars: vec![],
            events: vec![],
            books: vec![],
            contacts: vec![],
            dav_status: String::new(),
            dav_busy: false,
            dav_write_pending: false,
            contact_query: String::new(),
            selected_event: None,
            selected_contact: None,
            event_editor: None,
            contact_editor: None,
            confirm_delete_event: false,
            confirm_delete_contact: false,
            compose: None,
            textures: HashMap::new(),
            images: HashMap::new(),
            image_info: HashMap::new(),
            avatars: HashMap::new(),
            identicons: std::cell::RefCell::new(HashMap::new()),
            doc: None,
            layout_cache: None,
            html_sel: None,
            zoom: 1.0,
            html_mode: true,
            read_mode: false,
            focus_t: 0.0,
            read_offset: 0.0,
            read_content: 0.0,
            read_view: 0.0,
            img_requested: false,
            img_failed: 0,
            img_retried: HashSet::new(),
            avatar_failed: HashSet::new(),
            avatar_asked: HashSet::new(),
            avatar_svc_asked: HashSet::new(),
            preview: HashSet::new(),
            sync: HashMap::new(),
            confirm_url: None,
            setup: None,
            settings_open: false,
            confirm_remove: None,
            update_busy: false,
            update_status: String::new(),
            update_info: None,
            core_ready: false,
            fatal: None,
        }
    }

    pub fn policy(&self) -> FxPolicy {
        FxPolicy::for_mode(self.run_mode, self.cfg.reduced_motion)
    }
    pub(crate) fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    pub(crate) fn save_cfg(&mut self) {
        self.cfg.power_plan = self.plan;
        self.cfg.show_debug = self.governor.show_debug;
        config::save(&self.cfg);
    }

    pub(crate) fn request_mode(&mut self, want: RunMode) {
        if want != self.run_mode {
            self.pending_mode = Some(want);
        }
    }

    pub(crate) fn apply_mode(&mut self, want: RunMode, now: Instant) {
        self.pending_mode = None;
        self.run_mode = want;
        match want {
            RunMode::Calm => {
                self.fx.settle(now);
                self.theater = Some(Theater::new(TheaterKind::Sleep));
            }
            RunMode::Lively => {
                self.theater = Some(Theater::new(TheaterKind::Wake));
            }
        }
        self.chip
            .kick(if want == RunMode::Lively { 6.0 } else { -3.0 });
    }

    pub(crate) fn cycle_plan(&mut self) {
        self.plan = match self.plan {
            PowerPlan::Calm => PowerPlan::Lively,
            PowerPlan::Lively => PowerPlan::Auto,
            PowerPlan::Auto => PowerPlan::Calm,
        };
        self.request_mode(power::resolve(self.plan, self.power));
        self.save_cfg();
    }

    pub(crate) fn reset_list(&mut self) {
        self.messages.clear();
        self.cursor = None;
        self.has_more = true;
        self.focus = 0;
        self.open_key = None;
        self.body = BodyState::Loading;
        self.picked.clear();
        self.snippet_asked.clear();
        self.row_rects.clear();
        self.searching = false;
        self.search_pending = None;
        self.server_query = None;
        self.server_total = 0;
    }

    pub(crate) fn select_account(&mut self, id: String) {
        self.selected = Some(id.clone());
        self.mailbox = "INBOX".into();
        self.drafts_mode = false;
        self.outbox_mode = false;
        self.outbox.clear();
        self.dav_mode = DavMode::Mail;
        self.calendars.clear();
        self.events.clear();
        self.books.clear();
        self.contacts.clear();
        self.dav_status.clear();
        self.dav_busy = false;
        self.event_editor = None;
        self.contact_editor = None;
        self.selected_event = None;
        self.selected_contact = None;
        self.reset_list();
        self.core.send(Cmd::Mailboxes(id.clone()));
        self.core.send(Cmd::Outbox(id.clone()));
        self.core.send(Cmd::DavData(id.clone()));
        self.load_page(true);
    }

    pub(crate) fn select_mailbox(&mut self, name: String) {
        self.mailbox = name;
        self.dav_mode = DavMode::Mail;
        self.drafts_mode = false;
        self.outbox_mode = false;
        self.reset_list();
        self.load_page(true);
    }

    pub(crate) fn open_drafts(&mut self) {
        self.dav_mode = DavMode::Mail;
        self.drafts_mode = true;
        self.outbox_mode = false;
        self.searching = false;
        self.search_pending = None;
        self.server_query = None;
        self.server_total = 0;
        self.open_key = None;
        self.picked.clear();
        if let Some(a) = self.selected.clone() {
            self.core.send(Cmd::Drafts(a));
        }
    }

    pub(crate) fn open_outbox(&mut self) {
        self.dav_mode = DavMode::Mail;
        self.outbox_mode = true;
        self.drafts_mode = false;
        self.searching = false;
        self.search_pending = None;
        self.server_query = None;
        self.server_total = 0;
        self.open_key = None;
        self.picked.clear();
        if let Some(a) = self.selected.clone() {
            self.core.send(Cmd::Outbox(a));
        }
    }


    pub(crate) fn open_calendar(&mut self) {
        self.dav_mode = DavMode::Calendar;
        self.read_mode = false;
        self.contact_editor = None;
        if let Some(a) = self.selected.clone() {
            self.core.send(Cmd::DavData(a));
        }
    }

    pub(crate) fn open_contacts(&mut self) {
        self.dav_mode = DavMode::Contacts;
        self.read_mode = false;
        self.event_editor = None;
        if let Some(a) = self.selected.clone() {
            self.core.send(Cmd::DavData(a));
        }
    }

    pub(crate) fn load_page(&mut self, reset: bool) {
        if let Some(a) = self.selected.clone() {
            self.loading = true;
            self.core.send(Cmd::Page {
                account: a,
                mailbox: self.mailbox.clone(),
                before: if reset { None } else { self.cursor },
                limit: 50,
                reset,
            });
        }
    }

    pub(crate) fn sync_now(&mut self) {
        self.server_query = None;
        self.server_total = 0;
        if let Some(a) = self.selected.clone() {
            if self.mailbox.starts_with("__") {
                self.load_page(true);
            } else {
                self.loading = true;
                self.core.send(Cmd::SyncNow {
                    account: a,
                    mailbox: self.mailbox.clone(),
                });
            }
        }
    }

    pub(crate) fn backfill(&mut self) {
        self.server_query = None;
        self.server_total = 0;
        if let (Some(a), Some(last)) = (self.selected.clone(), self.messages.last().cloned()) {
            self.loading = true;
            self.core.send(Cmd::Backfill {
                account: a,
                mailbox: self.mailbox.clone(),
                before_uid: last.uid,
                limit: 50,
            });
        }
    }

    pub(crate) fn search_server(&mut self) {
        let q = self.search.trim().to_string();
        if q.is_empty() || self.searching || self.drafts_mode || self.outbox_mode || self.dav_mode != DavMode::Mail {
            return;
        }
        if self.mailbox.starts_with("__") {
            self.toasts.push(
                format!("Select a real mailbox to search the server"),
                timing::LIVELY_SPRING * 6,
                None,
            );
            return;
        }
        let Some(a) = self.selected.clone() else {
            return;
        };
        self.searching = true;
        self.loading = true;
        self.search_pending = Some(q.clone());
        self.core.send(Cmd::Search {
            account: a,
            mailbox: self.mailbox.clone(),
            query: q,
            limit: 100,
        });
    }

    pub(crate) fn clear_search(&mut self) {
        self.search.clear();
        if self.searching {
            self.searching = false;
            self.search_pending = None;
            self.loading = false;
        }
        if self.server_query.take().is_some() {
            self.server_total = 0;
            self.picked.clear();
            self.load_page(true);
        }
    }

    pub(crate) fn open_message(&mut self, m: &Message) {
        let key = (m.account_id.clone(), m.mailbox_name.clone(), m.uid);
        // Re-clicking the row already loading or loaded must not restart
        // the fetch: that queued a second lease behind the first and
        // refetched the same body. Err stays retryable by clicking again.
        if self.open_key.as_ref() == Some(&key) && !matches!(self.body, BodyState::Err(_)) {
            return;
        }
        self.open_key = Some(key.clone());
        self.open_seq += 1;
        self.img_requested = false;
        self.img_failed = 0;
        self.img_retried.clear();
        self.body = BodyState::Loading;
        self.doc = None;
        self.layout_cache = None;
        self.core.send(Cmd::Open {
            account: key.0.clone(),
            mailbox: key.1.clone(),
            uid: key.2,
        });
        if is_unread(&m.flags) {
            self.core.send(Cmd::Act {
                account: key.0.clone(),
                mailbox: key.1.clone(),
                uid: key.2,
                action: MailAction::Read,
            });
            if let Some(e) = self.messages.iter_mut().find(|e| e.id == m.id) {
                e.flags = add_flag(&e.flags, "Seen");
            }
        }
    }

    pub(crate) fn triage(
        &mut self,
        ids: Vec<i64>,
        action: MailAction,
        now: Instant,
        at: Option<egui::Pos2>,
    ) {
        let mut items: Vec<(usize, Message)> = vec![];
        for id in &ids {
            if let Some(i) = self.messages.iter().position(|e| e.id == *id) {
                items.push((i, self.messages[i].clone()));
            }
        }
        if items.is_empty() {
            return;
        }
        let p = self.policy();
        let pos = at.unwrap_or_else(|| egui::pos2(300.0, 300.0));
        match action {
            MailAction::Archive => self.fx.puff(pos, theme::MINT, &p, now),
            MailAction::Delete => self.fx.puff(pos, theme::CORAL, &p, now),
            MailAction::Star => self.fx.puff(pos, theme::GOLD, &p, now),
            _ => {}
        }
        if action.destructive() {
            let mut sorted = items.clone();
            sorted.sort_by_key(|(i, _)| *i);
            for (_, m) in sorted.iter().rev() {
                if let Some(i) = self.messages.iter().position(|e| e.id == m.id) {
                    self.messages.remove(i);
                }
            }
            let verb = if action == MailAction::Archive {
                "Archived"
            } else {
                "Deleted"
            };
            let msg = if items.len() == 1 {
                format!("{verb} 1 message")
            } else {
                format!("{verb} {} messages", items.len())
            };
            let tok = self.token();
            self.toasts
                .push(msg, toasts::undo_ttl(), Some(("Undo".into(), tok)));
            self.pending.push(Pending {
                toast: tok,
                due: now + toasts::undo_ttl(),
                items: sorted,
                action,
            });
            if let Some(k) = &self.open_key {
                if items
                    .iter()
                    .any(|(_, m)| m.uid == k.2 && m.account_id == k.0)
                {
                    self.open_key = None;
                }
            }
        } else {
            for (_, m) in &items {
                self.core.send(Cmd::Act {
                    account: m.account_id.clone(),
                    mailbox: m.mailbox_name.clone(),
                    uid: m.uid,
                    action,
                });
                if let Some(e) = self.messages.iter_mut().find(|e| e.id == m.id) {
                    e.flags = match action {
                        MailAction::Read => add_flag(&e.flags, "Seen"),
                        MailAction::Unread => del_flag(&e.flags, "Seen"),
                        MailAction::Star => add_flag(&e.flags, "Flagged"),
                        MailAction::Unstar => del_flag(&e.flags, "Flagged"),
                        _ => e.flags.clone(),
                    };
                }
            }
        }
        self.picked.clear();
        if self.focus >= self.messages.len() {
            self.focus = self.messages.len().saturating_sub(1);
        }
    }

    pub(crate) fn undo(&mut self, tok: u64) {
        if let Some(i) = self.pending.iter().position(|p| p.toast == tok) {
            let p = self.pending.remove(i);
            for (idx, m) in p.items {
                let at = idx.min(self.messages.len());
                self.messages.insert(at, m);
            }
            self.toasts
                .push("Restored", timing::LIVELY_SPRING * 6, None);
        }
    }

    pub(crate) fn reply(&mut self, forward: bool) {
        let Some(key) = self.open_key.clone() else {
            return;
        };
        let Some(m) = self
            .messages
            .iter()
            .find(|m| m.uid == key.2 && m.account_id == key.0)
            .cloned()
        else {
            return;
        };
        let mut c = Compose::new();
        let subj = m.subject.clone().unwrap_or_default();
        if forward {
            c.subject = if subj.to_lowercase().starts_with("fwd:") {
                subj
            } else {
                format!("Fwd: {subj}")
            };
        } else {
            c.to = theme::sender_addr(m.sender.as_deref().unwrap_or(""));
            c.subject = if subj.to_lowercase().starts_with("re:") {
                subj
            } else {
                format!("Re: {subj}")
            };
        }
        if let BodyState::Ready(b) = &self.body {
            if forward {
                let fwd_subject = c.subject.clone();
                c.body = format!(
                    "\n\n---------- Forwarded message ----------\nFrom: {}\nDate: {}\nSubject: {}\n\n{}",
                    b.from, b.date, fwd_subject, b.text
                );
            } else {
                c.body = crate::core::mime::quote_reply(&b.from, &b.date, &b.text);
            }
        }
        self.compose = Some(c);
    }

    pub(crate) fn pump(&mut self, ctx: &egui::Context, now: Instant) {
        while let Ok(ev) = self.core.events.try_recv() {
            match ev {
                Ev::Ready { accounts } => {
                    self.accounts = accounts;
                    self.core_ready = true;
                    if let Some(a) = self.accounts.first().cloned() {
                        self.select_account(a.id);
                    } else if self.setup.is_none() {
                        self.setup = Some(SetupForm::new());
                    }
                }
                Ev::Accounts(a) => {
                    self.accounts = a;
                    let ids: HashSet<String> = self.accounts.iter().map(|x| x.id.clone()).collect();
                    self.sync.retain(|id, _| ids.contains(id));
                    if let Some(id) = &self.confirm_remove {
                        if !ids.contains(id) {
                            self.confirm_remove = None;
                        }
                    }
                    let selected_gone = self
                        .selected
                        .as_ref()
                        .map(|id| !ids.contains(id))
                        .unwrap_or(false);
                    if selected_gone {
                        if let Some(first) = self.accounts.first().cloned() {
                            self.select_account(first.id);
                        } else {
                            self.selected = None;
                            self.mailboxes.clear();
                            self.drafts_mode = false;
                            self.reset_list();
                            if self.setup.is_none() {
                                self.setup = Some(SetupForm::new());
                            }
                        }
                    }
                }
                Ev::Mailboxes { account, boxes } => {
                    if Some(&account) == self.selected.as_ref() {
                        if let Some(inbox) =
                            boxes.iter().find(|b| b.name.eq_ignore_ascii_case("INBOX"))
                        {
                            if self.mailbox != inbox.name
                                && self.mailbox.eq_ignore_ascii_case(&inbox.name)
                            {
                                self.mailbox = inbox.name.clone();
                                self.load_page(true);
                            }
                            if inbox.unread_count == 0
                                && self
                                    .mailboxes
                                    .iter()
                                    .any(|b| b.name == inbox.name && b.unread_count > 0)
                            {
                                self.warmth_target = 1.0;
                                let p = self.policy();
                                self.fx.flash(theme::GOLD, &p, now);
                                self.toasts.push(
                                    "Inbox zero — golden hour",
                                    timing::LIVELY_SPRING * 8,
                                    None,
                                );
                            }
                        }
                        self.mailboxes = boxes;
                    }
                }
                Ev::Page {
                    account,
                    mailbox,
                    rows,
                    reset,
                } => {
                    if Some(&account) == self.selected.as_ref() && mailbox == self.mailbox {
                        let n = rows.len();
                        if reset {
                            self.messages = rows;
                            self.focus = 0;
                            self.snippet_asked.clear();
                        } else {
                            let have: HashSet<i64> = self.messages.iter().map(|e| e.id).collect();
                            self.messages
                                .extend(rows.iter().filter(|r| !have.contains(&r.id)).cloned());
                        }
                        self.has_more = n >= 50;
                        self.cursor = self.messages.last().map(|e| e.id);
                        self.loading = false;
                    }
                }
                Ev::Body {
                    account,
                    mailbox,
                    uid,
                    body,
                } => {
                    if self.open_key.as_ref() == Some(&(account.clone(), mailbox.clone(), uid)) {
                        if let Ok(b) = &body {
                            let s: String = b.text.chars().take(180).collect();
                            if let Some(e) = self
                                .messages
                                .iter_mut()
                                .find(|m| m.uid == uid && m.account_id == account)
                            {
                                e.snippet = Some(s);
                            }
                        }
                        if let Ok(b) = &body {
                            if let Some(html) = &b.html {
                                self.doc = Some(std::sync::Arc::new(render::parse(html)));
                                self.layout_cache = None;
                                for (cid, hash) in &b.cid_map {
                                    if !self.images.contains_key(cid) {
                                        self.images.insert(
                                            cid.clone(),
                                            self.textures.get(hash).cloned().unwrap_or_else(|| {
                                                ctx.load_texture(
                                                    "empty",
                                                    egui::ColorImage::new(
                                                        [1, 1],
                                                        egui::Color32::TRANSPARENT,
                                                    ),
                                                    egui::TextureOptions::LINEAR,
                                                )
                                            }),
                                        );
                                        self.core.send(Cmd::AttImage(hash.clone()));
                                    }
                                }
                            } else {
                                self.doc = None;
                            }
                        }
                        self.body = match body {
                            Ok(b) => BodyState::Ready(b),
                            Err(e) => BodyState::Err(e),
                        };
                    }
                }
                Ev::Snippets {
                    account,
                    mailbox,
                    map,
                } => {
                    if Some(&account) == self.selected.as_ref() && mailbox == self.mailbox {
                        for (uid, s) in map {
                            if let Some(e) = self.messages.iter_mut().find(|m| m.uid == uid) {
                                e.snippet = Some(s);
                            }
                        }
                    }
                }
                Ev::Acted { .. } => {}
                Ev::NewMail {
                    account,
                    mailbox,
                    count,
                } => {
                    if Some(&account) == self.selected.as_ref() {
                        self.core.send(Cmd::Mailboxes(account.clone()));
                        if mailbox.eq_ignore_ascii_case(&self.mailbox) {
                            self.mailbox = mailbox.clone();
                            self.load_page(true);
                            if count > 0 {
                                self.toasts.push(
                                    format!("{count} new message(s)"),
                                    timing::LIVELY_SPRING * 8,
                                    None,
                                );
                                let p = self.policy();
                                self.fx.float(
                                    egui::pos2(300.0, 120.0),
                                    &format!("+{count}"),
                                    theme::MINT,
                                    &p,
                                    now,
                                );
                            }
                        }
                    }
                }
                Ev::SearchResults {
                    account,
                    mailbox,
                    query,
                    total,
                    rows,
                } => {
                    let current = self.search_pending.as_deref() == Some(query.as_str())
                        && Some(&account) == self.selected.as_ref()
                        && mailbox == self.mailbox;
                    if current {
                        let shown = rows.len();
                        self.messages = rows;
                        self.focus = 0;
                        self.scroll_focus = true;
                        self.picked.clear();
                        self.snippet_asked.clear();
                        self.row_rects.clear();
                        self.has_more = false;
                        self.cursor = None;
                        self.server_query = Some(query);
                        self.server_total = total;
                        self.search_pending = None;
                        self.searching = false;
                        self.loading = false;
                        let msg = if total > shown {
                            format!("Showing newest {shown} of {total} server matches")
                        } else if total == 1 {
                            format!("1 server match")
                        } else {
                            format!("{total} server matches")
                        };
                        self.toasts.push(msg, timing::LIVELY_SPRING * 6, None);
                    }
                }
                Ev::SyncStatus { account, connected } => {
                    self.sync.insert(account, connected);
                }
                Ev::Synced(n) => {
                    self.loading = false;
                    if n > 0 {
                        self.toasts.push(
                            format!("Synced {n} new"),
                            timing::LIVELY_SPRING * 6,
                            None,
                        );
                    }
                    self.load_page(true);
                }
                Ev::SendStarted(_) => {
                    if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::Outbox(a));
                    }
                }
                Ev::SendQueued(id) => {
                    let tok = self.token();
                    self.toasts.push(
                        "Sending in 10s…",
                        toasts::undo_ttl() * 2,
                        Some(("Undo".into(), tok)),
                    );
                    self.send_tokens.insert(tok, id);
                    if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::Outbox(a));
                    }
                }
                Ev::Sent(_) => {
                    self.toasts.push("Sent", timing::LIVELY_SPRING * 6, None);
                    let p = self.policy();
                    self.fx.puff(egui::pos2(600.0, 300.0), theme::MINT, &p, now);
                    if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::Mailboxes(a.clone()));
                        self.core.send(Cmd::Outbox(a));
                    }
                }
                Ev::SendFailed { err, final_fail } => {
                    if final_fail {
                        self.toasts
                            .push(format!("Send failed: {err}"), timing::UNDO_WINDOW, None);
                    }
                if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::Outbox(a));
                    }
                }
                Ev::DavData {
                    account,
                    calendars,
                    events,
                    books,
                    contacts,
                } => {
                    if self.selected.as_deref() == Some(&account) {
                        self.calendars = calendars;
                        self.events = events;
                        self.books = books;
                        self.contacts = contacts;
                        if !self
                            .events
                            .iter()
                            .any(|e| Some(e.id) == self.selected_event)
                        {
                            self.selected_event = None;
                        }
                        if !self
                            .contacts
                            .iter()
                            .any(|c| Some(c.id) == self.selected_contact)
                        {
                            self.selected_contact = None;
                        }
                    }
                }
                Ev::DavStatus {
                    account,
                    busy,
                    message,
                } => {
                    if self.selected.as_deref() == Some(&account) {
                        self.dav_busy = busy;
                        self.dav_status = message;
                        if !busy {
                            self.dav_write_pending = false;
                        }
                    }
                }
                Ev::DavDone { account, message } => {
                    if self.selected.as_deref() == Some(&account) {
                        self.dav_busy = false;
                        self.dav_write_pending = false;
                        self.dav_status = message.clone();
                        self.event_editor = None;
                        self.contact_editor = None;
                        self.confirm_delete_event = false;
                        self.confirm_delete_contact = false;
                        self.toasts
                            .push(message, timing::LIVELY_SPRING * 6, None);
                    }
                }
                Ev::Outbox(items) => self.outbox = items,
                Ev::Drafts(d) => self.drafts = d,
                Ev::DraftSaved(id) => {
                    if let Some(c) = &mut self.compose {
                        c.draft_id = Some(id);
                        c.saved_snapshot = c
                            .pending_save_snapshot
                            .take()
                            .or_else(|| Some(c.snapshot()));
                        c.confirm_discard = false;
                    }
                    if self.drafts_mode {
                        if let Some(a) = self.selected.clone() {
                            self.core.send(Cmd::Drafts(a));
                        }
                    }
                    self.toasts
                        .push("Draft saved", timing::LIVELY_SPRING * 5, None);
                }
                Ev::RecipientSuggestions { query, items } => {
                    if let Some(c) = &mut self.compose {
                        c.accept_suggestions(query, items);
                    }
                }
                Ev::Picked(a) => {
                    if let Some(c) = &mut self.compose {
                        c.atts.extend(a);
                    }
                }
                Ev::SavedAtt(ok) => {
                    self.toasts.push(
                        if ok {
                            "Attachment saved"
                        } else {
                            "Save cancelled"
                        },
                        timing::LIVELY_SPRING * 5,
                        None,
                    );
                }
                Ev::AvatarLoaded { domain, w, h, rgba } => {
                    let img =
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    let tex =
                        ctx.load_texture(format!("av-{domain}"), img, egui::TextureOptions::LINEAR);
                    self.avatars.insert(domain.clone(), tex);
                    self.avatar_failed.remove(&domain);
                    self.layout_cache = None;
                }
                Ev::ImageLoaded { url, w, h, rgba } => {
                    tracing::info!("texture ready {w}x{h} {url}");
                    let img =
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    let tex =
                        ctx.load_texture(format!("img-{url}"), img, egui::TextureOptions::LINEAR);
                    self.images.insert(url.clone(), tex);
                    self.image_info.insert(
                        url,
                        ImageInfo {
                            w: w as f32,
                            h: h as f32,
                        },
                    );
                    self.layout_cache = None;
                }
                Ev::AttImage { hash, w, h, rgba } => {
                    let img =
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    let tex =
                        ctx.load_texture(format!("att-{hash}"), img, egui::TextureOptions::LINEAR);
                    self.textures.insert(hash.clone(), tex.clone());
                    self.images.insert(format!("cid:{hash}"), tex);
                    self.image_info.insert(
                        format!("cid:{hash}"),
                        ImageInfo {
                            w: w as f32,
                            h: h as f32,
                        },
                    );
                    self.layout_cache = None;
                }
                Ev::Discovered {
                    email,
                    imap_host,
                    imap_port,
                    smtp_host,
                    smtp_port,
                } => {
                    if let Some(f) = &mut self.setup {
                        if f.email.trim().eq_ignore_ascii_case(&email) {
                            f.imap_host = imap_host;
                            f.imap_port = imap_port.to_string();
                            f.smtp_host = smtp_host;
                            f.smtp_port = smtp_port.to_string();
                            f.status = Some("Servers found. Check them, then Connect.".into());
                        }
                        f.busy = false;
                    }
                }
                Ev::AccountAdded(acc) => {
                    self.setup = None;
                    if !self.accounts.iter().any(|a| a.id == acc.id) {
                        self.accounts.push(acc.clone());
                    }
                    let id = acc.id.clone();
                    self.select_account(id.clone());
                    self.core.send(Cmd::SyncNow {
                        account: id,
                        mailbox: "INBOX".into(),
                    });
                    self.toasts.push(
                        format!("{} added, syncing", acc.email),
                        timing::UNDO_WINDOW,
                        None,
                    );
                }
                Ev::SetupError(e) => {
                    if let Some(f) = &mut self.setup {
                        f.busy = false;
                        f.status = Some(e);
                    } else {
                        self.toasts
                            .push(format!("Setup: {e}"), timing::UNDO_WINDOW, None);
                    }
                }
                Ev::UpdateChecked(result) => {
                    self.update_busy = false;
                    match result {
                        Ok(info) => {
                            self.update_status = if info.newer {
                                format!("Version {} is available", info.latest)
                            } else {
                                format!(
                                    "You are on the latest version ({})",
                                    crate::core::update::CURRENT_VERSION
                                )
                            };
                            self.update_info = Some(info);
                        }
                        Err(e) => {
                            self.update_status = e;
                            self.update_info = None;
                        }
                    }
                }
                Ev::Fatal(e) => self.fatal = Some(e),
                Ev::Error(e) => {
                    self.loading = false;
                    self.searching = false;
                    self.search_pending = None;
                    self.toasts
                        .push(format!("Error: {e}"), timing::UNDO_WINDOW, None);
                }
                Ev::AvatarFailed(d) => {
                    self.avatar_failed.insert(d.clone());
                    if self.cfg.avatar_services && self.avatar_svc_asked.insert(d.clone()) {
                        self.core.send(Cmd::AvatarService(d));
                    }
                }
                Ev::ImageFailed { url, reason } => {
                    // Transient CDN failures are common; retry once silently so a
                    // single flaky asset never leaves a permanent hole in the mail.
                    if self.img_retried.insert(url.clone()) {
                        self.core.send(Cmd::LoadImages(vec![url.clone()]));
                        continue;
                    }
                    self.img_failed += 1;
                    tracing::warn!("image failed {url} — {reason}");
                    self.toasts
                        .push(format!("Image failed: {reason}"), timing::UNDO_WINDOW, None);
                }
                Ev::Info(m) => {
                    self.toasts.push(m, timing::LIVELY_SPRING * 6, None);
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.governor.begin_frame();
        let ft_target = if self.read_mode { 1.0 } else { 0.0 };
        if (self.focus_t - ft_target).abs() > 0.002 {
            self.focus_t += (ft_target - self.focus_t) * (dt * 11.0).min(1.0);
            self.governor.in_(std::time::Duration::from_millis(16));
        } else {
            self.focus_t = ft_target;
        }
        self.pump(ctx, now);

        if let Some(fatal) = self.fatal.clone() {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(120.0);
                    ui.label(
                        egui::RichText::new("SYSTEM FAULT")
                            .size(26.0)
                            .strong()
                            .color(theme::CORAL),
                    );
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(fatal).size(13.0).color(theme::PAPER));
                    ui.add_space(20.0);
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
            self.governor
                .finish(ctx, self.run_mode, self.policy(), false, true);
            return;
        }

        if self.read_mode && self.open_key.is_none() {
            if let Some(m) = self.messages.get(self.focus).cloned() {
                self.open_message(&m);
            }
        }

        let (events, pointer_down, focused) = ctx.input(|i| {
            (
                !i.events.is_empty(),
                i.pointer.any_down(),
                i.viewport().focused.unwrap_or(true),
            )
        });
        let typing = ctx.memory(|m| m.focused().is_some());
        if events || pointer_down {
            self.last_input = now;
        }
        let interacting = pointer_down || typing || events;
        let input_idle = now.duration_since(self.last_input);

        while let Ok(p) = self.power_rx.try_recv() {
            self.power = p;
            if self.plan == PowerPlan::Auto {
                self.request_mode(power::resolve(self.plan, p));
            }
        }

        let (cycle, debug, reduced, search_key, settings_key) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::J),
                i.key_pressed(egui::Key::F3),
                cmd && i.modifiers.shift && i.key_pressed(egui::Key::J),
                cmd && i.key_pressed(egui::Key::K),
                cmd && i.key_pressed(egui::Key::Comma),
            )
        });
        if cycle {
            self.cycle_plan();
        }
        if debug {
            self.governor.show_debug = !self.governor.show_debug;
            self.save_cfg();
        }
        if reduced {
            self.cfg.reduced_motion = !self.cfg.reduced_motion;
            if self.cfg.reduced_motion {
                self.fx.settle(now);
            }
            self.save_cfg();
        }
        if search_key {
            self.focus_search = true;
        }
        if settings_key && self.setup.is_none() {
            self.settings_open = !self.settings_open;
            if !self.settings_open {
                self.confirm_remove = None;
            }
        }

        if !typing && self.setup.is_none() && !self.settings_open && self.dav_mode == DavMode::Mail {
            let (down, up, open, esc, arch, del, star, unread, comp, rep, fwd, foc, back) = ctx
                .input(|i| {
                    (
                        i.key_pressed(egui::Key::J) || i.key_pressed(egui::Key::ArrowDown),
                        i.key_pressed(egui::Key::K) || i.key_pressed(egui::Key::ArrowUp),
                        i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::O),
                        i.key_pressed(egui::Key::Escape),
                        i.key_pressed(egui::Key::E),
                        i.key_pressed(egui::Key::X),
                        i.key_pressed(egui::Key::S),
                        i.key_pressed(egui::Key::U),
                        !i.modifiers.command && i.key_pressed(egui::Key::C),
                        i.key_pressed(egui::Key::R),
                        i.modifiers.shift && i.key_pressed(egui::Key::F),
                        !i.modifiers.shift && i.key_pressed(egui::Key::F),
                        i.key_pressed(egui::Key::Backspace),
                    )
                });
            let rows = self.rows();
            if !rows.is_empty() {
                let cur = rows.iter().position(|&i| i == self.focus).unwrap_or(0);
                if down {
                    self.focus = rows[(cur + 1).min(rows.len() - 1)];
                    self.scroll_focus = true;
                    if self.read_mode {
                        if let Some(m) = self.messages.get(self.focus).cloned() {
                            if self.open_key.as_ref().map(|k| k.2 != m.uid).unwrap_or(true) {
                                self.open_message(&m);
                            }
                        }
                    }
                    if self.focus + 6 >= self.messages.len() && self.has_more && !self.loading {
                        self.load_page(false);
                    }
                }
                if up {
                    self.focus = rows[cur.saturating_sub(1)];
                    self.scroll_focus = true;
                    if self.read_mode {
                        if let Some(m) = self.messages.get(self.focus).cloned() {
                            if self.open_key.as_ref().map(|k| k.2 != m.uid).unwrap_or(true) {
                                self.open_message(&m);
                            }
                        }
                    }
                }
                if open {
                    if let Some(m) = self.messages.get(self.focus).cloned() {
                        self.open_message(&m);
                    }
                }
                let target: Vec<i64> = if self.picked.is_empty() {
                    self.messages
                        .get(self.focus)
                        .map(|m| vec![m.id])
                        .unwrap_or_default()
                } else {
                    self.picked.iter().copied().collect()
                };
                let at = self
                    .messages
                    .get(self.focus)
                    .and_then(|m| self.row_rects.get(&m.id).copied())
                    .map(|r| r.center());
                if arch {
                    self.triage(target.clone(), MailAction::Archive, now, at);
                }
                if del {
                    self.triage(target.clone(), MailAction::Delete, now, at);
                }
                if star {
                    let a = self
                        .messages
                        .get(self.focus)
                        .map(|m| {
                            if is_starred(&m.flags) {
                                MailAction::Unstar
                            } else {
                                MailAction::Star
                            }
                        })
                        .unwrap_or(MailAction::Star);
                    self.triage(target.clone(), a, now, at);
                }
                if unread {
                    self.triage(target, MailAction::Unread, now, at);
                }
            }
            if foc {
                self.read_mode = !self.read_mode;
                if self.read_mode && self.open_key.is_none() {
                    if let Some(m) = self.messages.get(self.focus).cloned() {
                        self.open_message(&m);
                    }
                }
            }
            if back && self.read_mode {
                self.read_mode = false;
            }
            if esc {
                if self.html_sel.take().is_some() {
                    // Esc clears the text selection first.
                } else if self.read_mode {
                    self.read_mode = false;
                } else if self.confirm_url.is_some() {
                    self.confirm_url = None;
                } else if self.settings_open {
                    // Settings owns Esc so it can cancel remove or close.
                } else if self.setup.is_some() {
                    // Setup owns Esc so it can cancel without touching mail.
                } else if self.compose.is_some() {
                    // Compose owns Esc so dirty letters can confirm discard.
                } else {
                    self.open_key = None;
                }
            }
            if comp {
                self.compose = Some(Compose::new());
            }
            if rep {
                self.reply(false);
            }
            if fwd {
                self.reply(true);
            }
        }

        if let Some(want) = self.pending_mode {
            if input_idle >= timing::AUTO_SWITCH_IDLE_GATE {
                self.apply_mode(want, now);
            } else {
                self.governor
                    .at(self.last_input + timing::AUTO_SWITCH_IDLE_GATE);
            }
        }

        let policy = self.policy();
        self.fx.tick(dt, now);
        self.toasts.tick(now);
        if policy.springs == Springs::Live {
            self.chip.step(dt);
        } else {
            self.chip.snap(1.0);
        }
        self.warmth += (self.warmth_target - self.warmth) * (dt * 3.0).min(1.0);
        if let Some(t) = &self.theater {
            if t.done(now) {
                self.theater = None;
            } else {
                self.governor.at(t.ends_at());
            }
        }
        if let Some(end) = self.flourish_ends {
            if now >= end {
                self.flourish_ends = None;
            } else {
                self.governor.at(end);
            }
        }

        let due: Vec<u64> = self
            .pending
            .iter()
            .filter(|p| now >= p.due)
            .map(|p| p.toast)
            .collect();
        for tok in due {
            if let Some(i) = self.pending.iter().position(|p| p.toast == tok) {
                let p = self.pending.remove(i);
                for (_, m) in p.items {
                    self.core.send(Cmd::Act {
                        account: m.account_id,
                        mailbox: m.mailbox_name,
                        uid: m.uid,
                        action: p.action,
                    });
                }
            }
        }
        for p in &self.pending {
            self.governor.at(p.due);
        }

        let screen = ctx.screen_rect();
        let mut warmth = self.warmth;
        if let Some(t) = &self.theater {
            let pr = t.progress(now).clamp(0.0, 1.0);
            if t.kind == TheaterKind::Sleep {
                warmth *= 1.0 - pr * 0.3;
            }
        }
        crate::scene::paint_background(
            ctx,
            screen,
            ctx.input(|i| i.time) as f32,
            warmth,
            self.run_mode,
        );

        self.draw_status_bar(ctx);
        self.draw_sidebar(ctx);
        if self.dav_mode == DavMode::Mail {
            self.draw_list(ctx, now);
            self.draw_reader(ctx, now);
        } else {
            self.draw_dav(ctx);
        }
        self.draw_compose(ctx);
        self.draw_setup(ctx, screen);
        self.draw_settings(ctx, screen);
        self.draw_overlays(ctx, policy, now, screen);

        self.governor.maybe(self.fx.next_deadline());
        self.governor.maybe(self.toasts.next_deadline());
        if (self.warmth_target - self.warmth).abs() > 0.005 {
            self.governor.in_(timing::AMBIENT_LIVELY);
        }
        if policy.springs == Springs::Live && !self.chip.settled() {
            self.governor.in_(timing::INTERACTING);
        }
        self.governor
            .finish(ctx, self.run_mode, policy, interacting, focused);
    }
}
