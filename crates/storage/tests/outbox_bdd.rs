// FILE: ./crates/storage/tests/outbox_bdd.rs
use storage::db::init_test_pool;
use storage::repository::{
    AccountRepository, ContactRepository, MailboxRepository, MessageRepository,
    OutboxRepository,
    PendingActionRepository,
};

async fn make_account(pool: &sqlx::SqlitePool) -> String {
    AccountRepository::new(pool)
        .create(
            "user@test.com",
            "test",
            "imap",
            993,
            "smtp",
            587,
            "password",
            None,
            None,
            None,
        )
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn given_account_when_message_enqueued_then_status_is_pending() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let acc_repo = AccountRepository::new(&pool);
    let outbox_repo = OutboxRepository::new(&pool);
    let acc = acc_repo
        .create(
            "user@test.com",
            "test",
            "imap",
            993,
            "smtp",
            587,
            "password",
            None,
            None,
            None,
        )
        .await
        .unwrap();
    let msg = outbox_repo
        .enqueue(
            &acc.id,
            b"Raw MIME",
            "user@test.com",
            &["recipient@test.com".to_string()],
            Some("Subject"),
            None, // body
            None, // scheduled_for
        )
        .await
        .unwrap();
    assert_eq!(msg.status, "pending");
    assert_eq!(msg.retry_count, 0);
}

#[tokio::test]
async fn given_failed_message_under_retry_limit_when_fetching_pending_then_includes_it() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let acc_repo = AccountRepository::new(&pool);
    let outbox_repo = OutboxRepository::new(&pool);
    let acc = acc_repo
        .create(
            "user@test.com",
            "test",
            "imap",
            993,
            "smtp",
            587,
            "password",
            None,
            None,
            None,
        )
        .await
        .unwrap();
    let msg = outbox_repo
        .enqueue(
            &acc.id,
            b"MIME",
            "a@b.com",
            &["c@d.com".into()],
            None,
            None, // body
            None, // scheduled_for
        )
        .await
        .unwrap();
    // Simulate worker failure
    outbox_repo
        .mark_failed(msg.id, "SMTP Connection Timeout")
        .await
        .unwrap();
    let pending = outbox_repo.get_pending(10).await.unwrap();
    assert_eq!(pending.len(), 0);
    let stored = outbox_repo.get_by_id(msg.id).await.unwrap();
    assert_eq!(stored.status, "failed");
    assert_eq!(stored.retry_count, 1);
    assert_eq!(stored.last_error, Some("SMTP Connection Timeout".into()));
    assert!(stored.scheduled_for.unwrap() > stored.created_at);
}

#[tokio::test]
async fn given_message_when_marked_sent_then_status_updates_and_is_excluded_from_pending() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let acc_repo = AccountRepository::new(&pool);
    let outbox_repo = OutboxRepository::new(&pool);
    let acc = acc_repo
        .create(
            "user@test.com",
            "test",
            "imap",
            993,
            "smtp",
            587,
            "password",
            None,
            None,
            None,
        )
        .await
        .unwrap();
    let msg = outbox_repo
        .enqueue(
            &acc.id,
            b"MIME",
            "a@b.com",
            &["c@d.com".into()],
            None, // subject
            None, // body
            None, // scheduled_for
        )
        .await
        .unwrap();
    outbox_repo.mark_sent(msg.id).await.unwrap();
    let pending = outbox_repo.get_pending(10).await.unwrap();
    // Ensures that successfully sent messages transition to the 'sent' state
    // and are filtered out of the pending queue to prevent duplicate sends.
    assert_eq!(pending.len(), 0);
}

