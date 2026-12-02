//! The domain-tasks migration, `BookSend` part.
use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn unfinished_book_sends_end_as_interrupted(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'u', false, NULL);
           INSERT INTO book_sends (id, "userId", "deviceName", "fileName", bytes, status, error) VALUES
             (1, 1, 'K', 'a.epub', 1, 'queued', NULL), (2, 1, 'K', 'b.epub', 1, 'sending', NULL),
             (3, 1, 'K', 'c.epub', 1, 'sent', NULL), (4, 1, 'K', 'd.epub', 1, 'failed', 'rejected')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    crate::before_domain_tasks(&pool).await;
    sqlx::raw_sql(crate::migration_section("domain-tasks"))
        .execute(&pool)
        .await
        .unwrap();
    let got: Vec<(i32, String, Option<String>)> =
        sqlx::query_as("SELECT id, status, error FROM book_sends ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        got,
        [
            (1, "failed".into(), Some("interrupted".into())),
            (2, "failed".into(), Some("interrupted".into())),
            (3, "sent".into(), None),
            (4, "failed".into(), Some("rejected".into())),
        ]
    );
}
