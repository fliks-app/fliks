//! Karaoke core (`karaoke.md`): stems served with ranges and ACL, state, invalidation, eviction.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_engine_core::api::SessionKind;
use fliks_server::{
    account_session::QueueState,
    config::Config,
    events::{Identity, event::Repeat},
    karaoke::stale::{Aligned, Pitched, Stamp},
    karaoke::store::{self, New},
    presence::{LiveSession, now_ms},
    state::AppState,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn ctx(pool: &PgPool) -> (Router, AppState, String) {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["album"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
        INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (10, 'Alpha', 1973, 'album', 1, 'a');
        INSERT INTO album_details ("mediaId", "primaryType") VALUES (10, 'album');
        INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (1, 10, 'audio', 1, 1);
        INSERT INTO items (id, "mediaId", "editionId", title) VALUES (1, 10, 1, 'One');
        INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES (1, 10, 1, 1, 200000);
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
          (1, 10, 1, '1.flac', 1, 'FLAC', '{}'), (2, 10, 1, '2.flac', 1, 'FLAC', '{}');
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 1, 10, 0, 0);
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    let t = session::token(&st, 1, "admin").await;
    let app = fliks_server::karaoke::router()
        .merge(fliks_server::lyrics::router())
        .with_state(st.clone());
    (app, st, t)
}

async fn call(
    app: &Router,
    t: &str,
    method: &str,
    uri: &str,
    range: Option<&str>,
) -> (u16, Vec<u8>) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {t}"));
    if let Some(r) = range {
        b = b.header("range", r);
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

struct Dir(std::path::PathBuf);

impl Dir {
    fn new() -> Self {
        let d = std::env::temp_dir().join(format!(
            "fliks-karaoke-{}",
            fliks_server::config::random_hex(4)
        ));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

async fn stem(st: &AppState, dir: &std::path::Path, file: i32, kind: &str, model: &str) {
    let path = dir.join(format!("{file}-{kind}.opus"));
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(&path, b"0123456789").unwrap();
    store::put(
        &st.db,
        &New {
            file,
            kind,
            model,
            model_version: "1",
            provider: "cpu",
            path: path.to_str().unwrap(),
            size: 10,
            duration_ms: 200_000,
            revision: 1,
            audio: Some("a"),
        },
    )
    .await
    .unwrap();
}

/// An engine whose `Pcm` jobs write a few bytes and end at once: what the stem identity decodes.
async fn pcm_engine() -> String {
    use axum::{http::StatusCode, response::IntoResponse};
    use fliks_engine_core::api::{BgJobState, JobPriority, JobResult, JobSnapshot, PcmMeta};
    let app = Router::new().fallback(|req: Request<Body>| async move {
        let (method, path) = (req.method().to_string(), req.uri().path().to_owned());
        let body = axum::body::to_bytes(req.into_body(), 1 << 20)
            .await
            .unwrap();
        let ok = |v: Value| axum::Json(v).into_response();
        match (method.as_str(), path.as_str()) {
            ("GET", "/v1/hello") => ok(json!({"engineVersion": "0.2.0", "protocolVersion": 1,
                "instanceId": "x", "features": ["probe", "capabilities", "events"]})),
            ("GET", "/v1/config") => ok(json!({"revision": 1})),
            ("PUT", "/v1/config") => ok(json!({})),
            ("POST", "/v1/jobs") => {
                let req: Value = serde_json::from_slice(&body).unwrap();
                let out = req["kind"]["output"].as_str().unwrap();
                std::fs::write(out, b"pcm").unwrap();
                ok(json!({"jobId": hex(out)}))
            }
            ("GET", p) if p.starts_with("/v1/jobs/") => {
                let out = unhex(p.trim_start_matches("/v1/jobs/"));
                let snap = JobSnapshot {
                    job_id: hex(&out),
                    kind: "Pcm".into(),
                    media_file_id: 1,
                    priority: JobPriority::Low,
                    state: BgJobState::Done,
                    pct: 100.0,
                    created_ms: 0.0,
                    started_ms: None,
                    ended_ms: None,
                    result: Some(JobResult::Pcm {
                        pcm: PcmMeta {
                            path: out,
                            bytes: 3.0,
                            rate: 24_000,
                            channels: 1,
                        },
                    }),
                    error: None,
                    device: None,
                    pause_reason: None,
                };
                ok(serde_json::to_value(snap).unwrap())
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    url
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

/// [`ctx`] on an engine that decodes (`pcm_engine`), the library in a real folder.
async fn ctx_engine(pool: &PgPool) -> (AppState, Dir) {
    let url = pcm_engine().await;
    let _ = ctx(pool).await;
    let lib = Dir::new();
    std::fs::create_dir_all(lib.path()).unwrap();
    std::fs::write(lib.path().join("1.flac"), b"x").unwrap();
    sqlx::query("UPDATE library_folders SET path = $1")
        .bind(lib.path().to_str().unwrap())
        .execute(pool)
        .await
        .unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "FLIKS_ENGINE_URL" => Some(url.clone()),
        "FLIKS_ENGINE_TOKEN" => Some("tok".into()),
        _ => None,
    });
    let st = AppState::new(pool.clone(), cfg, SECRET);
    st.engine.start(pool.clone(), 4849).await;
    (st, lib)
}

#[sqlx::test(migrations = false)]
async fn a_forced_run_needs_the_right_to_edit_the_track(pool: PgPool) {
    let (app, st, admin) = ctx(&pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions) VALUES (60, 'Viewer', '["media.read"]');
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (2, 'reader', false, 60);
           INSERT INTO library_user_access ("userId", "libraryId") VALUES (2, 1);"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    let reader = session::token(&st, 2, "reader").await;
    let force = |t: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/items/1/karaoke")
            .header("authorization", format!("Bearer {t}"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"align":false,"melody":true,"force":true}"#))
            .unwrap()
    };
    assert_eq!(
        app.clone().oneshot(force(&reader)).await.unwrap().status(),
        403
    );
    assert_eq!(app.oneshot(force(&admin)).await.unwrap().status(), 409);
}

#[sqlx::test(migrations = false)]
async fn a_stem_is_served_with_ranges_to_a_session_or_its_own_file_token(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    let dir = Dir::new();
    stem(&st, dir.path(), 1, "vocals", "m").await;
    let uri = "/api/media-files/1/stems/vocals";
    let (s, body) = call(&app, &t, "GET", uri, None).await;
    assert_eq!((s, body.as_slice()), (200, &b"0123456789"[..]));
    let (s, body) = call(&app, &t, "GET", uri, Some("bytes=2-4")).await;
    assert_eq!((s, body.as_slice()), (206, &b"234"[..]));
    assert_eq!(
        call(&app, &t, "GET", "/api/media-files/1/stems/guide", None)
            .await
            .0,
        404
    );
    assert_eq!(
        call(&app, &t, "GET", "/api/media-files/1/stems/other", None)
            .await
            .0,
        404
    );
    let own = session::stream_for(&st, 1, "admin", 1).await;
    assert_eq!(call(&app, &own, "GET", uri, None).await.0, 200);
    let other = session::stream_for(&st, 1, "admin", 2).await;
    assert_eq!(call(&app, &other, "GET", uri, None).await.0, 401);
    let unbound = session::stream(&st, 1, "admin").await;
    assert_eq!(call(&app, &unbound, "GET", uri, None).await.0, 401);
}

#[sqlx::test(migrations = false)]
async fn the_state_lists_the_stems_and_a_delete_removes_them_and_the_generated_lyrics(
    pool: PgPool,
) {
    let (app, st, t) = ctx(&pool).await;
    let dir = Dir::new();
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    let none = json_of(&body);
    assert_eq!(
        (&none["state"], &none["fileId"]),
        (&json!("none"), &json!(1))
    );
    for k in store::KINDS {
        stem(&st, dir.path(), 1, k, "m").await;
    }
    sqlx::query(
        r#"INSERT INTO lyrics ("itemId", kind, lang, sync, source, doc)
           VALUES (1, 'main', 'und', 'word', 'generated', '{"agents":[],"lines":[]}')"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    let ready = json_of(&body);
    assert_eq!(
        (&ready["state"], &ready["lyrics"]),
        (&json!("ready"), &json!(true))
    );
    assert_eq!(ready["stems"]["vocals"]["size"], 10);
    assert!(ready["stems"]["guide"].is_null());
    assert_eq!(
        call(&app, &t, "DELETE", "/api/items/1/karaoke", None)
            .await
            .0,
        204
    );
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    let gone = json_of(&body);
    assert_eq!(
        (&gone["state"], &gone["lyrics"]),
        (&json!("none"), &json!(false))
    );
    assert!(!dir.path().exists());
}

#[sqlx::test(migrations = false)]
async fn preparing_needs_the_setting_then_the_engine(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    assert_eq!(
        call(&app, &t, "POST", "/api/items/1/karaoke", None).await.0,
        409
    );
    sqlx::query("INSERT INTO app_settings (key, value) VALUES ('karaoke.enabled', 'true')")
        .execute(&st.db)
        .await
        .unwrap();
    assert_eq!(
        call(&app, &t, "POST", "/api/items/1/karaoke", None).await.0,
        503
    );
    assert_eq!(
        call(&app, &t, "GET", "/api/items/99/karaoke", None).await.0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn stems_are_outdated_by_other_audio_and_evicted_by_the_budget(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let dir = Dir::new();
    for (file, model) in [(1, "old"), (2, "new")] {
        for k in store::KINDS {
            stem(&st, dir.path(), file, k, model).await;
        }
    }
    assert!(store::valid(&st.db, 2, &want("new", "1")).await.unwrap());
    // Another model's stems stay served until the file is separated again.
    assert!(!store::valid(&st.db, 1, &want("new", "1")).await.unwrap());
    assert_eq!(
        store::missing(&st.db, 1, Some(&want("new", "1")))
            .await
            .unwrap(),
        store::KINDS
    );
    assert_eq!(store::rows(&st.db, 1).await.unwrap().len(), 2);
    // Other audio in the file (a new recording) outdates the stems; unknown audio too.
    for (file_audio, valid) in [(Some("b"), false), (None, false), (Some("a"), true)] {
        sqlx::query(r#"UPDATE derived_audio SET "fileAudioSha256" = $1 WHERE "mediaFileId" = 2"#)
            .bind(file_audio)
            .execute(&st.db)
            .await
            .unwrap();
        assert_eq!(
            store::valid(&st.db, 2, &want("new", "1")).await.unwrap(),
            valid
        );
    }
    // Rows younger than the grace are never evicted, even over the budget.
    assert_eq!(store::evict(&st.db, 0).await.unwrap(), 0);
    // A file goes whole, and a young row protects its siblings.
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() - interval '1 hour' WHERE kind <> 'vocals'"#)
        .execute(&st.db)
        .await
        .unwrap();
    assert_eq!(store::evict(&st.db, 10).await.unwrap(), 0);
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() - interval '1 hour'"#)
        .execute(&st.db)
        .await
        .unwrap();
    assert_eq!(store::evict(&st.db, 10).await.unwrap(), 4);
    assert_eq!(store::total(&st.db).await.unwrap(), 0);
}

#[sqlx::test(migrations = false)]
async fn eviction_spares_stems_a_commit_rewrote_while_it_picked_the_file(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let dir = Dir::new();
    for k in store::KINDS {
        stem(&st, dir.path(), 1, k, "old").await;
    }
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() - interval '1 hour'"#)
        .execute(&st.db)
        .await
        .unwrap();
    // A commit rewrites the stems and holds their rows; the eviction picked the file before it.
    let mut tx = st.db.begin().await.unwrap();
    for k in store::KINDS {
        let path = dir.path().join(format!("1-{k}-new.opus"));
        store::put_in(
            &mut tx,
            &New {
                file: 1,
                kind: k,
                model: "new",
                model_version: "1",
                provider: "cpu",
                path: path.to_str().unwrap(),
                size: 10,
                duration_ms: 200_000,
                revision: 1,
                audio: Some("a"),
            },
        )
        .await
        .unwrap();
    }
    let db = st.db.clone();
    let evicting = tokio::spawn(async move { store::evict(&db, 0).await.unwrap() });
    loop {
        let waiting: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE wait_event_type = 'Lock' AND query ILIKE 'DELETE FROM derived_audio%')"#,
        )
        .fetch_one(&st.db)
        .await
        .unwrap();
        if waiting {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    tx.commit().await.unwrap();
    assert_eq!(evicting.await.unwrap(), 0);
    assert_eq!(
        store::rows(&st.db, 1).await.unwrap().len(),
        store::KINDS.len()
    );
}

#[sqlx::test(migrations = false)]
async fn a_karaoke_request_touches_every_stem_of_the_file_and_serving_does_not(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let dir = Dir::new();
    for k in store::KINDS {
        stem(&st, dir.path(), 1, k, "m").await;
    }
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() - interval '1 hour'"#)
        .execute(&st.db)
        .await
        .unwrap();
    let fresh = || async {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*) FROM derived_audio WHERE "lastUsedAt" > now() - interval '1 minute'"#,
        )
        .fetch_one(&st.db)
        .await
        .unwrap()
    };
    assert!(store::serve(&st.db, 1, "vocals").await.unwrap().is_some());
    assert!(store::serve(&st.db, 1, "other").await.unwrap().is_none());
    assert_eq!(fresh().await, 0);
    store::touch(&st.db, 1).await.unwrap();
    assert_eq!(fresh().await, 2);
}

#[sqlx::test(migrations = false)]
async fn a_melody_never_overwrites_a_lyrics_edit_made_while_it_ran(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let doc = |text: &str| {
        json!({"agents": [], "lines": [{"text": text, "cues": [
            {"start": 0, "end": 5, "byteStart": 0, "byteEnd": text.len()}]}]})
    };
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO lyrics ("itemId", kind, lang, sync, source, doc)
           VALUES (1, 'main', 'und', 'word', 'generated', $1) RETURNING id"#,
    )
    .bind(sqlx::types::Json(doc("la la")))
    .fetch_one(&st.db)
    .await
    .unwrap();
    let snapshot = |text: &str| serde_json::from_value(doc(text)).unwrap();
    let notes = vec![vec![(0, 5, 60.0)]];
    sqlx::query("UPDATE lyrics SET doc = $2 WHERE id = $1")
        .bind(id)
        .bind(sqlx::types::Json(doc("edited")))
        .execute(&st.db)
        .await
        .unwrap();
    assert!(
        !fliks_server::karaoke::run::write_pitch(
            &mut st.db.acquire().await.unwrap(),
            id,
            &snapshot("la la"),
            &notes,
            &pitched()
        )
        .await
        .unwrap()
    );
    let kept: Value = sqlx::query_scalar("SELECT doc FROM lyrics WHERE id = $1")
        .bind(id)
        .fetch_one(&st.db)
        .await
        .unwrap();
    assert_eq!(kept, doc("edited"));
    assert!(
        fliks_server::karaoke::run::write_pitch(
            &mut st.db.acquire().await.unwrap(),
            id,
            &snapshot("edited"),
            &notes,
            &pitched()
        )
        .await
        .unwrap()
    );
    let pitched: Value = sqlx::query_scalar("SELECT doc FROM lyrics WHERE id = $1")
        .bind(id)
        .fetch_one(&st.db)
        .await
        .unwrap();
    assert_eq!(pitched["lines"][0]["cues"][0]["pitch"], 60.0);
}

#[sqlx::test(migrations = false)]
async fn a_reader_without_access_to_the_library_gets_404_on_the_stems(pool: PgPool) {
    let (app, st, _t) = ctx(&pool).await;
    let dir = Dir::new();
    stem(&st, dir.path(), 1, "vocals", "m").await;
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions) VALUES (60, 'Viewer', '["media.read"]');
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (2, 'reader', false, 60);"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    let t = session::token(&st, 2, "reader").await;
    let uri = "/api/media-files/1/stems/vocals";
    assert_eq!(call(&app, &t, "GET", uri, None).await.0, 404);
    assert_eq!(
        call(&app, &t, "GET", "/api/items/1/karaoke", None).await.0,
        404
    );
    sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") VALUES (2, 1)"#)
        .execute(&st.db)
        .await
        .unwrap();
    assert_eq!(call(&app, &t, "GET", uri, None).await.0, 200);
}

#[sqlx::test(migrations = false)]
async fn a_generated_row_does_not_stop_a_provider_fetch(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    sqlx::query(
        r#"INSERT INTO lyrics ("itemId", kind, lang, sync, source, doc)
           VALUES (1, 'main', 'und', 'word', 'generated', '{"agents":[],"lines":[]}')"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    assert!(
        !fliks_server::lyrics::store::has_synced_main(&st.db, 1)
            .await
            .unwrap()
    );
}

#[sqlx::test(migrations = false)]
async fn ultrastar_stems_are_imported_kept_and_dropped_with_their_header(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    let dir = Dir::new();
    let song = |head: &str| format!("#TITLE:T\n#BPM:120\n{head}\n: 0 4 0 la\nE\n");
    std::fs::write(dir.path().join("1.flac"), b"x").unwrap();
    std::fs::write(dir.path().join("v.mp3"), b"vocals").unwrap();
    std::fs::write(dir.path().join("i.mp3"), b"instr").unwrap();
    let run = |text: String| {
        std::fs::write(dir.path().join("1.txt"), text).unwrap();
        let st = st.clone();
        let audio = dir.path().join("1.flac");
        async move {
            let listing = fliks_server::lyrics::discover::listing(audio.parent().unwrap()).await;
            fliks_server::lyrics::discover::file(
                &st,
                1,
                1,
                &audio,
                Some(200_000),
                Some(&Default::default()),
                &listing,
            )
            .await
            .unwrap();
        }
    };
    run(song(
        "#VOCALS:v.mp3\n#INSTRUMENTAL:i.mp3\n#INSTRUMENTAL2:../x",
    ))
    .await;
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    let state = json_of(&body);
    assert_eq!(state["state"], "ready");
    assert!(state["stems"]["vocals"].is_object() && state["stems"]["instrumental"].is_object());
    assert!(state["stems"]["guide"].is_null());
    assert_eq!(
        call(&app, &t, "GET", "/api/media-files/1/stems/vocals", None)
            .await
            .1,
        b"vocals"
    );
    assert!(store::valid(&st.db, 1, &want("m", "1")).await.unwrap());
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() - interval '1 hour'"#)
        .execute(&st.db)
        .await
        .unwrap();
    assert_eq!(store::evict(&st.db, 0).await.unwrap(), 0);
    // A header naming a path or a missing file imports nothing; one kind dropped removes its row.
    run(song("#VOCALS:v.mp3\n#INSTRUMENTAL:../i.mp3")).await;
    assert_eq!(store::rows(&st.db, 1).await.unwrap().len(), 1);
    run(song("")).await;
    assert!(store::rows(&st.db, 1).await.unwrap().is_empty());
    store::invalidate_files(&st.db, &[1]).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn without_a_cdg_the_state_says_so_and_the_route_is_404_or_401(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    assert_eq!(json_of(&body)["cdg"], false);
    assert_eq!(
        call(&app, &t, "GET", "/api/media-files/1/cdg", None)
            .await
            .0,
        404
    );
    let own = session::stream_for(&st, 1, "admin", 2).await;
    assert_eq!(
        call(&app, &own, "GET", "/api/media-files/1/cdg", None)
            .await
            .0,
        401
    );
}

async fn import_row(st: &AppState, file: i32, kind: &str, provider: &str) {
    store::put(
        &st.db,
        &New {
            file,
            kind,
            model: "ultrastar",
            model_version: "1",
            provider,
            path: "/nowhere",
            size: 10,
            duration_ms: 200_000,
            revision: 1,
            audio: Some("a"),
        },
    )
    .await
    .unwrap();
}

fn want(model: &str, version: &str) -> Stamp {
    Stamp {
        model: model.into(),
        version: version.into(),
        revision: 1,
    }
}

fn m() -> Stamp {
    want("m", "1")
}

fn aligned(model: &str, text: &str) -> Aligned {
    Aligned {
        by: want(model, "1"),
        text: text.into(),
        matched: 0.1,
        fallback: None,
        audio: None,
    }
}

fn pitched() -> Pitched {
    Pitched {
        by: want("pitch", "1"),
        analysis: None,
        audio: None,
    }
}

async fn second_track(st: &AppState) {
    sqlx::raw_sql(
        r#"INSERT INTO items (id, "mediaId", "editionId", title) VALUES (2, 10, 1, 'Two');
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES (2, 10, 1, 2, 200000);
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (2, 2, 10, 0, 0);"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn the_background_pass_skips_a_track_with_both_imported_stems(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    second_track(&st).await;
    assert_eq!(
        store::unprepared(&st.db, &[], 20, &m(), true, false)
            .await
            .unwrap(),
        [2, 1]
    );
    import_row(&st, 1, "vocals", "import").await;
    assert_eq!(
        store::unprepared(&st.db, &[], 20, &m(), true, false)
            .await
            .unwrap(),
        [2, 1],
        "one import is not enough"
    );
    import_row(&st, 1, "instrumental", "import").await;
    assert_eq!(
        store::unprepared(&st.db, &[], 20, &m(), true, false)
            .await
            .unwrap(),
        [2]
    );
    assert_eq!(
        store::unprepared(&st.db, &[2], 20, &m(), true, false)
            .await
            .unwrap(),
        Vec::<i32>::new()
    );
    for kind in store::KINDS {
        import_row(&st, 2, kind, "cpu").await;
    }
    // Stems of another model come after tracks with none; those of the current model are done.
    assert_eq!(
        store::unprepared(&st.db, &[], 20, &m(), true, false)
            .await
            .unwrap(),
        [2]
    );
    assert!(
        store::unprepared(&st.db, &[], 20, &want("ultrastar", "1"), true, false)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrations = false)]
async fn without_separations_the_pass_still_aligns_lyrics_that_came_after_the_stems(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    second_track(&st).await;
    for kind in store::KINDS {
        import_row(&st, 1, kind, "import").await;
    }
    let want = m();
    let unprepared = |separate, sync| store::unprepared(&st.db, &[], 20, &want, separate, sync);
    assert!(
        unprepared(false, true).await.unwrap().is_empty(),
        "no lyrics yet"
    );
    sqlx::query(
        r#"INSERT INTO lyrics ("itemId", kind, lang, sync, source, doc)
           VALUES (1, 'main', 'und', 'line', 'provider:lrclib', '{"agents":[],"lines":[]}')"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    assert_eq!(unprepared(false, true).await.unwrap(), [1]);
    assert_eq!(unprepared(true, true).await.unwrap(), [2, 1]);
    assert!(unprepared(false, false).await.unwrap().is_empty());
}

#[sqlx::test(migrations = false)]
async fn imports_stay_out_of_the_disk_budget_they_cannot_be_evicted_for(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    for kind in ["vocals", "instrumental"] {
        import_row(&st, 1, kind, "import").await;
    }
    assert_eq!(store::total(&st.db).await.unwrap(), 0);
    for kind in store::KINDS {
        import_row(&st, 2, kind, "cpu").await;
    }
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() - interval '1 hour'"#)
        .execute(&st.db)
        .await
        .unwrap();
    assert_eq!(store::total(&st.db).await.unwrap(), 20);
    assert_eq!(
        store::evict(&st.db, 20).await.unwrap(),
        0,
        "the generated stems fit alone"
    );
    assert_eq!(store::evict(&st.db, 0).await.unwrap(), 2);
    assert_eq!(store::rows(&st.db, 1).await.unwrap().len(), 2);
}

#[sqlx::test(migrations = false)]
async fn a_failed_copy_keeps_the_imported_stem_the_header_still_names(pool: PgPool) {
    use std::os::unix::fs::PermissionsExt;
    let (_app, st, _t) = ctx(&pool).await;
    let dir = Dir::new();
    std::fs::write(dir.path().join("1.flac"), b"x").unwrap();
    std::fs::write(dir.path().join("v.mp3"), b"vocals").unwrap();
    std::fs::write(dir.path().join("i.mp3"), b"instr").unwrap();
    std::fs::write(
        dir.path().join("1.txt"),
        "#TITLE:T\n#BPM:120\n#VOCALS:v.mp3\n#INSTRUMENTAL:i.mp3\n: 0 4 0 la\nE\n",
    )
    .unwrap();
    let audio = dir.path().join("1.flac");
    let run = || async {
        let listing = fliks_server::lyrics::discover::listing(dir.path()).await;
        fliks_server::lyrics::discover::file(
            &st,
            1,
            1,
            &audio,
            Some(200_000),
            Some(&Default::default()),
            &listing,
        )
        .await
        .unwrap();
    };
    run().await;
    let held = store::rows(&st.db, 1).await.unwrap();
    assert_eq!(held.len(), 2);
    // A longer vocals file that cannot be read: the copy fails, the held one stays.
    std::fs::write(dir.path().join("v.mp3"), b"vocals, longer").unwrap();
    std::fs::set_permissions(
        dir.path().join("v.mp3"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    run().await;
    let after = store::rows(&st.db, 1).await.unwrap();
    assert_eq!(after.len(), 2);
    assert!(store::valid(&st.db, 1, &want("m", "1")).await.unwrap());
    store::invalidate_files(&st.db, &[1]).await.unwrap();
}

use fliks_engine_core::api::{JobResultRequest, SeparateOutput, StemUpload};
use fliks_server::karaoke::remote::{profile_of, result, result_for, upload_path};
use fliks_server::tasks::exec::worker::{NewWorkerJob, enqueue_in};

/// A random job id: parallel tests share the uploads folder.
async fn separate_lease(st: &AppState) -> i64 {
    let mut new = NewWorkerJob::new("separate", json!({}), "h");
    new.media_file_id = Some(1);
    new.priority = -1;
    let mut tx = st.db.begin().await.unwrap();
    let queued = enqueue_in(&mut tx, &new).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tasks SET state = 'running', phase = 'leased', attempt = 1 WHERE id = $1")
        .bind(queued.task_id)
        .execute(&st.db)
        .await
        .unwrap();
    sqlx::query_scalar(
        r#"UPDATE worker_jobs SET "jobId" = 1000 + (random() * 1e9)::bigint, "workerId" = 'k',
             "leaseUntil" = now() + interval '1 minute' WHERE "taskId" = $1 RETURNING "jobId""#,
    )
    .bind(queued.task_id)
    .fetch_one(&st.db)
    .await
    .unwrap()
}

/// The wire state of an active job, else the outcome of its `karaoke_steps` row.
async fn job_state(st: &AppState, job: i64) -> String {
    sqlx::query_scalar(
        r#"SELECT state FROM (
             SELECT w."jobId" AS id, CASE WHEN t.state = 'running' THEN t.phase ELSE t.state END AS state
               FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
             UNION ALL SELECT "jobId", outcome FROM karaoke_steps) j WHERE id = $1"#,
    )
    .bind(job)
    .fetch_one(&st.db)
    .await
    .unwrap()
}

/// Replaces the active job by a finished step of the same file.
async fn end_as(st: &AppState, job: i64, outcome: &str, payload: Value) {
    sqlx::query(
        r#"DELETE FROM tasks WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#,
    )
    .bind(job)
    .execute(&st.db)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO karaoke_steps ("jobId", kind, outcome, "mediaFileId", payload)
           VALUES ($1, 'separate', $2, 1, $3)"#,
    )
    .bind(job)
    .bind(outcome)
    .bind(payload)
    .execute(&st.db)
    .await
    .unwrap();
}

fn sha_of(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// Writes the three uploads of attempt 1 and the worker's result for them.
fn uploaded(job: i64, sha_vocals: Option<&str>) -> JobResultRequest {
    let dir = upload_path(job, 1, "vocals")
        .parent()
        .unwrap()
        .to_path_buf();
    std::fs::create_dir_all(dir).unwrap();
    let mut stems = vec![];
    for name in ["vocals", "instrumental", "guide"] {
        let body = format!("stem-{name}");
        std::fs::write(upload_path(job, 1, name), &body).unwrap();
        let sha = match (name, sha_vocals) {
            ("vocals", Some(s)) => s.to_owned(),
            _ => sha_of(body.as_bytes()),
        };
        stems.push(StemUpload {
            name: name.into(),
            size: body.len() as f64,
            sha256: sha,
        });
    }
    JobResultRequest {
        worker_id: "w".into(),
        attempt: 1,
        ok: true,
        out_size: 0.0,
        out_sha256: None,
        out_info: None,
        error: None,
        level: None,
        copy_reason: None,
        sampled_savings_pct: None,
        savings_pct: None,
        ssim: None,
        nothing_to_do: false,
        analysis: None,
        separate: Some(SeparateOutput {
            model: "m".into(),
            model_version: "1".into(),
            provider: "cuda".into(),
            duration_seconds: 12.3456,
            revision: 1,
            stems,
        }),
    }
}

#[sqlx::test(migrations = false)]
async fn a_worker_result_stores_its_stems_without_the_guide_and_ends_the_job(pool: PgPool) {
    let (st, _lib) = ctx_engine(&pool).await;
    let job = separate_lease(&st).await;
    let _ = result(&st, "k", job, uploaded(job, None)).await.unwrap();
    let rows = store::rows(&st.db, 1).await.unwrap();
    let error: Option<Value> = sqlx::query_scalar(
        r#"SELECT error FROM (SELECT w."jobId" AS id, t.error FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
             UNION ALL SELECT "jobId", error FROM karaoke_steps) j WHERE id = $1"#,
    )
    .bind(job)
    .fetch_one(&st.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "{error:?}");
    assert!(!upload_path(job, 1, "guide").exists());
    assert!(
        rows.iter()
            .all(|r| r.provider == "cuda" && r.duration_ms == 12346)
    );
    assert!(rows.iter().all(|r| std::path::Path::new(&r.path).is_file()));
    // The identity is the decoded audio's, the same for the stems and the file.
    assert!(
        rows.iter()
            .all(|r| r.audio.as_deref() == Some(sha_of(b"pcm").as_str())
                && r.audio == r.file_audio)
    );
    assert!(!upload_path(job, 1, "vocals").exists());
    assert_eq!(job_state(&st, job).await, "done");
    store::invalidate_files(&st.db, &[1]).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_mismatched_stem_hash_stores_nothing_and_requeues_as_network(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let job = separate_lease(&st).await;
    let _ = result(&st, "k", job, uploaded(job, Some("00")))
        .await
        .unwrap();
    assert!(store::rows(&st.db, 1).await.unwrap().is_empty());
    let (state, failures, class): (String, i32, String) =
        sqlx::query_as(
            r#"SELECT CASE WHEN t.state = 'running' THEN t.phase ELSE t.state END, w.failures, t.error->>'class'
               FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id WHERE w."jobId" = $1"#,
        )
            .bind(job)
            .fetch_one(&st.db)
            .await
            .unwrap();
    assert_eq!(
        (state.as_str(), failures, class.as_str()),
        ("queued", 1, "network")
    );
    for name in ["vocals", "instrumental", "guide"] {
        let _ = std::fs::remove_file(upload_path(job, 1, name));
    }
}

#[sqlx::test(migrations = false)]
async fn a_track_already_valid_discards_the_uploads(pool: PgPool) {
    let (st, _lib) = ctx_engine(&pool).await;
    let dir = Dir::new();
    for kind in store::KINDS {
        stem(&st, dir.path(), 1, kind, "m").await;
    }
    let job = separate_lease(&st).await;
    let _ = result(&st, "k", job, uploaded(job, None)).await.unwrap();
    let rows = store::rows(&st.db, 1).await.unwrap();
    assert!(
        rows.iter().all(|r| r.provider == "cpu"),
        "the earlier stems stay"
    );
    assert!(!upload_path(job, 1, "guide").exists());
}

#[sqlx::test(migrations = false)]
async fn a_track_with_a_queued_or_leased_separation_is_not_unprepared(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    assert_eq!(
        store::unprepared(&st.db, &[], 10, &m(), true, false)
            .await
            .unwrap(),
        [1]
    );
    let job = separate_lease(&st).await;
    assert!(
        store::unprepared(&st.db, &[], 10, &m(), true, false)
            .await
            .unwrap()
            .is_empty()
    );
    end_as(&st, job, "failed", json!({})).await;
    assert_eq!(
        store::unprepared(&st.db, &[], 10, &m(), true, false)
            .await
            .unwrap(),
        [1]
    );
}

#[sqlx::test(migrations = false)]
async fn a_commit_of_another_model_version_stores_nothing_and_ends_the_job(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let job = separate_lease(&st).await;
    let current = want("m", "2");
    let _ = result_for(&st, "k", job, uploaded(job, None), Some(&current))
        .await
        .unwrap();
    assert!(store::rows(&st.db, 1).await.unwrap().is_empty());
    assert!(!upload_path(job, 1, "vocals").exists());
    assert_eq!(job_state(&st, job).await, "done");
    assert!(!st.queue.karaoke_blocked("k"));
}

fn model_failure(job: i64) -> JobResultRequest {
    let mut r = uploaded(job, None);
    r.ok = false;
    r.separate = None;
    r.error = Some(fliks_engine_core::api::JobError {
        class: fliks_engine_core::api::JobErrorClass::Model,
        message: "x".into(),
        stderr_tail: None,
    });
    r
}

#[sqlx::test(migrations = false)]
async fn a_model_failure_on_a_stale_job_deletes_it_without_blocking_the_worker(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let job = separate_lease(&st).await;
    let current = want("m", "2");
    let _ = result_for(&st, "k", job, model_failure(job), Some(&current))
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM worker_jobs WHERE "jobId" = $1"#)
        .bind(job)
        .fetch_one(&st.db)
        .await
        .unwrap();
    assert_eq!((left, st.queue.karaoke_blocked("k")), (0, false));
    // A job of the current version fails as usual and blocks the worker.
    let job = separate_lease(&st).await;
    sqlx::query(r#"UPDATE worker_jobs SET "profileHash" = $2 WHERE "jobId" = $1"#)
        .bind(job)
        .bind(profile_of(&want("m", "2")))
        .execute(&st.db)
        .await
        .unwrap();
    let _ = result_for(&st, "k", job, model_failure(job), Some(&current))
        .await
        .unwrap();
    assert!(st.queue.karaoke_blocked("k"));
    for name in ["vocals", "instrumental", "guide"] {
        let _ = std::fs::remove_file(upload_path(job, 1, name));
    }
}

#[sqlx::test(migrations = false)]
async fn a_failed_separation_sticks_and_a_stale_queued_one_is_dropped(pool: PgPool) {
    let (_app, st, _t) = ctx(&pool).await;
    let job = separate_lease(&st).await;
    end_as(
        &st,
        job,
        "failed",
        json!({"profile": profile_of(&want("m", "2"))}),
    )
    .await;
    assert!(
        store::unprepared(&st.db, &[], 10, &want("m", "2"), true, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store::unprepared(&st.db, &[], 10, &want("m", "3"), true, false)
            .await
            .unwrap(),
        [1]
    );
    let mut queued = NewWorkerJob::new("separate", json!({}), profile_of(&want("m", "2")));
    queued.media_file_id = Some(1);
    queued.priority = -1;
    let mut tx = st.db.begin().await.unwrap();
    enqueue_in(&mut tx, &queued).await.unwrap();
    tx.commit().await.unwrap();
    let n = fliks_server::karaoke::drop_stale_separations(&st, &profile_of(&want("m", "3")))
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = false)]
async fn a_track_with_two_versions_is_prepared_and_reported_on_its_newest_file(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    sqlx::query(
        r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 2, 10, 1, 0)"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    assert_eq!(store::track_file(&st.db, 1).await.unwrap(), Some(2));
    assert_eq!(store::track_of(&st.db, 2).await.unwrap(), Some(1));
    assert_eq!(store::track_of(&st.db, 1).await.unwrap(), None);
    let dir = Dir::new();
    // Stems of the older version neither make the track ready nor take it out of the pass.
    for k in store::KINDS {
        stem(&st, dir.path(), 1, k, "m").await;
    }
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    let state = json_of(&body);
    assert_eq!(
        (&state["state"], &state["fileId"]),
        (&json!("none"), &json!(2))
    );
    assert_eq!(
        store::unprepared(&st.db, &[], 10, &m(), true, false)
            .await
            .unwrap(),
        [1]
    );
    assert!(store::ready_tracks(&st.db, &[1]).await.unwrap().is_empty());
    for k in store::KINDS {
        stem(&st, dir.path(), 2, k, "m").await;
    }
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    assert_eq!(json_of(&body)["state"], "ready");
    assert!(
        store::unprepared(&st.db, &[], 10, &m(), true, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(store::ready_tracks(&st.db, &[1]).await.unwrap(), [1]);
}

#[sqlx::test(migrations = false)]
async fn a_failed_step_is_kept_reported_and_left_out_of_the_pass_until_a_delete(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions) VALUES (60, 'Viewer', '["media.read"]');
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (2, 'reader', false, 60);
           INSERT INTO library_user_access ("userId", "libraryId") VALUES (2, 1);"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    let failed = |kind: &str, result: Value| {
        sqlx::query(
            r#"INSERT INTO karaoke_steps ("jobId", kind, outcome, "mediaFileId", payload, error, result)
               VALUES (nextval('"worker_jobs_jobId_seq"'), $1, 'failed', 1, $2,
                 '{"class": "engine", "message": "x"}', $3)"#,
        )
        .bind(kind.to_owned())
        .bind(json!({"karaoke": {"item": 1, "align": true, "melody": true, "force": false,
            "separate": true}, "profile": profile_of(&m())}))
        .bind(result)
        .execute(&st.db)
    };
    failed(
        "separate",
        json!({"failure": {"code": "failed", "message": "unreadable audio"}}),
    )
    .await
    .unwrap();
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    let state = json_of(&body);
    assert_eq!(state["state"], "failed");
    assert_eq!(
        state["error"],
        json!({"code": "failed", "message": "unreadable audio"})
    );
    let reader = session::token(&st, 2, "reader").await;
    let (_, body) = call(&app, &reader, "GET", "/api/items/1/karaoke", None).await;
    assert_eq!(json_of(&body)["error"], json!({"code": "failed"}));
    assert!(
        store::unprepared(&st.db, &[], 10, &m(), true, false)
            .await
            .unwrap()
            .is_empty()
    );
    // A rejection stays on its failed `align` row, which the aligner reads back (rule 18).
    failed(
        "align",
        json!({"failure": {"code": "no_word_timed"}, "rejected": aligned("a", "t")}),
    )
    .await
    .unwrap();
    assert_eq!(
        fliks_server::karaoke::jobs::rejected(&st.db, 1)
            .await
            .unwrap(),
        Some(aligned("a", "t"))
    );
    let (_, body) = call(&app, &t, "GET", "/api/items/1/karaoke", None).await;
    assert_eq!(
        json_of(&body)["lyricsError"],
        json!({"code": "no_word_timed"})
    );
    assert_eq!(
        call(&app, &t, "DELETE", "/api/items/1/karaoke", None)
            .await
            .0,
        204
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM karaoke_steps")
        .fetch_one(&st.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrations = false)]
async fn a_delete_removes_a_leased_step_and_its_commit_writes_nothing(pool: PgPool) {
    let (app, st, t) = ctx(&pool).await;
    let job = separate_lease(&st).await;
    assert_eq!(
        call(&app, &t, "DELETE", "/api/items/1/karaoke", None)
            .await
            .0,
        204
    );
    let left: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM worker_jobs WHERE "jobId" = $1"#)
        .bind(job)
        .fetch_one(&st.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let dir = Dir::new();
    let path = dir.path().join("v.opus");
    std::fs::write(&path, b"x").unwrap();
    let row = New {
        file: 1,
        kind: "vocals",
        model: "m",
        model_version: "1",
        provider: "cpu",
        path: path.to_str().unwrap(),
        size: 1,
        duration_ms: 1,
        revision: 1,
        audio: Some("a"),
    };
    assert!(
        !store::commit_stems(&st, (job, "k", 1), &[row])
            .await
            .unwrap()
    );
    assert!(store::rows(&st.db, 1).await.unwrap().is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_file_changed_during_a_separation_leaves_its_stems_outdated_and_the_end_marks_the_chain(
    pool: PgPool,
) {
    let (st, lib) = ctx_engine(&pool).await;
    let source = lib.path().join("1.flac");
    let mut written = vec![];
    for rescanned in [false, true] {
        let job = separate_lease(&st).await;
        let meta = std::fs::metadata(&source).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        sqlx::query(
            r#"UPDATE worker_jobs SET "inPath" = $2, "inSize" = $3, "inMtimeMs" = $4 WHERE "jobId" = $1"#,
        )
        .bind(job)
        .bind(source.to_str().unwrap())
        .bind(meta.len() as i64)
        .bind(mtime)
        .execute(&st.db)
        .await
        .unwrap();
        let audio = store::audio_sha256(&st, 1, &source, fliks_engine_core::api::JobPriority::Low)
            .await
            .unwrap();
        if rescanned {
            std::fs::write(&source, b"another recording").unwrap();
        }
        let path = lib.path().join(format!("v-{rescanned}.opus"));
        std::fs::write(&path, b"x").unwrap();
        let row = New {
            file: 1,
            kind: "vocals",
            model: "m",
            model_version: "1",
            provider: "cpu",
            path: path.to_str().unwrap(),
            size: 1,
            duration_ms: 1,
            revision: 1,
            audio: Some(&audio),
        };
        assert!(
            store::commit_stems(&st, (job, "k", 1), &[row])
                .await
                .unwrap()
        );
        let r = store::rows(&st.db, 1).await.unwrap().remove(0);
        assert_eq!(r.audio.as_deref(), Some(audio.as_str()));
        assert_eq!(r.file_audio.is_none(), rescanned);
        assert_eq!(r.current(Some(&m())), !rescanned);
        written.push(job);
    }
    let marked: Vec<i64> = sqlx::query_scalar(
        r#"SELECT "jobId" FROM karaoke_steps WHERE result ? 'chain' ORDER BY "jobId""#,
    )
    .fetch_all(&st.db)
    .await
    .unwrap();
    let mut sorted = written.clone();
    sorted.sort_unstable();
    assert_eq!(marked, sorted);
    // A row whose file is no track has no chain to carry on: its mark goes.
    sqlx::query(r#"UPDATE karaoke_steps SET "mediaFileId" = 2 WHERE "jobId" = $1"#)
        .bind(written[0])
        .execute(&st.db)
        .await
        .unwrap();
    fliks_server::karaoke::jobs::settle(&st.db, written[1]).await;
    assert!(fliks_server::karaoke::jobs::resume(&st).await);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM karaoke_steps WHERE result ? 'chain'")
        .fetch_one(&st.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    store::invalidate_files(&st.db, &[1]).await.unwrap();
}

fn live(sid: &str, user: i32, target: &str, stage: bool, queue: QueueState) -> LiveSession {
    LiveSession {
        session_id: sid.into(),
        owner_key: user.to_string(),
        user_id: Some(user),
        username: None,
        media_file_id: 1,
        media_title: Some("M".into()),
        media_type: None,
        poster_url: None,
        fanart_url: None,
        profile_hash: None,
        quality: None,
        qualities: None,
        attributed_user_id: None,
        autoplay_blocked: false,
        has_next: false,
        kind: SessionKind::Directplay,
        device_label: None,
        system_name: None,
        app_version: None,
        sse_connection_id: None,
        owner: Some(Identity {
            target_id: Some(target.into()),
            ..Identity::default()
        }),
        started_at: now_ms(),
        last_beat: now_ms(),
        position: 0.0,
        state: fliks_server::events::event::PlayState::Playing,
        episode_label: None,
        item_id: None,
        media_id: None,
        episode_id: None,
        duration: None,
        play: None,
        supports_volume: Some(true),
        subtitle_id: None,
        audio_track_index: None,
        subtitle_track_index: None,
        volume: None,
        muted: None,
        playback_rate: 1.0,
        stem_mode: None,
        vocal_level: None,
        pitch: None,
        stems_available: None,
        karaoke_stage: Some(stage),
        karaoke_hold: None,
        can_shift_key: None,
        queue: Some(queue),
        audio_plan: None,
        source_fps: None,
        bitrate_by_quality: None,
        hdr_ladder: false,
        transcode_reasons: vec![],
        client_tonemap: false,
    }
}

fn queue(ids: &[i64], index: i64) -> QueueState {
    QueueState {
        item_ids: ids.to_vec(),
        index,
        shuffle: false,
        repeat: Repeat::Off,
        fade_out: 0.0,
    }
}

/// Items 2 to 4 as tracks of their own files, karaoke on, and `rows` of jobs (file, payload, priority).
async fn upcoming_ctx(pool: &PgPool, rows: &[(i32, &str, i32)]) -> (Router, AppState, String) {
    let (app, st, t) = ctx(pool).await;
    second_track(&st).await;
    sqlx::raw_sql(
        r#"INSERT INTO app_settings (key, value) VALUES ('karaoke.enabled', 'true');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo")
             VALUES (3, 10, 1, '3.flac', 1, 'FLAC', '{}'), (4, 10, 1, '4.flac', 1, 'FLAC', '{}');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (3, 10, 1, 'Three'), (4, 10, 1, 'Four');
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs")
             VALUES (3, 10, 1, 3, 200000), (4, 10, 1, 4, 200000);
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position)
             VALUES (3, 3, 10, 0, 0), (4, 4, 10, 0, 0);"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    for (file, payload, priority) in rows {
        let mut new = NewWorkerJob::new("separate", payload.parse().unwrap(), "h");
        new.media_file_id = Some(*file);
        new.priority = *priority;
        let mut tx = st.db.begin().await.unwrap();
        enqueue_in(&mut tx, &new).await.unwrap();
        tx.commit().await.unwrap();
    }
    (app, st, t)
}

const MARKED: &str = r#"{"karaoke":{"item":0,"upcoming":true}}"#;

/// The karaoke rows as (file, priority).
async fn rows(st: &AppState) -> Vec<(i32, i32)> {
    sqlx::query_as(
        r#"SELECT "mediaFileId", priority FROM tasks WHERE kind IN ('separate', 'align', 'melody') ORDER BY 1"#,
    )
        .fetch_all(&st.db)
        .await
        .unwrap()
}

/// Waits for a spawned registry update to leave `want`.
async fn rows_become(st: &AppState, want: &[(i32, i32)]) {
    for _ in 0..100 {
        if rows(st).await == want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(rows(st).await, want);
}

#[sqlx::test(migrations = false)]
async fn a_staged_beat_raises_the_next_tracks_and_closing_the_stage_drops_only_marked_rows(
    pool: PgPool,
) {
    let (_app, st, t) = upcoming_ctx(&pool, &[(2, "{}", -1), (3, MARKED, 1), (4, MARKED, 2)]).await;
    let app = fliks_server::playback::router().with_state(st.clone());
    st.presence
        .create(live("s", 1, "pc#1", false, queue(&[1, 2, 3, 4], 0)));
    let beat = |stage: bool| {
        let body = json!({"sessionId": "s", "mediaFileId": 1, "itemId": 1, "positionSeconds": 1,
            "state": "playing", "karaokeStage": stage, "queue": {"itemIds": [1, 2, 3, 4], "index": 0}});
        let req = Request::builder()
            .method("PUT")
            .uri("/api/playback/media/10/state")
            .header("authorization", format!("Bearer {t}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let app = app.clone();
        async move { app.oneshot(req).await.unwrap().status().as_u16() }
    };
    assert!(beat(true).await < 300);
    // The pass's row joins the list at programme priority, without the mark.
    rows_become(&st, &[(2, 1), (3, 1), (4, 2)]).await;
    assert!(beat(false).await < 300);
    // The registry's own row goes; the raised one and the one a user raised stay.
    rows_become(&st, &[(2, 1), (4, 2)]).await;
}

#[sqlx::test(migrations = false)]
async fn an_item_another_owner_or_the_current_track_holds_keeps_its_row_until_the_stop(
    pool: PgPool,
) {
    let (_app, st, _t) = upcoming_ctx(&pool, &[(3, MARKED, 1)]).await;
    let prepare = |sid: &'static str, target: &'static str, stage: bool, q: QueueState| {
        st.presence.create(live(sid, 1, target, stage, q));
        fliks_server::karaoke::prepare_session(&st, sid)
    };
    prepare("a", "pc#1", true, queue(&[1, 3], 0)).await;
    prepare("b", "tv#1", true, queue(&[1, 3], 0)).await;
    prepare("a", "pc#1", false, queue(&[1, 3], 0)).await;
    assert_eq!(
        rows(&st).await,
        [(3, 1)],
        "item 3 is still upcoming on the TV"
    );
    // The TV's next track is a new session of its target: the item it moves to keeps its row.
    prepare("b2", "tv#1", true, queue(&[1, 3], 1)).await;
    let gone = st.presence.stop("b").unwrap();
    fliks_server::karaoke::release_owner(&st, &gone, now_ms()).await;
    assert_eq!(
        rows(&st).await,
        [(3, 1)],
        "the target beat on stage within the TTL"
    );
    let gone = st.presence.stop("b2").unwrap();
    fliks_server::karaoke::release_owner(&st, &gone, after_ttl()).await;
    assert_eq!(rows(&st).await, []);
}

#[sqlx::test(migrations = false)]
async fn a_session_prepares_only_the_tracks_its_user_may_open(pool: PgPool) {
    let (_app, st, _t) = upcoming_ctx(&pool, &[(2, "{}", -1)]).await;
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions) VALUES (60, 'Viewer', '["media.read"]');
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (2, 'reader', false, 60);"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
    st.presence
        .create(live("s", 2, "pc#2", true, queue(&[1, 999, 2], 0)));
    fliks_server::karaoke::prepare_session(&st, "s").await;
    assert_eq!(rows(&st).await, [(2, -1)]);
    sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") VALUES (2, 1)"#)
        .execute(&st.db)
        .await
        .unwrap();
    fliks_server::karaoke::prepare_session(&st, "s").await;
    assert_eq!(rows(&st).await, [(2, 1)]);
}

fn after_ttl() -> f64 {
    now_ms() + fliks_server::presence::ttl_ms() + 1.0
}

#[sqlx::test(migrations = false)]
async fn a_track_change_that_stops_the_old_session_first_keeps_the_rows(pool: PgPool) {
    let (_app, st, _t) = upcoming_ctx(&pool, &[(3, MARKED, 1)]).await;
    st.presence
        .create(live("a", 1, "pc#1", true, queue(&[1, 2, 3], 0)));
    fliks_server::karaoke::prepare_session(&st, "a").await;
    // As playback-info opens it: no target, no stage, no queue until its first beat.
    let mut next = live("b", 1, "pc#1", true, queue(&[1, 2, 3], 1));
    (next.owner, next.karaoke_stage, next.queue) = (None, None, None);
    st.presence.create(next);
    let gone = st.presence.stop("a").unwrap();
    fliks_server::karaoke::session_stopped(&st, &gone);
    // A pass wake right after the stop: the owner beat on stage moments ago.
    fliks_server::karaoke::prune(&st, now_ms()).await;
    assert_eq!(rows(&st).await, [(3, 1)]);
    // The successor's first staged beat lands before the check: the owner stays.
    st.presence
        .create(live("b", 1, "pc#1", true, queue(&[1, 2, 3], 1)));
    fliks_server::karaoke::prepare_session(&st, "b").await;
    fliks_server::karaoke::release_owner(&st, &gone, now_ms()).await;
    assert_eq!(rows(&st).await, [(3, 1)]);
    // A TTL with no staged beat (an audiobook took the target): the check drops it.
    fliks_server::karaoke::release_owner(&st, &gone, after_ttl()).await;
    assert_eq!(rows(&st).await, []);
}

#[sqlx::test(migrations = false)]
async fn a_request_racing_a_drop_never_joins_a_row_being_deleted(pool: PgPool) {
    use fliks_server::karaoke::{jobs, run::Opts};
    let (_app, st, _t) = upcoming_ctx(&pool, &[(2, MARKED, 1)]).await;
    // Holding the file's lock parks both until they contend for it.
    let mut tx = st.db.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('karaoke-file:2'))")
        .execute(&mut *tx)
        .await
        .unwrap();
    let (a, b) = (st.clone(), st.clone());
    let request = tokio::spawn(async move {
        jobs::enqueue(&a, 2, Opts::ALL, jobs::USER, Some(1), None, false).await
    });
    let drop = tokio::spawn(async move { jobs::drop_upcoming(&b, 2).await });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!request.is_finished() && !drop.is_finished());
    assert_eq!(rows(&st).await, [(2, 1)], "neither touched the row");
    tx.commit().await.unwrap();
    let start = request.await.unwrap();
    drop.await.unwrap().unwrap();
    if start == jobs::Start::Idle {
        assert_eq!(
            rows(&st).await,
            [(2, jobs::USER)],
            "the joined row survives"
        );
    } else {
        assert_eq!(rows(&st).await, [], "the request came after the drop");
    }
}
