//! Data-plane contract. MailCore emits Ev (data) and Juice (feel). No game layer.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use storage::models::{Account, Mailbox, Message};
use crate::core::update::UpdateInfo;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MailId {
    pub account: String,
    pub mailbox: String,
    pub uid: i32,
}

pub enum Juice {
    MailArrived(Vec<MailId>),
    Archived { from: egui::Rect },
    Sent,
    InboxZero,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AttView {
    pub name: String,
    pub mime: String,
    pub size: usize,
    pub hash: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct BodyView {
    #[serde(default)]
    pub v: u32,
    pub subject: String,
    pub from: String,
    pub date: String,
    pub text: String,
    #[serde(default)]
    pub html: Option<String>,
    pub links: Vec<String>,
    pub atts: Vec<AttView>,
    pub remote_images: usize,
    #[serde(default)]
    pub cid_map: std::collections::HashMap<String, String>,
    /// True when the message genuinely has no HTML part. Lets us accept
    /// text-only caches while rejecting pre-renderer caches missing `html`.
    #[serde(default)]
    pub html_absent: bool,
}

#[derive(Clone)]
pub struct OutAttach {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone)]
pub struct DraftView {
    pub id: i64,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub atts: Vec<OutAttach>,
    pub subject: String,
    pub body: String,
    pub created: i64,
}

#[derive(Clone)]
pub struct OutboxView {
    pub id: i64,
    pub to: String,
    pub subject: String,
    pub status: String,
    pub retry_count: i32,
    pub last_error: Option<String>,
    pub created: i64,
    pub scheduled_for: Option<i64>,
}

impl OutboxView {
    pub fn status_label(&self, now: i64) -> String {
        match self.status.as_str() {
            "sending" => "Sending".to_string(),
            "failed" if self.retry_count >= 5 => "Failed permanently".to_string(),
            "failed" => match self.scheduled_for {
                Some(t) if t > now => {
                    format!(
                        "Failed · retry {}/5 · next in {}s",
                        self.retry_count,
                        t - now
                    )
                }
                _ => format!("Failed · retry {}/5", self.retry_count),
            },
            "pending" => match self.scheduled_for {
                Some(t) if t > now => format!("Queued · sends in {}s", t - now),
                _ => "Queued".to_string(),
            },
            other => other.to_string(),
        }
    }
}

#[derive(Clone)]
pub struct RecipientSuggestion {
    pub name: String,
    pub email: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MailAction {
    Read,
    Unread,
    Star,
    Unstar,
    Archive,
    Delete,
}

impl MailAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Unread => "unread",
            Self::Star => "star",
            Self::Unstar => "unstar",
            Self::Archive => "archive",
            Self::Delete => "delete",
        }
    }
    pub fn destructive(self) -> bool {
        matches!(self, Self::Archive | Self::Delete)
    }
}

#[derive(Clone)]
pub struct CalendarView {
    pub id: i64,
    pub name: String,
    pub url: String,
}

#[derive(Clone)]
pub struct EventView {
    pub id: i64,
    pub calendar_id: i64,
    pub calendar_name: String,
    pub uid: String,
    pub etag: String,
    pub url: String,
    pub summary: String,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub all_day: bool,
    pub location: String,
    pub description: String,
    pub recurring: bool,
    pub raw: String,
}

#[derive(Clone)]
pub struct ContactBookView {
    pub id: i64,
    pub name: String,
    pub url: String,
}

#[derive(Clone)]
pub struct ContactView {
    pub id: i64,
    pub book_id: i64,
    pub book_name: String,
    pub uid: String,
    pub etag: String,
    pub url: String,
    pub name: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub org: String,
    pub note: String,
    pub raw: String,
}

