//! The import of a finished recording, and the retention of what it linked.
use super::*;
use crate::ingest::disk::recorded;
use crate::livetv::recordings::{import, retention, schedule};

fn probe(height: u32) -> Value {
    json!({"ok": true, "info": {"video": [{"streamIndex": 0, "codec": "h264", "width": 1920, "height": height}],
        "audio": [], "subtitles": [], "durationSeconds": 60.0}})
}

/// The ingest queues jobs of its own on the same route.
fn remuxes(w: &World) -> usize {
    let jobs = w.c.fake.seen("POST", "/v1/jobs");
    let remux = |b: &Value| b["kind"]["type"] == "RecordingRemux";
    jobs.iter().filter(|j| remux(&j.body)).count()
}

/// Every remux job ends like this one; `error` is what a failed one says.
fn remux_fails(w: &World, error: &str) {
    w.c.fake
        .script("POST", "/v1/jobs", vec![ok(json!({"jobId": "r1"}))]);
    w.c.fake.script(
        "GET",
        "/v1/jobs/r1",
        vec![ok(
            json!({"jobId": "r1", "kind": "RecordingRemux", "mediaFileId": 0, "priority": "low",
            "state": "failed", "pct": 0, "createdMs": 1, "error": error}),
        )],
    );
}

/// A recording of channel A, `from` minutes away, that is over with `parts` part files on disk.
async fn over(w: &World, from: i64, title: &str, parts: u32) -> (i32, PathBuf) {
    w.c.fake.script("POST", "/v1/probe", vec![ok(probe(1080))]);
    let starts = w.programme("a", from, 30, title).await;
    let id = w.record(w.a, starts).await;
    let dir = w.dir.join(format!(".fliks-recordings/{id}"));
    std::fs::create_dir_all(&dir).unwrap();
    for n in 0..parts {
        std::fs::write(dir.join(format!("part-{n:03}.ts")), format!("{id}-{n}")).unwrap();
    }
    sqlx::query(
        r#"UPDATE livetv_recordings SET state = 'importing', "stagingDir" = $2 WHERE id = $1"#,
    )
    .bind(id)
    .bind(dir.to_str().unwrap())
    .execute(&w.c.pool)
    .await
    .unwrap();
    (id, dir)
}

/// What the engine publishes for the first group.
fn published(dir: &std::path::Path) {
    std::fs::write(dir.join("group-0.mkv"), b"mkv").unwrap();
}

/// `(season, episode)` of the file a row names.
async fn numbers(w: &World, id: i32) -> (i32, i32) {
    sqlx::query_as(
        r#"SELECT g."number", i."number" FROM livetv_recordings r
           JOIN item_parts p ON p."mediaFileId" = r."mediaFileId" JOIN items i ON i.id = p."itemId"
           JOIN item_groups g ON g.id = i."groupId" WHERE r.id = $1"#,
    )
    .bind(id)
    .fetch_one(&w.c.pool)
    .await
    .unwrap()
}

async fn files(w: &World) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM media_files")
        .fetch_one(&w.c.pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_published_output_is_taken_as_is_and_a_new_title_downloads_nothing(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 2).await;
    published(&dir);
    assert_eq!(import::import_row(&w.c.st, id, false).await.unwrap(), 1);
    assert_eq!(remuxes(&w), 0);
    let row = w.row(id).await;
    assert_eq!(row.state, "done");
    assert!(!dir.join("part-000.ts").exists() && !dir.join("group-0.mkv").exists());
    let monitored: bool = sqlx::query_scalar(
        r#"SELECT m.monitored OR m."monitorNewSeasons"
             OR EXISTS (SELECT 1 FROM item_groups g WHERE g."mediaId" = m.id AND g.monitored)
             OR EXISTS (SELECT 1 FROM items i WHERE i."mediaId" = m.id AND i.monitored)
           FROM media m WHERE m.id = $1"#,
    )
    .bind(row.media_id)
    .fetch_one(&w.c.pool)
    .await
    .unwrap();
    assert!(!monitored);
}

