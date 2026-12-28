//! IMAP operations that need PEEK semantics (no implicit \Seen side effect).
use crate::core::pool::{self, Lease};
use futures::StreamExt;

pub async fn fetch_body_peek(
    lease: &mut Lease<'_>,
    mailbox: &str,
    uid: u32,
) -> Result<Vec<u8>, String> {
    let t = std::time::Instant::now();
    pool::ensure(lease, mailbox, false).await?;
    let mut stream = lease
        .sess()
        .uid_fetch(uid.to_string(), "(BODY.PEEK[])")
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!("body: fetch command {}ms", t.elapsed().as_millis());
    while let Some(f) = stream.next().await {
        let f = f.map_err(|e| e.to_string())?;
        if let Some(b) = f.body() {
            return Ok(b.to_vec());
        }
    }
    Err("Message body not found on server".into())
}
