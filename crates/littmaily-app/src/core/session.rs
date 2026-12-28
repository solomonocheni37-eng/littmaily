//! Keyring + IMAP/SMTP session helpers (ported from the Tauri services).

use email_core::oauth::Credentials;
use storage::models::Account;

pub fn get_password(account_id: &str, service: &str) -> Result<String, String> {
    let e = keyring::Entry::new(service, account_id).map_err(|x| format!("Keychain init: {x}"))?;
    e.get_password()
        .map_err(|x| format!("Keychain access: {x}"))
}
pub fn set_password(account_id: &str, service: &str, pw: &str) -> Result<(), String> {
    let e = keyring::Entry::new(service, account_id).map_err(|x| format!("Keychain init: {x}"))?;
    e.set_password(pw)
        .map_err(|x| format!("Keychain write: {x}"))
}
pub fn delete_password(account_id: &str, service: &str) {
    if let Ok(e) = keyring::Entry::new(service, account_id) {
        let _ = e.delete_credential();
    }
}

pub async fn imap_session(
    acc: &Account,
) -> Result<async_imap::Session<email_core::ImapStream>, String> {
    if acc.auth_method == "oauth2" {
        let creds = Credentials::oauth2(
            acc.email.clone(),
            acc.id.clone(),
            acc.oauth_client_id.clone().unwrap_or_default(),
            acc.oauth_client_secret.clone().unwrap_or_default(),
            acc.oauth_token_url.clone().unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        email_core::connect_account(&acc.imap_host, acc.imap_port as u16, &creds)
            .await
            .map_err(|e| e.to_string())
    } else {
        // get_password is a BLOCKING Secret Service / D-Bus call. Running it on
        // a 2-worker runtime stalls every other command behind it.
        let t = std::time::Instant::now();
        let id = acc.id.clone();
        let pw = tokio::task::spawn_blocking(move || get_password(&id, "imap"))
            .await
            .map_err(|e| format!("keyring task: {e}"))??;
        tracing::info!("imap: keyring {}ms", t.elapsed().as_millis());
        email_core::connect_imap(&acc.imap_host, acc.imap_port as u16, &acc.email, &pw)
            .await
            .map_err(|e| e.to_string())
    }
}

pub async fn smtp_send(acc: &Account, from: &str, to: &[String], raw: &[u8]) -> Result<(), String> {
    if acc.auth_method == "oauth2" {
        let creds = Credentials::oauth2(
            acc.email.clone(),
            acc.id.clone(),
            acc.oauth_client_id.clone().unwrap_or_default(),
            acc.oauth_client_secret.clone().unwrap_or_default(),
            acc.oauth_token_url.clone().unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        let token = match &creds {
            Credentials::OAuth2 { token_manager, .. } => token_manager
                .get_access_token()
                .await
                .map_err(|e| e.to_string())?,
            _ => return Err("bad creds".into()),
        };
        email_core::smtp::send_raw_mime_xoauth2(
            &acc.smtp_host,
            acc.smtp_port as u16,
            &acc.email,
            &token,
            from,
            to,
            raw,
        )
        .await
    } else {
        let pw = get_password(&acc.id, "smtp")?;
        let enc = if acc.smtp_port == 587 {
            email_core::discovery::Encryption::StartTls
        } else {
            email_core::discovery::Encryption::Tls
        };
        let cfg = email_core::smtp::SmtpConfig {
            host: acc.smtp_host.clone(),
            port: acc.smtp_port as u16,
            username: acc.email.clone(),
            password: pw,
            encryption: enc,
        };
        email_core::smtp::send_raw_mime(&cfg, from, to, raw).await
    }
}
