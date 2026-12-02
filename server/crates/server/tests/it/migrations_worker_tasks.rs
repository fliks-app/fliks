//! The worker-tasks section of `1789000001310_unified-tasks.sql` moves a `jobs` table of every state into tasks, worker rows and facts.
use sqlx::PgPool;
use sqlx::migrate::Migrator;

/// Test databases are copies of a migrated template1: start from an empty one.
async fn empty(admin: &PgPool) -> PgPool {
    let name = format!("empty_{}", fliks_server::config::random_hex(6));
    run(admin, &format!("CREATE DATABASE {name} TEMPLATE template0")).await;
    PgPool::connect_with(admin.connect_options().as_ref().clone().database(&name))
        .await
        .unwrap()
}

static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

const SEED: &str = r#"
INSERT INTO libraries (id, name) VALUES (1, 'L');
INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (1, 'Movie', 'movie', 1, 'm');
INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo")
  SELECT n, 1, 1, 'f' || n || '.mkv', 1, 'x', '{}' FROM generate_series(1, 12) n;

INSERT INTO jobs (id, kind, "mediaFileId", payload, "profileHash", state, priority, attempt, failures, "workerId",
                  "deviceId", "leaseUntil", progress, paused, error, "inPath", "inSize", "inMtimeMs", "outSize", result,
                  diff, "createdAt", "startedAt", "encodedAt", "finishedAt", "updatedAt", "runsOn") VALUES
 (1, 'optimize', 1, '{"plan": {"level": "transcode"}}', 'h', 'done', 0, 1, 0, 'w', 'gpu0', NULL, 1, false, NULL,
  '/m/f1.mkv', 100, 5, 60,
  '{"level": "transcode", "journal": {"backup": "/t/1"}, "trashPath": "/t/1", "ocrTrash": [{"p": 1}]}',
  '{"changes": ["a"]}', '2026-01-01', '2026-01-01 00:01', '2026-01-01 00:05', '2026-01-01 00:06', '2026-01-01 00:06', NULL),
 (2, 'optimize', 2, '{}', 'h', 'done', 0, 1, 0, NULL, NULL, NULL, 1, false, NULL, NULL, NULL, NULL, NULL,
  '{"trashPath": "/t/2", "trashPurgedAt": "2026-02-01T00:00:00Z", "restore": {"steps": []}, "restoredAt": "2026-02-02T00:00:00Z"}',
  NULL, '2026-01-02', NULL, NULL, '2026-01-02', '2026-01-02', NULL),
 (3, 'verify', 3, '{}', 'v', 'done', 0, 1, 0, NULL, NULL, NULL, 1, false, NULL, NULL, NULL, NULL, NULL,
  '{"corruptNotifiedAt": "2026-03-01T00:00:00Z"}', NULL, '2026-01-03', NULL, NULL, '2026-01-03 01:00', '2026-01-03 01:00', NULL),
 (4, 'separate', 4, '{"x": 1}', 's', 'done', 1, 1, 0, NULL, NULL, NULL, 1, false, NULL, NULL, NULL, NULL, NULL,
  '{"stems": 4}', NULL, '2026-01-04', NULL, NULL, '2026-01-04', '2026-01-04', NULL),
 (5, 'align', 5, '{}', 'a', 'failed', 0, 1, 1, NULL, NULL, NULL, 0, false, '{"class": "align", "message": "no lyrics"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-05', NULL, NULL, '2026-01-05', '2026-01-05', NULL),
 (6, 'melody', 6, '{}', 'm', 'skipped', 0, 0, 0, NULL, NULL, NULL, 0, false, '{"class": "unchanged"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-06', NULL, NULL, '2026-01-06', '2026-01-06', NULL),
 (7, 'optimize', 7, '{}', 'h', 'failed', 0, 3, 3, 'w', 'cpu', NULL, 0.25, false, '{"class": "encode", "message": "x"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-07', NULL, NULL, '2026-01-07', '2026-01-07', NULL),
 (8, 'optimize', 8, '{}', 'h', 'skipped', 0, 0, 0, NULL, NULL, NULL, 0, false, '{"class": "ocr_pending", "message": "x"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-08', NULL, NULL, '2026-01-08 02:00', '2026-01-08 02:00', NULL),
 (9, 'optimize', 9, '{}', 'h', 'cancelled', 0, 0, 0, NULL, NULL, NULL, 0, false, NULL,
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-09', NULL, NULL, '2026-01-09', '2026-01-09', NULL),
 (10, 'optimize', 10, '{"plan": {"codec": "hevc"}}', 'h', 'queued', 5, 0, 0, NULL, NULL, NULL, 0, false, NULL,
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-10', NULL, NULL, NULL, '2026-01-10', NULL),
 (11, 'optimize', 11, '{}', 'h', 'leased', 0, 2, 1, 'w1', 'd1', '2099-01-01', 0.5, true, NULL,
  '/m/f11.mkv', 7, 8, NULL, NULL, '{"changes": []}', '2026-01-11', '2026-01-11 00:01', NULL, NULL, '2026-01-11', 'cpu'),
 (12, 'verify', 12, '{}', 'v', 'queued', -1, 0, 0, NULL, NULL, NULL, 0, false, NULL,
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-12', NULL, NULL, NULL, '2026-01-12', NULL),
 (13, 'optimize', 4, '{}', 'h', 'skipped', 0, 0, 0, NULL, NULL, NULL, 0, false, '{"class": "shared", "message": "x"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-13', NULL, NULL, '2026-01-13 03:00', '2026-01-13 03:00', NULL),
 (14, 'separate', 1, '{"x": 2}', 'p1', 'failed', 0, 2, 2, NULL, NULL, NULL, 0, false, '{"class": "separate", "message": "x"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-14', NULL, NULL, '2026-01-14', '2026-01-14', NULL),
 (15, 'separate', 2, '{}', 'p2', 'cancelled', 0, 0, 0, NULL, NULL, NULL, 0, false, NULL,
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-15', NULL, NULL, '2026-01-15', '2026-01-15', NULL),
 (16, 'verify', 5, '{}', 'v', 'cancelled', 0, 0, 0, NULL, NULL, NULL, 0, false, '{"class": "cancelled", "message": "by an admin"}',
  NULL, NULL, NULL, NULL, NULL, NULL, '2026-01-16', NULL, NULL, '2026-01-16', '2026-01-16', NULL);
SELECT setval('jobs_id_seq', 16);
"#;

async fn run(pool: &PgPool, q: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(q))
        .execute(pool)
        .await
        .unwrap();
}

async fn rows<T>(pool: &PgPool, q: &str) -> Vec<T>
where
    T: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
{
    sqlx::query_as(sqlx::AssertSqlSafe(q))
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[allow(clippy::type_complexity)]
async fn the_jobs_table_becomes_tasks_worker_rows_and_facts(admin: PgPool) {
    let pool = empty(&admin).await;
    MIGRATOR.run_to(1_789_000_001_300, &pool).await.unwrap();
    run(&pool, crate::migration_section("unified-tasks")).await;
    run(&pool, SEED).await;
    run(&pool, crate::migration_section("worker-tasks")).await;

    let gone: bool = sqlx::query_scalar("SELECT to_regclass('jobs') IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(gone, "the jobs table is dropped");

    let tasks: Vec<(
        i64,
        String,
        String,
        String,
        Option<String>,
        i32,
        i64,
        Option<String>,
    )> = rows(
        &pool,
        r#"SELECT w."jobId", t.kind, t.lane, t.state, t.phase, t.priority, t.position - t.id, t."dedupeKey"
           FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id ORDER BY w."jobId""#,
    )
    .await;
    assert_eq!(
        tasks,
        [
            (
                10,
                "optimize".into(),
                "optimize".into(),
                "queued".into(),
                None,
                2,
                -5 << 32,
                Some("file:10".into())
            ),
            (
                11,
                "optimize".into(),
                "optimize".into(),
                "running".into(),
                Some("leased".into()),
                0,
                0,
                Some("file:11".into())
            ),
            (
                12,
                "verify".into(),
                "optimize".into(),
                "queued".into(),
                None,
                -1,
                0,
                Some("file:12".into())
            ),
        ],
        "only the active jobs become tasks; a position is the task id, a band above `user` sorts first"
    );
    let ids: Vec<i64> = sqlx::query_scalar(
        r#"SELECT t.id FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id ORDER BY w."jobId""#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        ids.windows(2).all(|w| w[0] < w[1]),
        "task ids follow the job order, so the backlog keeps its order"
    );
    let behind: bool = sqlx::query_scalar(
        "SELECT nextval(pg_get_serial_sequence('tasks', 'id')) > (SELECT max(position) FROM tasks)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(behind, "a job queued later lands behind the backlog");
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(all, 3, "the cancelled and finished jobs leave no task");

    let lease: (String, String, f32, bool, i32, String, i64, i64, bool) = sqlx::query_as(
        r#"SELECT "workerId", "deviceId", progress, paused, failures, "runsOn", "inSize", "inMtimeMs",
             "leaseUntil" > now() FROM worker_jobs WHERE "jobId" = 11"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        lease,
        (
            "w1".into(),
            "d1".into(),
            0.5,
            true,
            1,
            "cpu".into(),
            7,
            8,
            true
        )
    );
    let attempt: i32 = sqlx::query_scalar(r#"SELECT t.attempt FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id WHERE w."jobId" = 11"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(attempt, 2);

    let encodes: Vec<(i64, String, String, Option<String>, bool, bool, bool, bool)> = rows(
        &pool,
        r#"SELECT "jobId", kind, outcome, "trashPath", "trashPurgedAt" IS NOT NULL, "restoreJournal" IS NOT NULL,
             "restoredAt" IS NOT NULL, COALESCE(result ? 'trashPath' OR result ? 'restore', false) FROM optimize_encodes ORDER BY "jobId""#,
    )
    .await;
    assert_eq!(
        encodes,
        [
            (
                1,
                "optimize".into(),
                "done".into(),
                Some("/t/1".into()),
                false,
                false,
                false,
                false
            ),
            (
                2,
                "optimize".into(),
                "done".into(),
                Some("/t/2".into()),
                true,
                true,
                true,
                false
            ),
            (
                3,
                "verify".into(),
                "done".into(),
                None,
                false,
                false,
                false,
                false
            ),
            (
                7,
                "optimize".into(),
                "failed".into(),
                None,
                false,
                false,
                false,
                false
            ),
            (
                9,
                "optimize".into(),
                "skipped".into(),
                None,
                false,
                false,
                false,
                false
            ),
            (
                16,
                "verify".into(),
                "skipped".into(),
                None,
                false,
                false,
                false,
                false
            ),
        ],
        "the journal keys leave `result` for their columns; a skipped review marker is a per-file fact"
    );
    let cancelled: Vec<(i64, Option<String>)> = rows(
        &pool,
        r#"SELECT "jobId", error ->> 'class' FROM optimize_encodes WHERE "jobId" IN (9, 16) ORDER BY "jobId""#,
    )
    .await;
    assert_eq!(
        cancelled,
        [
            (9, Some("cancelled".into())),
            (16, Some("cancelled".into()))
        ],
        "a 7.4.0 cancelled job stays a fact, so the hourly review does not queue its file again"
    );
    let report: (String, String, Option<serde_json::Value>, i64, serde_json::Value) = sqlx::query_as(
        r#"SELECT result ->> 'level', result #>> '{journal,backup}', "ocrTrash", "inSize", diff FROM optimize_encodes WHERE "jobId" = 1"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(report.0, "transcode");
    assert_eq!(
        report.1, "/t/1",
        "the report keeps the backup the restore reads"
    );
    assert_eq!(report.2, Some(serde_json::json!([{"p": 1}])));
    assert_eq!(
        (report.3, report.4),
        (100, serde_json::json!({"changes": ["a"]}))
    );

    let steps: Vec<(i64, String, String, i32, i32, i32, Option<String>)> = rows(
        &pool,
        r#"SELECT "jobId", kind, outcome, priority, attempt, failures, payload ->> 'profile'
           FROM karaoke_steps ORDER BY "jobId""#,
    )
    .await;
    assert_eq!(
        steps,
        [
            (
                4,
                "separate".into(),
                "done".into(),
                1,
                1,
                0,
                Some("s".into())
            ),
            (5, "align".into(), "failed".into(), 0, 1, 1, None),
            (6, "melody".into(), "skipped".into(), 0, 0, 0, None),
            (
                14,
                "separate".into(),
                "failed".into(),
                0,
                2,
                2,
                Some("p1".into())
            ),
            (
                15,
                "separate".into(),
                "failed".into(),
                0,
                0,
                0,
                Some("p2".into())
            ),
        ],
        "a failed or cancelled separation stays failed for its profile, with its attempts and failures"
    );
    let step_cancel: Option<String> =
        sqlx::query_scalar(r#"SELECT error ->> 'class' FROM karaoke_steps WHERE "jobId" = 15"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        step_cancel.as_deref(),
        Some("cancelled"),
        "the fact tells the pass the step was cancelled"
    );
    let stems: Option<i64> = sqlx::query_scalar(
        r#"SELECT (result ->> 'stems')::bigint FROM karaoke_steps WHERE "jobId" = 4"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stems, Some(4));

    let facts: Vec<(i32, bool, bool, bool)> = rows(
        &pool,
        r#"SELECT "mediaFileId", COALESCE("lastVerifiedAt" = '2026-01-03 01:00+00', false),
             COALESCE("corruptNotifiedAt" = '2026-03-01+00', false),
             COALESCE("reviewSharedAt" IS NOT NULL, false) FROM media_file_optimization ORDER BY 1"#,
    )
    .await;
    assert_eq!(
        facts,
        [
            (3, true, true, false),
            (4, false, false, true),
            (8, false, false, true)
        ],
        "verification, corruption notice and shared review are per-file facts"
    );

    let next: i64 = sqlx::query_scalar(r#"SELECT nextval('"worker_jobs_jobId_seq"')"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(next, 17, "new jobs continue the old id sequence");
}

const COMMANDS: &str = r#"
INSERT INTO libraries (id, name) VALUES (1, 'L');
INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (1, 'Movie', 'movie', 1, 'm');
INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo", "createdAt", "enrichedAt") VALUES
  (1, 1, 1, 'new.mkv', 1, 'x', '{}', now(), NULL),
  (2, 1, 1, 'old.mkv', 1, 'x', '{}', now() - interval '30 days', NULL),
  (3, 1, 1, 'done.mkv', 1, 'x', '{}', now(), now());
INSERT INTO commands (id, name, status, trigger, body) VALUES
  (1, 'RescanAll', 'completed', 'manual', '{"x": 1}'),
  (2, 'Backup', 'failed', 'scheduled', '{"error": "boom"}'),
  (3, 'Rescan', 'running', 'manual', '{}'),
  (4, 'Analyze', 'queued', 'other', NULL);
SELECT setval('commands_id_seq', 4);
"#;

type Legacy = (
    i64,
    String,
    String,
    String,
    Option<String>,
    serde_json::Value,
);

#[sqlx::test(migrations = false)]
async fn commands_and_unfinished_import_follow_ups_become_tasks(admin: PgPool) {
    let pool = empty(&admin).await;
    MIGRATOR.run_to(1_789_000_001_300, &pool).await.unwrap();
    run(&pool, COMMANDS).await;
    run(&pool, crate::migration_section("unified-tasks")).await;
    run(&pool, crate::migration_section("import-family")).await;

    let legacy: Vec<Legacy> = rows(
        &pool,
        r#"SELECT id, kind, state, "originKind", error ->> 'key', payload FROM tasks
           WHERE kind NOT IN ('Enrich', 'Settle') ORDER BY id"#,
    )
    .await;
    let row = |id: i64,
               kind: &str,
               state: &str,
               origin: &str,
               key: Option<&str>,
               body: serde_json::Value|
     -> Legacy {
        (
            id,
            kind.into(),
            state.into(),
            origin.into(),
            key.map(Into::into),
            body,
        )
    };
    assert_eq!(
        legacy,
        [
            row(
                1,
                "RescanAll",
                "done",
                "manual",
                None,
                serde_json::json!({"x": 1})
            ),
            row(
                2,
                "Backup",
                "failed",
                "scheduled",
                Some("boom"),
                serde_json::json!({})
            ),
            row(
                3,
                "Rescan",
                "failed",
                "manual",
                Some("system.command_interrupted"),
                serde_json::json!({})
            ),
            row(
                4,
                "Analyze",
                "failed",
                "system",
                Some("system.command_interrupted"),
                serde_json::json!({})
            ),
        ],
        "commands keep their ids, an active one was interrupted, the error leaves the payload"
    );
    let follow_ups: Vec<(String, String, String)> = rows(
        &pool,
        r#"SELECT kind, state, "dedupeKey" FROM tasks WHERE kind IN ('Enrich', 'Settle') ORDER BY id"#,
    )
    .await;
    assert_eq!(
        follow_ups,
        [
            ("Enrich".into(), "queued".into(), "enrich:1".into()),
            ("Settle".into(), "queued".into(), "settle:1".into()),
        ],
        "only the recent unenriched file is queued, and its media settles after it"
    );
    let after: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM task_deps WHERE edge = 'after'"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, 1);
    let next: i64 = sqlx::query_scalar("SELECT nextval(pg_get_serial_sequence('tasks', 'id'))")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(next > 6, "new tasks continue the ids");
}
