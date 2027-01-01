//! Background loops: IMAP IDLE sync manager, outbox (10s undo-send, retry cap 5),
//! offline action retry, CalDAV/CardDAV, pruner + blob GC.
use super::dav_parse;
use super::events::{CalendarView, ContactBookView, ContactView, Ev, EventView};
use super::pool::{lanes, lease};
use super::{WorkerMap, mime, session};
use email_core::oauth::{Credentials, FileStore};
use email_core::sync_worker::{SyncCommand, SyncEvent, SyncWorker};
use sqlx::SqlitePool;
use std::collections::HashSet;
use storage::blob::BlobStore;
use storage::models::Account;
use storage::repository::*;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{Duration, sleep};

fn emit(ui: &std::sync::mpsc::Sender<Ev>, ctx: &egui::Context, ev: Ev) {
    let _ = ui.send(ev);
    ctx.request_repaint();
}

pub async fn insert_header(
    pool: &SqlitePool,
    acc: &str,
    mailbox: &str,
    h: &email_core::MessageHeader,
) -> Result<bool, String> {

    let flags: Vec<String> = h.flags.iter().map(|f| format!("{f:?}")).collect();
    let fj = serde_json::to_string(&flags).unwrap_or_else(|_| "[]".into());
    let ts = h
        .date
        .as_deref()
        .and_then(|d| chrono::DateTime::parse_from_rfc2822(d).ok())
        .map(|d| d.timestamp());
    let refs = serde_json::to_string(&h.references).unwrap_or_else(|_| "[]".into());
    let snippet = mime::clean_snippet(h.snippet.as_deref());
    let before: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM messages WHERE account_id=? AND mailbox_name=? AND uid=?")
        .bind(acc).bind(mailbox).bind(h.uid as i32)
        .fetch_optional(pool).await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO messages (account_id, mailbox_name, uid, subject, sender, date, date_timestamp, flags, size, has_attachments, snippet, blob_hash, attachment_names, message_id, in_reply_to, references_json, thread_id, thread_subject)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(account_id, mailbox_name, uid) DO UPDATE SET
           subject=excluded.subject, sender=excluded.sender, date=excluded.date,
           date_timestamp=excluded.date_timestamp,
           flags=CASE WHEN EXISTS (
             SELECT 1 FROM pending_actions
             WHERE account_id=messages.account_id
               AND mailbox_name=messages.mailbox_name
               AND uid=messages.uid
               AND action IN ('read','unread','star','unstar')
           ) THEN messages.flags ELSE excluded.flags END,
           size=excluded.size,
           has_attachments=excluded.has_attachments, attachment_names=excluded.attachment_names,
           message_id=excluded.message_id, in_reply_to=excluded.in_reply_to,
           references_json=excluded.references_json, thread_id=excluded.thread_id,
           thread_subject=excluded.thread_subject WHERE ? = 0")
        .bind(acc).bind(mailbox).bind(h.uid as i32)
        .bind(&h.subject).bind(&h.from).bind(h.date.as_deref()).bind(ts)
        .bind(&fj).bind(h.size as i32).bind(h.attachment_names.is_some())
        .bind(snippet.as_deref()).bind::<Option<String>>(None).bind(h.attachment_names.as_deref())
        .bind(h.message_id.as_deref()).bind(h.in_reply_to.as_deref()).bind(&refs)
        .bind(&h.thread_id).bind(&h.thread_subject).bind(h.quarantined as i32)
        .execute(pool).await.map_err(|e| e.to_string())?;
    Ok(before.is_none())
}

pub fn spawn_all(
    pool: SqlitePool,
    blobs: BlobStore,
    ui: std::sync::mpsc::Sender<Ev>,
    ctx: egui::Context,
    map: WorkerMap,
) {
    {
        let (p, u, c, m) = (pool.clone(), ui.clone(), ctx.clone(), map.clone());
        tokio::spawn(async move {
            sleep(Duration::from_secs(2)).await;
            sync_manager(p, u, c, m).await;
        });
    }
    {
        let (p, u, c) = (pool.clone(), ui.clone(), ctx.clone());
        tokio::spawn(async move {
            sleep(Duration::from_secs(4)).await;
            outbox_loop(p, u, c).await;
        });
    }
    {
        let (p, u, c) = (pool.clone(), ui.clone(), ctx.clone());
        tokio::spawn(async move {
            sleep(Duration::from_secs(8)).await;
            action_loop(p, u, c).await;
        });
    }
    {
        let (p, u, c) = (pool.clone(), ui.clone(), ctx.clone());
        tokio::spawn(async move {
            sleep(Duration::from_secs(20)).await;
            dav_loop(p, u, c).await;
        });
    }
    {
        let (p, b) = (pool.clone(), blobs.clone());
        tokio::spawn(async move {
            sleep(Duration::from_secs(90)).await;
            maintenance(p, b).await;
        });
    }
}

