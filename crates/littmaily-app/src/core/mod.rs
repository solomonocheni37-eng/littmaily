//! MailCore: owns the tokio runtime, SQLCipher pool, blob store, keychain.
//! Talks to the egui thread via channels only; never blocks the UI.

pub mod avatars;
pub mod dav_parse;
pub mod events;
pub mod imap_ops;
pub mod mime;
pub mod pool;
pub mod remote;
pub mod session;
pub mod update;
pub mod workers;

use events::{AttView, BodyView, Cmd, DraftView, Ev, MailAction, OutboxView};
use futures::StreamExt;
use pool::{BODY_TIMEOUT, NET_TIMEOUT, SYNC_BATCH, lanes, lease};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use storage::blob::BlobStore;
use storage::repository::{
    AccountRepository, ContactRepository, MailboxRepository, MessageRepository, OutboxRepository,
    PendingActionRepository,
};
use tokio::sync::mpsc;

/// Bump when BodyView's shape or the reader's rendering contract changes.
/// v1 caches carried no HTML and uncapped URLs; they must be refetched.
pub const BODY_CACHE_VERSION: u32 = 3;

/// Bodies currently being fetched, keyed by (account, mailbox, uid).
/// Every Cmd runs in its own task, so a second Open for the same message
/// would otherwise queue on the interactive lane and refetch a body the
/// first task is already downloading and has not cached yet.
static OPEN_INFLIGHT: std::sync::OnceLock<
    Mutex<std::collections::HashSet<(String, String, i32)>>,
> = std::sync::OnceLock::new();

struct OpenClaim((String, String, i32));

impl Drop for OpenClaim {
    fn drop(&mut self) {
        if let Some(set) = OPEN_INFLIGHT.get() {
            set.lock().unwrap().remove(&self.0);
        }
    }
}

fn claim_open(account: &str, mailbox: &str, uid: i32) -> Option<OpenClaim> {
    let key = (account.to_string(), mailbox.to_string(), uid);
    let set = OPEN_INFLIGHT.get_or_init(|| Mutex::new(std::collections::HashSet::new()));
    if set.lock().unwrap().insert(key.clone()) {
        Some(OpenClaim(key))
    } else {
        tracing::info!("open uid {uid}: already in flight, coalescing");
        None
    }
}

pub type WorkerMap = Arc<
    Mutex<
        HashMap<
            String,
            (
                mpsc::Sender<email_core::sync_worker::SyncCommand>,
                tokio::task::JoinHandle<()>,
            ),
        >,
    >,
>;

pub struct Core {
    pub cmd: mpsc::UnboundedSender<Cmd>,
    pub events: std::sync::mpsc::Receiver<Ev>,
}

impl Core {
    pub fn send(&self, cmd: Cmd) {
        let _ = self.cmd.send(cmd);
    }
}

fn emit(ui: &std::sync::mpsc::Sender<Ev>, ctx: &egui::Context, ev: Ev) {
    let _ = ui.send(ev);
    ctx.request_repaint();
}

fn stop_worker(map: &WorkerMap, account: &str) {
    if let Some((tx, handle)) = map.lock().unwrap().remove(account) {
        let _ = tx.try_send(email_core::sync_worker::SyncCommand::Shutdown);
        handle.abort();
    }
}

async fn outbox_views(pool: &sqlx::SqlitePool, account: &str) -> Vec<OutboxView> {
    OutboxRepository::new(pool)
        .list_outbox(account)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let to: Vec<String> = serde_json::from_str(&m.envelope_to).unwrap_or_default();
            OutboxView {
                id: m.id,
                to: to.join(", "),
                subject: m.subject.unwrap_or_default(),
                status: m.status,
                retry_count: m.retry_count,
                last_error: m.last_error,
                created: m.created_at,
                scheduled_for: m.scheduled_for,
            }
        })
        .collect()
}

pub fn spawn(ctx: egui::Context) -> Core {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Cmd>();
    let (ev_tx, ev_rx) = std::sync::mpsc::channel::<Ev>();

    std::thread::Builder::new().name("mailcore".into()).spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2).enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let key = match crypto::MasterKeyManager::get_or_create_key() {
                Ok(k) => k,
                Err(e) => {
                    emit(&ev_tx, &ctx, Ev::Fatal(format!(
                        "Cannot access the OS keychain.\nOn Linux run a Secret Service provider (gnome-keyring / KeePassXC).\n\n{e}")));
                    return;
                }
            };
            let dir = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("littmaily");
            let pool = match storage::db::init_file_pool(&dir.join("app.db"), &hex::encode(key).to_uppercase()).await {
                Ok(p) => p,
                Err(e) => { emit(&ev_tx, &ctx, Ev::Fatal(format!("Database init failed: {e}"))); return; }
            };
            let blobs = BlobStore::new(dir.join("blobs"), key);
            if let Err(e) = blobs.init().await {
                emit(&ev_tx, &ctx, Ev::Fatal(format!("Blob store init failed: {e}"))); return;
            }
            let avatars = dir.join("avatars");
            let _ = std::fs::create_dir_all(&avatars);
            let accounts = AccountRepository::new(&pool).list_all().await.unwrap_or_default();
            emit(&ev_tx, &ctx, Ev::Ready { accounts });

            { let p = pool.clone(); tokio::spawn(async move { let _ = storage::db::run_background_migrations(&p).await; }); }

            let map: WorkerMap = Arc::new(Mutex::new(HashMap::new()));
            workers::spawn_all(pool.clone(), blobs.clone(), ev_tx.clone(), ctx.clone(), map.clone());

            while let Some(cmd) = cmd_rx.recv().await {
                let pool = pool.clone();
                let blobs = blobs.clone();
                let ui = ev_tx.clone();
                let ctx = ctx.clone();
                let map = map.clone();
                let avatars = avatars.clone();
                tokio::spawn(async move { handle(cmd, pool, blobs, avatars, ui, ctx, map).await; });
            }
        });
    }).expect("mailcore thread");

    Core {
        cmd: cmd_tx,
        events: ev_rx,
    }
}