pub enum Cmd {
    RefreshAccounts,
    Mailboxes(String),
    Page {
        account: String,
        mailbox: String,
        before: Option<i64>,
        limit: i64,
        reset: bool,
    },
    Search {
        account: String,
        mailbox: String,
        query: String,
        limit: usize,
    },
    Open {
        account: String,
        mailbox: String,
        uid: i32,
    },
    Refetch {
        account: String,
        mailbox: String,
        uid: i32,
    },
    Act {
        account: String,
        mailbox: String,
        uid: i32,
        action: MailAction,
    },
    Snippets {
        account: String,
        mailbox: String,
        uids: Vec<i32>,
    },
    Backfill {
        account: String,
        mailbox: String,
        before_uid: i32,
        limit: u32,
    },
    SyncNow {
        account: String,
        mailbox: String,
    },
    Send {
        account: String,
        to: Vec<String>,
        cc: Vec<String>,
        bcc: Vec<String>,
        subject: String,
        body: String,
        atts: Vec<OutAttach>,
        draft_id: Option<i64>,
    },
    CancelSend(i64),
    SaveDraft {
        account: String,
        to: String,
        cc: String,
        bcc: String,
        subject: String,
        body: String,
        atts: Vec<OutAttach>,
        id: Option<i64>,
    },
    Drafts(String),
    DeleteDraft(i64),
    Outbox(String),
    RetryOutbox {
        account: String,
        id: i64,
    },
    CancelOutbox {
        account: String,
        id: i64,
    },
    RecipientSuggestions {
        account: String,
        query: String,
    },
    PickFiles,
    SaveAtt {
        hash: String,
        name: String,
    },
    AttImage(String),
    Avatar(String),
    AvatarService(String),
    LoadImages(Vec<String>),
    Discover {
        email: String,
    },
    AddAccount {
        email: String,
        password: String,
        imap_host: String,
        imap_port: u16,
        smtp_host: String,
        smtp_port: u16,
    },
    RemoveAccount(String),
    SetSyncWindow {
        account: String,
        window: String,
    },
    DavData(String),
    DavSync(String),
    SaveEvent {
        account: String,
        calendar_id: i64,
        calendar_url: String,
        uid: Option<String>,
        etag: Option<String>,
        url: Option<String>,
        raw: Option<String>,
        summary: String,
        start: i64,
        end: i64,
        all_day: bool,
        location: String,
        description: String,
    },
    DeleteEvent {
        account: String,
        calendar_id: i64,
        url: String,
        etag: String,
    },
    SaveContact {
        account: String,
        book_id: i64,
        book_url: String,
        uid: Option<String>,
        etag: Option<String>,
        url: Option<String>,
        raw: Option<String>,
        name: String,
        emails: Vec<String>,
        phones: Vec<String>,
        org: String,
        note: String,
    },
    DeleteContact {
        account: String,
        book_id: i64,
        url: String,
        etag: String,
    },    CheckUpdate,

}

pub enum Ev {
    Ready {
        accounts: Vec<Account>,
    },
    Accounts(Vec<Account>),
    Mailboxes {
        account: String,
        boxes: Vec<Mailbox>,
    },
    Page {
        account: String,
        mailbox: String,
        rows: Vec<Message>,
        reset: bool,
    },
    Body {
        account: String,
        mailbox: String,
        uid: i32,
        body: Result<BodyView, String>,
    },
    Snippets {
        account: String,
        mailbox: String,
        map: HashMap<i32, String>,
    },
    Acted {
        account: String,
        mailbox: String,
        uid: i32,
        action: MailAction,
    },
    NewMail {
        account: String,
        mailbox: String,
        count: usize,
    },
    SyncStatus {
        account: String,
        connected: bool,
    },
    SearchResults {
        account: String,
        mailbox: String,
        query: String,
        total: usize,
        rows: Vec<Message>,
    },
    Synced(u32),
    SendStarted(i64),
    SendQueued(i64),
    Sent(i64),
    SendFailed {
        err: String,
        final_fail: bool,
    },
    Drafts(Vec<DraftView>),
    DraftSaved(i64),
    Outbox(Vec<OutboxView>),
    RecipientSuggestions {
        query: String,
        items: Vec<RecipientSuggestion>,
    },
    Picked(Vec<OutAttach>),
    SavedAtt(bool),
    AttImage {
        hash: String,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    ImageLoaded {
        url: String,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    ImageFailed {
        url: String,
        reason: String,
    },
    AvatarLoaded {
        domain: String,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    AvatarFailed(String),
    Discovered {
        email: String,
        imap_host: String,
        imap_port: u16,
        smtp_host: String,
        smtp_port: u16,
    },
    AccountAdded(Account),
    SetupError(String),
    Fatal(String),
    Error(String),
    Info(String),
    DavData {
        account: String,
        calendars: Vec<CalendarView>,
        events: Vec<EventView>,
        books: Vec<ContactBookView>,
        contacts: Vec<ContactView>,
    },
    DavStatus {
        account: String,
        busy: bool,
        message: String,
    },
    DavDone {
        account: String,
        message: String,
    },    UpdateChecked(Result<UpdateInfo, String>),

}