async fn sync_manager(
    pool: SqlitePool,
    ui: std::sync::mpsc::Sender<Ev>,
    ctx: egui::Context,
    map: WorkerMap,
) {
    loop {
        let accounts = AccountRepository::new(&pool)
            .list_all()
            .await
            .unwrap_or_default();
        let ids: HashSet<String> = accounts.iter().map(|a| a.id.clone()).collect();
        {
            let mut w = map.lock().unwrap();
            w.retain(|id, (tx, handle)| {
                if handle.is_finished() {
                    tracing::warn!("sync worker for {id} finished, respawning");
                    let _ = tx.try_send(SyncCommand::Shutdown);
                    false
                } else if ids.contains(id) {
                    true
                } else {
                    let _ = tx.try_send(SyncCommand::Shutdown);
                    handle.abort();
                    false
                }
            });
        }
        for acc in accounts {
            if map.lock().unwrap().contains_key(&acc.id) {
                continue;
            }
            let creds: Credentials<FileStore> = if acc.auth_method == "oauth2" {
                match Credentials::oauth2(
                    acc.email.clone(),
                    acc.id.clone(),
                    acc.oauth_client_id.clone().unwrap_or_default(),
                    acc.oauth_client_secret.clone().unwrap_or_default(),
                    acc.oauth_token_url.clone().unwrap_or_default(),
                ) {
                    Ok(c) => c,
                    Err(_) => continue,
                }
            } else {
                match session::get_password(&acc.id, "imap") {
                    Ok(pw) => Credentials::Password {
                        full_name: "User".into(),
                        email: acc.email.clone(),
                        password: zeroize::Zeroizing::new(pw),
                    },
                    Err(_) => continue,
                }
            };
            // One pooled connection, one LIST. This previously opened two
            // throwaway sessions and ran LIST twice for the same account.
            let mb_list = match lease(&lanes().bulk, &acc).await {
                Ok(mut l) => email_core::list_mailboxes(l.sess())
                    .await
                    .unwrap_or_default(),
                Err(_) => vec![],
            };
            let inbox = mb_list
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case("INBOX"))
                .map(|m| m.name.clone())
                .unwrap_or_else(|| "INBOX".into());
            let _ = MailboxRepository::new(&pool)
                .upsert(&acc.id, &inbox, Some("/"), &[])
                .await;
            for mb in mb_list {
                let attrs: Vec<String> = mb.attributes.iter().map(|a| format!("{a:?}")).collect();
                let _ = MailboxRepository::new(&pool)
                    .upsert(&acc.id, &mb.name, mb.delimiter.as_deref(), &attrs)
                    .await;
            }
            let (cmd_tx, cmd_rx) = mpsc::channel(10);
            let (ev_tx, _) = broadcast::channel(128);
            let mut ev_rx = ev_tx.subscribe();
            let worker = SyncWorker::new(
                creds,
                acc.imap_host.clone(),
                acc.imap_port as u16,
                inbox.clone(),
                cmd_rx,
                ev_tx,
                acc.sync_window.clone(),
            );
            let handle = tokio::spawn(worker.run());
            let ack_tx = cmd_tx.clone();
            map.lock().unwrap().insert(acc.id.clone(), (cmd_tx, handle));

            let (p, u, c, acc_id, mb) = (
                pool.clone(),
                ui.clone(),
                ctx.clone(),
                acc.id.clone(),
                inbox.clone(),
            );
            tokio::spawn(async move {
                loop {
                    let event = match ev_rx.recv().await {
                        Ok(e) => e,
                        Err(broadcast::error::RecvError::Lagged(n)) => {
                            tracing::warn!("sync listener lagged by {n}, skipping ahead");
                            continue;
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    };
                    match event {
                        SyncEvent::NewMessages { headers, initial, batch, highest } => {
                            let mut n = 0usize;
                            let mut ack_up_to = headers
                                .first()
                                .map(|h| h.uid.saturating_sub(1))
                                .unwrap_or(0);
                            for h in &headers {
                                match insert_header(&p, &acc_id, &mb, h).await {
                                    Ok(inserted) => {
                                        if inserted {
                                            n += 1;
                                        }
                                        ack_up_to = h.uid;
                                    }
                                    Err(_) => {
                                        tracing::warn!(
                                            "sync {mb}: insert uid {} failed, ack stops at {ack_up_to}",
                                            h.uid
                                        );
                                        break;
                                    }
                                }
                            }
                            ack_up_to = ack_up_to.min(highest);
                            let _ = ack_tx
                                .send(SyncCommand::Persisted { batch, up_to: ack_up_to })
                                .await;
                            tracing::info!("sync {mb}: ack batch {batch} up_to {ack_up_to}");
                            tracing::info!(
                                "sync {mb}: {} fetched, {n} inserted, initial={initial}",
                                headers.len()
                            );
                            if initial || n > 0 {
                                emit(
                                    &u,
                                    &c,
                                    Ev::NewMail {
                                        account: acc_id.clone(),
                                        mailbox: mb.clone(),
                                        count: if initial { 0 } else { n },
                                    },
                                );
                            }
                        }
                        SyncEvent::StateSync(updates) => {
                            if updates.is_empty() {
                                continue;
                            }
                            let min_uid = updates.iter().map(|(u, _)| *u).min().unwrap_or(1);
                            let server: HashSet<u32> = updates.iter().map(|(u, _)| *u).collect();
                            let local: Vec<(i32, String)> = sqlx::query_as(
                                "SELECT uid, flags FROM messages WHERE account_id=? AND mailbox_name=?")
                                .bind(&acc_id).bind(&mb).fetch_all(&p).await.unwrap_or_default();
                            let pending_flags: HashSet<u32> = sqlx::query_scalar(
                                "SELECT uid FROM pending_actions WHERE account_id=? AND mailbox_name=? AND action IN ('read','unread','star','unstar')")
                                .bind(&acc_id).bind(&mb).fetch_all(&p).await.unwrap_or_default()
                                .into_iter().map(|u: i32| u as u32).collect();
                            for (uid, flags) in &updates {
                                if pending_flags.contains(uid) {
                                    continue;
                                }
                                let fj = serde_json::to_string(
                                    &flags.iter().map(|f| format!("{f:?}")).collect::<Vec<_>>(),
                                )
                                .unwrap_or_else(|_| "[]".into());
                                if let Some((_, lf)) = local.iter().find(|(u, _)| *u as u32 == *uid)
                                {
                                    if lf != &fj {
                                        let _ = sqlx::query("UPDATE messages SET flags=? WHERE account_id=? AND mailbox_name=? AND uid=?")
                                            .bind(&fj).bind(&acc_id).bind(&mb).bind(*uid as i32).execute(&p).await;
                                    }
                                }
                            }
                            // Only delete inside the fetched window (fixes the Tauri-era bug).
                            for (uid, _) in &local {
                                if *uid as u32 >= min_uid && !server.contains(&(*uid as u32)) {
                                    let _ = sqlx::query("DELETE FROM messages WHERE account_id=? AND mailbox_name=? AND uid=?")
                                        .bind(&acc_id).bind(&mb).bind(uid).execute(&p).await;
                                }
                            }
                            emit(
                                &u,
                                &c,
                                Ev::NewMail {
                                    account: acc_id.clone(),
                                    mailbox: mb.clone(),
                                    count: 0,
                                },
                            );
                        }
                        SyncEvent::Connected => emit(
                            &u,
                            &c,
                            Ev::SyncStatus {
                                account: acc_id.clone(),
                                connected: true,
                            },
                        ),
                        SyncEvent::Disconnected(_) => emit(
                            &u,
                            &c,
                            Ev::SyncStatus {
                                account: acc_id.clone(),
                                connected: false,
                            },
                        ),
                        SyncEvent::Error(e) => tracing::warn!("sync: {e}"),
                        SyncEvent::SyncComplete => {}
                    }
                }
            });
        }
        sleep(Duration::from_secs(20)).await;
    }
}

