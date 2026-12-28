//! Littmaily — cozy post-office mail. Battery governor + sacred read/write path.
use crate::config::{self, Config};
use crate::core::{
    self, Core,
    events::{BodyView, Cmd, DraftView, Ev, MailAction, OutAttach},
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
use crate::ui::toasts::{self, Toasts};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use storage::models::{Account, Mailbox, Message};

pub enum BodyState {
    Loading,
    Ready(BodyView),
    Err(String),
}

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
    fn new() -> Self {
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

struct Pending {
    toast: u64,
    due: Instant,
    items: Vec<(usize, Message)>,
    action: MailAction,
}

pub struct App {
    pub plan: PowerPlan,
    pub power: PowerState,
    power_rx: std::sync::mpsc::Receiver<PowerState>,
    pub run_mode: RunMode,
    pending_mode: Option<RunMode>,
    theater: Option<Theater>,
    pub governor: RepaintGovernor,
    pub fx: Fx,
    pub toasts: Toasts,
    cfg: Config,
    chip: Spring,
    warmth: f32,
    warmth_target: f32,
    last_input: Instant,
    flourish_ends: Option<Instant>,
    next_token: u64,
    open_seq: u64,
    send_tokens: HashMap<u64, i64>,
    core: Core,
    accounts: Vec<Account>,
    selected: Option<String>,
    mailboxes: Vec<Mailbox>,
    mailbox: String,
    messages: Vec<Message>,
    cursor: Option<i64>,
    has_more: bool,
    loading: bool,
    focus: usize,
    scroll_focus: bool,
    open_key: Option<(String, String, i32)>,
    body: BodyState,
    search: String,
    focus_search: bool,
    unread_only: bool,
    oldest_first: bool,
    picked: HashSet<i64>,
    row_rects: HashMap<i64, egui::Rect>,
    snippet_asked: HashSet<i32>,
    pending: Vec<Pending>,
    drafts: Vec<DraftView>,
    drafts_mode: bool,
    compose: Option<Compose>,
    textures: HashMap<String, egui::TextureHandle>,
    images: HashMap<String, egui::TextureHandle>,
    image_info: HashMap<String, ImageInfo>,
    avatars: HashMap<String, egui::TextureHandle>,
    identicons: std::cell::RefCell<HashMap<String, egui::TextureHandle>>,
    doc: Option<std::sync::Arc<render::Doc>>,
    layout_cache: Option<(f32, f32, std::sync::Arc<rl::Out>)>,
    zoom: f32,
    html_mode: bool,
    read_mode: bool,
    focus_t: f32,
    read_offset: f32,
    read_content: f32,
    read_view: f32,
    img_requested: bool,
    img_failed: usize,
    img_retried: HashSet<String>,
    avatar_failed: HashSet<String>,
    avatar_asked: HashSet<String>,
    avatar_svc_asked: HashSet<String>,
    preview: HashSet<String>,
    sync: HashMap<String, bool>,
    confirm_url: Option<String>,
    core_ready: bool,
    fatal: Option<String>,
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
            unread_only: false,
            oldest_first: false,
            picked: HashSet::new(),
            row_rects: HashMap::new(),
            snippet_asked: HashSet::new(),
            pending: vec![],
            drafts: vec![],
            drafts_mode: false,
            compose: None,
            textures: HashMap::new(),
            images: HashMap::new(),
            image_info: HashMap::new(),
            avatars: HashMap::new(),
            identicons: std::cell::RefCell::new(HashMap::new()),
            doc: None,
            layout_cache: None,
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
            core_ready: false,
            fatal: None,
        }
    }

    pub fn policy(&self) -> FxPolicy {
        FxPolicy::for_mode(self.run_mode, self.cfg.reduced_motion)
    }
    fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    fn save_cfg(&mut self) {
        self.cfg.power_plan = self.plan;
        self.cfg.show_debug = self.governor.show_debug;
        config::save(&self.cfg);
    }

    fn request_mode(&mut self, want: RunMode) {
        if want != self.run_mode {
            self.pending_mode = Some(want);
        }
    }

    fn apply_mode(&mut self, want: RunMode, now: Instant) {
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

    fn cycle_plan(&mut self) {
        self.plan = match self.plan {
            PowerPlan::Calm => PowerPlan::Lively,
            PowerPlan::Lively => PowerPlan::Auto,
            PowerPlan::Auto => PowerPlan::Calm,
        };
        self.request_mode(power::resolve(self.plan, self.power));
        self.save_cfg();
    }

    fn reset_list(&mut self) {
        self.messages.clear();
        self.cursor = None;
        self.has_more = true;
        self.focus = 0;
        self.open_key = None;
        self.body = BodyState::Loading;
        self.picked.clear();
        self.snippet_asked.clear();
        self.row_rects.clear();
    }

    fn select_account(&mut self, id: String) {
        self.selected = Some(id.clone());
        self.mailbox = "INBOX".into();
        self.drafts_mode = false;
        self.reset_list();
        self.core.send(Cmd::Mailboxes(id.clone()));
        self.load_page(true);
    }

    fn select_mailbox(&mut self, name: String) {
        self.mailbox = name;
        self.drafts_mode = false;
        self.reset_list();
        self.load_page(true);
    }

    fn open_drafts(&mut self) {
        self.drafts_mode = true;
        self.open_key = None;
        self.picked.clear();
        if let Some(a) = self.selected.clone() {
            self.core.send(Cmd::Drafts(a));
        }
    }

    fn load_page(&mut self, reset: bool) {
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

    fn sync_now(&mut self) {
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

    fn backfill(&mut self) {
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

    fn open_message(&mut self, m: &Message) {
        let key = (m.account_id.clone(), m.mailbox_name.clone(), m.uid);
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

    fn triage(&mut self, ids: Vec<i64>, action: MailAction, now: Instant, at: Option<egui::Pos2>) {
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

    fn undo(&mut self, tok: u64) {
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

    fn reply(&mut self, forward: bool) {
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
            c.body = crate::core::mime::quote_reply(&b.from, &b.date, &b.text);
        }
        self.compose = Some(c);
    }

    fn rows(&self) -> Vec<usize> {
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

    fn pump(&mut self, ctx: &egui::Context, now: Instant) {
        while let Ok(ev) = self.core.events.try_recv() {
            match ev {
                Ev::Ready { accounts } => {
                    self.accounts = accounts;
                    self.core_ready = true;
                    if let Some(a) = self.accounts.first().cloned() {
                        self.select_account(a.id);
                    }
                }
                Ev::Accounts(a) => self.accounts = a,
                Ev::Mailboxes { account, boxes } => {
                    if Some(&account) == self.selected.as_ref() {
                        if let Some(inbox) =
                            boxes.iter().find(|b| b.name.eq_ignore_ascii_case("INBOX"))
                        {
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
                        if mailbox == self.mailbox {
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
                Ev::SendQueued(id) => {
                    let tok = self.token();
                    self.toasts.push(
                        "Sending in 10s…",
                        toasts::undo_ttl() * 2,
                        Some(("Undo".into(), tok)),
                    );
                    self.send_tokens.insert(tok, id);
                }
                Ev::Sent(_) => {
                    self.toasts.push("Sent", timing::LIVELY_SPRING * 6, None);
                    let p = self.policy();
                    self.fx.puff(egui::pos2(600.0, 300.0), theme::MINT, &p, now);
                    if let Some(a) = self.selected.clone() {
                        self.core.send(Cmd::Mailboxes(a));
                    }
                }
                Ev::SendFailed { err, final_fail } => {
                    if final_fail {
                        self.toasts
                            .push(format!("Send failed: {err}"), timing::UNDO_WINDOW, None);
                    }
                }
                Ev::Drafts(d) => self.drafts = d,
                Ev::DraftSaved(id) => {
                    if let Some(c) = &mut self.compose {
                        c.draft_id = Some(id);
                    }
                    self.toasts
                        .push("Draft saved", timing::LIVELY_SPRING * 5, None);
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
                Ev::Fatal(e) => self.fatal = Some(e),
                Ev::Error(e) => {
                    self.loading = false;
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

    // ---------- message row (painter-drawn, fixed height, ellipsized) ----------
    fn draw_row(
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
}

fn is_unread(flags: &str) -> bool {
    !serde_json::from_str::<Vec<String>>(flags)
        .map(|f| f.iter().any(|x| x == "Seen"))
        .unwrap_or(flags.contains("Seen"))
}
fn is_starred(flags: &str) -> bool {
    serde_json::from_str::<Vec<String>>(flags)
        .map(|f| f.iter().any(|x| x == "Flagged"))
        .unwrap_or(flags.contains("Flagged"))
}
fn add_flag(flags: &str, f: &str) -> String {
    let mut v: Vec<String> = serde_json::from_str(flags).unwrap_or_default();
    if !v.iter().any(|x| x == f) {
        v.push(f.into());
    }
    serde_json::to_string(&v).unwrap_or_default()
}
fn del_flag(flags: &str, f: &str) -> String {
    let mut v: Vec<String> = serde_json::from_str(flags).unwrap_or_default();
    v.retain(|x| x != f);
    serde_json::to_string(&v).unwrap_or_default()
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

        let (cycle, debug, reduced, search_key) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::J),
                i.key_pressed(egui::Key::F3),
                cmd && i.modifiers.shift && i.key_pressed(egui::Key::J),
                cmd && i.key_pressed(egui::Key::K),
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

        if !typing {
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
                        i.key_pressed(egui::Key::C),
                        i.key_pressed(egui::Key::R),
                        i.key_pressed(egui::Key::F),
                        i.key_pressed(egui::Key::F),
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
                if self.read_mode {
                    self.read_mode = false;
                } else if self.confirm_url.is_some() {
                    self.confirm_url = None;
                } else if self.compose.is_some() {
                    self.compose = None;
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

        // ---------- status bar ----------
        egui::TopBottomPanel::top("status")
            .frame(egui::Frame::new().fill(theme::GLASS).inner_margin(egui::Margin::same(10)))
            .show(ctx, |ui| {
                if self.read_mode {
                    ui.horizontal(|ui| {
                        if ui.button("< Back").on_hover_text("Esc / Backspace").clicked() { self.read_mode = false; }
                        ui.separator();
                        let total = self.messages.len();
                        let pos = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)).map(|i| i + 1).unwrap_or(0);
                        ui.label(egui::RichText::new(format!("{pos} / {total}")).size(12.0).color(theme::MUTED));
                        if ui.button("<").on_hover_text("Previous (k)").clicked() {
                            if let Some(i) = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)) {
                                if i > 0 { let m = self.messages[i - 1].clone(); self.focus = i - 1; self.open_message(&m); }
                            }
                        }
                        if ui.button(">").on_hover_text("Next (j)").clicked() {
                            if let Some(i) = self.messages.iter().position(|m| Some(m.uid) == self.open_key.as_ref().map(|k| k.2)) {
                                if i + 1 < self.messages.len() { let m = self.messages[i + 1].clone(); self.focus = i + 1; self.open_message(&m); }
                            }
                        }
                        ui.separator();
                        if let Some(k) = &self.open_key {
                            if let Some(m) = self.messages.iter().find(|m| m.uid == k.2 && m.account_id == k.0) {
                                ui.label(egui::RichText::new(m.subject.as_deref().unwrap_or("(no subject)")).size(14.0).strong().color(theme::PAPER));
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Exit").clicked() { self.read_mode = false; }
                            ui.label(egui::RichText::new("j / k move · Esc back").size(11.0).color(theme::DIM));
                        });
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Littmaily").size(19.0).strong().color(theme::PAPER));
                    let chip = match self.run_mode { RunMode::Calm => "calm", RunMode::Lively => "lively" };
                    let chip_col = if self.run_mode == RunMode::Calm { theme::MINT } else { theme::GOLD };
                    if ui.add(egui::Button::new(egui::RichText::new(chip).size(12.0).color(chip_col))
                        .fill(theme::SURFACE).corner_radius(10.0))
                        .on_hover_text("Ctrl+J cycles Calm / Lively / Auto").clicked() { self.cycle_plan(); }
                    let live = self.selected.as_ref().and_then(|a| self.sync.get(a)).copied().unwrap_or(false);
                    let (orb, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(orb.center(), 4.0, if live { theme::MINT } else { theme::DIM });
                    let unread: i64 = self.mailboxes.iter().map(|b| b.unread_count).sum();
                    ui.label(egui::RichText::new(format!("{unread} unread")).size(12.0).color(theme::MUTED));
                    let icons = self.cfg.sender_icons;
                    if ui.add(egui::Button::new(egui::RichText::new(if icons { "Icons" } else { "Initials" }).size(11.5)
                        .color(if icons { theme::MINT } else { theme::MUTED }))
                        .fill(theme::SURFACE).corner_radius(10.0))
                        .on_hover_text("Sender icons are fetched from the sender's own domain and cached encrypted")
                        .clicked()
                    {
                        self.cfg.sender_icons = !icons;
                        self.avatar_asked.clear();
                        self.avatar_svc_asked.clear();
                        self.avatar_failed.clear();
                        self.save_cfg();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Filter  ·  Ctrl+K").desired_width(230.0));
                        if self.focus_search { r.request_focus(); self.focus_search = false; }
                        if ui.button("Compose").on_hover_text("c").clicked() { self.compose = Some(Compose::new()); }
                    });
                });
            });

        // ---------- sidebar ----------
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

        // ---------- list ----------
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

        // ---------- reader ----------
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

        // ---------- compose ----------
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

        // ---------- link confirm ----------
        if let Some(url) = self.confirm_url.clone() {
            let mut go = false;
            let mut no = false;
            egui::Window::new("Open external link?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .frame(
                    egui::Frame::new()
                        .fill(theme::GLASS)
                        .corner_radius(12.0)
                        .inner_margin(egui::Margin::same(14)),
                )
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(egui::RichText::new(&url).size(12.5).color(theme::PAPER));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Open").clicked() {
                            go = true;
                        }
                        if ui.button("Cancel").clicked() {
                            no = true;
                        }
                    });
                });
            if go {
                let _ = open::that(&url);
                self.confirm_url = None;
            }
            if no {
                self.confirm_url = None;
            }
        }

        // ---------- overlays ----------
        if let Some((_, tok)) = self.toasts.draw(ctx, &policy, now) {
            if let Some(id) = self.send_tokens.remove(&tok) {
                self.core.send(Cmd::CancelSend(id));
            } else {
                self.undo(tok);
            }
        }
        let fg = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("fx"),
        ));
        self.fx.draw(&fg, now, screen);
        if self.governor.show_debug {
            let line = self.governor.debug_line(self.run_mode, self.fx.len());
            egui::Area::new(egui::Id::new("perf"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::NIGHT)
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(line)
                                    .size(11.0)
                                    .color(theme::MUTED)
                                    .monospace(),
                            );
                        });
                });
        }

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
