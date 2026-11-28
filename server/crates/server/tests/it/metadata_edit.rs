//! The edit routes of `metadata-orchestrator.md` rules 43-46: each level's `set` and `unlock`, the locks a refresh honours.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{
    config::Config,
    media::{self, service::apply_season},
    metadata::service::{EpisodeDetails, SeasonDetails},
    persons,
    state::AppState,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn ctx(pool: &PgPool) -> (Router, String, String) {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["media.read"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL), (2, 'plain', false, 1);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["movie","series","album","book"]');
        INSERT INTO media (id, title, type, "libraryId") VALUES
          (1, 'Show', 'series', 1), (2, 'Disc', 'album', 1), (3, 'Tome', 'book', 1), (4, 'Film', 'movie', 1);
        INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'video'), (2, 2, 'audio'), (3, 3, 'text'), (4, 4, 'video');
        INSERT INTO item_groups (id, "mediaId", "number") VALUES (1, 1, 1);
        INSERT INTO items (id, "mediaId", "editionId", "groupId", "number", title) VALUES (1, 1, 1, 1, 1, 'Pilot');
        INSERT INTO items (id, "mediaId", "editionId", title) VALUES (2, 2, 2, 'Song'), (3, 4, 4, NULL);
        INSERT INTO track_details ("itemId", "mediaId", position) VALUES (2, 2, 1);
        INSERT INTO persons (id, name) VALUES (1, 'Ann'), (2, 'Bob');
        INSERT INTO media_credits ("mediaId", "personId", role, position, character) VALUES (4, 1, 'cast', 0, 'Hero');
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    let admin = session::token(&st, 1, "admin").await;
    let plain = session::token(&st, 2, "plain").await;
    (
        media::router().merge(persons::router()).with_state(st),
        admin,
        plain,
    )
}

