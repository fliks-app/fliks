//! Offline replays (`playedAt`) against the live heartbeat write, on a throwaway database.
use super::{
    db::find_state,
    watched::{Watch, record_watch},
};
use crate::{
    events::Hub,
    media::items::{Link, sole_item},
};
use chrono::{DateTime, Duration, Utc};
use fliks_domain::media::{family::Family, kind::MediaKind};
use sqlx::PgPool;

async fn seed(pool: &PgPool) -> (i32, i32, i32) {
    crate::db::migrate(pool).await.unwrap();
    let user = sqlx::query_scalar(r#"INSERT INTO users (username) VALUES ('u') RETURNING id"#)
        .fetch_one(pool)
        .await
        .unwrap();
    let lib: i32 =
        sqlx::query_scalar(r#"WITH l AS (INSERT INTO libraries (name) VALUES ('L') RETURNING id), f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, '/l' FROM l) SELECT id FROM l"#)
            .fetch_one(pool)
            .await
            .unwrap();
    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", "folderName")
           VALUES ('M', 'movie', $1, 'M') RETURNING id"#,
    )
    .bind(lib)
    .fetch_one(pool)
    .await
    .unwrap();
    let file = sqlx::query_scalar(
        r#"INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId")
           VALUES ($1, 'M.mkv', 1, 'x', (SELECT min(id) FROM library_folders)) RETURNING id"#,
    )
    .bind(media)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut c = pool.acquire().await.unwrap();
    crate::media::items::create_shell(&mut c, media, MediaKind::Movie, Default::default())
        .await
        .unwrap();
    let links = [Link {
        file,
        owner: None,
        last: None,
    }];
    crate::media::items::attach(pool, media, &links)
        .await
        .unwrap();
    (user, media, file)
}

async fn watch(
    pool: &PgPool,
    ids: (i32, i32, i32),
    position: f64,
    at: Option<DateTime<Utc>>,
) -> Watch {
    Watch {
        position,
        duration: 3600.0,
        file: ids.2,
        item: sole_item(pool, ids.1).await.unwrap().unwrap(),
        episode: None,
        client_played_at: at,
        family: Family::Video,
        last_chapter_start: None,
        progression: None,
        locator: None,
        clear_locator: false,
        external: false,
    }
}

async fn play(pool: &PgPool, ids: (i32, i32, i32), position: f64, at: Option<DateTime<Utc>>) {
    let w = watch(pool, ids, position, at).await;
    record_watch(pool, &Hub::new(), ids.0, ids.1, &w)
        .await
        .unwrap();
}

async fn row(pool: &PgPool, user: i32, media: i32) -> (f64, bool, DateTime<Utc>) {
    let item = sole_item(pool, media).await.unwrap().unwrap();
    let r = find_state(pool, user, item).await.unwrap().unwrap();
    (r.position_seconds, r.completed, r.last_played_at)
}

fn ms(t: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(t.timestamp_millis()).unwrap()
}

#[sqlx::test(migrations = false)]
async fn stale_replay_leaves_the_newer_row_alone(pool: PgPool) {
    let ids = seed(&pool).await;
    play(&pool, ids, 900.0, None).await;
    let before = row(&pool, ids.0, ids.1).await;
    let old = Utc::now() - Duration::days(2);
    let replay = watch(&pool, ids, 100.0, Some(old)).await;
    let out = record_watch(&pool, &Hub::new(), ids.0, ids.1, &replay)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out.row["positionSeconds"], 900.0);
    assert!(
        out.written.is_none(),
        "a replay older than the state writes nothing"
    );
    assert_eq!(row(&pool, ids.0, ids.1).await, before);
}

#[sqlx::test(migrations = false)]
async fn newer_replay_is_applied_with_its_own_timestamp(pool: PgPool) {
    let ids = seed(&pool).await;
    play(&pool, ids, 100.0, None).await;
    let at = ms(Utc::now() + Duration::minutes(5));
    play(&pool, ids, 700.0, Some(at)).await;
    assert_eq!(row(&pool, ids.0, ids.1).await, (700.0, false, at));
}

#[sqlx::test(migrations = false)]
async fn replay_creates_a_missing_row_and_never_uncompletes(pool: PgPool) {
    let ids = seed(&pool).await;
    let at = ms(Utc::now() - Duration::hours(1));
    play(&pool, ids, 10.0, Some(at)).await;
    assert_eq!(row(&pool, ids.0, ids.1).await, (10.0, false, at));
    play(&pool, ids, 3590.0, None).await;
    play(
        &pool,
        ids,
        60.0,
        Some(ms(Utc::now() + Duration::minutes(5))),
    )
    .await;
    let (pos, completed, _) = row(&pool, ids.0, ids.1).await;
    assert!(completed && pos == 60.0);
}