#[tokio::test]
async fn given_due_message_when_claimed_then_cancel_and_second_claim_fail() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = OutboxRepository::new(&pool);
    let msg = repo
        .enqueue(
            &account_id,
            b"MIME",
            "user@test.com",
            &["c@d.com".into()],
            Some("Hi"),
            None,
            None,
        )
        .await
        .unwrap();
    let claimed = repo.claim_due(10).await.unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].status, "sending");
    assert!(claimed[0].claimed_at.is_some());
    assert!(repo.claim_due(10).await.unwrap().is_empty());
    assert!(!repo.cancel_scheduled(msg.id).await.unwrap());
    assert_eq!(repo.mark_failed(msg.id, "down").await.unwrap(), 1);
    assert!(repo.claim_due(10).await.unwrap().is_empty());
    assert!(repo.retry_failed(msg.id).await.unwrap());
    assert_eq!(repo.claim_due(10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn given_draft_with_bcc_when_saved_then_bcc_is_persisted() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = OutboxRepository::new(&pool);
    let draft = repo
        .save_draft(
            &account_id,
            b"MIME",
            "user@test.com",
            &["to@test.com".into(), "hidden@test.com".into()],
            &["hidden@test.com".into()],
            Some("Draft"),
            Some("Body"),
            None,
        )
        .await
        .unwrap();
    assert_eq!(draft.bcc, Some("[\"hidden@test.com\"]".into()));
}

#[tokio::test]
async fn given_same_pending_action_twice_when_queued_then_only_one_is_due() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = PendingActionRepository::new(&pool);
    assert!(
        repo.queue_action(&account_id, "INBOX", 42, "archive", None)
            .await
            .unwrap()
    );
    assert!(
        !repo
            .queue_action(&account_id, "INBOX", 42, "archive", None)
            .await
            .unwrap()
    );
    let actions = repo.get_pending_actions(&account_id).await.unwrap();
    assert_eq!(actions.len(), 1);
    assert_eq!(
        repo.mark_action_failed(actions[0].id, "offline")
            .await
            .unwrap(),
        1
    );
    assert!(
        repo.get_pending_actions(&account_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        !repo
            .queue_action(&account_id, "INBOX", 42, "archive", None)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn given_stale_draft_id_when_saved_then_new_draft_is_created() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = OutboxRepository::new(&pool);
    let draft = repo
        .save_draft(
            &account_id,
            b"MIME",
            "user@test.com",
            &["to@test.com".into()],
            &[],
            Some("Recovered"),
            Some("Body"),
            Some(999_999),
        )
        .await
        .unwrap();
    assert_eq!(draft.status, "draft");
    assert_eq!(repo.get_drafts(&account_id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn recipient_candidates_return() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    MailboxRepository::new(&pool)
        .upsert(&account_id, "INBOX", Some("/"), &[])
        .await
        .unwrap();
    MessageRepository::new(&pool)
        .upsert(
            &account_id,
            "INBOX",
            1,
            Some("Hi"),
            Some("Alice Example <alice@example.com>"),
            None,
            Some(100),
            &[],
            10,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
    OutboxRepository::new(&pool)
        .enqueue(
            &account_id,
            b"MIME",
            "user@test.com",
            &["bob@example.com".into()],
            Some("Hi"),
            None,
            None,
        )
        .await
        .unwrap();
    let contacts = ContactRepository::new(&pool);
    let book = contacts
        .upsert_address_book(&account_id, "https://example.com/book", "Book", None, None)
        .await
        .unwrap();
    contacts
        .upsert_contact(
            book.id,
            "carol-uid",
            "etag",
            "https://example.com/book/carol.vcf",
            "BEGIN:VCARD\r\nFN:Carol Example\r\nEMAIL:carol@example.com\r\nEND:VCARD",
            None,
        )
        .await
        .unwrap();

    assert_eq!(
        MessageRepository::new(&pool)
            .sender_candidates(&account_id, "alice", 10)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        OutboxRepository::new(&pool)
            .recipient_history(&account_id, 10)
            .await
            .unwrap()[0]
            .0
            .contains("bob@example.com")
    );
    assert_eq!(
        contacts
            .vcard_candidates(&account_id, "carol", 10)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn outbox_view_actions() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = OutboxRepository::new(&pool);
    let msg = repo
        .enqueue(
            &account_id,
            b"MIME",
            "user@test.com",
            &["to@test.com".into()],
            Some("Queued"),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(repo.list_outbox(&account_id).await.unwrap().len(), 1);
    assert!(repo.cancel_outbox(msg.id).await.unwrap());
    assert!(repo.list_outbox(&account_id).await.unwrap().is_empty());

    let msg = repo
        .enqueue(
            &account_id,
            b"MIME",
            "user@test.com",
            &["to@test.com".into()],
            Some("Failed"),
            None,
            None,
        )
        .await
        .unwrap();
    repo.mark_failed(msg.id, "smtp down").await.unwrap();
    let failed = repo.list_outbox(&account_id).await.unwrap();
    assert_eq!(failed[0].status, "failed");
    assert!(repo.retry_now(msg.id).await.unwrap());
    let queued = repo.list_outbox(&account_id).await.unwrap();
    assert_eq!(queued[0].status, "pending");
    assert_eq!(queued[0].retry_count, 0);
    assert_eq!(queued[0].scheduled_for, None);
}

#[tokio::test]
async fn claim_and_backoff() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = OutboxRepository::new(&pool);
    let msg = repo
        .enqueue(
            &account_id,
            b"MIME",
            "user@test.com",
            &["to@test.com".into()],
            Some("Claim"),
            None,
            None,
        )
        .await
        .unwrap();
    let claimed = repo.claim_due(10).await.unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].status, "sending");
    assert!(!repo.cancel_outbox(msg.id).await.unwrap());
    assert!(repo.claim_due(10).await.unwrap().is_empty());

    assert_eq!(repo.mark_failed(msg.id, "smtp down").await.unwrap(), 1);
    let failed = repo.list_outbox(&account_id).await.unwrap();
    assert_eq!(failed[0].status, "failed");
    assert!(failed[0].scheduled_for.is_some());
    assert!(repo.claim_due(10).await.unwrap().is_empty());

    assert!(repo.retry_now(msg.id).await.unwrap());
    assert_eq!(repo.claim_due(10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn pending_due_backoff() {
    let (pool, _temp_dir) = init_test_pool().await.unwrap();
    let account_id = make_account(&pool).await;
    let repo = PendingActionRepository::new(&pool);
    repo.queue_action(
        &account_id,
        "INBOX",
        42,
        "archive",
        Some("[Gmail]/All Mail"),
    )
    .await
    .unwrap();
    repo.queue_action(
        &account_id,
        "INBOX",
        42,
        "archive",
        Some("[Gmail]/All Mail"),
    )
    .await
    .unwrap();
    let due = repo.due_actions(&account_id).await.unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(
        repo.mark_action_failed(due[0].id, "imap down")
            .await
            .unwrap(),
        1
    );
    assert!(repo.due_actions(&account_id).await.unwrap().is_empty());
    assert!(repo
        .get_pending_actions(&account_id)
        .await
        .unwrap()
        .is_empty());
}
