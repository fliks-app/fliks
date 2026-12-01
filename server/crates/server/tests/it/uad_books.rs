//! The domain-tasks migration, `BookMerge` part.
use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn in_flight_merges_become_queued_tasks(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"ALTER TABLE book_merges DROP CONSTRAINT "CK_book_merges_state";
           ALTER TABLE book_merges ADD COLUMN attempts int NOT NULL DEFAULT 0,
             ADD COLUMN "nextAttemptAt" timestamptz, ADD COLUMN "jobId" text;
           ALTER TABLE book_merges ADD CONSTRAINT "CK_book_merges_state"
             CHECK (state IN ('running', 'failed', 'retry', 'replace', 'done'));
           ALTER TABLE libraries ADD COLUMN "mergeM4bBackfill" int NOT NULL DEFAULT 0;
           INSERT INTO libraries (id, name, type) VALUES (1, 'b', 'book');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/b');
           INSERT INTO media (id, title, type, "libraryId") VALUES (1, 'a', 'book', 1), (2, 'b', 'book', 1), (3, 'c', 'book', 1);
           INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'audio'), (2, 2, 'audio'), (3, 3, 'audio');
           INSERT INTO book_merges ("mediaId", "editionId", fingerprint, state, "folderId", output, "jobId") VALUES
             (1, 1, 'f1', 'running', 1, 'a.m4b', 'job-1'), (2, 2, 'f2', 'retry', 1, 'b.m4b', NULL),
             (3, 3, 'f3', 'done', 1, 'c.m4b', NULL)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/1789000001350_domain-tasks.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    let tasks: Vec<(String, String, Option<String>)> = sqlx::query_as(
        r#"SELECT "dedupeKey", state, "engineJobId" FROM tasks WHERE kind = 'BookMerge' ORDER BY 1"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tasks,
        [
            ("merge:1".into(), "queued".into(), Some("job-1".into())),
            ("merge:2".into(), "queued".into(), None)
        ]
    );
    let states: Vec<String> =
        sqlx::query_scalar(r#"SELECT state FROM book_merges ORDER BY "mediaId""#)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(states, ["running", "running", "done"]);
    let dropped: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM information_schema.columns WHERE table_name = 'book_merges'
           AND column_name IN ('attempts', 'nextAttemptAt', 'jobId')"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dropped, 0);
}