#[sqlx::test(migrations = false)]
async fn two_airings_in_a_day_are_two_episodes_and_a_rescan_keeps_them(pool: PgPool) {
    let w = world(pool).await;
    let (first, dir) = over(&w, 1, "Show", 1).await;
    published(&dir);
    import::import_row(&w.c.st, first, false).await.unwrap();
    let (second, dir) = over(&w, 40, "Show", 1).await;
    published(&dir);
    // One day whatever the clock: 40 minutes from now may be tomorrow.
    sqlx::query(
        r#"UPDATE livetv_recordings SET "startsAt" = (SELECT "startsAt" FROM livetv_recordings WHERE id = $1) WHERE id = $2"#,
    )
    .bind(first)
    .bind(second)
    .execute(&w.c.pool)
    .await
    .unwrap();
    import::import_row(&w.c.st, second, false).await.unwrap();
    let (a, b) = (numbers(&w, first).await, numbers(&w, second).await);
    assert_eq!((a.0, a.1 + 1), b);
    let media = w.row(first).await.media_id.unwrap();
    let url = format!("/api/media/{media}/rescan");
    let (_, admin) = viewer(&w.c, "admin", true).await;
    let (s, _) = call(&w.c.app, "POST", &url, &admin, None).await;
    assert_eq!(s, 201);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(
        (numbers(&w, first).await, numbers(&w, second).await),
        (a, b)
    );
}