async fn handle(
    cmd: Cmd,
    pool: sqlx::SqlitePool,
    blobs: BlobStore,
    avatars: std::path::PathBuf,
    ui: std::sync::mpsc::Sender<Ev>,
    ctx: egui::Context,
    map: WorkerMap,
) {
    match cmd {
        Cmd::CheckUpdate => {
            let result = update::check().await;
            emit(&ui, &ctx, Ev::UpdateChecked(result));
        }
        Cmd::RefreshAccounts => {
            let a = AccountRepository::new(&pool)
                .list_all()
                .await
                .unwrap_or_default();
            emit(&ui, &ctx, Ev::Accounts(a));
        }
        Cmd::RemoveAccount(account) => {
            let email = AccountRepository::new(&pool)
                .get_by_id(&account)
                .await
                .ok()
                .flatten()
                .map(|a| a.email);
            stop_worker(&map, &account);
            pool::evict(&account).await;
            match AccountRepository::new(&pool).delete(&account).await {
                Ok(()) => {
                    let id = account.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        session::delete_password(&id, "imap");
                        session::delete_password(&id, "smtp");
                    })
                    .await;
                    let a = AccountRepository::new(&pool)
                        .list_all()
                        .await
                        .unwrap_or_default();
                    emit(&ui, &ctx, Ev::Accounts(a));
                    emit(
                        &ui,
                        &ctx,
                        Ev::Info(match email {
                            Some(e) => format!("Removed {e}"),
                            None => "Account removed".into(),
                        }),
                    );
                }
                Err(e) => emit(
                    &ui,
                    &ctx,
                    Ev::Error(format!("Could not remove account: {e}")),
                ),
            }
        }
        Cmd::SetSyncWindow { account, window } => {
            let valid = matches!(
                window.as_str(),
                "LAST_100_MESSAGES" | "LAST_30_DAYS" | "LAST_6_MONTHS" | "EVERYTHING"
            );
            if !valid {
                emit(
                    &ui,
                    &ctx,
                    Ev::Error(format!("Unknown sync window: {window}")),
                );
            } else {
                match AccountRepository::new(&pool)
                    .update_sync_window(&account, &window)
                    .await
                {
                    Ok(()) => {
                        stop_worker(&map, &account);
                        let a = AccountRepository::new(&pool)
                            .list_all()
                            .await
                            .unwrap_or_default();
                        emit(&ui, &ctx, Ev::Accounts(a));
                        emit(&ui, &ctx, Ev::Info("Sync window updated".into()));
                    }
                    Err(e) => emit(
                        &ui,
                        &ctx,
                        Ev::Error(format!("Could not update sync window: {e}")),
                    ),
                }
            }
        }
        Cmd::Mailboxes(account) => {
            let boxes = MailboxRepository::new(&pool)
                .list_for_account(&account)
                .await
                .unwrap_or_default();
            emit(
                &ui,
                &ctx,
                Ev::Mailboxes {
                    account: account.clone(),
                    boxes,
                },
            );
            // TLS+LOGIN is the dominant first-open cost. Pay it now, in the
            // background, so the first message reuse a warm session.
            if let Ok(Some(acc)) = AccountRepository::new(&pool).get_by_id(&account).await {
                // Warm both lanes, but only if cold. Re-spawning on every
                // Mailboxes call queued on the mutex behind an in-flight open.
                for lane in [&lanes().interactive, &lanes().actions] {
                    let warm = lane
                        .try_lock()
                        .map(|g| g.contains_key(&account))
                        .unwrap_or(false);
                    if warm {
                        continue;
                    }
                    let acc = acc.clone();
                    tokio::spawn(async move {
                        if let Ok(_l) = lease(lane, &acc).await {
                            tracing::info!("lane warm: {}", acc.email);
                        }
                    });
                }
            }
        }
        Cmd::Page {
            account,
            mailbox,
            before,
            limit,
            reset,
        } => {
            let rows = MessageRepository::new(&pool)
                .list_threads_cursor(&account, &mailbox, before, limit)
                .await
                .unwrap_or_default();
            emit(
                &ui,
                &ctx,
                Ev::Page {
                    account,
                    mailbox,
                    rows,
                    reset,
                },
            );
        }
        Cmd::Open {
            account,
            mailbox,
            uid,
        } => {
            let Some(_claim) = claim_open(&account, &mailbox, uid) else {
                return;
            };
            open_body(&pool, &blobs, &ui, &ctx, account, mailbox, uid).await;
        }
        Cmd::Refetch {
            account,
            mailbox,
            uid,
        } => {
            // Claim before clearing the cache: a refetch racing an in-flight
            // open must not null the blob_hash that open is about to write.
            let Some(_claim) = claim_open(&account, &mailbox, uid) else {
                return;
            };
            let _ = sqlx::query("UPDATE messages SET blob_hash = NULL WHERE account_id = ? AND mailbox_name = ? AND uid = ?")
                .bind(&account).bind(&mailbox).bind(uid)
                .execute(&pool).await;
            open_body(&pool, &blobs, &ui, &ctx, account, mailbox, uid).await;
        }
        Cmd::Act {
            account,
            mailbox,
            uid,
            action,
        } => {
            apply_action(&pool, &ui, &ctx, &account, &mailbox, uid, action).await;
            emit(
                &ui,
                &ctx,
                Ev::Acted {
                    account: account.clone(),
                    mailbox: mailbox.clone(),
                    uid,
                    action,
                },
            );
            let boxes = MailboxRepository::new(&pool)
                .list_for_account(&account)
                .await
                .unwrap_or_default();
            emit(&ui, &ctx, Ev::Mailboxes { account, boxes });
        }
        Cmd::Snippets {
            account,
            mailbox,
            uids,
        } => snippets(&pool, &ui, &ctx, account, mailbox, uids).await,
        Cmd::Backfill {
            account,
            mailbox,
            before_uid,
            limit,
        } => {
            backfill(&pool, &ui, &ctx, account, mailbox, before_uid, limit).await;
        }
        Cmd::Search {
            account,
            mailbox,
            query,
            limit,
        } => {
            search_server(&pool, &ui, &ctx, account, mailbox, query, limit).await;
        }
        Cmd::SyncNow { account, mailbox } => sync_now(&pool, &ui, &ctx, account, mailbox).await,
        Cmd::Send {
            account,
            to,
            cc,
            bcc,
            subject,
            body,
            atts,
            draft_id,
        } => {
            let acc = match AccountRepository::new(&pool).get_by_id(&account).await {
                Ok(Some(a)) => a,
                _ => {
                    emit(&ui, &ctx, Ev::Error("Account not found".into()));
                    return;
                }
            };
            let to = mime::normalize_recipient_list(&to);
            let cc = mime::normalize_recipient_list(&cc);
            let bcc = mime::normalize_recipient_list(&bcc);
            let invalid = mime::invalid_recipients(&to, &cc, &bcc);
            if !invalid.is_empty() {
                emit(
                    &ui,
                    &ctx,
                    Ev::Error(format!("Invalid recipient: {}", invalid.join(", "))),
                );
                return;
            }
            let all = mime::envelope_recipients(&to, &cc, &bcc);
            if all.is_empty() {
                emit(&ui, &ctx, Ev::Error("No recipients".into()));
                return;
            }
            let raw = mime::build_mime(&acc.email, &to, &cc, &subject, &body, &atts);
            let scheduled = chrono::Utc::now().timestamp() + 10;
            let repo = OutboxRepository::new(&pool);
            match repo
                .enqueue(
                    &account,
                    &raw,
                    &acc.email,
                    &all,
                    Some(&subject),
                    Some(&body),
                    Some(scheduled),
                )
                .await
            {
                Ok(m) => {
                    if let Some(id) = draft_id {
                        let _ = repo.delete_draft(id).await;
                    }
                    emit(&ui, &ctx, Ev::SendQueued(m.id));
                }
                Err(e) => emit(&ui, &ctx, Ev::Error(e.to_string())),
            }
        }
        Cmd::CancelSend(id) => {
            let _ = OutboxRepository::new(&pool).cancel_scheduled(id).await;
            emit(&ui, &ctx, Ev::Info("Send cancelled".into()));
        }
        Cmd::RecipientSuggestions { account, query } => {
            let q = query.trim().to_lowercase();
            let mut items: Vec<events::RecipientSuggestion> = Vec::new();
            if q.len() >= 2 {
                let mut push = |name: String, email: String| {
                    if !mime::valid_email(&email)
                        || (!email.to_lowercase().contains(&q) && !name.to_lowercase().contains(&q))
                    {
                        return;
                    }
                    if let Some(existing) = items
                        .iter_mut()
                        .find(|x| x.email.eq_ignore_ascii_case(&email))
                    {
                        if existing.name.is_empty() {
                            existing.name = name;
                        }
                    } else if items.len() < 8 {
                        items.push(events::RecipientSuggestion { name, email });
                    }
                };
                for vcard in ContactRepository::new(&pool)
                    .vcard_candidates(&account, &q, 50)
                    .await
                    .unwrap_or_default()
                {
                    for (name, email) in mime::suggestions_from_vcard(&vcard) {
                        push(name, email);
                    }
                }
                for (to_json, bcc_json) in OutboxRepository::new(&pool)
                    .recipient_history(&account, 100)
                    .await
                    .unwrap_or_default()
                {
                    for json in [Some(to_json), bcc_json].into_iter().flatten() {
                        let emails: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
                        for email in emails {
                            push(String::new(), email);
                        }
                    }
                }
                for raw in MessageRepository::new(&pool)
                    .sender_candidates(&account, &q, 50)
                    .await
                    .unwrap_or_default()
                {
                    if let Some((name, email)) = mime::suggestion_from_sender(&raw) {
                        push(name, email);
                    }
                }
            }
            emit(&ui, &ctx, Ev::RecipientSuggestions { query, items });
        }
        Cmd::SaveDraft {
            account,
            to,
            cc,
            bcc,
            subject,
            body,
            atts,
            id,
        } => {
            let acc = match AccountRepository::new(&pool).get_by_id(&account).await {
                Ok(Some(a)) => a,
                _ => return,
            };
            let tos = mime::split_recipients(&to);
            let ccs = mime::split_recipients(&cc);
            let bccs = mime::split_recipients(&bcc);
            let envelope = mime::envelope_recipients(&tos, &ccs, &bccs);
            let raw = mime::build_mime(&acc.email, &tos, &ccs, &subject, &body, &atts);
            match OutboxRepository::new(&pool)
                .save_draft(
                    &account,
                    &raw,
                    &acc.email,
                    &envelope,
                    &bccs,
                    Some(&subject),
                    Some(&body),
                    id,
                )
                .await
            {
                Ok(m) => emit(&ui, &ctx, Ev::DraftSaved(m.id)),
                Err(e) => emit(&ui, &ctx, Ev::Error(e.to_string())),
            }
        }
        Cmd::Drafts(account) => {
            let rows = OutboxRepository::new(&pool)
                .get_drafts(&account)
                .await
                .unwrap_or_default();
            let drafts = rows
                .into_iter()
                .map(|m| {
                    let envelope: Vec<String> =
                        serde_json::from_str(&m.envelope_to).unwrap_or_default();
                    let bcc: Vec<String> = m
                        .bcc
                        .as_deref()
                        .and_then(|j| serde_json::from_str(j).ok())
                        .unwrap_or_default();
                    let to =
                        mime::draft_header_recipients(&m.raw_mime, "to").unwrap_or_else(|| {
                            envelope
                                .iter()
                                .filter(|a| !bcc.iter().any(|b| b.eq_ignore_ascii_case(a)))
                                .cloned()
                                .collect()
                        });
                    let cc = mime::draft_header_recipients(&m.raw_mime, "cc").unwrap_or_default();
                    let atts = email_core::mime_parser::parse_mime(&m.raw_mime)
                        .map(|parsed| {
                            parsed
                                .attachments
                                .into_iter()
                                .map(|a| events::OutAttach {
                                    name: a.filename.unwrap_or_else(|| "attachment".into()),
                                    mime: a.mime_type,
                                    bytes: a.content,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    DraftView {
                        id: m.id,
                        to: to.join(", "),
                        cc: cc.join(", "),
                        bcc: bcc.join(", "),
                        atts,
                        subject: m.subject.unwrap_or_default(),
                        body: m.body.unwrap_or_default(),
                        created: m.created_at,
                    }
                })
                .collect();
            emit(&ui, &ctx, Ev::Drafts(drafts));
        }
        Cmd::DeleteDraft(id) => {
            let _ = OutboxRepository::new(&pool).delete_draft(id).await;
        }
        Cmd::Outbox(account) => {
            let items = outbox_views(&pool, &account).await;
            emit(&ui, &ctx, Ev::Outbox(items));
        }
        Cmd::RetryOutbox { account, id } => {
            let ok = OutboxRepository::new(&pool)
                .retry_now(id)
                .await
                .unwrap_or(false);
            emit(
                &ui,
                &ctx,
                Ev::Info(
                    if ok {
                        "Retry queued"
                    } else {
                        "That message is already sending or gone"
                    }
                    .into(),
                ),
            );
            let items = outbox_views(&pool, &account).await;
            emit(&ui, &ctx, Ev::Outbox(items));
        }
        Cmd::CancelOutbox { account, id } => {
            let ok = OutboxRepository::new(&pool)
                .cancel_outbox(id)
                .await
                .unwrap_or(false);
            emit(
                &ui,
                &ctx,
                Ev::Info(
                    if ok {
                        "Outbox message cancelled"
                    } else {
                        "That message is already sending or gone"
                    }
                    .into(),
                ),
            );
            let items = outbox_views(&pool, &account).await;
            emit(&ui, &ctx, Ev::Outbox(items));
        }
        Cmd::DavData(account) => {
            emit_dav_data(&pool, &ui, &ctx, &account).await;
        }
        Cmd::DavSync(account) => {
            emit(
                &ui,
                &ctx,
                Ev::DavStatus {
                    account: account.clone(),
                    busy: true,
                    message: "Syncing calendar and contacts…".into(),
                },
            );
            match load_account(&pool, &account).await {
                None => emit(
                    &ui,
                    &ctx,
                    Ev::DavStatus {
                        account,
                        busy: false,
                        message: "Account not found".into(),
                    },
                ),
                Some(acc) => {
                    let result = workers::dav_sync_account(&pool, &acc).await;
                    emit_dav_data(&pool, &ui, &ctx, &account).await;
                    emit(
                        &ui,
                        &ctx,
                        Ev::DavStatus {
                            account,
                            busy: false,
                            message: match result {
                                Ok(m) => m,
                                Err(e) => e,
                            },
                        },
                    );
                }
            }
        }
        Cmd::SaveEvent {
            account,
            calendar_id,
            calendar_url,
            uid,
            etag,
            url,
            raw,
            summary,
            start,
            end,
            all_day,
            location,
            description,
        } => {
            let result = if summary.trim().is_empty() {
                Err("Give the event a title.".to_string())
            } else if end <= start {
                Err("The event must end after it starts.".to_string())
            } else {
                match load_account(&pool, &account).await {
                    None => Err("Account not found".to_string()),
                    Some(acc) => {
                        workers::dav_save_event(
                            &pool,
                            &acc,
                            calendar_id,
                            &calendar_url,
                            uid,
                            etag,
                            url,
                            raw,
                            &summary,
                            start,
                            end,
                            all_day,
                            &location,
                            &description,
                        )
                        .await
                    }
                }
            };
            finish_dav_write(&pool, &ui, &ctx, account, result).await;
        }
        Cmd::DeleteEvent {
            account,
            calendar_id,
            url,
            etag,
        } => {
            let result = match load_account(&pool, &account).await {
                None => Err("Account not found".to_string()),
                Some(acc) => workers::dav_delete_event(&pool, &acc, calendar_id, &url, &etag).await,
            };
            finish_dav_write(&pool, &ui, &ctx, account, result).await;
        }
        Cmd::SaveContact {
            account,
            book_id,
            book_url,
            uid,
            etag,
            url,
            raw,
            name,
            emails,
            phones,
            org,
            note,
        } => {
            let result = if name.trim().is_empty() && emails.is_empty() {
                Err("Give the contact a name or an email.".to_string())
            } else {
                match load_account(&pool, &account).await {
                    None => Err("Account not found".to_string()),
                    Some(acc) => {
                        workers::dav_save_contact(
                            &pool, &acc, book_id, &book_url, uid, etag, url, raw, &name, &emails,
                            &phones, &org, &note,
                        )
                        .await
                    }
                }
            };
            finish_dav_write(&pool, &ui, &ctx, account, result).await;
        }
        Cmd::DeleteContact {
            account,
            book_id,
            url,
            etag,
        } => {
            let result = match load_account(&pool, &account).await {
                None => Err("Account not found".to_string()),
                Some(acc) => workers::dav_delete_contact(&pool, &acc, book_id, &url, &etag).await,
            };
            finish_dav_write(&pool, &ui, &ctx, account, result).await;
        }
        Cmd::PickFiles => {
            if let Some(files) = rfd::AsyncFileDialog::new().pick_files().await {
                let mut out = vec![];
                let mut total = 0usize;
                for f in files {
                    let bytes = tokio::fs::read(f.path()).await.unwrap_or_default();
                    total += bytes.len();
                    if total > 25 * 1024 * 1024 {
                        break;
                    }
                    let name = f.file_name();
                    out.push(events::OutAttach {
                        mime: mime::mime_for(&name),
                        name,
                        bytes,
                    });
                }
                emit(&ui, &ctx, Ev::Picked(out));
            }
        }
        Cmd::SaveAtt { hash, name } => {
            let bytes = match blobs.load(&hash).await {
                Ok(b) => b,
                Err(_) => {
                    emit(&ui, &ctx, Ev::SavedAtt(false));
                    return;
                }
            };
            let safe = mime::safe_filename(&name, &hash);
            if let Some(f) = rfd::AsyncFileDialog::new()
                .set_file_name(&safe)
                .save_file()
                .await
            {
                emit(
                    &ui,
                    &ctx,
                    Ev::SavedAtt(tokio::fs::write(f.path(), &bytes).await.is_ok()),
                );
            }
        }
        Cmd::LoadImages(urls) => {
            tracing::info!("LoadImages: {} url(s) requested", urls.len());
            for url in urls.into_iter().take(60) {
                let ui = ui.clone();
                let ctx = ctx.clone();
                tokio::spawn(async move {
                    match remote::fetch_image_negotiated(&url).await {
                        Ok((w, h, rgba)) => {
                            tracing::info!("image ok {w}x{h} {url}");
                            emit(&ui, &ctx, Ev::ImageLoaded { url, w, h, rgba });
                        }
                        Err(reason) => {
                            tracing::warn!("image FAILED {url} — {reason}");
                            emit(&ui, &ctx, Ev::ImageFailed { url, reason });
                        }
                    }
                });
            }
        }
        Cmd::Avatar(domain) => {
            // Favicons are public brand assets; cache them as plain per-domain
            // files rather than pulling in a hash function or the blob store.
            let safe: String = domain
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let path = avatars.join(format!("{safe}.bin"));
            let data = match tokio::fs::read(&path).await {
                Ok(d) if d.len() > 8 => Some(d),
                _ => {
                    let d = avatars::fetch(&domain).await;
                    if let Some(bytes) = &d {
                        let _ = tokio::fs::write(&path, bytes).await;
                    }
                    d
                }
            };
            match data {
                Some(d) if d.len() > 8 => {
                    let w = u32::from_le_bytes([d[0], d[1], d[2], d[3]]);
                    let h = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
                    emit(
                        &ui,
                        &ctx,
                        Ev::AvatarLoaded {
                            domain,
                            w,
                            h,
                            rgba: d[8..].to_vec(),
                        },
                    );
                }
                _ => emit(&ui, &ctx, Ev::AvatarFailed(domain)),
            }
        }
        Cmd::AvatarService(domain) => {
            let safe: String = domain
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let path = avatars.join(format!("{safe}.bin"));
            match avatars::fetch_favicon_service(&domain).await {
                Some(bytes) if bytes.len() > 8 => {
                    let _ = tokio::fs::write(&path, &bytes).await;
                    let w = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    let h = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                    emit(
                        &ui,
                        &ctx,
                        Ev::AvatarLoaded {
                            domain,
                            w,
                            h,
                            rgba: bytes[8..].to_vec(),
                        },
                    );
                }
                _ => emit(&ui, &ctx, Ev::AvatarFailed(domain)),
            }
        }
        Cmd::AttImage(hash) => {
            if let Ok(bytes) = blobs.load(&hash).await {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let img = img.thumbnail(560, 560).to_rgba8();
                    let (w, h) = img.dimensions();
                    emit(
                        &ui,
                        &ctx,
                        Ev::AttImage {
                            hash,
                            w,
                            h,
                            rgba: img.into_raw(),
                        },
                    );
                }
            }
        }
        Cmd::Discover { email } => {
            let email = email.trim().to_lowercase();
            match email_core::discovery::discover_provider(&email).await {
                Ok(cfg) => emit(
                    &ui,
                    &ctx,
                    Ev::Discovered {
                        email,
                        imap_host: cfg.imap.host,
                        imap_port: cfg.imap.port,
                        smtp_host: cfg.smtp.host,
                        smtp_port: cfg.smtp.port,
                    },
                ),
                Err(e) => emit(
                    &ui,
                    &ctx,
                    Ev::SetupError(format!(
                        "Discovery failed: {e}. Enter the servers manually."
                    )),
                ),
            }
        }
        Cmd::AddAccount {
            email,
            password,
            imap_host,
            imap_port,
            smtp_host,
            smtp_port,
        } => {
            let email = email.trim().to_lowercase();
            let imap_host = imap_host.trim().to_string();
            let smtp_host = smtp_host.trim().to_string();
            let provider = email.split('@').nth(1).unwrap_or("").to_string();
            let existing = AccountRepository::new(&pool).get_by_email(&email).await;
            if provider.is_empty() || imap_host.is_empty() || smtp_host.is_empty() {
                emit(
                    &ui,
                    &ctx,
                    Ev::SetupError("Email and both server hosts are required.".into()),
                );
            } else if matches!(existing, Ok(Some(_))) {
                emit(
                    &ui,
                    &ctx,
                    Ev::SetupError(format!("{email} is already added.")),
                );
            } else {
                // Test a real IMAP login before anything is saved.
                let test = tokio::time::timeout(std::time::Duration::from_secs(25), async {
                    let mut sess =
                        email_core::connect_imap(&imap_host, imap_port, &email, &password)
                            .await
                            .map_err(|e| e.to_string())?;
                    email_core::list_mailboxes(&mut sess)
                        .await
                        .map_err(|e| e.to_string())
                })
                .await;
                match test {
                    Err(_) => emit(
                        &ui,
                        &ctx,
                        Ev::SetupError(format!(
                            "Timed out connecting to {imap_host}:{imap_port}. Check the host and port."
                        )),
                    ),
                    Ok(Err(e)) => {
                        emit(&ui, &ctx, Ev::SetupError(format!("IMAP login failed: {e}")))
                    }
                    Ok(Ok(_boxes)) => {
                        let created = AccountRepository::new(&pool)
                            .create(
                                &email, &provider, &imap_host, imap_port, &smtp_host, smtp_port,
                                "password", None, None, None,
                            )
                            .await;
                        match created {
                            Err(e) => emit(
                                &ui,
                                &ctx,
                                Ev::SetupError(format!("Could not save account: {e}")),
                            ),
                            Ok(acc) => {
                                let id = acc.id.clone();
                                let pw = password.clone();
                                let stored = tokio::task::spawn_blocking(move || {
                                    session::set_password(&id, "imap", &pw)?;
                                    session::set_password(&id, "smtp", &pw)
                                })
                                .await;
                                match stored {
                                    Ok(Ok(())) => {
                                        emit(&ui, &ctx, Ev::AccountAdded(acc));
                                    }
                                    Ok(Err(e)) => {
                                        let _ = AccountRepository::new(&pool).delete(&acc.id).await;
                                        session::delete_password(&acc.id, "imap");
                                        session::delete_password(&acc.id, "smtp");
                                        emit(
                                            &ui,
                                            &ctx,
                                            Ev::SetupError(format!(
                                                "Could not store password in keyring: {e}"
                                            )),
                                        );
                                    }
                                    Err(e) => {
                                        let _ = AccountRepository::new(&pool).delete(&acc.id).await;
                                        session::delete_password(&acc.id, "imap");
                                        session::delete_password(&acc.id, "smtp");
                                        emit(
                                            &ui,
                                            &ctx,
                                            Ev::SetupError(format!("Keyring task failed: {e}")),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = map;
}

async fn emit_dav_data(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    account: &str,
) {
    let (calendars, events, books, contacts) = workers::dav_data(pool, account).await;
    emit(
        ui,
        ctx,
        Ev::DavData {
            account: account.to_string(),
            calendars,
            events,
            books,
            contacts,
        },
    );
}

async fn finish_dav_write(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    account: String,
    result: Result<String, String>,
) {
    emit_dav_data(pool, ui, ctx, &account).await;
    match result {
        Ok(message) => emit(ui, ctx, Ev::DavDone { account, message }),
        Err(e) => {
            emit(
                ui,
                ctx,
                Ev::DavStatus {
                    account,
                    busy: false,
                    message: e.clone(),
                },
            );
            emit(ui, ctx, Ev::Error(e));
        }
    }
}

async fn load_account(pool: &sqlx::SqlitePool, id: &str) -> Option<storage::models::Account> {
    AccountRepository::new(pool)
        .get_by_id(id)
        .await
        .ok()
        .flatten()
}

async fn sync_now(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    acc_id: String,
    mailbox: String,
) {
    if mailbox.starts_with("__") {
        emit(ui, ctx, Ev::Synced(0));
        return;
    }
    let Some(acc) = load_account(pool, &acc_id).await else {
        emit(ui, ctx, Ev::Error("Account not found".into()));
        return;
    };
    let _mr = MessageRepository::new(pool);
    let _ = MailboxRepository::new(pool)
        .upsert(&acc_id, &mailbox, Some("/"), &[])
        .await;
    // The incremental watermark must be the highest UID we hold, not the
    // newest-by-date thread: a backdated / NULL-date message (or a thread whose
    // representative is an older UID) made list_threads_cursor return a low UID,
    // so `start` was wrong and genuinely new mail was never fetched.
    let local_max: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(uid), 0) FROM messages WHERE account_id = ? AND mailbox_name = ?",
    )
    .bind(&acc_id)
    .bind(&mailbox)
    .fetch_optional(pool)
    .await
    .unwrap_or(None)
    .unwrap_or(0);
    let mut lease = match lease(&lanes().bulk, &acc).await {
        Ok(l) => l,
        Err(e) => {
            emit(ui, ctx, Ev::Error(format!("IMAP: {e}")));
            return;
        }
    };
    let uid_next = match lease.sess().examine(&mailbox).await {
        Ok(mb) => mb.uid_next,
        Err(e) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error(format!("SELECT failed: {e}")));
            return;
        }
    };
    // Never fetch `1:*` on an empty mailbox: clamp to the newest SYNC_BATCH UIDs.
    let floor = uid_next.unwrap_or(1).saturating_sub(SYNC_BATCH).max(1);
    let start = if local_max > 0 {
        (local_max as u32).saturating_add(1).max(floor)
    } else {
        floor
    };
    // Only short-circuit when UIDNEXT is actually known; servers that omit it
    // must still fetch instead of silently returning "0 new".
    if let Some(un) = uid_next {
        if start >= un {
            emit(ui, ctx, Ev::Synced(0));
            return;
        }
    }
    tracing::info!("sync {mailbox}: local_max={local_max} start={start} uid_next={uid_next:?}");
    match tokio::time::timeout(
        NET_TIMEOUT,
        email_core::fetch_headers_inner(lease.sess(), start, 0),
    )
    .await
    {
        Ok(Ok(headers)) => {
            let mut n = 0u32;
            for h in headers {
                if matches!(workers::insert_header(pool, &acc_id, &mailbox, &h).await, Ok(true)) {
                    n += 1;
                }
            }
            emit(ui, ctx, Ev::Synced(n));
            let boxes = MailboxRepository::new(pool)
                .list_for_account(&acc_id)
                .await
                .unwrap_or_default();
            emit(
                ui,
                ctx,
                Ev::Mailboxes {
                    account: acc_id,
                    boxes,
                },
            );
        }
        Ok(Err(e)) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error(format!("Sync failed: {e}")));
        }
        Err(_) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error("Sync timed out. Retry.".into()));
        }
    }
}

async fn search_server(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    acc_id: String,
    mailbox: String,
    query: String,
    limit: usize,
) {
    if mailbox.starts_with("__") {
        emit(
            ui,
            ctx,
            Ev::Error("Server search needs a real mailbox.".into()),
        );
        return;
    }
    let Some(acc) = load_account(pool, &acc_id).await else {
        emit(ui, ctx, Ev::Error("Account not found".into()));
        return;
    };
    let mut lease = match lease(&lanes().bulk, &acc).await {
        Ok(l) => l,
        Err(e) => {
            emit(ui, ctx, Ev::Error(format!("IMAP: {e}")));
            return;
        }
    };
    if let Err(e) = crate::core::pool::ensure(&mut lease, &mailbox, false).await {
        emit(ui, ctx, Ev::Error(format!("Search failed: {e}")));
        return;
    }
    let (total, uids) = match tokio::time::timeout(
        tokio::time::Duration::from_secs(60),
        email_core::search_uids(lease.sess(), &query, limit),
    )
    .await
    {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error(format!("Search failed: {e}")));
            return;
        }
        Err(_) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error("Search timed out.".into()));
            return;
        }
    };
    let headers = match tokio::time::timeout(
        NET_TIMEOUT,
        email_core::fetch_headers_uids(lease.sess(), &uids),
    )
    .await
    {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error(format!("Search fetch failed: {e}")));
            return;
        }
        Err(_) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error("Search fetch timed out.".into()));
            return;
        }
    };
    for h in &headers {
        if workers::insert_header(pool, &acc_id, &mailbox, h).await.is_err() { tracing::warn!("insert_header failed"); }
    }
    let rows = if headers.is_empty() {
        Vec::new()
    } else {
        let placeholders = std::iter::repeat("?")
            .take(headers.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT id, account_id, mailbox_name, uid, subject, sender, date, date_timestamp, flags, size, has_attachments, snippet, blob_hash, attachment_names, message_id, in_reply_to, references_json, thread_id, thread_subject, NULL AS thread_count FROM messages WHERE account_id = ? AND mailbox_name = ? AND uid IN ({placeholders}) ORDER BY date_timestamp DESC, uid DESC"
        );
        let mut q = sqlx::query_as::<_, storage::models::Message>(&sql)
            .bind(&acc_id)
            .bind(&mailbox);
        for h in &headers {
            q = q.bind(h.uid as i32);
        }
        match q.fetch_all(pool).await {
            Ok(r) => r,
            Err(e) => {
                emit(
                    ui,
                    ctx,
                    Ev::Error(format!("Search results load failed: {e}")),
                );
                return;
            }
        }
    };
    emit(
        ui,
        ctx,
        Ev::SearchResults {
            account: acc_id,
            mailbox,
            query,
            total,
            rows,
        },
    );
}

