//! Pooled IMAP sessions. TLS+LOGIN is the dominant latency cost, so we keep
//! authenticated connections alive and reuse them.
//!
//! Three lanes so bulk work can never block the reader:
//!   interactive -> Open        (user is waiting)
//!   actions     -> flag writes / moves
//!   bulk        -> SyncNow / Snippets / Backfill
//! IMAP cannot multiplex on one connection, so each lane serialises via mutex.
//! A lease marked broken is evicted on drop, forcing a fresh login next time.
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use storage::models::Account;
use tokio::sync::{Mutex, MutexGuard};

pub type ImapSession = async_imap::Session<email_core::ImapStream>;

/// A session plus the mailbox it currently has open. Re-SELECTing an already
/// selected mailbox makes the server re-scan and re-emit all untagged data.
pub struct Pooled {
    pub sess: ImapSession,
    pub selected: Option<String>,
    pub rw: bool,
}

pub type Map = Arc<Mutex<HashMap<String, Pooled>>>;

pub const SYNC_BATCH: u32 = 300;
pub const NET_TIMEOUT: Duration = Duration::from_secs(25);
pub const BODY_TIMEOUT: Duration = Duration::from_secs(45);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Lanes {
    pub interactive: Map,
    pub actions: Map,
    pub bulk: Map,
}

static LANES: OnceLock<Lanes> = OnceLock::new();
pub fn lanes() -> &'static Lanes {
    LANES.get_or_init(Lanes::default)
}

pub struct Lease<'a> {
    guard: MutexGuard<'a, HashMap<String, Pooled>>,
    key: String,
    broken: bool,
}

impl<'a> Lease<'a> {
    pub fn sess(&mut self) -> &mut ImapSession {
        &mut self
            .guard
            .get_mut(&self.key)
            .expect("leased session present")
            .sess
    }
    pub fn selected(&self) -> Option<String> {
        self.guard.get(&self.key).and_then(|p| p.selected.clone())
    }
    pub fn is_rw(&self) -> bool {
        self.guard.get(&self.key).map(|p| p.rw).unwrap_or(false)
    }
    fn set_selected(&mut self, m: String, rw: bool) {
        if let Some(p) = self.guard.get_mut(&self.key) {
            p.selected = Some(m);
            p.rw = rw;
        }
    }
    pub fn mark_broken(&mut self) {
        self.broken = true;
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if self.broken {
            self.guard.remove(&self.key);
        }
    }
}

pub async fn lease<'a>(map: &'a Map, acc: &Account) -> Result<Lease<'a>, String> {
    let t = std::time::Instant::now();
    let mut guard = map.lock().await;
    let waited = t.elapsed().as_millis();
    if !guard.contains_key(&acc.id) {
        let s = match tokio::time::timeout(CONNECT_TIMEOUT, super::session::imap_session(acc)).await
        {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                return Err(format!(
                    "IMAP connect timed out after {}s (DNS, network, or keyring).",
                    CONNECT_TIMEOUT.as_secs()
                ));
            }
        };
        guard.insert(
            acc.id.clone(),
            Pooled {
                sess: s,
                selected: None,
                rw: false,
            },
        );
    }
    tracing::info!(
        "lease: queue {waited}ms, total {}ms",
        t.elapsed().as_millis()
    );
    Ok(Lease {
        guard,
        key: acc.id.clone(),
        broken: false,
    })
}

/// Open `mailbox` only if it isn't already current on this session.
/// `rw=false` uses EXAMINE (read-only, no \Recent side effects, cheaper).
pub async fn ensure(lease: &mut Lease<'_>, mailbox: &str, rw: bool) -> Result<(), String> {
    if lease.selected().as_deref() == Some(mailbox) && (lease.is_rw() || !rw) {
        return Ok(());
    }
    let t = std::time::Instant::now();
    let res = if rw {
        lease.sess().select(mailbox).await.map(|_| ())
    } else {
        lease.sess().examine(mailbox).await.map(|_| ())
    };
    match res {
        Ok(_) => {
            lease.set_selected(mailbox.to_string(), rw);
            tracing::info!(
                "{} {mailbox}: {}ms",
                if rw { "select" } else { "examine" },
                t.elapsed().as_millis()
            );
            Ok(())
        }
        Err(e) => {
            lease.mark_broken();
            Err(e.to_string())
        }
    }
}

pub async fn evict(acc_id: &str) {
    lanes().interactive.lock().await.remove(acc_id);
    lanes().actions.lock().await.remove(acc_id);
    lanes().bulk.lock().await.remove(acc_id);
}
