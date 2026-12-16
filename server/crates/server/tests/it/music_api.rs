//! The music reads (`music.md` rules 44-49): list info, detail, tracks, favourites, playlists.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn ctx(pool: &PgPool) -> (Router, String) {
    let (app, t, _) = ctx_with_state(pool).await;
    (app, t)
}

async fn ctx_with_state(pool: &PgPool) -> (Router, String, AppState) {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["album"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
        INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (10, 'Alpha', 1973, 'album', 1, 'a');
        INSERT INTO album_details ("mediaId", "primaryType", "secondaryTypes") VALUES (10, 'album', '{live}');
        INSERT INTO persons (id, name, "sortName") VALUES (1, 'Ana', 'Ana'), (2, 'Wolf', 'Wolf');
        INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (10, 1, 'artist', 0);
        INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (1, 10, 'audio', 2, 1);
        INSERT INTO items (id, "mediaId", "editionId", title) VALUES (1, 10, 1, 'One'), (2, 10, 1, 'Two');
        INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES
          (1, 10, 1, 1, 200000), (2, 10, 1, 2, 100000);
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
          (1, 10, 1, '1.flac', 1, 'FLAC', '{}');
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 1, 10, 0, 0);
        INSERT INTO works (id, title, "composerPersonId") VALUES (1, 'Sonata', 2), (2, 'Allegro', 2);
        UPDATE works SET "parentWorkId" = 1 WHERE id = 2;
        INSERT INTO item_works ("itemId", "workId") VALUES (1, 2);
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    let t = session::token(&st, 1, "admin").await;
    let app = fliks_server::media::router()
        .merge(fliks_server::social::router())
        .merge(fliks_server::playlists::router())
        .merge(fliks_server::persons::router())
        .merge(fliks_server::music::router())
        .with_state(st.clone());
    (app, t, st)
}

async fn call(app: &Router, t: &str, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-fliks-kinds", "movie,series,book,comic,album")
        .header("authorization", format!("Bearer {t}"));
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrations = false)]
async fn album_reads_tracks_favourites_and_works(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let (_, list) = call(&app, &t, "GET", "/api/media?type=album", None).await;
    let info = &list["data"][0]["album"];
    assert_eq!(
        (&info["trackCount"], &info["durationSeconds"]),
        (&json!(1), &json!(200))
    );
    assert_eq!(info["artists"][0]["name"], "Ana");

    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    let tracks = d["album"]["tracks"].as_array().unwrap();
    assert_eq!(
        (
            tracks.len(),
            &tracks[0]["mediaFileId"],
            &tracks[1]["hasFile"]
        ),
        (2, &json!(1), &json!(false))
    );
    assert_eq!(tracks[0]["artists"][0]["name"], "Ana");
    assert_eq!(tracks[0]["works"][0]["composerName"], "Wolf");

    assert_eq!(
        call(
            &app,
            &t,
            "PUT",
            "/api/items/1/rating",
            Some(json!({"rating": 4}))
        )
        .await
        .0,
        404
    );
    assert_eq!(
        call(&app, &t, "GET", "/api/tracks?sortBy=rating", None)
            .await
            .0,
        400
    );
    let (_, by_ids) = call(&app, &t, "GET", "/api/tracks?ids=2,999,1", None).await;
    let order: Vec<_> = by_ids
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["itemId"].clone())
        .collect();
    assert_eq!(order, vec![json!(2), json!(1)]);
    assert_eq!(
        call(&app, &t, "GET", "/api/tracks?ids=1,x", None).await.0,
        400
    );
    let too_many = (1..=501)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        call(
            &app,
            &t,
            "GET",
            &format!("/api/tracks?ids={too_many}"),
            None
        )
        .await
        .0,
        400
    );
    assert_eq!(
        call(
            &app,
            &t,
            "POST",
            "/api/likes",
            Some(json!({"mediaId": 10, "episodeId": 1}))
        )
        .await
        .0,
        201
    );
    let (_, rows) = call(&app, &t, "GET", "/api/tracks?favourite=true", None).await;
    assert_eq!(
        (
            rows.as_array().unwrap().len(),
            rows[0].get("rating"),
            &rows[0]["albumTitle"]
        ),
        (1, None, &json!("Alpha"))
    );

    let (_, cw) = call(&app, &t, "GET", "/api/composers/2/works", None).await;
    assert_eq!(
        (
            &cw[0]["title"],
            &cw[0]["recordingCount"],
            &cw[0]["children"][0]["title"]
        ),
        (&json!("Sonata"), &json!(1), &json!("Allegro"))
    );
    let (_, rec) = call(&app, &t, "GET", "/api/works/1/recordings", None).await;
    assert_eq!(
        (&rec[0]["itemId"], &rec[0]["mediaFileId"]),
        (&json!(1), &json!(1))
    );

    let (_, people) = call(&app, &t, "GET", "/api/persons?role=artist", None).await;
    assert_eq!(
        (
            &people[0]["name"],
            &people[0]["albumCount"],
            &people[0]["trackCount"]
        ),
        (&json!("Ana"), &json!(1), &json!(1))
    );

    let (_, pl) = call(
        &app,
        &t,
        "POST",
        "/api/playlists",
        Some(json!({"name": "P"})),
    )
    .await;
    let id = pl["id"].as_i64().unwrap();
    assert_eq!(
        call(
            &app,
            &t,
            "POST",
            &format!("/api/playlists/{id}/items"),
            Some(json!({"itemId": 1}))
        )
        .await
        .0,
        201
    );
    let (_, items) = call(&app, &t, "GET", &format!("/api/playlists/{id}/items"), None).await;
    assert_eq!(
        (
            &items[0]["track"]["title"],
            &items[0]["track"]["albumTitle"]
        ),
        (&json!("One"), &json!("Alpha"))
    );

    let (_, disco) = call(&app, &t, "GET", "/api/persons/1/discography", None).await;
    assert_eq!(
        (
            &disco["albums"][0]["owned"],
            &disco["albums"][0]["ownedTrackCount"]
        ),
        (&json!(true), &json!(1))
    );
}