async fn backfill(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    acc_id: String,
    mailbox: String,
    before_uid: i32,
    limit: u32,
) {
    if mailbox.starts_with("__") {
        emit(ui, ctx, Ev::Synced(0));
        return;
    }
    let Some(acc) = load_account(pool, &acc_id).await else {
        return;
    };
    let _ = MailboxRepository::new(pool)
        .upsert(&acc_id, &mailbox, Some("/"), &[])
        .await;
    let start = (before_uid as u32).saturating_sub(limit).max(1);
    let end = (before_uid as u32).saturating_sub(1);
    if start > end {
        emit(ui, ctx, Ev::Synced(0));
        return;
    }
    let mut lease = match lease(&lanes().bulk, &acc).await {
        Ok(l) => l,
        Err(e) => {
            emit(ui, ctx, Ev::Error(format!("IMAP: {e}")));
            return;
        }
    };
    match tokio::time::timeout(
        NET_TIMEOUT,
        email_core::fetch_headers_inner(lease.sess(), start, end),
    )
    .await
    {
        Ok(Ok(headers)) => {
            for h in headers {
                if workers::insert_header(pool, &acc_id, &mailbox, &h).await.is_err() { tracing::warn!("insert_header failed"); }
            }
            emit(ui, ctx, Ev::Synced(0));
        }
        Ok(Err(e)) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error(format!("Backfill failed: {e}")));
        }
        Err(_) => {
            lease.mark_broken();
            emit(ui, ctx, Ev::Error("Backfill timed out.".into()));
        }
    }
}