async fn patch(app: &Router, token: &str, uri: &str, body: Value) -> (u16, Value) {
    let req = Request::builder()
        .method("PATCH")
        .uri(uri)
        .header("x-fliks-kinds", "movie,series,book,comic,album")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn locked(pool: &PgPool, sql: &'static str) -> Vec<String> {
    sqlx::query_scalar(sql).fetch_all(pool).await.unwrap()
}

fn season(overview: &str, title: &str) -> SeasonDetails {
    SeasonDetails {
        season_number: 1,
        overview: Some(overview.to_owned()),
        air_date: Some("2020-01-02".to_owned()),
        poster_url: None,
        episodes: vec![EpisodeDetails {
            episode_number: 1,
            title: title.to_owned(),
            overview: Some("Their overview".to_owned()),
            runtime: Some(50),
            ..EpisodeDetails::default()
        }],
    }
}

#[sqlx::test(migrations = false)]
async fn a_season_and_an_episode_keep_their_edits_through_a_refresh(pool: PgPool) {
    let (app, admin, plain) = ctx(&pool).await;
    let (s, _) = patch(
        &app,
        &plain,
        "/api/item-groups/1/metadata",
        json!({"set": {"overview": "x"}}),
    )
    .await;
    assert_eq!(s, 403);
    let (s, v) = patch(
        &app,
        &admin,
        "/api/item-groups/1/metadata",
        json!({"set": {"overview": "Mine"}}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(v["overview"], "Mine");
    assert_eq!(v["fieldSources"]["overview"]["locked"], true);
    let (s, v) = patch(
        &app,
        &admin,
        "/api/items/1/metadata",
        json!({"set": {"title": "Mine title", "runtime": 42}}),
    )
    .await;
    assert_eq!(
        (s, &v["title"], &v["runtime"]),
        (200, &json!("Mine title"), &json!(42))
    );
    for (uri, body) in [
        (
            "/api/item-groups/1/metadata",
            json!({"set": {"title": "x"}}),
        ),
        ("/api/item-groups/1/metadata", json!({})),
        ("/api/items/1/metadata", json!({"set": {"kind": "issue"}})),
        (
            "/api/items/1/metadata",
            json!({"set": {"title": "x"}, "unlock": ["title"]}),
        ),
    ] {
        assert_eq!(patch(&app, &admin, uri, body).await.0, 400, "{uri}");
    }
    let mut c = pool.acquire().await.unwrap();
    apply_season(&mut c, 1, &season("Their season", "Their title"))
        .await
        .unwrap();
    let group: (Option<String>, Option<String>) =
        sqlx::query_as(r#"SELECT overview, "airDate"::text FROM item_groups WHERE id = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(group, (Some("Mine".into()), Some("2020-01-02".into())));
    let item: (Option<String>, Option<String>, Option<i32>) =
        sqlx::query_as("SELECT title, overview, runtime FROM items WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        item,
        (
            Some("Mine title".into()),
            Some("Their overview".into()),
            Some(42)
        )
    );
    let (s, v) = patch(
        &app,
        &admin,
        "/api/items/1/metadata",
        json!({"unlock": ["title", "runtime"]}),
    )
    .await;
    assert_eq!((s, &v["fieldSources"]), (200, &json!({})));
    apply_season(&mut c, 1, &season("Their season", "Their title"))
        .await
        .unwrap();
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM items WHERE id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(title.as_deref(), Some("Their title"));
}

#[sqlx::test(migrations = false)]
async fn a_track_edit_is_database_only_and_locked(pool: PgPool) {
    let (app, admin, _) = ctx(&pool).await;
    let (s, v) = patch(
        &app,
        &admin,
        "/api/items/2/metadata",
        json!({"set": {"title": "Tune", "artists": ["Ann", "Bob"], "trackNumber": 3, "discNumber": 2}}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        (&v["title"], &v["trackNumber"], &v["discNumber"]),
        (&json!("Tune"), &json!(3), &json!(2))
    );
    let names: Vec<&str> = v["artists"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Ann", "Bob"]);
    let mut got = locked(
        &pool,
        r#"SELECT unnest("lockedFields") FROM items WHERE id = 2"#,
    )
    .await;
    got.sort();
    assert_eq!(got, ["artists", "discNumber", "title", "trackNumber"]);
    let (s, _) = patch(
        &app,
        &admin,
        "/api/items/2/metadata",
        json!({"set": {"discNumber": null}}),
    )
    .await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn a_person_edit_locks_the_row_and_needs_a_readable_credit(pool: PgPool) {
    let (app, admin, plain) = ctx(&pool).await;
    let body = json!({"set": {"name": "Anne", "biography": "Bio"}});
    assert_eq!(
        patch(&app, &plain, "/api/persons/1/metadata", body.clone())
            .await
            .0,
        403
    );
    assert_eq!(
        patch(&app, &admin, "/api/persons/2/metadata", body.clone())
            .await
            .0,
        404
    );
    let (s, v) = patch(&app, &admin, "/api/persons/1/metadata", body).await;
    assert_eq!(
        (s, &v["name"], &v["biography"]),
        (200, &json!("Anne"), &json!("Bio"))
    );
    assert_eq!(v["fieldSources"]["name"]["locked"], true);
    let mut got = locked(
        &pool,
        r#"SELECT unnest("lockedFields") FROM persons WHERE id = 1"#,
    )
    .await;
    got.sort();
    assert_eq!(got, ["biography", "name"]);
    let (s, v) = patch(
        &app,
        &admin,
        "/api/persons/1/metadata",
        json!({"unlock": ["name", "avatarUrl"]}),
    )
    .await;
    assert_eq!(
        (s, v["fieldSources"].as_object().map(|o| o.len())),
        (200, Some(1))
    );
}

#[sqlx::test(migrations = false)]
async fn an_edition_edit_locks_its_facts_and_credits(pool: PgPool) {
    let (app, admin, _) = ctx(&pool).await;
    let (s, v) = patch(
        &app,
        &admin,
        "/api/editions/3/metadata",
        json!({"set": {"publisher": "P", "pageCount": 300, "format": "epub", "narrators": ["Ann Reader"]}}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        (&v["publisher"], &v["pageCount"], &v["narrators"][0]["name"]),
        (&json!("P"), &json!(300), &json!("Ann Reader"))
    );
    let mut got = locked(
        &pool,
        r#"SELECT field FROM edition_field_sources WHERE "editionId" = 3 AND locked"#,
    )
    .await;
    got.sort();
    assert_eq!(got, ["format", "narrators", "pageCount", "publisher"]);
    let (s, v) = patch(
        &app,
        &admin,
        "/api/editions/3/metadata",
        json!({"unlock": ["publisher"]}),
    )
    .await;
    assert_eq!(
        (s, v["fieldSources"].as_object().map(|o| o.len())),
        (200, Some(3))
    );
    for (id, body) in [
        (3, json!({"set": {"format": "EPUB!"}})),
        (3, json!({"set": {"pageCount": 0}})),
        (1, json!({"set": {"publisher": "P"}})),
    ] {
        let uri = format!("/api/editions/{id}/metadata");
        assert_eq!(patch(&app, &admin, &uri, body).await.0, 400, "{uri}");
    }
    assert_eq!(
        patch(
            &app,
            &admin,
            "/api/editions/99/metadata",
            json!({"set": {"publisher": "P"}})
        )
        .await
        .0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn a_media_edit_locks_each_field_and_replaces_the_credits(pool: PgPool) {
    let (app, admin, _) = ctx(&pool).await;
    let (s, v) = patch(
        &app,
        &admin,
        "/api/media/4/metadata",
        json!({"set": {"title": "Renamed", "genres": ["Drama"], "releaseDates": {"releaseDate": "2020-05-06"},
                       "credits": [{"personId": 2, "role": "cast", "character": "Sidekick"},
                                   {"personId": 1, "role": "crew", "job": "Director", "department": "Directing"}]}}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        (&v["title"], &v["genres"]),
        (&json!("Renamed"), &json!(["Drama"]))
    );
    assert_eq!(
        v["fieldSources"]["credits"],
        json!({"provider": null, "locked": true})
    );
    let cast: Vec<(i32, String)> = sqlx::query_as(
        r#"SELECT "personId", role FROM media_credits WHERE "mediaId" = 4 ORDER BY role, position"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cast, [(2, "cast".to_owned()), (1, "crew".to_owned())]);
    for body in [
        json!({"set": {"credits": [{"personId": 99, "role": "cast"}]}}),
        json!({"set": {"posterUrl": "https://x.test/p.jpg"}}),
        json!({"set": {"status": "ended"}}),
        json!({"set": {"collection": {"id": 1}}}),
    ] {
        assert_eq!(
            patch(&app, &admin, "/api/media/4/metadata", body).await.0,
            400
        );
    }
    let (s, v) = patch(
        &app,
        &admin,
        "/api/media/4/metadata",
        json!({"unlock": ["title", "posterUrl"]}),
    )
    .await;
    assert_eq!(s, 200);
    assert!(v["fieldSources"].get("title").is_none());
}