#[sqlx::test(migrations = false)]
async fn the_track_text_filter_matches_track_album_and_artist(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    for (q, n) in [("one", 1), ("alph", 1), ("ana", 1), ("zzz", 0)] {
        let (status, rows) = call(&app, &t, "GET", &format!("/api/tracks?q={q}"), None).await;
        assert_eq!((status, rows.as_array().unwrap().len()), (200, n), "{q}");
    }
    sqlx::query("UPDATE persons SET name = 'Aná' WHERE name = 'Ana'")
        .execute(&pool)
        .await
        .unwrap();
    for q in ["ana", "an%C3%A1", "AN%C3%81"] {
        let (_, rows) = call(&app, &t, "GET", &format!("/api/tracks?q={q}"), None).await;
        assert_eq!(rows.as_array().unwrap().len(), 1, "{q}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_media_text_search_finds_an_album_by_its_artist(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    for (q, n) in [("ana", 1), ("alph", 1), ("wolf", 0)] {
        let (_, v) = call(
            &app,
            &t,
            "GET",
            &format!("/api/media?type=album&q={q}"),
            None,
        )
        .await;
        assert_eq!(v["data"].as_array().unwrap().len(), n, "{q}");
    }
}

#[sqlx::test(migrations = false)]
async fn work_search_survives_characters_the_fold_expands(pool: PgPool) {
    let (_, t, st) = ctx_with_state(&pool).await;
    let app = fliks_server::metadata::music::works::router().with_state(st);
    for q in ["8%C2%BD", "%E2%91%B4", "alleg"] {
        let (status, rows) = call(&app, &t, "GET", &format!("/api/works?q={q}"), None).await;
        assert_eq!(status, 200, "{q}");
        assert_eq!(
            rows.as_array().unwrap().len(),
            usize::from(q == "alleg"),
            "{q}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn a_track_row_carries_the_latest_transfer_event_of_its_unit(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let last = |d: &Value| {
        d["album"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["acquisition"]["transfer"]["kind"].clone())
            .collect::<Vec<_>>()
    };
    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    assert_eq!(last(&d), [Value::Null, Value::Null]);
    sqlx::raw_sql(
        r#"INSERT INTO acquisition_events ("mediaId", "itemId", kind, "lastAt")
           VALUES (10, 1, 'grabbed', now() - interval '3 min'), (10, 1, 'imported', now() - interval '2 min'),
                  (10, 2, 'failed', now() - interval '1 min')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    assert_eq!(last(&d), [json!("imported"), json!("failed")]);
}

#[sqlx::test(migrations = false)]
async fn the_detail_carries_the_latest_search_of_any_unit(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    assert_eq!(d["lastSearch"], Value::Null);
    sqlx::raw_sql(
        r#"INSERT INTO acquisition_events ("mediaId", "itemId", kind, data, "lastAt")
           VALUES (10, 1, 'search', '{"outcome":"none","found":3,"eligible":0,"rejections":[],"nextAt":null}', now())"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    assert_eq!(d["lastSearch"]["found"], 3);
    assert_eq!(d["lastSearch"]["failed"], json!([]));
    assert_eq!(d["acquisition"]["lastSearch"], Value::Null);
}

#[sqlx::test(migrations = false)]
async fn a_like_change_is_announced_to_its_user(pool: PgPool) {
    use fliks_server::events::Bus;
    let (app, t, st) = ctx_with_state(&pool).await;
    let mut rx = st.hub.subscribe();
    let body = json!({"mediaId": 10, "itemId": 1});
    assert_eq!(
        call(&app, &t, "POST", "/api/likes", Some(body.clone()))
            .await
            .0,
        201
    );
    assert_eq!(
        call(&app, &t, "DELETE", "/api/likes", Some(body)).await.0,
        200
    );
    let mut seen = vec![];
    while let Ok(b) = rx.try_recv() {
        if let Bus::Sse(e) = &*b {
            seen.push(serde_json::to_value(e).unwrap());
        }
    }
    assert_eq!(
        seen,
        [
            json!({"type": "likes.changed", "mediaId": 10, "itemId": 1, "liked": true}),
            json!({"type": "likes.changed", "mediaId": 10, "itemId": 1, "liked": false}),
        ]
    );
}