/// Streaming half: borrows the session, returns an owned map so no borrow
/// escapes into the caller's error handling.
async fn snippets_inner(
    lease: &mut crate::core::pool::Lease<'_>,
    mailbox: &str,
    uids: &[i32],
) -> Result<HashMap<i32, String>, String> {
    pool::ensure(lease, mailbox, false).await?;
    let sess = lease.sess();
    let list = uids
        .iter()
        .take(12)
        .map(|u| u.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let stream = sess
        .uid_fetch(&list, "(UID BODY.PEEK[]<0.4000>)")
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = Box::pin(stream);
    let mut map = HashMap::new();
    while let Some(Ok(fetch)) = stream.next().await {
        if let Some(uid) = fetch.uid {
            if let Some(body) = fetch.body() {
                if let Some(s) = mime::snippet_from_partial(body) {
                    map.insert(uid as i32, s);
                }
            }
        }
    }
    Ok(map)
}

async fn snippets(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    acc_id: String,
    mailbox: String,
    uids: Vec<i32>,
) {
    if uids.is_empty() || mailbox.starts_with("__") {
        return;
    }
    let Some(acc) = load_account(pool, &acc_id).await else {
        return;
    };
    let mut lease = match lease(&lanes().bulk, &acc).await {
        Ok(l) => l,
        Err(_) => return,
    };

    // Bind first: the borrowing future is dropped at the end of this statement,
    // so `lease` is free to be mutated in the error arm below.
    let res = snippets_inner(&mut lease, &mailbox, &uids).await;
    let map = match res {
        Ok(m) => m,
        Err(_) => {
            lease.mark_broken();
            return;
        }
    };

    for (uid, s) in &map {
        let _ = MessageRepository::new(pool)
            .update_snippet(&acc_id, &mailbox, *uid, s)
            .await;
    }
    if !map.is_empty() {
        emit(
            ui,
            ctx,
            Ev::Snippets {
                account: acc_id,
                mailbox,
                map,
            },
        );
    }
}

async fn open_body(
    pool: &sqlx::SqlitePool,
    blobs: &BlobStore,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    acc_id: String,
    mailbox: String,
    uid: i32,
) {
    let t_open = std::time::Instant::now();
    let mr = MessageRepository::new(pool);
    let row = mr.get_by_uid(&acc_id, &mailbox, uid).await.ok().flatten();
    if let Some(m) = &row {
        if m.size > 50 * 1024 * 1024 {
            emit(
                ui,
                ctx,
                Ev::Body {
                    account: acc_id,
                    mailbox,
                    uid,
                    body: Err("Message larger than 50 MB — skipped.".into()),
                },
            );
            return;
        }
        if let Some(hash) = &m.blob_hash {
            if let Ok(bytes) = blobs.load(hash).await {
                if let Ok(b) = serde_json::from_slice::<BodyView>(&bytes) {
                    if b.v == BODY_CACHE_VERSION {
                        emit(
                            ui,
                            ctx,
                            Ev::Body {
                                account: acc_id,
                                mailbox,
                                uid,
                                body: Ok(b),
                            },
                        );
                        return;
                    }
                    tracing::info!(
                        "body cache v{} stale (want v{}), refetching",
                        b.v,
                        BODY_CACHE_VERSION
                    );
                }
            }
        }
    }
    let Some(acc) = load_account(pool, &acc_id).await else {
        emit(
            ui,
            ctx,
            Ev::Body {
                account: acc_id,
                mailbox,
                uid,
                body: Err("Account not found".into()),
            },
        );
        return;
    };
    let mut lease = match lease(&lanes().interactive, &acc).await {
        Ok(l) => l,
        Err(e) => {
            emit(
                ui,
                ctx,
                Ev::Body {
                    account: acc_id,
                    mailbox,
                    uid,
                    body: Err(e),
                },
            );
            return;
        }
    };
    tracing::info!("open uid {uid}: lease {}ms", t_open.elapsed().as_millis());
    let raw = match tokio::time::timeout(
        BODY_TIMEOUT,
        imap_ops::fetch_body_peek(&mut lease, &mailbox, uid as u32),
    )
    .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            lease.mark_broken();
            emit(
                ui,
                ctx,
                Ev::Body {
                    account: acc_id,
                    mailbox,
                    uid,
                    body: Err(e),
                },
            );
            return;
        }
        Err(_) => {
            lease.mark_broken();
            emit(
                ui,
                ctx,
                Ev::Body {
                    account: acc_id,
                    mailbox,
                    uid,
                    body: Err("Timed out fetching message. Retry.".into()),
                },
            );
            return;
        }
    };
    tracing::info!(
        "open uid {uid}: fetch {}ms ({} bytes)",
        t_open.elapsed().as_millis(),
        raw.len()
    );
    match email_core::mime_parser::parse_mime(&raw) {
        Ok(p) => {
            let t_parse = std::time::Instant::now();
            let mut atts = vec![];
            let mut cid_map = std::collections::HashMap::new();
            // One pass: hashing every inline image twice was pure waste.
            for a in &p.attachments {
                if let Ok(hash) = blobs.save(&a.content).await {
                    if let Some(cid) = &a.content_id {
                        cid_map.insert(
                            format!("cid:{}", cid.trim_matches(|c| c == '<' || c == '>')),
                            hash.clone(),
                        );
                    }
                    atts.push(AttView {
                        name: a.filename.clone().unwrap_or_else(|| "attachment".into()),
                        mime: a.mime_type.clone(),
                        size: a.size,
                        hash,
                    });
                }
            }
            let (ht, links, remote) = p
                .html_body
                .as_deref()
                .map(mime::html_to_text)
                .unwrap_or_default();
            let text = mime::tidy_body(
                &p.text_body
                    .clone()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or(ht),
            );
            tracing::info!(
                html = p.html_body.is_some(),
                text = p.text_body.is_some(),
                atts = atts.len(),
                cid = cid_map.len(),
                parse_ms = t_parse.elapsed().as_millis(),
                "parsed body for uid {uid}"
            );
            let body = BodyView {
                html_absent: p.html_body.is_none(),
                v: BODY_CACHE_VERSION,
                subject: p.subject.unwrap_or_default(),
                from: p.from,
                date: row
                    .as_ref()
                    .and_then(|m| m.date.clone())
                    .unwrap_or_default(),
                text,
                html: p.html_body.clone(),
                links,
                atts,
                remote_images: remote,
                cid_map,
            };
            // Show the message NOW. Encrypting + writing the cache must not sit on
            // the critical path between "fetched" and "on screen".
            emit(
                ui,
                ctx,
                Ev::Body {
                    account: acc_id.clone(),
                    mailbox: mailbox.clone(),
                    uid,
                    body: Ok(body.clone()),
                },
            );
            tracing::info!(
                "open uid {uid}: on screen in {}ms",
                t_open.elapsed().as_millis()
            );
            // Cache write stays inline AFTER emit: the message is already
            // on screen, and holding the in-flight claim until the blob
            // lands means a reopen after this task ends always cache-hits
            // instead of racing the write and refetching.
            if let Ok(json) = serde_json::to_vec(&body) {
                if let Ok(hash) = blobs.save(&json).await {
                    let _ = mr.update_blob_hash(&acc_id, &mailbox, uid, &hash).await;
                }
            }
            if let Some(sn) = mime::clean_snippet(body.text.lines().next()) {
                let _ = mr
                    .update_snippet(&acc_id, &mailbox, uid, &sn.chars().take(180).collect::<String>())
                    .await;
            }
        }
        Err(e) => emit(
            ui,
            ctx,
            Ev::Body {
                account: acc_id,
                mailbox,
                uid,
                body: Err(e.to_string()),
            },
        ),
    }
}