#[sqlx::test(migrations = false)]
async fn a_crash_after_the_link_registers_the_same_file(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 1).await;
    published(&dir);
    import::import_row(&w.c.st, id, false).await.unwrap();
    let file: String = sqlx::query_scalar(r#"SELECT "relativePath" FROM media_files"#)
        .fetch_one(&w.c.pool)
        .await
        .unwrap();
    // As if the database write never happened: the link is there, the row is not.
    std::fs::hard_link(w.dir.join(&file), dir.join("group-0.mkv")).unwrap();
    std::fs::write(dir.join("part-000.ts"), b"x").unwrap();
    sqlx::query("DELETE FROM media_files")
        .execute(&w.c.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE livetv_recordings SET state = 'importing' WHERE id = $1")
        .bind(id)
        .execute(&w.c.pool)
        .await
        .unwrap();
    import::import_row(&w.c.st, id, false).await.unwrap();
    let after: Vec<String> = sqlx::query_scalar(r#"SELECT "relativePath" FROM media_files"#)
        .fetch_all(&w.c.pool)
        .await
        .unwrap();
    assert_eq!(after, [file]);
}

#[sqlx::test(migrations = false)]
async fn a_full_disk_imports_the_parts_of_both_groups(pool: PgPool) {
    let w = world(pool).await;
    let (id, _) = over(&w, 1, "Show", 2).await;
    let answers = vec![ok(probe(1080)), ok(probe(720)), ok(probe(1080))];
    w.c.fake.script("POST", "/v1/probe", answers);
    remux_fails(&w, "nospace");
    assert_eq!(import::import_row(&w.c.st, id, false).await.unwrap(), 2);
    assert_eq!(files(&w).await, 2);
    assert_eq!(w.row(id).await.state, "done");
}

#[sqlx::test(migrations = false)]
async fn an_engine_down_keeps_the_parts_until_retry(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 1).await;
    w.c.fake.script("POST", "/v1/jobs", vec![status(500)]);
    assert!(import::import_row(&w.c.st, id, false).await.is_err());
    assert_eq!(w.row(id).await.state, "importing");
    assert!(dir.join("part-000.ts").exists());
    sqlx::query("UPDATE livetv_recordings SET state = 'failed' WHERE id = $1")
        .bind(id)
        .execute(&w.c.pool)
        .await
        .unwrap();
    let url = format!("/api/livetv/recordings/{id}/retry");
    let (s, v) = call(&w.c.app, "POST", &url, &w.token, None).await;
    assert_eq!((s, v["state"].as_str()), (200, Some("importing")), "{v}");
    published(&dir);
    assert_eq!(import::import_row(&w.c.st, id, false).await.unwrap(), 1);
}

#[sqlx::test(migrations = false)]
async fn a_taken_name_gets_a_number(pool: PgPool) {
    let w = world(pool).await;
    for from in [1, 40] {
        let (id, dir) = over(&w, from, "Show", 1).await;
        sqlx::query(
            r#"UPDATE livetv_recordings SET "seasonNumber" = 1, "episodeNumber" = 1 WHERE id = $1"#,
        )
        .bind(id)
        .execute(&w.c.pool)
        .await
        .unwrap();
        published(&dir);
        import::import_row(&w.c.st, id, false).await.unwrap();
    }
    assert_eq!(files(&w).await, 2);
}

#[sqlx::test(migrations = false)]
async fn a_channel_restricted_after_the_recording_never_reaches_another_library(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 1).await;
    published(&dir);
    set(&w.c.pool, "livetv_restricted_groups", r#"["Live"]"#).await;
    import::import_row(&w.c.st, id, false).await.unwrap();
    let row = w.row(id).await;
    assert_eq!(
        (row.state.as_str(), row.reason.as_deref()),
        ("failed", Some("restricted"))
    );
    assert!(dir.join("part-000.ts").exists());
    let folder = w.dir.join("adult");
    std::fs::create_dir_all(&folder).unwrap();
    let adult = library(&w.c.pool, "Adult", "series", folder.to_str().unwrap()).await;
    set(
        &w.c.pool,
        "livetv_recording_restricted_library",
        &adult.to_string(),
    )
    .await;
    sqlx::query("UPDATE livetv_recordings SET state = 'importing' WHERE id = $1")
        .bind(id)
        .execute(&w.c.pool)
        .await
        .unwrap();
    import::import_row(&w.c.st, id, false).await.unwrap();
    let library: i32 = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(w.row(id).await.media_id)
        .fetch_one(&w.c.pool)
        .await
        .unwrap();
    assert_eq!(library, adult);
}

#[sqlx::test(migrations = false)]
async fn retention_takes_only_what_every_request_lets_go(pool: PgPool) {
    let w = world(pool).await;
    let mut ids = vec![];
    for from in [1, 40, 80, 120] {
        let (id, dir) = over(&w, from, "Show", 1).await;
        published(&dir);
        import::import_row(&w.c.st, id, false).await.unwrap();
        ids.push(id);
    }
    let rule: i32 = sqlx::query_scalar(
        r#"INSERT INTO livetv_recording_rules ("userId", "anyChannel", title, "seriesKey", "mediaType", "padBefore", "padAfter", "keepLast")
           VALUES ($1, true, 'Show', 'show', 'series', 0, 0, 1) RETURNING id"#,
    )
    .bind(w.uid)
    .fetch_one(&w.c.pool)
    .await
    .unwrap();
    // The oldest is the rule's, the next was also asked by hand, the third was kept for a gone rule.
    for (id, kind, by) in [
        (ids[0], "rule", Some(rule)),
        (ids[1], "hand", None),
        (ids[2], "keep", None),
        (ids[3], "rule", Some(rule)),
    ] {
        sqlx::query(r#"UPDATE livetv_recording_requests SET kind = $2, "ruleId" = $3 WHERE "recordingId" = $1"#)
            .bind(id)
            .bind(kind)
            .bind(by)
            .execute(&w.c.pool)
            .await
            .unwrap();
    }
    retention::run(&w.c.st).await;
    let left: Vec<i32> = sqlx::query_scalar(
        r#"SELECT id FROM livetv_recordings WHERE "mediaFileId" IS NOT NULL ORDER BY id"#,
    )
    .fetch_all(&w.c.pool)
    .await
    .unwrap();
    assert_eq!(left, ids[1..]);
}

#[sqlx::test(migrations = false)]
async fn a_title_another_library_holds_is_joined_only_when_a_requester_reads_it(pool: PgPool) {
    let w = world(pool).await;
    let folder = w.dir.join("other");
    std::fs::create_dir_all(&folder).unwrap();
    let other = library(&w.c.pool, "Other", "series", folder.to_str().unwrap()).await;
    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", "folderName") VALUES ('Show', 'series', $1, 'Show') RETURNING id"#,
    )
    .bind(other)
    .fetch_one(&w.c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'series', 'tmdb', '42')"#)
        .bind(media)
        .execute(&w.c.pool)
        .await
        .unwrap();
    let at = async |restricted: bool, visible: &[i32]| {
        recorded::placement(&w.c.st, w.library, "42", restricted, visible).await
    };
    assert_eq!(at(false, &[other]).await, (other, Some(media), false));
    assert_eq!(at(false, &[w.library]).await, (w.library, None, true));
    assert_eq!(at(true, &[other]).await, (w.library, None, true));
}

#[sqlx::test(migrations = false)]
async fn a_second_group_that_fails_to_link_keeps_its_parts(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 2).await;
    w.c.fake
        .script("POST", "/v1/probe", vec![ok(probe(1080)), ok(probe(720))]);
    published(&dir);
    // Nothing that can be linked.
    std::fs::create_dir(dir.join("group-1.mkv")).unwrap();
    assert!(import::import_row(&w.c.st, id, false).await.is_err());
    assert_eq!(files(&w).await, 1);
    assert!(!dir.join("part-000.ts").exists() && dir.join("part-001.ts").exists());
    assert_eq!(w.row(id).await.state, "importing");
}

