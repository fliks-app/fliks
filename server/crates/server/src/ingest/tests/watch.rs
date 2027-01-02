//! Watched library folders (`library-watch.md`): a temp library, the polling detector at a hundredth of its delays.
use super::*;
use std::sync::atomic::Ordering;

const FILM: &str = "Some Movie (2010)/Some.Movie.2010.1080p.mkv";

async fn until<F, Fut>(c: &Ctx, what: &str, mut f: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..400 {
        if f().await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let rows: Vec<(String, String, String, Option<String>)> =
        sqlx::query_as(r#"SELECT kind, state, "originKind", COALESCE(error::text, result::text) FROM tasks ORDER BY id"#)
            .fetch_all(&c.st.db)
            .await
            .unwrap();
    panic!("timed out waiting for {what}: {rows:?}");
}

#[test]
fn hidden_files_and_system_folders_are_not_listed() {
    let d = tmp();
    for n in [
        "#recycle/a.mkv",
        "@Recycle/a.mkv",
        "$RECYCLE.BIN/a.mkv",
        "@eaDir/a.mkv",
        ".Trashes/a.mkv",
        ".fliks-trash/a.mkv",
        "ok/._b.mkv",
        ".hack/H.mkv",
        "ok/c.mkv",
    ] {
        touch(&d.join(n), b"x");
    }
    let mut out = vec![];
    let listing = crate::ingest::disk::collect_checked(
        &d,
        0,
        &[fliks_domain::media::kind::MediaKind::Movie],
        &mut out,
    );
    let names: Vec<String> = out
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["H.mkv", "c.mkv"]);
    assert!(listing.complete && listing.dangling.is_empty());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_file_counts_for_one_kind_by_the_precedence_of_the_library_kinds() {
    use fliks_domain::media::kind::MediaKind::{Album, Book, Comic, Movie, Podcast, Series};
    let k = crate::ingest::kind_of;
    assert_eq!(k(&[Book, Comic], "a.cbz"), Some(Book));
    assert_eq!(k(&[Comic], "a.cbz"), Some(Comic));
    assert_eq!(k(&[Book, Comic], "a.pdf"), Some(Book));
    assert_eq!(k(&[Book], "a.mp3"), Some(Book));
    assert_eq!(k(&[Podcast], "a.mp3"), Some(Podcast));
    assert_eq!(k(&[Album], "a.wav"), Some(Album));
    assert_eq!(k(&[Album], "a.mkv"), None);
    assert_eq!(k(&[Movie, Series], "a.mkv"), Some(Movie));
    assert_eq!(k(&[Series], "a.mkv"), Some(Series));
    assert_eq!(k(&[Movie, Series], "a.flac"), None);
    assert_eq!(k(&[Movie], "Sample.mkv"), None);
}

#[test]
fn the_rows_of_a_watched_folder_are_listed_exactly_as_the_walk_reaches_them() {
    use fliks_domain::media::kind::MediaKind::{Album, Book, Comic, Movie, Podcast, Series};
    let names = [
        "x.mkv",
        "x.epub",
        "x.cbz",
        "x.flac",
        "x.mp3",
        "x.txt",
        "Sample.mkv",
        "._h.mkv",
    ];
    let dirs = [
        "",
        "a/",
        "a/b/",
        "a/b/c/",
        "a/b/c/d/",
        "a/b/c/d/e/",
        "a/Extras/",
        ".fliks-x/",
    ];
    let d = tmp();
    let mut rels = vec![];
    for dir in dirs {
        for n in names {
            touch(&d.join(format!("{dir}{n}")), b"x");
            rels.push(format!("{dir}{n}"));
        }
    }
    for types in [
        vec![Movie, Series],
        vec![Book],
        vec![Comic],
        vec![Album],
        vec![Podcast],
    ] {
        let mut out = vec![];
        crate::ingest::disk::collect_checked(&d, 0, &types, &mut out);
        let mut walked: Vec<String> = out
            .iter()
            .map(|p| crate::ingest::fsx::rel_under(&d, p).unwrap())
            .collect();
        let mut listed: Vec<String> = rels
            .iter()
            .filter(|r| crate::ingest::disk::is_listed(r, &types))
            .cloned()
            .collect();
        walked.sort();
        listed.sort();
        assert_eq!(walked, listed, "{types:?}");
        assert!(!walked.is_empty(), "{types:?}");
    }
    fs::remove_dir_all(d).unwrap();
}

/// A library of movies and series with its watch on (`mode`), its delays divided by 100.
async fn watched(pool: PgPool, mode: &str) -> (Ctx, i32, i32, PathBuf) {
    let c = ctx(pool).await;
    scan_whole(&c, 2.0);
    watch_on(c, mode).await
}

/// The engine's scan of every file ends at `end` seconds: the files are whole (the watch fails closed without a scan).
fn scan_whole(c: &Ctx, end: f64) {
    c.fake
        .script("POST", "/v1/jobs", vec![ok(json!({"jobId": "w1"}))]);
    c.fake.script(
        "GET",
        "/v1/jobs/w1",
        vec![ok(json!({
            "jobId": "w1", "kind": "Scan", "mediaFileId": 0, "priority": "high", "state": "done",
            "pct": 100, "createdMs": 1,
            "result": {"type": "Scan", "scan": {"keyframes": [], "end": end, "audioConfigChanges": {}}},
        }))],
    );
}

async fn watch_on(c: Ctx, mode: &str) -> (Ctx, i32, i32, PathBuf) {
    watch_library(c, mode, "movies", r#"["movie","series"]"#).await
}

/// `watch_on` for a library of any kinds, its folder `dir` under the test directory.
async fn watch_library(c: Ctx, mode: &str, dir: &str, types: &str) -> (Ctx, i32, i32, PathBuf) {
    c.st.watch.speedup.store(100, Ordering::Relaxed);
    let root = c.dir.join(dir);
    let lib = library(&c, "M", &root, types).await;
    let admin: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE libraries SET "watchMode" = $2, "watchUserId" = $3 WHERE id = $1"#)
        .bind(lib)
        .bind(mode)
        .bind(admin)
        .execute(&c.st.db)
        .await
        .unwrap();
    let folder: i32 =
        sqlx::query_scalar(r#"SELECT id FROM library_folders WHERE "libraryId" = $1"#)
            .bind(lib)
            .fetch_one(&c.st.db)
            .await
            .unwrap();
    c.st.watch.refresh(&c.st, lib);
    (c, lib, folder, root)
}

async fn linked(c: &Ctx) -> i64 {
    count(c, "SELECT count(*) FROM media_files").await
}

/// The roots whose body ended: `result.counts.total` is the number of children each queued (a failed root has none).
async fn totals(c: &Ctx) -> Vec<i64> {
    sqlx::query_scalar(
        r#"SELECT (result -> 'counts' ->> 'total')::bigint FROM tasks
           WHERE kind = 'WatchSync' AND "originKind" = 'watch' AND result -> 'counts' ->> 'total' IS NOT NULL ORDER BY id"#,
    )
    .fetch_all(&c.st.db)
    .await
    .unwrap()
}

async fn imports_queued(c: &Ctx) -> i64 {
    count(
        c,
        r#"SELECT count(*) FROM tasks WHERE kind = 'LibraryTitle' AND "originKind" = 'watch'"#,
    )
    .await
}

#[sqlx::test(migrations = false)]
async fn a_film_folder_copied_in_is_imported_in_place_by_one_watch_root(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    let src = root.join(FILM);
    touch(&src, b"movie");
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
    assert!(src.exists(), "a watch import links in place");
    until(&c, "the root's body", || async {
        !totals(&c).await.is_empty()
    })
    .await;
    assert_eq!(totals(&c).await, [1]);
    assert_eq!(
        count(&c, r#"SELECT count(*) FROM tasks WHERE kind = 'WatchSync'"#).await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn a_hundred_episodes_of_two_series_are_one_root_and_two_imports(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    for show in ["Alpha", "Beta"] {
        for e in 1..=50 {
            touch(
                &root.join(format!("{show}/Season 1/{show}.S01E{e:02}.1080p.mkv")),
                b"ep",
            );
        }
    }
    until(&c, "the episodes linked", || async {
        linked(&c).await == 100
    })
    .await;
    until(&c, "the root's body", || async {
        !totals(&c).await.is_empty()
    })
    .await;
    assert_eq!(totals(&c).await, [2]);
}

#[sqlx::test(migrations = false)]
async fn three_root_level_movies_are_three_imports(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    for n in [
        "One.2011.1080p.mkv",
        "Two.2012.1080p.mkv",
        "Three.2013.1080p.mkv",
    ] {
        touch(&root.join(n), b"movie");
    }
    until(&c, "three movies linked", || async {
        linked(&c).await == 3
    })
    .await;
    until(&c, "the root's body", || async {
        !totals(&c).await.is_empty()
    })
    .await;
    assert_eq!(totals(&c).await, [3]);
}

#[sqlx::test(migrations = false)]
async fn a_file_still_filling_waits_for_its_end(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    let src = root.join(FILM);
    touch(&src, b"a");
    let mut size = 1;
    for _ in 0..8 {
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        size += 1;
        touch(&src, &vec![b'a'; size]);
    }
    assert_eq!(imports_queued(&c).await, 0, "a growing file is not offered");
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
}

#[sqlx::test(migrations = false)]
async fn hidden_and_temporary_files_are_never_imported(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    for n in [
        "Film (2010)/._Film.2010.1080p.mkv",
        "Film (2010)/.Film.2010.1080p.mkv.a1B2c3",
        ".fliks-tmp-x.mkv",
    ] {
        touch(&root.join(n), b"x");
    }
    touch(&root.join(FILM), b"movie");
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(linked(&c).await, 1);
}

/// A 4800 s file whose scan ends at `short` the first time and at its end the second.
async fn scanned_twice(pool: PgPool, short: f64) -> Ctx {
    let c = ctx(pool).await;
    let mut p = probe_ok();
    p["info"]["durationSeconds"] = json!(4800.0);
    c.fake.script("POST", "/v1/probe", vec![ok(p)]);
    let scan = |end: f64, job: &str| {
        json!({"jobId": job, "kind": "Scan", "mediaFileId": 0, "priority": "high", "state": "done",
               "pct": 100, "createdMs": 1,
               "result": {"type": "Scan", "scan": {"keyframes": [], "end": end, "audioConfigChanges": {}}}})
    };
    c.fake.script(
        "POST",
        "/v1/jobs",
        vec![ok(json!({"jobId": "j1"})), ok(json!({"jobId": "j2"}))],
    );
    c.fake
        .script("GET", "/v1/jobs/j1", vec![ok(scan(short, "j1"))]);
    c.fake
        .script("GET", "/v1/jobs/j2", vec![ok(scan(4800.0, "j2"))]);
    c
}

#[sqlx::test(migrations = false)]
async fn a_file_that_ends_short_is_skipped_incomplete_then_imported_once_whole(pool: PgPool) {
    let (c, _, _, root) = watch_on(scanned_twice(pool, 1764.0).await, "polling").await;
    touch(&root.join(FILM), b"movie");
    until(&c, "the incomplete skip", || async {
        count(
            &c,
            r#"SELECT count(*) FROM tasks WHERE kind = 'LibraryTitle' AND state = 'skipped'
               AND error ->> 'key' = 'tasks.skipped.incomplete'"#,
        )
        .await
            == 1
    })
    .await;
    assert_eq!(linked(&c).await, 0);
    until(&c, "the film linked once whole", || async {
        linked(&c).await == 1
    })
    .await;
}

#[sqlx::test(migrations = false)]
async fn the_global_pause_holds_the_root_until_it_is_lifted(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    crate::tasks::pause::set(&c.st, None).await.unwrap();
    touch(&root.join(FILM), b"movie");
    until(&c, "the held root", || async {
        count(
            &c,
            r#"SELECT count(*) FROM tasks WHERE kind = 'WatchSync' AND state = 'queued'"#,
        )
        .await
            == 1
    })
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(linked(&c).await, 0);
    crate::tasks::pause::clear(&c.st).await.unwrap();
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
}

#[sqlx::test(migrations = false)]
async fn an_empty_directory_in_place_of_the_root_is_unavailable_and_removes_nothing(pool: PgPool) {
    let (c, _, folder, root) = watched(pool, "polling").await;
    touch(&root.join(FILM), b"movie");
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
    fs::rename(&root, c.dir.join("away")).unwrap();
    fs::create_dir(&root).unwrap();
    until(&c, "the folder unavailable", || async {
        c.st.watch
            .status(folder)
            .is_some_and(|s| s.detector == "unavailable" && s.reason == Some("empty"))
    })
    .await;
    // Past the grace (3 s) and many walks: a lost mount removes nothing.
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert_eq!(linked(&c).await, 1, "no row goes with the mount");
}

#[sqlx::test(migrations = false)]
async fn a_link_to_nothing_is_unavailable_and_never_removed(pool: PgPool) {
    let (c, _, folder, root) = watched(pool, "polling").await;
    films(&c, &root, 3).await;
    let file = root.join("Film 00 (2010)/Film.00.2010.1080p.mkv");
    fs::remove_file(&file).unwrap();
    symlink(c.dir.join("nowhere.mkv"), &file).unwrap();
    until(&c, "the dangling link seen", || async {
        c.st.watch
            .status(folder)
            .is_some_and(|s| s.detector == "unavailable" && s.reason == Some("dangling_links"))
    })
    .await;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert_eq!(
        linked(&c).await,
        3,
        "a link whose target is out of reach is not a removal"
    );
}

/// `n` films, each in its own folder, linked by the watch.
async fn films(c: &Ctx, root: &Path, n: usize) {
    for i in 0..n {
        touch(
            &root.join(format!("Film {i:02} (2010)/Film.{i:02}.2010.1080p.mkv")),
            b"movie",
        );
    }
    until(c, "every film linked", || async {
        linked(c).await == n as i64
    })
    .await;
}

#[sqlx::test(migrations = false)]
async fn a_deleted_title_folder_loses_its_rows_only_after_the_grace_and_two_walks(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    films(&c, &root, 12).await;
    fs::remove_dir_all(root.join("Film 00 (2010)")).unwrap();
    // The grace is 3 s here: several walks have seen the folder gone, and the row is still there.
    tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
    assert_eq!(linked(&c).await, 12, "no removal inside the grace");
    until(&c, "its row gone", || async { linked(&c).await == 11 }).await;
    assert!(root.join("Film 01 (2010)").exists());
}

#[sqlx::test(migrations = false)]
async fn a_mass_removal_waits_for_the_admin(pool: PgPool) {
    let (c, lib, folder, root) = watched(pool, "polling").await;
    films(&c, &root, 12).await;
    for i in 0..4 {
        fs::remove_dir_all(root.join(format!("Film {i:02} (2010)"))).unwrap();
    }
    until(&c, "the attention", || async {
        c.st.watch
            .status(folder)
            .is_some_and(|s| s.detector == "attention")
    })
    .await;
    assert_eq!(linked(&c).await, 12, "nothing goes before the confirmation");
    let (s, b) = call(
        &c,
        "POST",
        &format!("/api/libraries/{lib}/watch/confirm"),
        &c.admin,
        json!({}),
    )
    .await;
    assert_eq!((s, b), (200, json!({"confirmed": 1})));
    until(&c, "the rows gone", || async { linked(&c).await == 8 }).await;
}

#[sqlx::test(migrations = false)]
async fn a_renamed_title_folder_keeps_its_rows(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    touch(&root.join(FILM), b"movie");
    touch(
        &root.join("Other Movie (2011)/Other.Movie.2011.1080p.mkv"),
        b"other",
    );
    until(&c, "both linked", || async { linked(&c).await == 2 }).await;
    let ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM media_files ORDER BY id")
        .fetch_all(&c.st.db)
        .await
        .unwrap();
    fs::rename(root.join("Some Movie (2010)"), root.join("Some Movie 2010")).unwrap();
    until(&c, "the row follows", || async {
        count(
            &c,
            r#"SELECT count(*) FROM media_files WHERE "relativePath" LIKE 'Some Movie 2010/%'"#,
        )
        .await
            == 1
    })
    .await;
    let after: Vec<i32> = sqlx::query_scalar("SELECT id FROM media_files ORDER BY id")
        .fetch_all(&c.st.db)
        .await
        .unwrap();
    assert_eq!(
        after, ids,
        "a move keeps its rows, none is removed and imported"
    );
}

#[sqlx::test(migrations = false)]
async fn notifications_see_a_file_finished_by_a_rename_in_a_folder_that_had_no_video(pool: PgPool) {
    let (c, _, folder, root) = watched(pool, "notifications").await;
    until(&c, "the detector", || async {
        c.st.watch
            .status(folder)
            .is_some_and(|s| s.detector == "notifications" && s.last_walk_ms.is_some())
    })
    .await;
    // The title folder appears empty; the file arrives under a temporary name and is renamed. Without a poll
    // (3.6 minutes here) only a watch on the new, still empty folder can see the rename.
    let dir = root.join("Some Movie (2010)");
    fs::create_dir(&dir).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    touch(&dir.join(".Some.Movie.2010.1080p.mkv.a1B2c3"), b"movie");
    fs::rename(
        dir.join(".Some.Movie.2010.1080p.mkv.a1B2c3"),
        dir.join("Some.Movie.2010.1080p.mkv"),
    )
    .unwrap();
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
}

#[sqlx::test(migrations = false)]
async fn an_emptied_title_directory_keeps_its_rows_and_the_other_titles_still_import(pool: PgPool) {
    let (c, _, folder, root) = watched(pool, "polling").await;
    films(&c, &root, 12).await;
    // What an unmounted share leaves: the mount point, empty.
    fs::remove_file(root.join("Film 03 (2010)/Film.03.2010.1080p.mkv")).unwrap();
    until(&c, "the empty directory named", || async {
        c.st.watch.status(folder).is_some_and(|s| {
            s.detector == "polling"
                && s.reason == Some("empty")
                && s.detail
                    .as_deref()
                    .is_some_and(|d| d.contains("Film 03 (2010)"))
        })
    })
    .await;
    touch(
        &root.join("Late Film (2012)/Late.Film.2012.1080p.mkv"),
        b"movie",
    );
    until(&c, "the other title imported", || async {
        linked(&c).await == 13
    })
    .await;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert_eq!(linked(&c).await, 13, "the emptied folder's row is kept");
}

#[sqlx::test(migrations = false)]
async fn a_restarted_burst_imports_each_file_once(pool: PgPool) {
    let (c, lib, folder, root) = watched(pool, "off").await;
    touch(&root.join(FILM), b"movie");
    let payload = json!({
        "libraryId": lib, "folderId": folder, "path": root, "files": [FILM], "boot": true
    });
    for _ in 0..2 {
        let new = crate::tasks::NewTask::new("WatchSync")
            .origin(crate::tasks::Origin::new(crate::tasks::OriginKind::Watch))
            .payload(payload.clone());
        let ended = crate::tasks::run_now_and_wait(&c.st, new).await.unwrap();
        assert_eq!(
            ended.state,
            crate::tasks::TaskState::Done,
            "{:?}",
            ended.error
        );
    }
    assert_eq!(linked(&c).await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_restart_with_a_queued_root_and_a_running_import_imports_each_file_once(pool: PgPool) {
    use crate::tasks::{NewTask, Origin, OriginKind};
    let (c, lib, folder, root) = watched(pool, "off").await;
    let file = root.join(FILM);
    touch(&file, b"movie");
    let admin: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    crate::tasks::pause::set(&c.st, None).await.unwrap();
    let item = json!({"libraryId": lib, "type": "movie", "folderName": "Some Movie (2010)", "folderId": folder,
        "reorganize": false, "title": "Some Movie", "year": 2010, "provider": "tmdb", "auto": true,
        "files": [{"filePath": file}]});
    let import =
        super::super::disk::import_child(&item, admin, &[]).origin(Origin::new(OriginKind::Watch));
    let import = crate::tasks::enqueue(&c.st, import).await.unwrap().id;
    let root_task = NewTask::new("WatchSync")
        .origin(Origin::new(OriginKind::Watch))
        .payload(json!({"libraryId": lib, "folderId": folder, "path": root, "files": [FILM]}));
    crate::tasks::enqueue(&c.st, root_task).await.unwrap();
    // The server stopped while the import ran.
    sqlx::query("UPDATE tasks SET state = 'running', phase = 'body' WHERE id = $1")
        .bind(import)
        .execute(&c.st.db)
        .await
        .unwrap();
    crate::tasks::boot::recover(&c.st.db).await.unwrap();
    assert_eq!(
        count(
            &c,
            &format!("SELECT count(*) FROM tasks WHERE id = {import} AND state = 'queued'")
        )
        .await,
        1,
        "an in-place import resumes"
    );
    crate::tasks::pause::clear(&c.st).await.unwrap();
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(linked(&c).await, 1);
    assert_eq!(
        count(&c, "SELECT count(*) FROM tasks WHERE state = 'failed'").await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn folder_gone_reaches_only_the_folder_it_names(pool: PgPool) {
    let c = ctx(pool).await;
    let (a, b) = (c.dir.join("a"), c.dir.join("b"));
    let lib = library(&c, "M", &a, r#"["movie"]"#).await;
    fs::create_dir_all(&b).unwrap();
    let folder_a: i32 =
        sqlx::query_scalar(r#"SELECT id FROM library_folders WHERE "libraryId" = $1"#)
            .bind(lib)
            .fetch_one(&c.st.db)
            .await
            .unwrap();
    let folder_b: i32 = sqlx::query_scalar(
        r#"INSERT INTO library_folders ("libraryId", path) VALUES ($1, $2) RETURNING id"#,
    )
    .bind(lib)
    .bind(b.to_string_lossy().as_ref())
    .fetch_one(&c.st.db)
    .await
    .unwrap();
    let m = media(&c, lib, "Show", "movie").await;
    file_row(&c, m, "a.mkv").await;
    sqlx::query(
        r#"INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId")
           VALUES ($1, 'Show/b.mkv', 1, 'x', $2)"#,
    )
    .bind(m)
    .bind(folder_b)
    .execute(&c.st.db)
    .await
    .unwrap();
    // Neither title folder exists; only the one of folder A is a confirmed removal.
    let guard = c.st.ingest.media.lock(m).await;
    let opts = super::super::rescan::Opts {
        force: false,
        folder_gone: Some(folder_a),
        add_new: false,
    };
    super::super::rescan::rescan_files_with(&c.st, &guard, m, opts)
        .await
        .unwrap();
    let rows: Vec<String> =
        sqlx::query_scalar(r#"SELECT "relativePath" FROM media_files ORDER BY id"#)
            .fetch_all(&c.st.db)
            .await
            .unwrap();
    assert_eq!(rows, ["Show/b.mkv"], "the row of the other folder stays");
}

/// A `LibraryTitle` child as a manual batch builds it.
fn manual_import(item: &Value, user: i32) -> crate::tasks::NewTask {
    super::super::disk::batch_child(item, 0, 1, &json!(user), 1)
}

fn series_item(lib: i32, folder: i32, root: &Path, eps: &[u32]) -> Value {
    let files: Vec<Value> = eps
        .iter()
        .map(|e| json!({"filePath": root.join(format!("Show/Show.S01E{e:02}.1080p.mkv"))}))
        .collect();
    json!({"libraryId": lib, "type": "series", "folderName": "Show", "folderId": folder, "reorganize": false,
        "title": "Show", "provider": "tmdb", "auto": true, "files": files})
}

fn stamp(eps: &[u32]) -> Vec<Value> {
    eps.iter()
        .map(|e| json!({"rel": format!("Show/Show.S01E{e:02}.1080p.mkv"), "size": 2, "mtimeMs": 5}))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn a_watch_import_and_a_manual_one_of_one_title_join(pool: PgPool) {
    let (c, lib, folder, root) = watched(pool, "off").await;
    let file = root.join(FILM);
    touch(&file, b"movie");
    let admin: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    let item = json!({"libraryId": lib, "type": "movie", "folderName": "Some Movie (2010)", "folderId": folder,
        "reorganize": false, "title": "Some Movie", "year": 2010, "provider": "tmdb", "auto": true,
        "files": [{"filePath": file}]});
    crate::tasks::pause::set(&c.st, None).await.unwrap();
    let manual = crate::tasks::enqueue(&c.st, manual_import(&item, admin))
        .await
        .unwrap();
    let seen = [json!({"rel": FILM, "size": 5, "mtimeMs": 7})];
    let watch = super::super::disk::import_child(&item, admin, &seen);
    let joined = crate::tasks::enqueue(&c.st, watch).await.unwrap();
    assert!(
        joined.joined && joined.id == manual.id,
        "one import for one title"
    );
    let payload: Value = sqlx::query_scalar("SELECT payload FROM tasks WHERE id = $1")
        .bind(manual.id)
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    assert_eq!(
        payload["watch"]["files"],
        json!(seen),
        "the watch stamp and its completeness gate survive"
    );
    crate::tasks::pause::clear(&c.st).await.unwrap();
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
}

#[sqlx::test(migrations = false)]
async fn a_second_burst_of_one_series_joining_a_queued_import_loses_nothing(pool: PgPool) {
    let (c, lib, folder, root) = watched(pool, "off").await;
    let admin: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    crate::tasks::pause::set(&c.st, None).await.unwrap();
    let first = super::super::disk::import_child(
        &series_item(lib, folder, &root, &[1, 2]),
        admin,
        &stamp(&[1, 2]),
    );
    let first = crate::tasks::enqueue(&c.st, first).await.unwrap();
    let second = super::super::disk::import_child(
        &series_item(lib, folder, &root, &[3]),
        admin,
        &stamp(&[3]),
    );
    let second = crate::tasks::enqueue(&c.st, second).await.unwrap();
    assert!(second.joined && second.id == first.id);
    let payload: Value = sqlx::query_scalar("SELECT payload FROM tasks WHERE id = $1")
        .bind(first.id)
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    let files = payload["item"]["files"].as_array().unwrap().len();
    let stamped = payload["watch"]["files"].as_array().unwrap().len();
    assert_eq!((files, stamped), (3, 3), "{payload}");
}

#[sqlx::test(migrations = false)]
async fn a_manual_import_of_a_whole_series_joining_a_watch_one_takes_every_file(pool: PgPool) {
    let (c, lib, folder, root) = watched(pool, "off").await;
    let admin: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    for e in 1..=3 {
        touch(&root.join(format!("Show/Show.S01E{e:02}.1080p.mkv")), b"xx");
    }
    crate::tasks::pause::set(&c.st, None).await.unwrap();
    let watch = super::super::disk::import_child(
        &series_item(lib, folder, &root, &[1]),
        admin,
        &stamp(&[1]),
    );
    let watch = crate::tasks::enqueue(&c.st, watch).await.unwrap();
    let mut whole = series_item(lib, folder, &root, &[]);
    whole.as_object_mut().unwrap().remove("files");
    let manual = crate::tasks::enqueue(&c.st, manual_import(&whole, admin))
        .await
        .unwrap();
    assert!(manual.joined && manual.id == watch.id);
    crate::tasks::pause::clear(&c.st).await.unwrap();
    until(&c, "every episode linked", || async {
        linked(&c).await == 3
    })
    .await;
}

#[sqlx::test(migrations = false)]
async fn a_second_burst_joining_a_running_import_is_rerun_with_its_files(pool: PgPool) {
    let (c, lib, folder, root) = watched(pool, "off").await;
    let admin: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    crate::tasks::pause::set(&c.st, None).await.unwrap();
    let first = super::super::disk::import_child(
        &series_item(lib, folder, &root, &[1, 2]),
        admin,
        &stamp(&[1, 2]),
    );
    let first = crate::tasks::enqueue(&c.st, first).await.unwrap();
    sqlx::query("UPDATE tasks SET state = 'running', phase = 'body' WHERE id = $1")
        .bind(first.id)
        .execute(&c.st.db)
        .await
        .unwrap();
    let second = super::super::disk::import_child(
        &series_item(lib, folder, &root, &[3]),
        admin,
        &stamp(&[3]),
    );
    let second = crate::tasks::enqueue(&c.st, second).await.unwrap();
    assert!(second.id == first.id && second.outcome == crate::tasks::Outcome::Rerun);
    let (files, flag): (Value, bool) = sqlx::query_as(
        r#"SELECT payload #> '{item,files}', "rerunRequested" FROM tasks WHERE id = $1"#,
    )
    .bind(first.id)
    .fetch_one(&c.st.db)
    .await
    .unwrap();
    assert_eq!((files.as_array().unwrap().len(), flag), (3, true));
}

fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let mut w = ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (n, b) in entries {
        w.start_file(*n, o).unwrap();
        w.write_all(b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nxxxx";

fn epub_bytes(title: &str) -> Vec<u8> {
    let container = br#"<?xml version="1.0"?><container><rootfiles>
      <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = format!(
        r#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title>
        <dc:creator>Una Roe</dc:creator></metadata><manifest/></package>"#
    );
    zip_bytes(&[
        ("META-INF/container.xml", container),
        ("OEBPS/content.opf", opf.as_bytes()),
    ])
}

fn cbz_bytes() -> Vec<u8> {
    zip_bytes(&[("1.png", PNG), ("2.png", PNG)])
}

fn pdf_bytes(whole: bool) -> Vec<u8> {
    let mut b = b"%PDF-1.4\n1 0 obj<<>>endobj\n".to_vec();
    if whole {
        b.extend_from_slice(b"trailer<<>>\n%%EOF\n");
    }
    b
}

/// The audio probe every file of the test answers with, and an engine scan ending at `end` of its 60 s.
fn audio_engine(c: &Ctx, end: f64) {
    c.fake.script(
        "POST",
        "/v1/probe",
        vec![ok(json!({"ok": true, "info": {"video": [], "audio": [{"streamIndex": 0, "codec": "mp3", "language": "und"}],
            "subtitles": [], "durationSeconds": 60.0,
            "tags": {"album": "Orfaline", "artist": "Olympe Faucheval"}}}))],
    );
    scan_whole(c, end);
}

async fn titles_of(c: &Ctx, kind: &str) -> i64 {
    count(
        c,
        &format!("SELECT count(*) FROM media WHERE type = '{kind}'"),
    )
    .await
}

/// Every file of the test is written with its own bytes: the watch tells files by size and mtime.
fn track(root: &Path, rel: &str, n: u8) {
    touch(&root.join(rel), &vec![n; 10 + n as usize]);
}

#[sqlx::test(migrations = false)]
async fn each_format_is_proven_whole_by_its_own_structure(pool: PgPool) {
    use crate::ingest::library::unfinished;
    let c = ctx(pool).await;
    let d = c.dir.join("proof");
    let epub = epub_bytes("Alpha");
    let cbz = cbz_bytes();
    let cut = |b: &[u8]| b[..b.len() - 30].to_vec();
    let mut zeroed = epub.clone();
    let n = zeroed.len();
    zeroed[n - 40..].fill(0);
    let mut mobi = vec![0u8; 200];
    mobi[76..78].copy_from_slice(&2u16.to_be_bytes());
    mobi[78..82].copy_from_slice(&100u32.to_be_bytes());
    mobi[86..90].copy_from_slice(&120u32.to_be_bytes());
    let cases: Vec<(&str, Vec<u8>, bool)> = vec![
        ("a.epub", epub.clone(), true),
        ("b.epub", zeroed, false),
        ("c.cbz", cbz.clone(), true),
        ("d.cbz", cut(&cbz), false),
        ("e.pdf", pdf_bytes(true), true),
        ("f.pdf", pdf_bytes(false), false),
        (
            "g.fb2",
            b"<FictionBook><body>x</body></FictionBook>\n".to_vec(),
            true,
        ),
        ("h.fb2", b"<FictionBook><body>x</bo".to_vec(), false),
        ("i.mobi", mobi.clone(), true),
        ("j.mobi", mobi[..110].to_vec(), false),
    ];
    for (name, bytes, whole) in cases {
        touch(&d.join(name), &bytes);
        let why = unfinished(&c.st, &d.join(name)).await;
        assert_eq!(why.is_none(), whole, "{name}: {why:?}");
    }
}

#[sqlx::test(migrations = false)]
async fn an_audio_file_ending_short_of_its_declared_end_is_not_whole(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 50.0);
    track(&c.dir, "short.mp3", 1);
    let why = crate::ingest::library::unfinished(&c.st, &c.dir.join("short.mp3")).await;
    assert!(why.is_some_and(|w| w.starts_with("data ends")));
}

#[sqlx::test(migrations = false)]
async fn an_audio_file_whose_scan_reaches_its_declared_end_is_whole(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 58.0);
    track(&c.dir, "whole.mp3", 2);
    assert_eq!(
        crate::ingest::library::unfinished(&c.st, &c.dir.join("whole.mp3")).await,
        None
    );
}

#[sqlx::test(migrations = false)]
async fn an_audio_file_with_an_estimated_duration_is_not_judged_by_it(pool: PgPool) {
    let c = ctx(pool).await;
    c.fake.script(
        "POST",
        "/v1/probe",
        vec![ok(json!({"ok": true, "info": {"video": [], "audio": [{"streamIndex": 0, "codec": "aac", "language": "und"}],
            "subtitles": [], "durationSeconds": 7980.0, "durationEstimated": true}}))],
    );
    scan_whole(&c, 300.0);
    track(&c.dir, "estimated.aac", 3);
    assert_eq!(
        crate::ingest::library::unfinished(&c.st, &c.dir.join("estimated.aac")).await,
        None
    );
}

#[sqlx::test(migrations = false)]
async fn a_new_album_folder_is_one_import_anchored_by_its_folder(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    for n in 1..=3 {
        track(&root, &format!("Ana/Alpha/0{n}.mp3"), n);
    }
    until(&c, "the tracks linked", || async { linked(&c).await == 3 }).await;
    until(&c, "the root's body", || async {
        !totals(&c).await.is_empty()
    })
    .await;
    assert_eq!(totals(&c).await, [1]);
    assert_eq!(titles_of(&c, "album").await, 1);
    let folder: String =
        sqlx::query_scalar(r#"SELECT "folderName" FROM media WHERE type = 'album'"#)
            .fetch_one(&c.st.db)
            .await
            .unwrap();
    assert_eq!(folder, "Ana/Alpha");
    assert!(root.join("Ana/Alpha/01.mp3").exists());
}

#[sqlx::test(migrations = false)]
async fn a_track_added_to_an_imported_album_joins_it_anchored_or_not(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    track(&root, "Ana/Alpha/01.mp3", 1);
    track(&root, "loose-a.mp3", 2);
    track(&root, "loose-b.mp3", 3);
    until(&c, "three tracks linked", || async {
        linked(&c).await == 3
    })
    .await;
    assert_eq!(titles_of(&c, "album").await, 2);
    track(&root, "Ana/Alpha/02.mp3", 4);
    track(&root, "loose-c.mp3", 5);
    until(&c, "five tracks linked", || async { linked(&c).await == 5 }).await;
    assert_eq!(
        titles_of(&c, "album").await,
        2,
        "no second media for a new track"
    );
}

#[sqlx::test(migrations = false)]
async fn a_new_podcast_episode_joins_its_show(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "pods", r#"["podcast"]"#).await;
    track(&root, "Show/one.mp3", 1);
    until(&c, "the first episode", || async { linked(&c).await == 1 }).await;
    track(&root, "Show/two.mp3", 2);
    until(&c, "the second episode", || async { linked(&c).await == 2 }).await;
    assert_eq!(titles_of(&c, "podcast").await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_new_epub_is_one_book_and_an_unfinished_second_format_holds_it_whole(pool: PgPool) {
    let c = ctx(pool).await;
    let (c, _, _, root) = watch_library(c, "polling", "books", r#"["book"]"#).await;
    touch(&root.join("Una Roe/Alpha/Alpha.epub"), &epub_bytes("Alpha"));
    touch(&root.join("Una Roe/Alpha/Alpha.pdf"), &pdf_bytes(false));
    until(&c, "the pdf waits", || async {
        !totals(&c).await.is_empty()
    })
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(linked(&c).await, 0, "the epub waits for its pdf");
    touch(&root.join("Una Roe/Alpha/Alpha.pdf"), &pdf_bytes(true));
    until(&c, "both formats linked", || async {
        linked(&c).await == 2
    })
    .await;
    assert_eq!(titles_of(&c, "book").await, 1);
}

#[sqlx::test(migrations = false)]
async fn an_audiobook_folder_of_parts_is_one_book(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "books", r#"["book"]"#).await;
    for n in 1..=3 {
        track(&root, &format!("Una Roe/Alpha/Part {n}.mp3"), n);
    }
    until(&c, "the parts linked", || async { linked(&c).await == 3 }).await;
    assert_eq!(titles_of(&c, "book").await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_cbz_is_one_volume_and_the_next_issue_joins_it(pool: PgPool) {
    let c = ctx(pool).await;
    let (c, _, _, root) = watch_library(c, "polling", "comics", r#"["comic"]"#).await;
    touch(&root.join("Beta/Issue 1.cbz"), &cbz_bytes());
    until(&c, "the first issue", || async { linked(&c).await == 1 }).await;
    touch(
        &root.join("Beta/Issue 2.cbz"),
        &zip_bytes(&[("1.png", PNG), ("3.png", PNG)]),
    );
    until(&c, "the second issue", || async { linked(&c).await == 2 }).await;
    assert_eq!(titles_of(&c, "comic").await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_comic_cut_short_waits_then_is_imported_once_whole(pool: PgPool) {
    let c = ctx(pool).await;
    let (c, _, _, root) = watch_library(c, "polling", "comics", r#"["comic"]"#).await;
    let whole = cbz_bytes();
    touch(&root.join("Beta/Issue 1.cbz"), &whole[..whole.len() - 30]);
    until(&c, "the incomplete skip", || async {
        count(
            &c,
            r#"SELECT count(*) FROM tasks WHERE kind = 'LibraryTitle' AND state = 'skipped'
               AND error ->> 'key' = 'tasks.skipped.incomplete'"#,
        )
        .await
            == 1
    })
    .await;
    assert_eq!(linked(&c).await, 0);
    touch(&root.join("Beta/Issue 1.cbz"), &whole);
    until(&c, "the issue linked once whole", || async {
        linked(&c).await == 1
    })
    .await;
}

async fn confirm_removals(c: &Ctx, lib: i32) -> u16 {
    let path = format!("/api/libraries/{lib}/watch/confirm");
    call(c, "POST", &path, &c.admin, json!({})).await.0
}

#[sqlx::test(migrations = false)]
async fn a_removed_track_loses_its_row_and_a_deleted_album_folder_its_rows(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, lib, folder, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    for n in 1..=3 {
        track(&root, &format!("Ana/Alpha/0{n}.mp3"), n);
    }
    until(&c, "the tracks linked", || async { linked(&c).await == 3 }).await;
    // One title of one is over the guard's ratio: the removal waits for the admin.
    let held = |c: &Ctx| {
        c.st.watch
            .status(folder)
            .is_some_and(|s| s.detector == "attention")
    };
    fs::remove_file(root.join("Ana/Alpha/03.mp3")).unwrap();
    until(&c, "the attention", || async { held(&c) }).await;
    assert_eq!(confirm_removals(&c, lib).await, 200);
    until(&c, "the track removed", || async { linked(&c).await == 2 }).await;
    fs::remove_dir_all(root.join("Ana")).unwrap();
    track(&root, "Bo/Beta/01.mp3", 9);
    until(&c, "the folder gone", || async {
        if held(&c) {
            confirm_removals(&c, lib).await;
        }
        count(
            &c,
            r#"SELECT count(*) FROM media_files WHERE "relativePath" LIKE 'Ana/%'"#,
        )
        .await
            == 0
    })
    .await;
}

#[sqlx::test(migrations = false)]
async fn a_renamed_album_folder_keeps_its_rows(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    for n in 1..=2 {
        track(&root, &format!("Ana/Alpha/0{n}.mp3"), n);
    }
    until(&c, "the tracks linked", || async { linked(&c).await == 2 }).await;
    let before: Vec<i32> = sqlx::query_scalar("SELECT id FROM media_files ORDER BY id")
        .fetch_all(&c.st.db)
        .await
        .unwrap();
    fs::rename(root.join("Ana/Alpha"), root.join("Ana/Alpha 2")).unwrap();
    until(&c, "the album renamed", || async {
        count(
            &c,
            r#"SELECT count(*) FROM media WHERE type = 'album' AND "folderName" = 'Ana/Alpha 2'"#,
        )
        .await
            == 1
    })
    .await;
    let after: Vec<i32> = sqlx::query_scalar("SELECT id FROM media_files ORDER BY id")
        .fetch_all(&c.st.db)
        .await
        .unwrap();
    assert_eq!(before, after);
}

async fn file_ids(c: &Ctx) -> Vec<i32> {
    sqlx::query_scalar("SELECT id FROM media_files ORDER BY id")
        .fetch_all(&c.st.db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_folder_renamed_with_its_files_keeps_its_rows(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    for n in 1..=2 {
        track(&root, &format!("Ana/Alpha/0{n}.mp3"), n);
    }
    until(&c, "the tracks linked", || async { linked(&c).await == 2 }).await;
    let before = file_ids(&c).await;
    fs::create_dir_all(root.join("Ana/Beta")).unwrap();
    fs::rename(
        root.join("Ana/Alpha/01.mp3"),
        root.join("Ana/Beta/01 One.mp3"),
    )
    .unwrap();
    fs::rename(
        root.join("Ana/Alpha/02.mp3"),
        root.join("Ana/Beta/02 Two.mp3"),
    )
    .unwrap();
    fs::remove_dir(root.join("Ana/Alpha")).unwrap();
    until(&c, "the album renamed", || async {
        count(
            &c,
            r#"SELECT count(*) FROM media WHERE type = 'album' AND "folderName" = 'Ana/Beta'"#,
        )
        .await
            == 1
    })
    .await;
    assert_eq!(file_ids(&c).await, before);
    assert_eq!(titles_of(&c, "album").await, 1);
}

#[sqlx::test(migrations = false)]
async fn loose_tracks_moved_together_into_a_folder_keep_their_rows(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    track(&root, "a.mp3", 1);
    track(&root, "b.mp3", 2);
    until(&c, "the tracks linked", || async { linked(&c).await == 2 }).await;
    let before = file_ids(&c).await;
    fs::create_dir_all(root.join("Moved")).unwrap();
    fs::rename(root.join("a.mp3"), root.join("Moved/a.mp3")).unwrap();
    fs::rename(root.join("b.mp3"), root.join("Moved/b.mp3")).unwrap();
    until(&c, "the rows moved", || async {
        count(
            &c,
            r#"SELECT count(*) FROM media_files WHERE "relativePath" LIKE 'Moved/%'"#,
        )
        .await
            == 2
    })
    .await;
    assert_eq!(file_ids(&c).await, before);
    assert_eq!(titles_of(&c, "album").await, 1);
}

#[sqlx::test(migrations = false)]
async fn an_album_copied_in_slower_than_the_settle_is_one_album(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    for n in 1..=2 {
        track(&root, &format!("Ana/Alpha/0{n}.mp3"), n);
    }
    let last = root.join("Ana/Alpha/03.mp3");
    for step in 1..=6u8 {
        touch(&last, &vec![3; 10 * step as usize]);
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    until(&c, "the three tracks linked", || async {
        linked(&c).await == 3
    })
    .await;
    assert_eq!(titles_of(&c, "album").await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_merge_being_written_is_never_imported_nor_listed(pool: PgPool) {
    let c = ctx(pool).await;
    let (c, lib, _, root) = watch_library(c, "polling", "books", r#"["book"]"#).await;
    media(&c, lib, "Alpha", "book").await;
    touch(&root.join("Alpha/.fliks-merge-1.m4b"), b"merged");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert_eq!(imports_queued(&c).await, 0);
    assert!(!super::super::disk::is_listed(
        "Alpha/.fliks-merge-1.m4b",
        &[fliks_domain::media::kind::MediaKind::Book]
    ));
}

#[sqlx::test(migrations = false)]
async fn a_watch_rescan_of_a_book_links_no_new_file_and_a_manual_one_does(pool: PgPool) {
    let c = ctx(pool).await;
    let (c, lib, _, root) = watch_library(c, "off", "books", r#"["book"]"#).await;
    let m = media(&c, lib, "Alpha", "book").await;
    touch(&root.join("Alpha/Alpha.epub"), &epub_bytes("Alpha"));
    let run = |add_new: bool| {
        let c = &c;
        async move {
            let guard = c.st.ingest.media.lock(m).await;
            let opts = super::super::rescan::Opts {
                force: false,
                folder_gone: None,
                add_new,
            };
            super::super::rescan::rescan_files_with(&c.st, &guard, m, opts)
                .await
                .unwrap();
        }
    };
    run(false).await;
    assert_eq!(linked(&c).await, 0);
    run(true).await;
    assert_eq!(linked(&c).await, 1);
}

#[sqlx::test(migrations = false)]
async fn an_episode_still_growing_at_the_cap_is_not_imported_until_it_settles(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    let ep = |n: u32| root.join(format!("Alpha/Season 1/Alpha.S01E0{n}.1080p.mkv"));
    touch(&ep(1), b"one");
    let grown = ep(2);
    for step in 1..=80usize {
        touch(&grown, &vec![b'x'; 5 + step]);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(linked(&c).await, 1, "only the settled episode is imported");
    until(&c, "the second episode", || async { linked(&c).await == 2 }).await;
}

#[sqlx::test(migrations = false)]
async fn a_name_in_a_decomposed_form_is_imported_like_any_other(pool: PgPool) {
    let (c, _, _, root) = watched(pool, "polling").await;
    touch(
        &root.join("Cafe\u{301}/Season 1/Cafe\u{301}.S01E01.1080p.mkv"),
        b"ep",
    );
    until(&c, "the episode linked", || async { linked(&c).await == 1 }).await;
}

#[sqlx::test(migrations = false)]
async fn a_held_book_comes_back_while_the_root_has_other_children(pool: PgPool) {
    let c = ctx(pool).await;
    let (c, _, _, root) = watch_library(c, "polling", "mixed", r#"["book","movie"]"#).await;
    scan_whole(&c, 2.0);
    touch(&root.join("Una Roe/Alpha/Alpha.epub"), &epub_bytes("Alpha"));
    touch(&root.join("Una Roe/Alpha/Alpha.pdf"), &pdf_bytes(false));
    touch(&root.join(FILM), b"movie");
    until(&c, "the film linked", || async { linked(&c).await == 1 }).await;
    touch(&root.join("Una Roe/Alpha/Alpha.pdf"), &pdf_bytes(true));
    until(&c, "both formats linked", || async {
        linked(&c).await == 3
    })
    .await;
    assert_eq!(titles_of(&c, "book").await, 1);
}

#[sqlx::test(migrations = false)]
async fn two_bursts_of_loose_tracks_of_one_album_make_one_album(pool: PgPool) {
    let c = ctx(pool).await;
    audio_engine(&c, 60.0);
    let (c, _, _, root) = watch_library(c, "polling", "music", r#"["album"]"#).await;
    track(&root, "Ana/one.mp3", 1);
    until(&c, "the first track", || async { linked(&c).await == 1 }).await;
    track(&root, "Ana/two.mp3", 2);
    until(&c, "the second track", || async { linked(&c).await == 2 }).await;
    assert_eq!(titles_of(&c, "album").await, 1);
}

/// A copy of two files into `folder` of a watched library whose second probe is slow: the watch runs between them.
async fn slow_two_part_transfer(
    kind: &str,
    types: &str,
    folder: &str,
    names: [&str; 2],
    pool: PgPool,
) {
    let c = ctx(pool).await;
    let probe = || {
        ok(
            json!({"ok": true, "info": {"video": [], "audio": [{"streamIndex": 0, "codec": "mp3", "language": "und"}],
            "subtitles": [], "durationSeconds": 60.0,
            "tags": {"album": "Orfaline", "artist": "Olympe Faucheval"}}}),
        )
    };
    c.fake.script(
        "POST",
        "/v1/probe",
        vec![
            probe(),
            probe(),
            crate::engine::testkit::slow(2500, probe()),
            probe(),
        ],
    );
    scan_whole(&c, 60.0);
    let (c, lib, _, _) = watch_library(c, "polling", "shelf", types).await;
    let m = media(&c, lib, folder, kind).await;
    sqlx::query("UPDATE media SET title = 'Orfaline' WHERE id = $1")
        .bind(m)
        .execute(&c.st.db)
        .await
        .unwrap();
    let src = c.dir.join("incoming");
    let files: Vec<crate::ingest::library::File> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            track(&src, n, i as u8 + 1);
            crate::ingest::library::File {
                path: src.join(n),
                episode_id: None,
            }
        })
        .collect();
    let guard = c.st.ingest.media.lock(m).await;
    let st = c.st.clone();
    let slow = tokio::spawn(async move {
        crate::ingest::library::ingest(
            &st,
            &guard,
            crate::ingest::library::Request {
                media_id: m,
                files,
                transfer: crate::ingest::transfer::Method::Copy,
                fallback_quality: None,
                release_name: None,
                captured: false,
                force: false,
                uniquify_on_collision: false,
                folder_id: None,
                replace_existing: false,
                language: None,
            },
        )
        .await
        .unwrap()
    });
    until(&c, "the first part linked", || async {
        linked(&c).await >= 1
    })
    .await;
    let settles = || count(&c, r#"SELECT count(*) FROM tasks WHERE kind = 'Settle'"#);
    assert_eq!(
        settles().await,
        0,
        "no settle while parts are still landing"
    );
    let out = slow.await.unwrap();
    assert_eq!(settles().await, 1, "one settle once the batch ends");
    assert_eq!(out.imported.len(), 2);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(linked(&c).await, 2);
    assert_eq!(titles_of(&c, kind).await, 1, "one media");
    assert_eq!(
        count(
            &c,
            r#"SELECT count(*) FROM tasks WHERE kind = 'LibraryTitle'"#
        )
        .await,
        0,
        "the watch imports nothing the transfer registered"
    );
}

#[sqlx::test(migrations = false)]
async fn a_slow_audiobook_transfer_into_a_watched_library_is_one_book(pool: PgPool) {
    slow_two_part_transfer(
        "book",
        r#"["book"]"#,
        "Una Roe/Alpha",
        ["Part 1.mp3", "Part 2.mp3"],
        pool,
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn a_slow_album_transfer_into_a_watched_library_is_one_album(pool: PgPool) {
    slow_two_part_transfer(
        "album",
        r#"["album"]"#,
        "Olympe Faucheval/Orfaline",
        ["01.mp3", "02.mp3"],
        pool,
    )
    .await;
}
