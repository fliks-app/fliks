//! The import family on tasks: follow-ups in the registration transaction, stop, the Enrich backlog,
//! payload-carried provider data, re-armed settles, a plugin call replayed or joined late, the end counts.
use super::*;
use crate::ingest::{
    library::{self, File, Request},
    post_import,
    transfer::Method,
};
use crate::tasks::{self, NewTask, TaskCtx, store};
use tokio_util::sync::CancellationToken;

async fn bring(c: &Ctx, m: i32, src: &Path) -> library::Outcome {
    let guard = c.st.ingest.media.lock(m).await;
    library::ingest(
        &c.st,
        &guard,
        Request {
            media_id: m,
            files: vec![File {
                path: src.to_path_buf(),
                episode_id: None,
            }],
            transfer: Method::Copy,
            fallback_quality: None,
            release_name: Some("Movie.2020.1080p.WEB-DL-GRP".into()),
            captured: false,
            force: false,
            uniquify_on_collision: false,
            folder_id: None,
            replace_existing: true,
            language: None,
        },
    )
    .await
    .unwrap()
}

async fn movie(c: &Ctx) -> i32 {
    let l = library(c, "Movies", &c.dir.join("movies"), r#"["movie"]"#).await;
    media(c, l, "Movie (2020)", "movie").await
}

fn later() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now() + chrono::Duration::days(1)
}

async fn n(c: &Ctx, sql: &'static str, id: i64) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&c.st.db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn the_follow_ups_commit_with_the_file_row(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let src = c.dir.join("dl/movie.mkv");
    touch(&src, b"movie");
    let out = bring(&c, m, &src).await;
    let file = i64::from(out.imported[0].file_id);
    let enrich = r#"SELECT count(*) FROM tasks WHERE kind = 'Enrich' AND "mediaFileId" = $1"#;
    let settle = r#"SELECT count(*) FROM tasks WHERE kind = 'Settle' AND "mediaId" = $1"#;
    assert_eq!(
        (n(&c, enrich, file).await, n(&c, settle, i64::from(m)).await),
        (1, 1)
    );
}