#[sqlx::test(migrations = false)]
async fn a_part_the_probe_could_not_read_is_kept(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 1).await;
    let unread = json!({"ok": false, "info": {"video": [], "audio": [], "subtitles": []}});
    w.c.fake.script("POST", "/v1/probe", vec![ok(unread)]);
    assert!(import::import_row(&w.c.st, id, false).await.is_err());
    assert_eq!(w.row(id).await.state, "importing");
    assert!(dir.join("part-000.ts").exists() && !dir.join("groups.json").exists());
}

#[sqlx::test(migrations = false)]
async fn a_picture_without_a_size_neither_blocks_nor_splits(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 3).await;
    let stub = json!({"ok": true, "info": {"video": [{"streamIndex": 0, "codec": "h264", "width": 0, "height": 0}],
        "audio": [{"streamIndex": 1, "codec": "aac", "language": "und"}], "subtitles": [], "durationSeconds": 0.7}});
    w.c.fake.script(
        "POST",
        "/v1/probe",
        vec![ok(probe(1080)), ok(stub), ok(probe(1080))],
    );
    // One group: a second one would ask the engine for its own output.
    published(&dir);
    assert_eq!(import::import_row(&w.c.st, id, false).await.unwrap(), 1);
    assert_eq!(remuxes(&w), 0);
    assert_eq!(w.row(id).await.state, "done");
}

#[cfg(unix)]
#[sqlx::test(migrations = false)]
async fn a_part_that_cannot_be_read_is_tried_again(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 1).await;
    // A link to itself: every look at it errs, none says it is missing.
    let part = dir.join("part-001.ts");
    std::os::unix::fs::symlink(&part, &part).unwrap();
    assert!(import::import_row(&w.c.st, id, false).await.is_err());
    assert_eq!(w.row(id).await.state, "importing");
    assert!(dir.join("part-000.ts").exists());
}

