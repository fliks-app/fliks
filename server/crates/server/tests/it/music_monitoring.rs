//! An album's monitoring is derived from its tracks (`music.md` rule 76): triggers, routes, list filters.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn ctx(pool: &PgPool) -> (Router, String) {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["album"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
        INSERT INTO media (id, title, year, type, "libraryId", "folderName", monitored)
          VALUES (10, 'Alpha', 1973, 'album', 1, 'a', true), (11, 'Beta', 1980, 'album', 1, 'b', false);
        INSERT INTO album_details ("mediaId") VALUES (10), (11);
        INSERT INTO media_release_dates ("mediaId", kind, date) VALUES (10, 'release', '1973-03-01');
        INSERT INTO persons (id, name, "sortName") VALUES (1, 'Zed', 'Zed');
        INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (10, 1, 'artist', 0);
        INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount")
          VALUES (1, 10, 'audio', 3, 1), (2, 11, 'audio', 1, 1);
        INSERT INTO items (id, "mediaId", "editionId", title, monitored) VALUES
          (1, 10, 1, 'One', true), (2, 10, 1, 'Two', true), (3, 10, 1, 'Three', false), (4, 11, 2, 'Solo', false);
        INSERT INTO track_details ("itemId", "mediaId", "discNumber", position) VALUES
          (1, 10, 1, 1), (2, 10, 1, 2), (3, 10, 1, 3), (4, 11, 1, 1);
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
          (1, 10, 1, '1.flac', 1, 'FLAC', '{}');
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 1, 10, 0, 0);
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    let t = session::token(&st, 1, "admin").await;
    let app = fliks_server::media::router()
        .merge(fliks_server::wanted::router())
        .merge(fliks_server::music::router())
        .with_state(st);
    (app, t)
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

async fn flag(pool: &PgPool, id: i32) -> (String, bool) {
    sqlx::query_as("SELECT album_monitoring(id), monitored FROM media WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn an_album_follows_its_tracks(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    assert_eq!(flag(&pool, 10).await, ("partial".into(), true));
    sqlx::query("UPDATE items SET monitored = false WHERE \"mediaId\" = 10")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(flag(&pool, 10).await, ("none".into(), false));
    sqlx::query("UPDATE items SET monitored = true WHERE id = 3")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(flag(&pool, 10).await, ("partial".into(), true));
    sqlx::query("UPDATE track_details SET \"orphanedAt\" = now() WHERE \"itemId\" <> 3")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        flag(&pool, 10).await,
        ("all".into(), true),
        "orphans are left out"
    );

    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    assert_eq!(d["monitoring"], "all");
    assert_eq!(
        d["episodeStats"],
        json!({"totalEpisodes": 1, "downloadedEpisodes": 0, "missingMonitored": 1})
    );
    assert_eq!(d["releaseDate"], "1973-03-01");
}

#[sqlx::test(migrations = false)]
async fn put_monitored_sets_every_track_either_way(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let (s, _) = call(
        &app,
        &t,
        "PUT",
        "/api/media/10",
        Some(json!({"monitored": true})),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        flag(&pool, 10).await,
        ("all".into(), true),
        "true on a partial album"
    );
    let (s, _) = call(
        &app,
        &t,
        "PUT",
        "/api/media/10",
        Some(json!({"monitored": false})),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(flag(&pool, 10).await, ("none".into(), false));
    let (_, list) = call(&app, &t, "GET", "/api/media?type=album", None).await;
    let alpha = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == 10)
        .unwrap();
    assert_eq!(alpha["monitoring"], "none");
    assert_eq!(
        alpha["episodeStats"],
        json!({"totalEpisodes": 3, "downloadedEpisodes": 1, "missingMonitored": 0})
    );
}