#[sqlx::test(migrations = false)]
async fn follow_ups_roll_back_with_their_transaction(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let f = file_row(&c, m, "a.mkv").await;
    let mut tx = c.st.db.begin().await.unwrap();
    post_import::follow_up_in(&mut tx, m, &[f], false)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        count(
            &c,
            "SELECT count(*) FROM tasks WHERE kind IN ('Enrich', 'Settle')"
        )
        .await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn a_stopped_import_copies_and_registers_nothing_more(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let src = c.dir.join("dl/movie.mkv");
    touch(&src, b"movie");
    let stop = CancellationToken::new();
    stop.cancel();
    let out = post_import::stoppable(stop, bring(&c, m, &src)).await;
    assert_eq!(out.imported.len(), 0);
    assert_eq!(count(&c, "SELECT count(*) FROM media_files").await, 0);
    assert!(!c.dir.join("movies/Movie (2020)").exists());
    assert_eq!(
        count(
            &c,
            "SELECT count(*) FROM tasks WHERE kind IN ('Enrich', 'Settle')"
        )
        .await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn the_enrich_backlog_ignores_cancelled_retrying_and_orphaned_rows(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let mut ids = vec![];
    for rel in ["a.mkv", "b.mkv", "c.mkv", "d.mkv"] {
        let f = file_row(&c, m, rel).await;
        let mut tx = c.st.db.begin().await.unwrap();
        let mut new = NewTask::new("Enrich")
            .media(m, Some(f))
            .payload(json!({"fileId": f, "mediaId": m, "bulk": false}))
            .not_before(later());
        new.priority = Some(0);
        ids.push(
            post_import::enqueue_in(&mut tx, &new)
                .await
                .unwrap()
                .unwrap()
                .id,
        );
        tx.commit().await.unwrap();
    }
    assert!(!c.st.ingest.queue.is_idle(&c.st).await);
    let set = |state: &str, attempt: i32, id: i64| {
        let (db, state) = (c.st.db.clone(), state.to_owned());
        async move {
            sqlx::query(r#"UPDATE tasks SET state = $2, attempt = $3 WHERE id = $1"#)
                .bind(id)
                .bind(state)
                .bind(attempt)
                .execute(&db)
                .await
                .unwrap();
        }
    };
    set("cancelled", 0, ids[0]).await;
    set("queued", 1, ids[1]).await;
    sqlx::query(
        r#"DELETE FROM media_files WHERE id = (SELECT "mediaFileId" FROM tasks WHERE id = $1)"#,
    )
    .bind(ids[2])
    .execute(&c.st.db)
    .await
    .unwrap();
    assert!(
        !c.st.ingest.queue.is_idle(&c.st).await,
        "the orphaned row still has its first attempt"
    );
    set("failed", 0, ids[2]).await;
    set("done", 0, ids[3]).await;
    assert!(c.st.ingest.queue.is_idle(&c.st).await);
}

#[sqlx::test(migrations = false)]
async fn the_provider_data_travels_in_the_payload_whatever_the_wait(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let details =
        crate::metadata::service::Details::from_value(&json!({"title": "Movie", "cast": []}));
    let tmdb = fliks_domain::external_id::Namespace::TMDB;
    // The running queue would claim the rows and delete them before this test reads them.
    tasks::pause::set(&c.st, None).await.unwrap();
    post_import::queue_images(&c.st, m, tmdb, &details, &[]).await;
    post_import::queue_credits(
        &c.st,
        m,
        fliks_domain::media::kind::MediaKind::Movie,
        tmdb,
        &details,
    )
    .await;
    for kind in ["MediaImages", "MediaCredits"] {
        let row = sqlx::query_scalar::<_, i64>("SELECT id FROM tasks WHERE kind = $1")
            .bind(kind)
            .fetch_one(&c.st.db)
            .await
            .unwrap();
        let row = store::get(&c.st.db, row).await.unwrap().unwrap();
        assert!(row.payload["details"].get("title").is_none());
        let ctx = TaskCtx {
            st: c.st.clone(),
            row,
            cancel: CancellationToken::new(),
        };
        let out = if kind == "MediaImages" {
            post_import::images_task(ctx).await
        } else {
            post_import::credits_task(ctx).await
        };
        assert!(out.is_ok(), "{kind}: {out:?}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_settle_follows_the_later_import_and_reruns_when_it_is_running(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let mut roots = vec![];
    for i in 0..2 {
        let new = NewTask::new("LibraryImport")
            .payload(json!({"libraryId": 1, "items": [], "i": i}))
            .not_before(later());
        roots.push(tasks::enqueue(&c.st, new).await.unwrap().id);
    }
    tasks::within(roots[0], c.st.ingest.settle.schedule(&c.st, m)).await;
    tasks::within(roots[1], c.st.ingest.settle.schedule(&c.st, m)).await;
    let (settles, parent): (i64, i64) = sqlx::query_as(
        r#"SELECT count(*), max("parentId") FROM tasks WHERE kind = 'Settle' AND "mediaId" = $1"#,
    )
    .bind(m)
    .fetch_one(&c.st.db)
    .await
    .unwrap();
    assert_eq!((settles, parent), (1, roots[1]));
    sqlx::query(r#"UPDATE tasks SET state = 'running' WHERE kind = 'Settle'"#)
        .execute(&c.st.db)
        .await
        .unwrap();
    c.st.ingest.settle.schedule(&c.st, m).await;
    let again: bool =
        sqlx::query_scalar(r#"SELECT "rerunRequested" FROM tasks WHERE kind = 'Settle'"#)
            .fetch_one(&c.st.db)
            .await
            .unwrap();
    assert!(again);
}

fn plugin_result() -> crate::plugins::runtime::fliks::plugin::types::IngestResult {
    use crate::plugins::runtime::fliks::plugin::types as t;
    t::IngestResult {
        imported: vec![t::ImportedFile {
            media_file_id: 7,
            relative_path: "A/A.mkv".into(),
            quality: "1080p".into(),
            edition_id: 3,
            item_ids: vec![9],
        }],
        already_present: vec!["x".into()],
        refused: vec![t::Refusal {
            file: "f".into(),
            class: t::RefusalClass::Retry,
            reason: "later".into(),
        }],
        unit: crate::plugins::units::unit_ref(Some(1), Some(2)),
    }
}

#[sqlx::test(migrations = false)]
async fn a_call_joining_after_the_body_ended_answers_from_the_stored_result(pool: PgPool) {
    use crate::plugins::ingest as pi;
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let new = NewTask::new("Import")
        .media(m, None)
        .payload(json!({"source": "plugin", "key": "import:p:r:video"}))
        .not_before(later());
    let id = tasks::enqueue(&c.st, new).await.unwrap().id;
    let stored = json!({"ingest": pi::result_to_json(&plugin_result())});
    let hold = NewTask::new("LibraryTitle")
        .parent(id)
        .payload(json!({"key": "hold"}))
        .not_before(later());
    tasks::enqueue(&c.st, hold).await.unwrap();
    sqlx::query(
        r#"UPDATE tasks SET state = 'running', phase = 'children', result = $2 WHERE id = $1"#,
    )
    .bind(id)
    .bind(stored)
    .execute(&c.st.db)
    .await
    .unwrap();
    sqlx::query(r#"UPDATE tasks SET "updatedAt" = now() - interval '20 minutes' WHERE id = $1"#)
        .bind(id)
        .execute(&c.st.db)
        .await
        .unwrap();
    let row = pi::body_over(&c.st, id).await.unwrap();
    let got = pi::outcome_of(row.result.as_ref()).unwrap();
    assert_eq!(
        pi::result_to_json(&got),
        pi::result_to_json(&plugin_result())
    );
    let failed = json!({"error": {"code": "ERR_DENIED", "message": "no"}});
    let e = pi::outcome_of(Some(&failed)).unwrap_err();
    assert_eq!((e.code.as_str(), e.message.as_str()), ("ERR_DENIED", "no"));
    assert!(pi::outcome_of(None).is_err());
}

#[test]
fn the_key_of_a_call_without_a_reference_is_stable() {
    let paths = ["/data/a.mkv".to_owned(), "/data/b.mkv".to_owned()];
    assert_eq!(
        crate::plugins::ingest::paths_hash(&paths),
        crate::plugins::ingest::paths_hash(&paths.clone())
    );
    assert_eq!(crate::plugins::ingest::paths_hash(&paths).len(), 16);
    assert_ne!(
        crate::plugins::ingest::paths_hash(&paths),
        crate::plugins::ingest::paths_hash(&paths[..1])
    );
}

#[sqlx::test(migrations = false)]
async fn a_replayed_import_links_the_one_a_restart_failed_and_counts_no_failure(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let key = "import:p:r:video";
    let payload = json!({"source": "plugin", "key": key});
    let first = tasks::enqueue(
        &c.st,
        NewTask::new("Import")
            .media(m, None)
            .payload(payload.clone())
            .not_before(later()),
    )
    .await
    .unwrap()
    .id;
    sqlx::query(r#"UPDATE tasks SET state = 'failed', "endedAt" = now(), error = '{"key": "system.command_interrupted"}' WHERE id = $1"#)
        .bind(first)
        .execute(&c.st.db)
        .await
        .unwrap();
    let since = chrono::Utc::now() - chrono::Duration::hours(1);
    assert_eq!(store::failures_since(&c.st.db, since).await.unwrap(), 1);
    let replay = tasks::enqueue(
        &c.st,
        NewTask::new("Import")
            .media(m, None)
            .payload(payload)
            .not_before(later()),
    )
    .await
    .unwrap()
    .id;
    crate::plugins::ingest::link_replayed(&c.st, key, replay)
        .await
        .unwrap();
    let linked = n(&c, r#"SELECT "retriedBy" FROM tasks WHERE id = $1"#, first).await;
    assert_eq!(linked, replay);
    assert_eq!(store::failures_since(&c.st.db, since).await.unwrap(), 0);
}

#[sqlx::test(migrations = false)]
async fn the_end_counts_of_a_library_import_survive_the_retention_of_its_titles(pool: PgPool) {
    let c = ctx(pool).await;
    let root = tasks::enqueue(
        &c.st,
        NewTask::new("LibraryImport")
            .payload(json!({"libraryId": 1, "items": []}))
            .not_before(later()),
    )
    .await
    .unwrap()
    .id;
    for (i, (state, result)) in [
        ("done", Some(json!({"created": true, "linked": 3}))),
        ("done", Some(json!({"created": false, "linked": 2}))),
        ("failed", None),
        ("cancelled", None),
    ]
    .into_iter()
    .enumerate()
    {
        let id = tasks::enqueue(
            &c.st,
            NewTask::new("LibraryTitle")
                .parent(root)
                .payload(json!({"index": i, "key": format!("t{i}")}))
                .not_before(later()),
        )
        .await
        .unwrap()
        .id;
        sqlx::query(r#"UPDATE tasks SET state = $2, result = $3, error = $4 WHERE id = $1"#)
            .bind(id)
            .bind(state)
            .bind(result)
            .bind((state == "failed").then(|| json!({"key": "tasks.error.nothing_linked"})))
            .execute(&c.st.db)
            .await
            .unwrap();
    }
    sqlx::query(r#"UPDATE tasks SET state = 'running', phase = 'children' WHERE id = $1"#)
        .bind(root)
        .execute(&c.st.db)
        .await
        .unwrap();
    let ended = tasks::wait_for(&c.st, root).await.unwrap();
    let counts = &ended.result.as_ref().unwrap()["counts"];
    assert_eq!(
        (
            counts["created"].as_i64(),
            counts["linked"].as_i64(),
            counts["failed"].as_i64()
        ),
        (Some(1), Some(5), Some(1))
    );
    let left = count(
        &c,
        r#"SELECT count(*) FROM tasks WHERE "parentId" IS NOT NULL AND state = 'done'"#,
    )
    .await;
    assert_eq!(left, 0, "the done titles were deleted by retention");
}

fn progress_frames(
    rx: &mut tokio::sync::broadcast::Receiver<std::sync::Arc<crate::events::Bus>>,
) -> Vec<(f64, f64)> {
    let mut frames = vec![];
    while let Ok(bus) = rx.try_recv() {
        if let crate::events::Bus::Sse(crate::events::SseEvent::TaskProgress {
            command,
            current,
            total,
            ..
        }) = &*bus
            && command == "OrphanImport"
        {
            frames.push((current.0, total.0));
        }
    }
    frames
}

async fn title_ctx(c: &Ctx, payload_extra: serde_json::Value) -> TaskCtx {
    let user: i32 = sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    let mut payload = json!({
        "source": "library", "index": 0, "total": 1, "key": "k", "lane": "l", "userId": user,
        "item": {"libraryId": 1, "type": "movie", "folderName": "", "files": [{"filePath": "/nonexistent/x.mkv"}]},
    });
    payload
        .as_object_mut()
        .unwrap()
        .extend(payload_extra.as_object().unwrap().clone());
    let id = tasks::enqueue(
        &c.st,
        NewTask::new("LibraryTitle")
            .payload(payload)
            .not_before(later()),
    )
    .await
    .unwrap()
    .id;
    TaskCtx {
        st: c.st.clone(),
        row: store::get(&c.st.db, id).await.unwrap().unwrap(),
        cancel: CancellationToken::new(),
    }
}

#[sqlx::test(migrations = false)]
async fn a_settle_whose_media_was_deleted_ends_done(pool: PgPool) {
    let c = ctx(pool).await;
    let id = tasks::enqueue(&c.st, NewTask::new("Settle").not_before(later()))
        .await
        .unwrap()
        .id;
    let ctx = TaskCtx {
        st: c.st.clone(),
        row: store::get(&c.st.db, id).await.unwrap().unwrap(),
        cancel: CancellationToken::new(),
    };
    assert!(matches!(post_import::settle_task(ctx).await, Ok(None)));
}

#[sqlx::test(migrations = false)]
async fn a_batch_title_opens_and_closes_the_banner_and_a_watch_title_never_touches_it(
    pool: PgPool,
) {
    let c = ctx(pool).await;
    let mut rx = c.st.hub.subscribe();
    let batch = title_ctx(&c, json!({})).await;
    let _ = crate::ingest::disk::import_item_task(&batch).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let frames = progress_frames(&mut rx);
    assert_eq!(
        frames.last(),
        Some(&(1.0, 1.0)),
        "the closing frame comes last: {frames:?}"
    );
    let mut watch = title_ctx(
        &c,
        json!({"key": "w", "watch": {"folderId": 1, "files": []}}),
    )
    .await;
    watch.row.payload["watch"] = json!({"folderId": 1, "files": []});
    let _ = crate::ingest::disk::import_item_task(&watch).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(progress_frames(&mut rx).is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_stopped_parent_takes_no_follow_up_but_the_registration_still_commits(pool: PgPool) {
    let c = ctx(pool).await;
    let m = movie(&c).await;
    let f = file_row(&c, m, "a.mkv").await;
    let user: i32 = sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    let parent = tasks::enqueue(
        &c.st,
        NewTask::new("LibraryImport")
            .payload(json!({"items": []}))
            .not_before(later()),
    )
    .await
    .unwrap()
    .id;
    sqlx::query(r#"UPDATE tasks SET state = 'running', "stoppedBy" = $2 WHERE id = $1"#)
        .bind(parent)
        .bind(user)
        .execute(&c.st.db)
        .await
        .unwrap();
    let mut tx = c.st.db.begin().await.unwrap();
    tasks::within(parent, post_import::follow_up_in(&mut tx, m, &[f], false))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        count(
            &c,
            "SELECT count(*) FROM tasks WHERE kind IN ('Enrich', 'Settle')"
        )
        .await,
        0
    );
}

#[test]
fn a_cancelled_copy_leaves_neither_the_destination_nor_a_temp_file() {
    let dir = tmp();
    let (src, dest) = (dir.join("a.bin"), dir.join("out/a.bin"));
    touch(&src, &vec![1u8; 3 << 20]);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    let stop = CancellationToken::new();
    stop.cancel();
    let r = crate::ingest::fsx::cancellable(Some(stop), || {
        crate::ingest::transfer::transfer_file(&src, &dest, Method::Copy, false)
    });
    assert_eq!(r.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
    assert_eq!(fs::read_dir(dest.parent().unwrap()).unwrap().count(), 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn only_a_plugin_import_fails_at_a_restart() {
    use crate::tasks::kinds::{Restart, lookup};
    let restart = |k: &str| lookup(k).unwrap().on_restart;
    assert_eq!(restart("Import"), Restart::Fail);
    for kind in [
        "LibraryImport",
        "LibraryTitle",
        "VolumeImport",
        "MediaImages",
        "MediaCredits",
    ] {
        assert_eq!(restart(kind), Restart::Resume, "{kind}");
    }
}