#[sqlx::test(migrations = false)]
async fn a_file_a_download_overwrote_is_no_longer_the_recordings(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 1).await;
    published(&dir);
    import::import_row(&w.c.st, id, false).await.unwrap();
    let row = w.row(id).await;
    let (media, file) = (row.media_id.unwrap(), row.media_file_id.unwrap());
    let (path, episode): (String, i32) = sqlx::query_as(
        r#"SELECT f."relativePath", p."itemId" FROM media_files f
           JOIN item_parts p ON p."mediaFileId" = f.id WHERE f.id = $1"#,
    )
    .bind(file)
    .fetch_one(&w.c.pool)
    .await
    .unwrap();
    let download = w
        .dir
        .join("download")
        .join(std::path::Path::new(&path).file_name().unwrap());
    std::fs::create_dir_all(download.parent().unwrap()).unwrap();
    std::fs::write(&download, b"download").unwrap();
    let guard = w.c.st.ingest.media.lock(media).await;
    crate::ingest::library::ingest(
        &w.c.st,
        &guard,
        crate::ingest::library::Request {
            media_id: media,
            files: vec![crate::ingest::library::File {
                path: download,
                episode_id: Some(episode),
            }],
            transfer: crate::ingest::transfer::Method::Copy,
            fallback_quality: None,
            release_name: None,
            captured: false,
            force: true,
            uniquify_on_collision: false,
            folder_id: None,
            replace_existing: true,
            language: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(w.row(id).await.media_file_id, None);
}

#[sqlx::test(migrations = false)]
async fn a_hand_request_cleared_from_the_list_still_keeps_the_file(pool: PgPool) {
    let w = world(pool).await;
    let (other, _) = viewer(&w.c, "other", false).await;
    let rule = keep_last(&w, other, 1).await;
    let mut ids = vec![];
    for from in [1, 40] {
        let (id, dir) = over(&w, from, "Show", 1).await;
        published(&dir);
        import::import_row(&w.c.st, id, false).await.unwrap();
        sqlx::query(r#"INSERT INTO livetv_recording_requests ("recordingId", "userId", "ruleId", kind) VALUES ($1, $2, $3, 'rule')"#)
            .bind(id)
            .bind(other)
            .bind(rule)
            .execute(&w.c.pool)
            .await
            .unwrap();
        ids.push(id);
    }
    let url = format!("/api/livetv/recordings/{}", ids[0]);
    let (s, v) = call(&w.c.app, "DELETE", &url, &w.token, None).await;
    assert_eq!(s, 200, "{v}");
    retention::run(&w.c.st).await;
    assert!(w.row(ids[0]).await.media_file_id.is_some());
}

#[sqlx::test(migrations = false)]
async fn a_cleared_line_is_hidden_but_still_under_retention(pool: PgPool) {
    let w = world(pool).await;
    let rule = keep_last(&w, w.uid, 1).await;
    let (_, admin) = viewer(&w.c, "admin", true).await;
    let mut ids = vec![];
    for from in [1, 40] {
        let (id, dir) = over(&w, from, "Show", 1).await;
        published(&dir);
        sqlx::query(r#"UPDATE livetv_recording_requests SET kind = 'rule', "ruleId" = $2 WHERE "recordingId" = $1"#)
            .bind(id)
            .bind(rule)
            .execute(&w.c.pool)
            .await
            .unwrap();
        ids.push(id);
    }
    import::import_row(&w.c.st, ids[0], false).await.unwrap();
    let url = format!("/api/livetv/recordings/{}", ids[0]);
    let (s, v) = call(&w.c.app, "DELETE", &url, &w.token, None).await;
    assert_eq!(s, 200, "{v}");
    assert!(w.row(ids[0]).await.media_file_id.is_some());
    let (_, v) = call(&w.c.app, "GET", "/api/livetv/recordings", &admin, None).await;
    let listed: Vec<_> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["id"])
        .collect();
    assert_eq!(listed, [ids[1]]);
    import::import_row(&w.c.st, ids[1], false).await.unwrap();
    assert_eq!(files(&w).await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_film_whose_title_has_no_folder_fails_at_once_and_retries_once_it_has(pool: PgPool) {
    let w = world(pool).await;
    let folder = w.dir.join("films");
    std::fs::create_dir_all(&folder).unwrap();
    let films = library(&w.c.pool, "Films", "movie", folder.to_str().unwrap()).await;
    set(
        &w.c.pool,
        "livetv_recording_movie_library",
        &films.to_string(),
    )
    .await;
    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", "folderName") VALUES ('Film', 'movie', $1, '') RETURNING id"#,
    )
    .bind(films)
    .fetch_one(&w.c.pool)
    .await
    .unwrap();
    let (id, dir) = over(&w, 1, "Film", 1).await;
    published(&dir);
    sqlx::query(r#"UPDATE livetv_recordings SET "mediaType" = 'movie', "libraryId" = $2, "mediaId" = $3 WHERE id = $1"#)
        .bind(id)
        .bind(films)
        .bind(media)
        .execute(&w.c.pool)
        .await
        .unwrap();
    import::import_row(&w.c.st, id, false).await.unwrap();
    let row = w.row(id).await;
    assert_eq!(
        (row.state.as_str(), row.reason.as_deref()),
        ("failed", Some("no_folder"))
    );
    assert!(dir.join("part-000.ts").exists());
    sqlx::query(r#"UPDATE media SET "folderName" = 'Film' WHERE id = $1"#)
        .bind(media)
        .execute(&w.c.pool)
        .await
        .unwrap();
    let url = format!("/api/livetv/recordings/{id}/retry");
    let (s, v) = call(&w.c.app, "POST", &url, &w.token, None).await;
    assert_eq!(s, 200, "{v}");
    import::import_row(&w.c.st, id, false).await.unwrap();
    assert_eq!(w.row(id).await.state, "done");
}

#[sqlx::test(migrations = false)]
async fn a_file_already_gone_takes_no_place_in_keep_last(pool: PgPool) {
    let w = world(pool).await;
    let rule = keep_last(&w, w.uid, 2).await;
    let mut ids = vec![];
    for from in [1, 40, 80] {
        let (id, dir) = over(&w, from, "Show", 1).await;
        published(&dir);
        import::import_row(&w.c.st, id, false).await.unwrap();
        sqlx::query(r#"UPDATE livetv_recording_requests SET kind = 'rule', "ruleId" = $2 WHERE "recordingId" = $1"#)
            .bind(id)
            .bind(rule)
            .execute(&w.c.pool)
            .await
            .unwrap();
        ids.push(id);
    }
    sqlx::query("DELETE FROM media_files WHERE id = $1")
        .bind(w.row(ids[2]).await.media_file_id)
        .execute(&w.c.pool)
        .await
        .unwrap();
    retention::run(&w.c.st).await;
    assert_eq!(files(&w).await, 2);
}

#[sqlx::test(migrations = false)]
async fn an_unreadable_part_is_left_behind_on_the_last_try(pool: PgPool) {
    let w = world(pool).await;
    let (id, dir) = over(&w, 1, "Show", 2).await;
    std::fs::write(dir.join("part-002.ts"), b"").unwrap();
    let unread = json!({"ok": false, "info": {"video": [], "audio": [], "subtitles": []}});
    w.c.fake
        .script("POST", "/v1/probe", vec![ok(probe(1080)), ok(unread)]);
    published(&dir);
    assert!(import::import_row(&w.c.st, id, true).await.is_err());
    assert_eq!(files(&w).await, 1);
    assert!(dir.join("part-001.ts").exists() && !dir.join("part-000.ts").exists());
}

#[sqlx::test(migrations = false)]
async fn a_row_restricted_before_its_library_is_set_still_starts(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", -1, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    sqlx::query(r#"INSERT INTO livetv_group_access ("userId", "groupName") VALUES ($1, 'Live')"#)
        .bind(w.uid)
        .execute(&w.c.pool)
        .await
        .unwrap();
    set(&w.c.pool, "livetv_restricted_groups", r#"["Live"]"#).await;
    schedule::sweep(&w.c.st).await;
    assert_eq!(w.row(id).await.library_id, None);
    let lib = w.library.to_string();
    set(&w.c.pool, "livetv_recording_restricted_library", &lib).await;
    w.pass().await;
    let row = w.row(id).await;
    assert_eq!(
        (row.state.as_str(), row.library_id),
        ("recording", Some(w.library))
    );
}

/// A rule of `user` keeping the last `count`.
async fn keep_last(w: &World, user: i32, count: i32) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO livetv_recording_rules ("userId", "anyChannel", title, "seriesKey", "mediaType", "padBefore", "padAfter", "keepLast")
           VALUES ($1, true, 'Show', 'show', 'series', 0, 0, $2) RETURNING id"#,
    )
    .bind(user)
    .bind(count)
    .fetch_one(&w.c.pool)
    .await
    .unwrap()
}