fn pick_mailbox(boxes: &[(String, String)], attr: &str, leaves: &[&str]) -> Option<String> {
    let usable: Vec<&(String, String)> = boxes
        .iter()
        .filter(|(_, attrs)| !attrs.to_lowercase().contains("noselect"))
        .collect();
    if let Some((name, _)) = usable
        .iter()
        .find(|(_, attrs)| attrs.to_lowercase().contains(attr))
    {
        return Some(name.clone());
    }
    if let Some((name, _)) = usable
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(leaves[0]))
    {
        return Some(name.clone());
    }
    usable
        .iter()
        .find(|(name, _)| {
            let leaf = name
                .rsplit(|c| c == '/' || c == '.')
                .next()
                .unwrap_or(name)
                .trim()
                .to_lowercase();
            leaves.contains(&leaf.as_str())
        })
        .map(|(name, _)| name.clone())
}

fn pick_sent(boxes: &[(String, String)]) -> Option<String> {
    pick_mailbox(
        boxes,
        "sent",
        &["sent", "sent mail", "sent items", "sent messages"],
    )
}

pub(crate) fn pick_archive(boxes: &[(String, String)]) -> Option<String> {
    pick_mailbox(boxes, "archive", &["archive", "all mail"])
}

async fn archive_mailbox(pool: &SqlitePool, account_id: &str) -> Option<String> {
    let boxes: Vec<(String, String)> = MailboxRepository::new(pool)
        .list_for_account(account_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.name, m.attributes))
        .collect();
    if boxes.is_empty() {
        return Some("Archive".to_string());
    }
    pick_archive(&boxes)
}