#[sqlx::test(migrations = false)]
async fn finishing_a_range_file_completes_every_episode_it_plays(pool: PgPool) {
    let (user, _, _) = seed(&pool).await;
    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "folderName") VALUES ('S', 'series', 'S') RETURNING id"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ids: Vec<i32> = sqlx::query_scalar(
        r#"WITH ed AS (INSERT INTO editions ("mediaId", family) VALUES ($1, 'video') RETURNING id),
                g AS (INSERT INTO item_groups ("mediaId", "number") VALUES ($1, 1) RETURNING id),
                i AS (INSERT INTO items ("groupId", "mediaId", "editionId", "number", monitored)
                      SELECT g.id, $1, ed.id, n, true FROM g, ed, generate_series(1, 3) n RETURNING id, "number")
           SELECT id FROM i ORDER BY "number""#,
    )
    .bind(media)
    .fetch_all(&pool)
    .await
    .unwrap();
    let file: i32 = sqlx::query_scalar(
        r#"WITH f AS (INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId")
                      VALUES ($1, 'S01E01-E03.mkv', 1, 'x', (SELECT min(id) FROM library_folders)) RETURNING id),
                p AS (INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", "version")
                      SELECT i, f.id, $1, 0 FROM f, UNNEST($2::int[]) i RETURNING 1)
           SELECT id FROM f"#,
    )
    .bind(media)
    .bind(&ids)
    .fetch_one(&pool)
    .await
    .unwrap();
    let w = |position| Watch {
        position,
        duration: 3600.0,
        file,
        item: ids[0],
        episode: Some(ids[0]),
        client_played_at: None,
        family: Family::Video,
        last_chapter_start: None,
        progression: None,
        locator: None,
        clear_locator: false,
        external: false,
    };
    record_watch(&pool, &Hub::new(), user, media, &w(100.0))
        .await
        .unwrap();
    let done = || async {
        sqlx::query_scalar::<_, i64>(r#"SELECT count(*) FROM playback_states WHERE completed"#)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(done().await, 0, "a partial play completes nothing");
    record_watch(&pool, &Hub::new(), user, media, &w(3590.0))
        .await
        .unwrap();
    assert_eq!(
        done().await,
        3,
        "the owner and the two episodes the file also plays"
    );
    let history: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM playback_history"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history, 3);
}

#[sqlx::test(migrations = false)]
async fn live_beat_still_stamps_now(pool: PgPool) {
    let ids = seed(&pool).await;
    let t0 = Utc::now();
    play(&pool, ids, 50.0, None).await;
    assert!(row(&pool, ids.0, ids.1).await.2 >= t0 - Duration::seconds(1));
}

#[sqlx::test(migrations = false)]
async fn a_beat_without_progression_keeps_the_stored_one(pool: PgPool) {
    let ids = seed(&pool).await;
    let pool = &pool;
    let at = |p: Option<f64>, l: Option<serde_json::Value>| async move {
        let w = Watch {
            progression: p,
            locator: l,
            ..watch(pool, ids, 0.0, None).await
        };
        record_watch(pool, &Hub::new(), ids.0, ids.1, &w)
            .await
            .unwrap();
        let item = sole_item(pool, ids.1).await.unwrap().unwrap();
        find_state(pool, ids.0, item).await.unwrap().unwrap()
    };
    let r = at(Some(0.3), Some(serde_json::json!({"href": "a"}))).await;
    assert_eq!(
        (r.progression, r.locator),
        (Some(0.3), Some(serde_json::json!({"href": "a"})))
    );
    let r = at(None, None).await;
    assert_eq!(
        (r.progression, r.locator),
        (Some(0.3), Some(serde_json::json!({"href": "a"})))
    );
    let r = at(Some(0.5), None).await;
    assert_eq!(
        (r.progression, r.locator),
        (Some(0.5), Some(serde_json::json!({"href": "a"})))
    );
}

#[sqlx::test(migrations = false)]
async fn a_beat_naming_a_replaced_file_keeps_the_progress(pool: PgPool) {
    let ids = seed(&pool).await;
    let w = watch(&pool, ids, 300.0, None).await;
    sqlx::query("DELETE FROM media_files WHERE id = $1")
        .bind(ids.2)
        .execute(&pool)
        .await
        .unwrap();
    let hub = Hub::new();
    let beat = || record_watch(&pool, &hub, ids.0, ids.1, &w);
    assert!(beat().await.unwrap().is_none(), "a plain deleted file");
    sqlx::query(
        r#"INSERT INTO item_version_aliases ("itemId", version, "toVersion") VALUES ($1, 0, 1)"#,
    )
    .bind(w.item)
    .execute(&pool)
    .await
    .unwrap();
    assert!(beat().await.unwrap().is_some());
    let r = find_state(&pool, ids.0, w.item).await.unwrap().unwrap();
    assert_eq!((r.position_seconds, r.media_file_id), (300.0, None));
}

#[sqlx::test(migrations = false)]
async fn an_image_item_completes_on_its_progression(pool: PgPool) {
    let ids = seed(&pool).await;
    let base = watch(&pool, ids, 0.0, None).await;
    let beat = |progression| Watch {
        family: Family::Image,
        progression: Some(progression),
        ..base.clone()
    };
    record_watch(&pool, &Hub::new(), ids.0, ids.1, &beat(0.5))
        .await
        .unwrap();
    assert!(!row(&pool, ids.0, ids.1).await.1);
    record_watch(&pool, &Hub::new(), ids.0, ids.1, &beat(1.0))
        .await
        .unwrap();
    assert!(row(&pool, ids.0, ids.1).await.1);
}

#[sqlx::test(migrations = false)]
async fn a_replayed_reader_beat_sets_played_at(pool: PgPool) {
    let ids = seed(&pool).await;
    let at = ms(Utc::now() - Duration::minutes(5));
    let w = Watch {
        family: Family::Text,
        progression: Some(0.3),
        ..watch(&pool, ids, 0.0, Some(at)).await
    };
    record_watch(&pool, &Hub::new(), ids.0, ids.1, &w)
        .await
        .unwrap();
    let item = sole_item(&pool, ids.1).await.unwrap().unwrap();
    let played: Option<DateTime<Utc>> =
        sqlx::query_scalar(r#"SELECT "playedAt" FROM playback_states WHERE "itemId" = $1"#)
            .bind(item)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(played.is_some());
}
