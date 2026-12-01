//! The domain-tasks migration, subtitle part: interrupted OCR and transcription runs become tasks.
use sqlx::PgPool;

async fn sql(pool: &PgPool, q: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(q))
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = false)]
async fn the_subtitle_runs_in_flight_become_tasks(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sql(
        &pool,
        r#"WITH l AS (INSERT INTO libraries (name) VALUES ('L') RETURNING id),
                f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, '/x' FROM l RETURNING id)
           INSERT INTO media (id, title, type, "libraryId") SELECT 1, 'm', 'movie', id FROM l;
           INSERT INTO media_files (id, "relativePath", size, quality, "mediaId", "folderId")
             SELECT 1, 'a.mkv', 1, '1080p', 1, min(id) FROM library_folders;
           INSERT INTO subtitle_files (id, language, "providerType", status, "streamIndex", "mediaId", "mediaFileId") VALUES
             (1, 'en', 'embedded', 'embedded', 2, 1, 1);
           INSERT INTO subtitle_files (id, language, "providerType", status, "sourceStreamIndex", "mediaId", "mediaFileId") VALUES
             (2, 'fr', 'ocr', 'processing', 2, 1, 1),
             (3, 'en', 'whisper', 'processing', 1, 1, 1),
             (4, 'de', 'ocr', 'processing', 9, 1, 1)"#,
    )
    .await;
    let migration = include_str!("../../../../migrations/1789000001350_domain-tasks.sql");
    sql(&pool, migration).await;
    let tasks: Vec<(String, String, String, i32)> = sqlx::query_as(
        r#"SELECT kind, lane, "dedupeKey", (payload ->> 'placeholder')::int FROM tasks
           WHERE kind IN ('SubtitleOcr', 'SubtitleTranscribe') ORDER BY kind"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tasks,
        [
            (
                "SubtitleOcr".into(),
                "subtitle-ocr".into(),
                "ocr:1:2".into(),
                2
            ),
            (
                "SubtitleTranscribe".into(),
                "subtitle-transcribe".into(),
                "transcribe:1:1".into(),
                3
            ),
        ]
    );
    let status: Vec<(i32, String)> =
        sqlx::query_as(r#"SELECT id, status::text FROM subtitle_files WHERE id > 1 ORDER BY id"#)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        status,
        [
            (2, "processing".into()),
            (3, "processing".into()),
            (4, "failed".into())
        ],
        "a run with no source track is failed"
    );
    sql(&pool, migration).await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE kind LIKE 'Subtitle%'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 2, "a replay adds no duplicate");
}