async fn sent_mailbox(pool: &SqlitePool, account_id: &str) -> Option<String> {
    let boxes: Vec<(String, String)> = MailboxRepository::new(pool)
        .list_for_account(account_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.name, m.attributes))
        .collect();
    if boxes.is_empty() {
        return Some("Sent".to_string());
    }
    pick_sent(&boxes)
}

fn send_permanent(err: &str) -> bool {
    let e = err.to_lowercase();
    e.contains("invalid to address")
        || e.contains("invalid from address")
        || e.contains("invalid envelope")
        || e.contains("no recipients")
        || e.contains("account not found")
}

async fn outbox_loop(pool: SqlitePool, ui: std::sync::mpsc::Sender<Ev>, ctx: egui::Context) {
    loop {
        let repo = OutboxRepository::new(&pool);
        for msg in repo.claim_due(10).await.unwrap_or_default() {
            emit(&ui, &ctx, Ev::SendStarted(msg.id));
            let acc = match AccountRepository::new(&pool)
                .get_by_id(&msg.account_id)
                .await
            {
                Ok(Some(a)) => a,
                _ => {
                    let err = "Account not found".to_string();
                    let _ = repo.mark_permanent_failed(msg.id, &err).await;
                    emit(
                        &ui,
                        &ctx,
                        Ev::SendFailed {
                            err,
                            final_fail: true,
                        },
                    );
                    continue;
                }
            };
            let to: Vec<String> = serde_json::from_str(&msg.envelope_to).unwrap_or_default();
            if to.is_empty() {
                let err = "No recipients".to_string();
                let _ = repo.mark_permanent_failed(msg.id, &err).await;
                emit(
                    &ui,
                    &ctx,
                    Ev::SendFailed {
                        err,
                        final_fail: true,
                    },
                );
                continue;
            }
            match session::smtp_send(&acc, &msg.envelope_from, &to, &msg.raw_mime).await {
                Ok(_) => {
                    let _ = repo.mark_sent(msg.id).await;
                    let saved = match sent_mailbox(&pool, &acc.id).await {
                        Some(mailbox) => match session::imap_session(&acc).await {
                            Ok(mut sess) => email_core::append_message(
                                &mut sess,
                                &mailbox,
                                &msg.raw_mime,
                                &["\\Seen"],
                            )
                            .await
                            .is_ok(),
                            Err(_) => false,
                        },
                        None => false,
                    };
                    if !saved {
                        emit(
                            &ui,
                            &ctx,
                            Ev::Info("Sent, but saving to Sent failed".into()),
                        );
                    }
                    emit(&ui, &ctx, Ev::Sent(msg.id));
                }
                Err(e) => {
                    let final_fail = if send_permanent(&e) {
                        let _ = repo.mark_permanent_failed(msg.id, &e).await;
                        true
                    } else {
                        let retry = repo
                            .mark_failed(msg.id, &e)
                            .await
                            .unwrap_or(msg.retry_count + 1);
                        retry >= 5
                    };
                    emit(&ui, &ctx, Ev::SendFailed { err: e, final_fail });
                }
            }
        }
        sleep(Duration::from_secs(2)).await;
    }
}

async fn action_loop(pool: SqlitePool, ui: std::sync::mpsc::Sender<Ev>, ctx: egui::Context) {
    loop {
        let pr = PendingActionRepository::new(&pool);
        let mut attempted = false;
        for acc in AccountRepository::new(&pool)
            .list_all()
            .await
            .unwrap_or_default()
        {
            let actions = pr.due_actions(&acc.id).await.unwrap_or_default();
            if actions.is_empty() {
                continue;
            }
            let Ok(mut sess) = session::imap_session(&acc).await else {
                continue;
            };
            for a in actions {
                attempted = true;
                let r: Result<(), String> = match a.action.as_str() {
                    "read" | "unread" => email_core::set_message_flag(
                        &mut sess,
                        &a.mailbox_name,
                        a.uid as u32,
                        "\\Seen",
                        a.action == "read",
                    )
                    .await
                    .map_err(|e| e.to_string()),
                    "star" | "unstar" => email_core::set_message_flag(
                        &mut sess,
                        &a.mailbox_name,
                        a.uid as u32,
                        "\\Flagged",
                        a.action == "star",
                    )
                    .await
                    .map_err(|e| e.to_string()),
                    "delete" => {
                        email_core::delete_message(&mut sess, &a.mailbox_name, a.uid as u32)
                            .await
                            .map_err(|e| e.to_string())
                    }
                    "archive" => {
                        let dest = match &a.dest_mailbox {
                            Some(d) if d != "Archive" => Some(d.clone()),
                            _ => archive_mailbox(&pool, &acc.id).await,
                        };
                        match dest {
                            Some(d) => email_core::move_message(
                                &mut sess,
                                &a.mailbox_name,
                                &d,
                                a.uid as u32,
                            )
                            .await
                            .map_err(|e| e.to_string()),
                            None => Err("No Archive folder found".to_string()),
                        }
                    }
                    "move" => match &a.dest_mailbox {
                        Some(d) => {
                            email_core::move_message(&mut sess, &a.mailbox_name, d, a.uid as u32)
                                .await
                                .map_err(|e| e.to_string())
                        }
                        None => Err("Move action has no destination".to_string()),
                    },
                    other => Err(format!("Unknown action {other}")),
                };
                match r {
                    Ok(()) => {
                        let _ = pr.delete_action(a.id).await;
                    }
                    Err(e) => {
                        let retry = pr
                            .mark_action_failed(a.id, &e)
                            .await
                            .unwrap_or(a.retry_count + 1);
                        if retry >= 10 {
                            emit(
                                &ui,
                                &ctx,
                                Ev::Error(format!("{} failed permanently: {e}", a.action)),
                            );
                        }
                        break;
                    }
                }
            }
        }
        sleep(Duration::from_secs(if attempted { 5 } else { 30 })).await;
    }
}