#[sqlx::test(migrations = false)]
async fn bulk_monitored_sets_every_track(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let (s, _) = call(
        &app,
        &t,
        "PATCH",
        "/api/media/bulk",
        Some(json!({"ids": [10, 11], "monitored": true})),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(flag(&pool, 10).await, ("all".into(), true));
    assert_eq!(flag(&pool, 11).await, ("all".into(), true));
    let (_, d) = call(&app, &t, "GET", "/api/media/10", None).await;
    assert_eq!(d["episodeStats"]["missingMonitored"], 2);
}

#[sqlx::test(migrations = false)]
async fn the_items_route_sets_some_tracks(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let uri = "/api/media/10/items/monitored";
    let (s, b) = call(
        &app,
        &t,
        "PATCH",
        uri,
        Some(json!({"itemIds": [3], "monitored": true})),
    )
    .await;
    assert_eq!(
        (s, &b),
        (200, &json!({"monitored": true, "monitoring": "all"}))
    );
    let (_, b) = call(
        &app,
        &t,
        "PATCH",
        uri,
        Some(json!({"itemIds": [1, 2], "monitored": false})),
    )
    .await;
    assert_eq!(b, json!({"monitored": true, "monitoring": "partial"}));
    let (_, b) = call(
        &app,
        &t,
        "PATCH",
        uri,
        Some(json!({"itemIds": null, "monitored": false})),
    )
    .await;
    assert_eq!(b, json!({"monitored": false, "monitoring": "none"}));
    let (s, _) = call(
        &app,
        &t,
        "PATCH",
        uri,
        Some(json!({"itemIds": [4], "monitored": true})),
    )
    .await;
    assert_eq!(s, 404, "a track of another album");
    let (s, _) = call(&app, &t, "PATCH", uri, Some(json!({"monitored": "yes"}))).await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn tracks_filter_by_missing_and_monitored(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let ids = |v: &Value| -> Vec<i64> {
        v["data"]
            .as_array()
            .or(v.as_array())
            .unwrap()
            .iter()
            .map(|x| x["itemId"].as_i64().unwrap())
            .collect()
    };
    let (s, v) = call(
        &app,
        &t,
        "GET",
        "/api/tracks?missing=true&sortBy=title",
        None,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(ids(&v), [4, 3, 2]);
    let (_, v) = call(
        &app,
        &t,
        "GET",
        "/api/tracks?missing=true&monitored=true",
        None,
    )
    .await;
    assert_eq!(ids(&v), [2]);
    let (_, v) = call(
        &app,
        &t,
        "GET",
        "/api/tracks?missing=true&monitored=false&sortBy=title",
        None,
    )
    .await;
    assert_eq!(ids(&v).len(), 2);
}

#[sqlx::test(migrations = false)]
async fn wanted_albums_count_their_missing_monitored_tracks(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    sqlx::query("INSERT INTO wants (\"mediaId\", family) VALUES (10, 'audio')")
        .execute(&pool)
        .await
        .unwrap();
    let (s, v) = call(&app, &t, "GET", "/api/wanted", None).await;
    assert_eq!(s, 200);
    let row = &v["data"][0];
    assert_eq!(
        (&row["mediaId"], &row["trackCount"]),
        (&json!(10), &json!(1))
    );
    assert_eq!(row["releaseDate"], "1973-03-01");
}

#[sqlx::test(migrations = false)]
async fn albums_sort_by_artist_and_release_date(pool: PgPool) {
    let (app, t) = ctx(&pool).await;
    let order = |v: &Value| -> Vec<i64> {
        v["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_i64().unwrap())
            .collect()
    };
    let (_, v) = call(
        &app,
        &t,
        "GET",
        "/api/media?type=album&sortBy=author&sortOrder=ASC",
        None,
    )
    .await;
    assert_eq!(
        order(&v),
        [10, 11],
        "an album with an artist sorts before one without"
    );
    let (_, v) = call(
        &app,
        &t,
        "GET",
        "/api/media?type=album&sortBy=published&sortOrder=ASC",
        None,
    )
    .await;
    assert_eq!(order(&v), [10, 11]);
}