pub async fn apply_action(
    pool: &sqlx::SqlitePool,
    ui: &std::sync::mpsc::Sender<Ev>,
    ctx: &egui::Context,
    acc_id: &str,
    mailbox: &str,
    uid: i32,
    action: MailAction,
) {
    let archive_dest = if action == MailAction::Archive {
        let boxes: Vec<(String, String)> = MailboxRepository::new(pool)
            .list_for_account(acc_id)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.name, m.attributes))
            .collect();
        workers::pick_archive(&boxes).unwrap_or_else(|| "Archive".to_string())
    } else {
        "Archive".to_string()
    };
    let mr = MessageRepository::new(pool);
    match action {
        MailAction::Read | MailAction::Unread | MailAction::Star | MailAction::Unstar => {
            if let Ok(Some(m)) = mr.get_by_uid(acc_id, mailbox, uid).await {
                let mut f: Vec<String> = serde_json::from_str(&m.flags).unwrap_or_default();
                let (flag, add) = match action {
                    MailAction::Read => ("Seen", true),
                    MailAction::Unread => ("Seen", false),
                    MailAction::Star => ("Flagged", true),
                    _ => ("Flagged", false),
                };
                if add {
                    if !f.iter().any(|x| x == flag) {
                        f.push(flag.into());
                    }
                } else {
                    f.retain(|x| x != flag);
                }
                let _ = mr.update_flags(acc_id, mailbox, uid, &f).await;
            }
        }
        MailAction::Delete => {
            let _ = mr.delete_by_uid(acc_id, mailbox, uid).await;
        }
        MailAction::Archive => {
            let _ = mr
                .move_to_mailbox(acc_id, mailbox, &archive_dest, uid)
                .await;
        }
    }
    let Some(acc) = load_account(pool, acc_id).await else {
        return;
    };
    let queue = || async {
        let _ = PendingActionRepository::new(pool)
            .queue_action(
                acc_id,
                mailbox,
                uid,
                action.as_str(),
                match action {
                    MailAction::Archive => Some(archive_dest.as_str()),
                    _ => None,
                },
            )
            .await;
    };
    let opposite = match action {
        MailAction::Read => Some("unread"),
        MailAction::Unread => Some("read"),
        MailAction::Star => Some("unstar"),
        MailAction::Unstar => Some("star"),
        _ => None,
    };
    if let Some(opposite) = opposite {
        let _ = sqlx::query(
            "DELETE FROM pending_actions WHERE account_id=? AND mailbox_name=? AND uid=? AND action=?")
            .bind(acc_id).bind(mailbox).bind(uid).bind(opposite)
            .execute(pool).await;
        queue().await;
        let _ = sqlx::query(
            "UPDATE pending_actions SET next_attempt_at=CAST(strftime('%s','now') AS INTEGER)+120 WHERE account_id=? AND mailbox_name=? AND uid=? AND action=?")
            .bind(acc_id).bind(mailbox).bind(uid).bind(action.as_str())
            .execute(pool).await;
    }
    match lease(&lanes().actions, &acc).await {
        Ok(mut lease) => {
            let sess = lease.sess();
            let r = match action {
                MailAction::Read | MailAction::Unread => {
                    email_core::set_message_flag(
                        sess,
                        mailbox,
                        uid as u32,
                        "\\Seen",
                        action == MailAction::Read,
                    )
                    .await
                }
                MailAction::Star | MailAction::Unstar => {
                    email_core::set_message_flag(
                        sess,
                        mailbox,
                        uid as u32,
                        "\\Flagged",
                        action == MailAction::Star,
                    )
                    .await
                }
                MailAction::Delete => email_core::delete_message(sess, mailbox, uid as u32).await,
                MailAction::Archive => {
                    email_core::move_message(sess, mailbox, &archive_dest, uid as u32).await
                }
            };
            if r.is_err() {
                lease.mark_broken();
                queue().await;
                let _ = sqlx::query(
                    "UPDATE pending_actions SET next_attempt_at=NULL WHERE account_id=? AND mailbox_name=? AND uid=? AND action=?")
                    .bind(acc_id).bind(mailbox).bind(uid).bind(action.as_str())
                    .execute(pool).await;
                emit(ui, ctx, Ev::Info("Offline — action queued".into()));
            } else if opposite.is_some() {
                let _ = sqlx::query(
                    "UPDATE pending_actions SET next_attempt_at=CAST(strftime('%s','now') AS INTEGER)+120 WHERE account_id=? AND mailbox_name=? AND uid=? AND action=?")
                    .bind(acc_id).bind(mailbox).bind(uid).bind(action.as_str())
                    .execute(pool).await;
            } else {
                let _ = sqlx::query(
                    "DELETE FROM pending_actions WHERE account_id=? AND mailbox_name=? AND uid=? AND action=?")
                    .bind(acc_id).bind(mailbox).bind(uid).bind(action.as_str())
                    .execute(pool).await;
            }
        }
        Err(_) => {
            queue().await;
            emit(ui, ctx, Ev::Info("Offline — action queued".into()));
        }
    }
}