async fn discover_dav(domain: &str, service: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let wk = format!("https://{domain}/.well-known/{service}");
    if let Ok(r) = client.get(&wk).send().await {
        let fin = r.url().to_string();
        let s = r.status().as_u16();
        if fin != wk || s == 200 || s == 401 || s == 405 {
            return Some(fin);
        }
    }
    for u in [
        format!("https://{service}.{domain}"),
        format!("https://dav.{domain}"),
    ] {
        if let Ok(r) = client.get(&u).send().await {
            let s = r.status().as_u16();
            if s == 200 || s == 401 || s == 405 {
                return Some(u);
            }
        }
    }
    None
}

pub async fn dav_data(
    pool: &SqlitePool,
    account: &str,
) -> (
    Vec<CalendarView>,
    Vec<EventView>,
    Vec<ContactBookView>,
    Vec<ContactView>,
) {
    let cal_repo = CalendarRepository::new(pool);
    let contact_repo = ContactRepository::new(pool);
    let mut calendars = Vec::new();
    let mut events = Vec::new();
    for cal in cal_repo
        .get_calendars_for_account(account)
        .await
        .unwrap_or_default()
    {
        calendars.push(CalendarView {
            id: cal.id,
            name: if cal.display_name.trim().is_empty() {
                "Calendar".to_string()
            } else {
                cal.display_name.clone()
            },
            url: cal.url.clone(),
        });
        for e in cal_repo
            .get_events_for_calendar(cal.id)
            .await
            .unwrap_or_default()
        {
            if e.ical_data.trim().is_empty() {
                continue;
            }
            let p = dav_parse::parse_event(&e.ical_data);
            events.push(EventView {
                id: e.id,
                calendar_id: cal.id,
                calendar_name: calendars.last().map(|c| c.name.clone()).unwrap_or_default(),
                uid: e.uid,
                etag: e.etag,
                url: e.url,
                summary: p.summary,
                start: p.start,
                end: p.end,
                all_day: p.all_day,
                location: p.location,
                description: p.description,
                recurring: p.recurring,
                raw: e.ical_data,
            });
        }
    }
    let mut books = Vec::new();
    let mut contacts = Vec::new();
    for book in contact_repo
        .get_address_books_for_account(account)
        .await
        .unwrap_or_default()
    {
        books.push(ContactBookView {
            id: book.id,
            name: if book.display_name.trim().is_empty() {
                "Contacts".to_string()
            } else {
                book.display_name.clone()
            },
            url: book.url.clone(),
        });
        for c in contact_repo
            .get_contacts_for_address_book(book.id)
            .await
            .unwrap_or_default()
        {
            if c.vcard_data.trim().is_empty() {
                continue;
            }
            let p = dav_parse::parse_contact(&c.vcard_data);
            contacts.push(ContactView {
                id: c.id,
                book_id: book.id,
                book_name: books.last().map(|b| b.name.clone()).unwrap_or_default(),
                uid: c.uid,
                etag: c.etag,
                url: c.url,
                name: p.name,
                emails: p.emails,
                phones: p.phones,
                org: p.org,
                note: p.note,
                raw: c.vcard_data,
            });
        }
    }
    (calendars, events, books, contacts)
}

fn dav_domain(acc: &Account) -> String {
    acc.email
        .split('@')
        .nth(1)
        .unwrap_or(&acc.imap_host)
        .to_string()
}

async fn dav_password(acc: &Account) -> Result<String, String> {
    let id = acc.id.clone();
    tokio::task::spawn_blocking(move || session::get_password(&id, "imap"))
        .await
        .map_err(|e| format!("Keyring task failed: {e}"))?
        .map_err(|_| "No stored password for this account.".to_string())
}

fn absolutize(base: &str, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        return url.to_string();
    }
    if let Some(path) = url.strip_prefix('/') {
        let mut parts = base.splitn(4, '/');
        let scheme = parts.next().unwrap_or("https:");
        let _empty = parts.next();
        let host = parts.next().unwrap_or("");
        if !host.is_empty() {
            return format!("{scheme}//{host}/{path}");
        }
    }
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        url.trim_start_matches('/')
    )
}

fn dav_missing_message(domain: &str, kind: &str) -> String {
    if domain == "gmail.com" || domain == "googlemail.com" {
        "Gmail calendar and contacts need Google OAuth for DAV, which is not wired yet".to_string()
    } else {
        format!("No {kind} server found for {domain}")
    }
}

pub async fn dav_sync_account(pool: &SqlitePool, acc: &Account) -> Result<String, String> {
    let domain = dav_domain(acc);
    let pw = dav_password(acc).await?;
    let mut errors: Vec<String> = Vec::new();
    let mut synced_any = false;

    match discover_dav(&domain, "caldav").await {
        None => errors.push(dav_missing_message(&domain, "CalDAV")),
        Some(url) => match caldav::CalDavClient::new(&url, &acc.email, &pw) {
            Err(e) => errors.push(format!("CalDAV: {e}")),
            Ok(client) => {
                let engine = caldav::SyncEngine::new(client);
                let repo = CalendarRepository::new(pool);
                match engine.discover_full_chain(&url).await {
                    Err(e) => errors.push(format!("CalDAV discovery failed: {e}")),
                    Ok(cals) if cals.is_empty() => {
                        errors.push("CalDAV server returned no calendars".to_string())
                    }
                    Ok(cals) => {
                        for c in cals {
                            let old = repo
                                .get_calendars_for_account(&acc.id)
                                .await
                                .ok()
                                .and_then(|v| v.into_iter().find(|x| x.url == c.url))
                                .and_then(|x| x.sync_token);
                            match engine.sync_collection(&c, old.as_deref()).await {
                                Err(e) => errors.push(format!("Calendar {}: {e}", c.display_name)),
                                Ok((changed, deleted, token)) => {
                                    synced_any = true;
                                    let id = repo
                                        .upsert_calendar(
                                            &acc.id,
                                            &c.url,
                                            &c.display_name,
                                            c.ctag.as_deref(),
                                            Some(&token),
                                        )
                                        .await
                                        .map(|x| x.id)
                                        .unwrap_or(0);
                                    for e in changed {
                                        let _ = repo
                                            .upsert_event(
                                                id,
                                                &e.uid,
                                                &e.etag,
                                                &e.url,
                                                &e.ical_data,
                                                None,
                                            )
                                            .await;
                                    }
                                    for h in deleted {
                                        let _ = repo.delete_event_by_url(id, &h).await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    }

    match discover_dav(&domain, "carddav").await {
        None => errors.push(dav_missing_message(&domain, "CardDAV")),
        Some(url) => match carddav::CardDavClient::new(&url, &acc.email, &pw) {
            Err(e) => errors.push(format!("CardDAV: {e}")),
            Ok(client) => {
                let engine = carddav::SyncEngine::new(client);
                let repo = ContactRepository::new(pool);
                match engine.discover_full_chain(&url).await {
                    Err(e) => errors.push(format!("CardDAV discovery failed: {e}")),
                    Ok(books) if books.is_empty() => {
                        errors.push("CardDAV server returned no address books".to_string())
                    }
                    Ok(books) => {
                        for b in books {
                            let old = repo
                                .get_address_books_for_account(&acc.id)
                                .await
                                .ok()
                                .and_then(|v| v.into_iter().find(|x| x.url == b.url))
                                .and_then(|x| x.sync_token);
                            match engine.sync_collection(&b, old.as_deref()).await {
                                Err(e) => {
                                    errors.push(format!("Address book {}: {e}", b.display_name))
                                }
                                Ok((changed, deleted, token)) => {
                                    synced_any = true;
                                    let id = repo
                                        .upsert_address_book(
                                            &acc.id,
                                            &b.url,
                                            &b.display_name,
                                            b.ctag.as_deref(),
                                            Some(&token),
                                        )
                                        .await
                                        .map(|x| x.id)
                                        .unwrap_or(0);
                                    for c in changed {
                                        let _ = repo
                                            .upsert_contact(
                                                id,
                                                &c.uid,
                                                &c.etag,
                                                &c.url,
                                                &c.vcard_data,
                                                None,
                                            )
                                            .await;
                                    }
                                    for h in deleted {
                                        let _ = repo.delete_contact_by_url(id, &h).await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    }

    errors.dedup();
    if synced_any {
        let (cals, events, books, contacts) = dav_data(pool, &acc.id).await;
        let mut msg = format!(
            "Synced {} calendar(s) · {} event(s) · {} address book(s) · {} contact(s)",
            cals.len(),
            events.len(),
            books.len(),
            contacts.len()
        );
        if !errors.is_empty() {
            msg.push_str(" · ");
            msg.push_str(&errors.join("; "));
        }
        Ok(msg)
    } else if errors.is_empty() {
        Err("Calendar/contacts sync found nothing to sync.".to_string())
    } else {
        Err(errors.join("; "))
    }
}

fn new_dav_uid() -> String {
    format!(
        "littmaily-{}-{:x}",
        chrono::Utc::now().timestamp_millis(),
        rand::random::<u64>()
    )
}

fn dav_write_error(kind: &str, err: String) -> String {
    if err.contains("412") {
        format!("{kind} changed on the server. Sync and try again.")
    } else if err.contains("401") || err.contains("403") {
        format!(
            "{kind} save was rejected ({err}). This provider may need OAuth or an app password for DAV."
        )
    } else {
        format!("{kind} save failed: {err}")
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn dav_save_event(
    pool: &SqlitePool,
    acc: &Account,
    calendar_id: i64,
    calendar_url: &str,
    uid: Option<String>,
    etag: Option<String>,
    url: Option<String>,
    raw: Option<String>,
    summary: &str,
    start: i64,
    end: i64,
    all_day: bool,
    location: &str,
    description: &str,
) -> Result<String, String> {
    let uid = uid.unwrap_or_else(new_dav_uid);
    let body = match raw.as_deref() {
        Some(raw) => dav_parse::update_event(
            raw,
            &uid,
            summary,
            start,
            end,
            all_day,
            location,
            description,
        ),
        None => dav_parse::build_event(&uid, summary, start, end, all_day, location, description),
    };
    let target =
        url.unwrap_or_else(|| format!("{}/{}.ics", calendar_url.trim_end_matches('/'), uid));
    let domain = dav_domain(acc);
    let base = discover_dav(&domain, "caldav")
        .await
        .ok_or_else(|| format!("No CalDAV server found for {domain}"))?;
    let pw = dav_password(acc).await?;
    let client = caldav::CalDavClient::new(&base, &acc.email, &pw)
        .map_err(|e| dav_write_error("Event", e.to_string()))?;
    let match_etag = etag.as_deref().filter(|e| *e != "local");
    client
        .put(&absolutize(&base, &target), &body, match_etag)
        .await
        .map_err(|e| dav_write_error("Event", e.to_string()))?;
    let _ = CalendarRepository::new(pool)
        .upsert_event(
            calendar_id,
            &uid,
            etag.as_deref().unwrap_or("local"),
            &target,
            &body,
            None,
        )
        .await;
    let _ = dav_sync_account(pool, acc).await;
    Ok("Event saved".to_string())
}

pub async fn dav_delete_event(
    pool: &SqlitePool,
    acc: &Account,
    calendar_id: i64,
    url: &str,
    etag: &str,
) -> Result<String, String> {
    let domain = dav_domain(acc);
    let base = discover_dav(&domain, "caldav")
        .await
        .ok_or_else(|| format!("No CalDAV server found for {domain}"))?;
    let pw = dav_password(acc).await?;
    let client = caldav::CalDavClient::new(&base, &acc.email, &pw)
        .map_err(|e| dav_write_error("Event", e.to_string()))?;
    let match_etag = if etag == "local" { None } else { Some(etag) };
    match client.delete(&absolutize(&base, url), match_etag).await {
        Ok(()) => {}
        Err(e) if e.to_string().contains("404") => {}
        Err(e) => return Err(dav_write_error("Event", e.to_string())),
    }
    let _ = CalendarRepository::new(pool)
        .delete_event_by_url(calendar_id, url)
        .await;
    let _ = dav_sync_account(pool, acc).await;
    Ok("Event deleted".to_string())
}

#[allow(clippy::too_many_arguments)]
pub async fn dav_save_contact(
    pool: &SqlitePool,
    acc: &Account,
    book_id: i64,
    book_url: &str,
    uid: Option<String>,
    etag: Option<String>,
    url: Option<String>,
    raw: Option<String>,
    name: &str,
    emails: &[String],
    phones: &[String],
    org: &str,
    note: &str,
) -> Result<String, String> {
    let uid = uid.unwrap_or_else(new_dav_uid);
    let body = match raw.as_deref() {
        Some(raw) => dav_parse::update_contact(raw, &uid, name, emails, phones, org, note),
        None => dav_parse::build_contact(&uid, name, emails, phones, org, note),
    };
    let target = url.unwrap_or_else(|| format!("{}/{}.vcf", book_url.trim_end_matches('/'), uid));
    let domain = dav_domain(acc);
    let base = discover_dav(&domain, "carddav")
        .await
        .ok_or_else(|| format!("No CardDAV server found for {domain}"))?;
    let pw = dav_password(acc).await?;
    let client = carddav::CardDavClient::new(&base, &acc.email, &pw)
        .map_err(|e| dav_write_error("Contact", e.to_string()))?;
    let match_etag = etag.as_deref().filter(|e| *e != "local");
    client
        .put(&absolutize(&base, &target), &body, match_etag)
        .await
        .map_err(|e| dav_write_error("Contact", e.to_string()))?;
    let _ = ContactRepository::new(pool)
        .upsert_contact(
            book_id,
            &uid,
            etag.as_deref().unwrap_or("local"),
            &target,
            &body,
            None,
        )
        .await;
    let _ = dav_sync_account(pool, acc).await;
    Ok("Contact saved".to_string())
}

pub async fn dav_delete_contact(
    pool: &SqlitePool,
    acc: &Account,
    book_id: i64,
    url: &str,
    etag: &str,
) -> Result<String, String> {
    let domain = dav_domain(acc);
    let base = discover_dav(&domain, "carddav")
        .await
        .ok_or_else(|| format!("No CardDAV server found for {domain}"))?;
    let pw = dav_password(acc).await?;
    let client = carddav::CardDavClient::new(&base, &acc.email, &pw)
        .map_err(|e| dav_write_error("Contact", e.to_string()))?;
    let match_etag = if etag == "local" { None } else { Some(etag) };
    match client.delete(&absolutize(&base, url), match_etag).await {
        Ok(()) => {}
        Err(e) if e.to_string().contains("404") => {}
        Err(e) => return Err(dav_write_error("Contact", e.to_string())),
    }
    let _ = ContactRepository::new(pool)
        .delete_contact_by_url(book_id, url)
        .await;
    let _ = dav_sync_account(pool, acc).await;
    Ok("Contact deleted".to_string())
}

async fn dav_loop(pool: SqlitePool, ui: std::sync::mpsc::Sender<Ev>, ctx: egui::Context) {
    loop {
        for acc in AccountRepository::new(&pool)
            .list_all()
            .await
            .unwrap_or_default()
        {
            if let Ok(message) = dav_sync_account(&pool, &acc).await {
                let (calendars, events, books, contacts) = dav_data(&pool, &acc.id).await;
                emit(
                    &ui,
                    &ctx,
                    Ev::DavData {
                        account: acc.id.clone(),
                        calendars,
                        events,
                        books,
                        contacts,
                    },
                );
                emit(
                    &ui,
                    &ctx,
                    Ev::DavStatus {
                        account: acc.id.clone(),
                        busy: false,
                        message,
                    },
                );
            }
        }
        sleep(Duration::from_secs(15 * 60)).await;
    }
}

async fn maintenance(pool: SqlitePool, blobs: BlobStore) {
    loop {
        let _ = sqlx::query("PRAGMA wal_checkpoint(PASSIVE);")
            .execute(&pool)
            .await;
        let mr = MessageRepository::new(&pool);
        for acc in AccountRepository::new(&pool)
            .list_all()
            .await
            .unwrap_or_default()
        {
            let days = match acc.sync_window.as_str() {
                "LAST_30_DAYS" => 30,
                "LAST_6_MONTHS" => 180,
                _ => continue,
            };
            let cutoff = chrono::Utc::now().timestamp() - days * 86400;
            let _ = mr.delete_older_than(&acc.id, cutoff).await;
        }
        if let Ok(hashes) = mr.list_all_blob_hashes().await {
            let _ = blobs.garbage_collect(&hashes).await;
        }
        sleep(Duration::from_secs(24 * 3600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::{pick_archive, pick_sent, send_permanent};

    #[test]
    fn sent_pick() {
        let gmail = vec![
            ("[Gmail]/All Mail".to_string(), "[]".to_string()),
            ("[Gmail]/Sent Mail".to_string(), "[\"\\Sent\"]".to_string()),
        ];
        assert_eq!(pick_sent(&gmail).as_deref(), Some("[Gmail]/Sent Mail"));

        let dovecot = vec![("INBOX.Sent Items".to_string(), "[]".to_string())];
        assert_eq!(pick_sent(&dovecot).as_deref(), Some("INBOX.Sent Items"));

        let noselect = vec![("Sent".to_string(), "[\"NoSelect\"]".to_string())];
        assert_eq!(pick_sent(&noselect), None);
        assert!(send_permanent("Invalid to address: bad"));
        assert!(!send_permanent("SMTP send failed: connection reset"));
    }

    #[test]
    fn archive_pick() {
        let gmail = vec![
            ("INBOX".to_string(), "[]".to_string()),
            ("[Gmail]/All Mail".to_string(), "[]".to_string()),
        ];
        assert_eq!(pick_archive(&gmail).as_deref(), Some("[Gmail]/All Mail"));
        let plain = vec![
            ("All Mail".to_string(), "[]".to_string()),
            ("Archive".to_string(), "[]".to_string()),
        ];
        assert_eq!(pick_archive(&plain).as_deref(), Some("Archive"));
    }
}
