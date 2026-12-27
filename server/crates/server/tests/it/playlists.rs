//! `/api/playlists/*` authorisation matrix, reorder, add targets and auto-remove (`docs/spec/playlists.md`).
use crate::{
    account_session::{drain, of},
    session,
};
use axum::{Router, body::Body, http::Request};
use fliks_server::{app, config::Config, events::Hub, playlists, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    pool: PgPool,
    tokens: Vec<String>,
}

/// Users 1 `a` (admin), 2 `b`, 3 `c`, 4 `d`; a movie (1, item 4) and a series (2) with 3 episodes (items 1-3) in library 1.
async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let mut tokens = vec![];
    for (name, admin) in [("a", true), ("b", false), ("c", false), ("d", false)] {
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "isAdmin") VALUES ($1, $2) RETURNING id"#,
        )
        .bind(name)
        .bind(admin)
        .fetch_one(&pool)
        .await
        .unwrap();
        tokens.push(session::token(&st, id, name).await);
    }
    for q in [
        r#"INSERT INTO libraries (name) VALUES ('l')"#,
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('movie', 'movie', 1), ('series', 'series', 1)"#,
        r#"INSERT INTO item_groups ("number", "mediaId") VALUES (1, 2), (2, 2)"#,
        r#"INSERT INTO editions ("mediaId", family) VALUES (1, 'video'), (2, 'video')"#,
        r#"INSERT INTO items ("number", title, "groupId", "mediaId", "editionId") VALUES (1, 'e1', 1, 2, 2), (2, 'e2', 1, 2, 2), (1, 'e3', 2, 2, 2)"#,
        r#"INSERT INTO items ("mediaId", "editionId") VALUES (1, 1)"#,
        r#"INSERT INTO library_user_access ("userId", "libraryId") SELECT id, 1 FROM users"#,
    ] {
        sqlx::query(q).execute(&pool).await.unwrap();
    }
    Ctx {
        app: app::router(st, None, "/nonexistent".into(), None),
        pool,
        tokens,
    }
}

impl Ctx {
    async fn call(&self, who: usize, method: &str, uri: &str, body: Value) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {}", self.tokens[who]))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn sql(&self, q: &str) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(q))
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn positions(&self) -> Vec<(i32, i32)> {
        sqlx::query_as("SELECT id, position FROM playlist_items ORDER BY position, id")
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }
}

/// Rule 6: (visibility, share role of `c`, `c` follows the owner) -> statuses of
/// GET :id, PATCH :id, POST items, DELETE :id and the role GET reports.
#[sqlx::test(migrations = false)]
async fn role_matrix(pool: PgPool) {
    let c = ctx(pool).await;
    #[allow(clippy::type_complexity)]
    let cases: [(&str, Option<&str>, bool, [u16; 4], &str); 9] = [
        (
            "private",
            Some("administrator"),
            false,
            [200, 200, 201, 403],
            "administrator",
        ),
        (
            "private",
            Some("editor"),
            false,
            [200, 403, 201, 403],
            "editor",
        ),
        (
            "private",
            Some("viewer"),
            false,
            [200, 403, 403, 403],
            "viewer",
        ),
        (
            "public",
            Some("editor"),
            false,
            [200, 403, 201, 403],
            "editor",
        ),
        ("public", None, false, [200, 404, 404, 403], "viewer"),
        ("followers", None, true, [200, 404, 404, 403], "viewer"),
        ("followers", None, false, [404, 404, 404, 404], ""),
        ("private", None, true, [404, 404, 404, 404], ""),
        (
            "public",
            Some("viewer"),
            true,
            [200, 403, 403, 403],
            "viewer",
        ),
    ];
    for (i, (visibility, share, follows, want, role)) in cases.into_iter().enumerate() {
        c.sql("DELETE FROM playlists; DELETE FROM user_follows")
            .await;
        c.sql(&format!(
            r#"INSERT INTO playlists (id, name, "ownerId", visibility) VALUES (1, 'p', 2, '{visibility}')"#
        ))
        .await;
        if let Some(r) = share {
            c.sql(&format!(
                r#"INSERT INTO playlist_shares ("playlistId", "userId", role) VALUES (1, 3, '{r}')"#
            ))
            .await;
        }
        if follows {
            c.sql(r#"INSERT INTO user_follows ("followerId","followingId") VALUES (3, 2)"#)
                .await;
        }
        let (get, body) = c.call(2, "GET", "/api/playlists/1", json!({})).await;
        let patch = c
            .call(2, "PATCH", "/api/playlists/1", json!({"name": "n"}))
            .await
            .0;
        let add = c
            .call(2, "POST", "/api/playlists/1/items", json!({"mediaId": 1}))
            .await
            .0;
        let del = c.call(2, "DELETE", "/api/playlists/1", json!({})).await.0;
        assert_eq!(
            [get, patch, add, del],
            want,
            "case {i}: {visibility} {share:?}"
        );
        if get == 200 {
            assert_eq!(body["role"], role, "case {i}");
        }
    }
    c.sql("DELETE FROM playlists").await;
    c.sql(r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2)"#)
        .await;
    assert_eq!(
        c.call(1, "DELETE", "/api/playlists/1", json!({})).await.0,
        200
    );
}

#[sqlx::test(migrations = false)]
async fn reorder_closes_gaps_and_rejects_bad_lists(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2)"#)
        .await;
    c.sql(
        r#"INSERT INTO playlist_items ("playlistId", "itemId", position) VALUES (1, 4, 5), (1, 1, 9)"#,
    )
    .await;
    let order = "/api/playlists/1/items/order";
    for bad in [json!([1]), json!([1, 1]), json!([1, 2, 3]), json!([])] {
        let (s, _) = c.call(1, "PUT", order, json!({"itemIds": bad})).await;
        assert_eq!(s, 400, "{bad}");
        assert_eq!(c.positions().await, vec![(1, 5), (2, 9)], "nothing written");
    }
    assert_eq!(
        c.call(1, "PUT", order, json!({"itemIds": [2, 1]})).await.0,
        200
    );
    assert_eq!(c.positions().await, vec![(2, 0), (1, 1)]);
}

#[sqlx::test(migrations = false)]
async fn an_editor_reorders_what_they_see_and_hidden_rows_keep_their_slot(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(r#"INSERT INTO libraries (name) VALUES ('hidden')"#)
        .await;
    c.sql(r#"INSERT INTO media (title, type, "libraryId") VALUES ('secret', 'movie', 2)"#)
        .await;
    c.sql(r#"INSERT INTO editions ("mediaId", family) VALUES (3, 'video')"#)
        .await;
    c.sql(r#"INSERT INTO items ("mediaId", "editionId") VALUES (3, 3)"#)
        .await;
    c.sql(r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2)"#)
        .await;
    c.sql(
        r#"INSERT INTO playlist_items ("playlistId", "itemId", position) VALUES (1, 4, 0), (1, 5, 1), (1, 1, 2)"#,
    )
    .await;
    let order = "/api/playlists/1/items/order";
    assert_eq!(
        c.call(1, "PUT", order, json!({"itemIds": [1, 2, 3]}))
            .await
            .0,
        400
    );
    assert_eq!(
        c.call(1, "PUT", order, json!({"itemIds": [3, 1]})).await.0,
        200
    );
    assert_eq!(c.positions().await, vec![(3, 0), (2, 1), (1, 2)]);
}

#[sqlx::test(migrations = false)]
async fn add_expands_series_and_seasons_and_skips_present(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2)"#)
        .await;
    let add = |body: Value| c.call(1, "POST", "/api/playlists/1/items", body);
    let (s, b) = add(json!({"seasonId": 1})).await;
    assert_eq!((s, b), (201, json!({"added": 2, "playable": 2})));
    let (s, b) = add(json!({"mediaId": 2})).await;
    assert_eq!(
        (s, b),
        (201, json!({"added": 1, "playable": 3})),
        "only the missing episode"
    );
    assert_eq!(
        add(json!({"mediaId": 2})).await.1,
        json!({"added": 0, "playable": 3})
    );
    assert_eq!(
        add(json!({"seasonId": 99})).await.1,
        json!({"added": 0, "playable": 0})
    );
    assert_eq!(
        add(json!({"episodeId": 1})).await.1["message"],
        "errors.media_already_in_playlist"
    );
    assert_eq!(add(json!({"mediaId": 1})).await.0, 201);
    assert_eq!(add(json!({"mediaId": 1})).await.0, 400);
    assert_eq!(
        add(json!({})).await.1["message"],
        "errors.playlist_add_target_required"
    );
    let items: Vec<(i32, i32)> =
        sqlx::query_as(r#"SELECT position, "itemId" FROM playlist_items ORDER BY position"#)
            .fetch_all(&c.pool)
            .await
            .unwrap();
    assert_eq!(items, vec![(0, 1), (1, 2), (2, 3), (3, 4)]);
}

#[sqlx::test(migrations = false)]
async fn add_expands_a_media_with_several_items_and_keeps_the_book_ambiguous(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(
        r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2);
           INSERT INTO media (id, title, type, "libraryId") VALUES (10, 'album', 'album', 1), (11, 'book', 'book', 1);
           INSERT INTO editions (id, "mediaId", family) VALUES (10, 10, 'audio'), (11, 11, 'text'), (12, 11, 'text');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES
             (20, 10, 10, 'b'), (21, 10, 10, 'a'), (22, 10, 10, 'unowned'), (23, 11, 11, 'x'), (24, 11, 12, 'y');
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES
             (20, 10, 1, 2, 1), (21, 10, 1, 1, 1), (22, 10, 1, 3, 1);
           INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
             SELECT n, 10, (SELECT min(id) FROM library_folders), 'f' || n, 1, 'q' FROM generate_series(1, 2) n;
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (20, 1, 10, 0, 0), (21, 2, 10, 0, 0)"#,
    )
    .await;
    let add = |body: Value| c.call(1, "POST", "/api/playlists/1/items", body);
    assert_eq!(
        add(json!({"mediaId": 10})).await.1,
        json!({"added": 2, "playable": 2})
    );
    let order: Vec<i32> =
        sqlx::query_scalar(r#"SELECT "itemId" FROM playlist_items ORDER BY position"#)
            .fetch_all(&c.pool)
            .await
            .unwrap();
    assert_eq!(order, vec![21, 20], "owned tracks in disc order");
    let (s, b) = add(json!({"mediaId": 11})).await;
    assert_eq!(
        (s, b["message"].as_str()),
        (409, Some("errors.ambiguous_item"))
    );
    assert_eq!(
        add(json!({"itemId": 24})).await.1,
        json!({"added": 1, "playable": 1})
    );
}

#[sqlx::test(migrations = false)]
async fn a_comic_volume_adds_the_issues_that_have_a_file_first(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(
        r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2), (2, 'q', 2);
           INSERT INTO media (id, title, type, "libraryId") VALUES (10, 'owned', 'comic', 1), (11, 'unowned', 'comic', 1);
           INSERT INTO editions (id, "mediaId", family) VALUES (10, 10, 'image'), (11, 11, 'image');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES
             (20, 10, 10, 'i1'), (21, 10, 10, 'i2'), (22, 10, 10, 'i3'), (23, 11, 11, 'j1'), (24, 11, 11, 'j2');
           INSERT INTO comic_issues ("itemId", "mediaId", kind, "sortNumber", label) VALUES
             (20, 10, 'issue', 1, '1'), (21, 10, 'issue', 2, '2'), (22, 10, 'issue', 3, '3'),
             (23, 11, 'issue', 1, '1'), (24, 11, 'issue', 2, '2');
           INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
             SELECT n, 10, (SELECT min(id) FROM library_folders), 'f' || n, 1, 'q' FROM generate_series(1, 2) n;
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (20, 1, 10, 0, 0), (22, 2, 10, 0, 0)"#,
    )
    .await;
    let add = async |playlist: i32, media: i32| {
        let uri = format!("/api/playlists/{playlist}/items");
        c.call(1, "POST", &uri, json!({"mediaId": media})).await
    };
    assert_eq!(
        add(1, 10).await.1,
        json!({"added": 2, "playable": 2}),
        "the issues with a file"
    );
    assert_eq!(
        add(2, 11).await.1,
        json!({"added": 2, "playable": 2}),
        "all of them when none has one"
    );
}

#[sqlx::test(migrations = false)]
async fn items_carry_the_details_of_their_kind_and_the_collection(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(
        r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2);
           INSERT INTO playlist_items ("playlistId", "itemId", position, "addedById") VALUES (1, 4, 0, 2), (1, 1, 1, 2);
           INSERT INTO movie_details ("mediaId", budget, tagline) VALUES (1, 7, 'm');
           INSERT INTO series_details ("mediaId", tagline) VALUES (2, 's');
           WITH c AS (INSERT INTO collections (name) VALUES ('Saga') RETURNING id),
                x AS (INSERT INTO collection_external_ids ("collectionId", provider, value) SELECT id, 'tmdb', '77' FROM c)
           INSERT INTO collection_entries ("collectionId", "mediaId") SELECT id, 1 FROM c"#,
    )
    .await;
    let (s, b) = c
        .call(1, "GET", "/api/playlists/1/items", Value::Null)
        .await;
    assert_eq!(s, 200);
    let (movie, series) = (&b[0]["media"], &b[1]["media"]);
    assert_eq!(
        (
            movie["tmdbCollectionId"].clone(),
            movie["tmdbCollectionName"].clone()
        ),
        (json!(77), json!("Saga"))
    );
    assert_eq!(series["tmdbCollectionId"], Value::Null);
    let (m, s) = (&movie["metadata"], &series["metadata"]);
    assert_eq!((&m["budget"], &m["tagline"]), (&json!("7"), &json!("m")));
    assert_eq!(
        (&s["budget"], &s["revenue"], &s["tagline"]),
        (&Value::Null, &Value::Null, &json!("s"))
    );
    for meta in [m, s] {
        assert!(meta.get("kind").is_none() && meta.get("mediaId").is_none());
    }
}

#[sqlx::test(migrations = false)]
async fn auto_remove_touches_only_the_watchers_own_playlists(pool: PgPool) {
    let c = ctx(pool).await;
    for q in [
        r#"INSERT INTO playlists (id, name, "ownerId", "autoRemoveWatched") VALUES (1, 'mine', 2, true), (2, 'theirs', 3, true), (3, 'manual', 2, false)"#,
        r#"INSERT INTO playlist_items ("playlistId", "itemId", position) VALUES
           (1, 4, 0), (2, 4, 0), (3, 4, 0), (1, 1, 1), (1, 2, 2), (1, 3, 3)"#,
    ] {
        c.sql(q).await;
    }
    let left = || async {
        sqlx::query_as::<_, (i32, i32)>(
            r#"SELECT "playlistId", "itemId" FROM playlist_items ORDER BY id"#,
        )
        .fetch_all(&c.pool)
        .await
        .unwrap()
    };
    playlists::remove_watched_from_auto_playlists(&c.pool, &Hub::new(), 2, &[]).await;
    assert_eq!(left().await.len(), 6, "an empty item list removes nothing");
    playlists::remove_watched_from_auto_playlists(&c.pool, &Hub::new(), 2, &[1, 3]).await;
    assert_eq!(left().await.len(), 4);
    playlists::remove_watched_from_auto_playlists(&c.pool, &Hub::new(), 2, &[4]).await;
    assert_eq!(left().await, vec![(2, 4), (3, 4), (1, 2)]);
}

#[sqlx::test(migrations = false)]
async fn playlist_deleted_while_waiting_for_the_lock_is_404(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2)"#)
        .await;
    for (method, uri, body) in [
        ("POST", "/api/playlists/1/items", json!({"mediaId": 1})),
        (
            "PUT",
            "/api/playlists/1/items/order",
            json!({"itemIds": []}),
        ),
    ] {
        let mut tx = c.pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM playlists WHERE id = 1 FOR UPDATE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let racer = async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            sqlx::query("DELETE FROM playlists WHERE id = 1")
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        };
        let (call, ()) = tokio::join!(c.call(1, method, uri, body), racer);
        assert_eq!(call.0, 404, "{method} {uri}");
        c.sql(r#"INSERT INTO playlists (id, name, "ownerId") VALUES (1, 'p', 2)"#)
            .await;
    }
}

impl Ctx {
    async fn events(&self, who: usize) -> axum::body::BodyDataStream {
        let req = Request::builder()
            .uri("/api/system/events")
            .header("authorization", format!("Bearer {}", self.tokens[who]))
            .body(Body::empty())
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        res.into_body().into_data_stream()
    }

    /// One video file for each of `items`.
    async fn files(&self, items: &[i32]) {
        self.sql(&format!(
            r#"INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m') ON CONFLICT DO NOTHING;
               INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
                 SELECT i.id, i."mediaId", 1, 'f' || i.id, 1, 'q' FROM items i WHERE i.id = ANY('{{{ids}}}');
               INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position)
                 SELECT i.id, i.id, i."mediaId", 0, 0 FROM items i WHERE i.id = ANY('{{{ids}}}')"#,
            ids = items.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
        ))
        .await;
    }

    async fn queue(&self, who: usize) -> (u16, Value) {
        let body = json!({"name": "Queue", "queue": "video"});
        self.call(who, "POST", "/api/playlists", body).await
    }

    async fn queued(&self) -> Vec<i32> {
        sqlx::query_scalar(r#"SELECT "itemId" FROM playlist_items ORDER BY position, id"#)
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }
}

/// The ids of the `playlist.changed` frames queued on `s`.
async fn changes(s: &mut axum::body::BodyDataStream) -> Vec<Value> {
    let events = drain(s).await;
    of(&events, "playlist.changed")
        .iter()
        .map(|e| e["playlistId"].clone())
        .collect()
}

#[sqlx::test(migrations = false)]
async fn the_queue_is_one_private_playlist_per_account(pool: PgPool) {
    let c = ctx(pool).await;
    let body = json!({"name": "Queue", "queue": "video", "autoPlay": false,
                      "autoRemoveWatched": false, "autoDownload": true});
    let (status, made) = c.call(1, "POST", "/api/playlists", body).await;
    assert_eq!(status, 201);
    assert_eq!(
        [&made["queue"], &made["visibility"]],
        [&json!("video"), &json!("private")]
    );
    assert_eq!(
        [
            &made["autoPlay"],
            &made["autoRemoveWatched"],
            &made["autoDownload"]
        ],
        [&json!(true), &json!(true), &json!(false)]
    );
    let (status, again) = c.queue(1).await;
    assert_eq!((status, &again["id"]), (200, &made["id"]));
    let (first, second) = tokio::join!(c.queue(2), c.queue(2));
    assert_eq!(first.1["id"], second.1["id"]);
    let rows: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM playlists WHERE "ownerId" = 3"#)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);

    let id = made["id"].as_i64().unwrap();
    for (method, uri, body) in [
        (
            "PATCH",
            format!("/api/playlists/{id}"),
            json!({"name": "n"}),
        ),
        (
            "POST",
            format!("/api/playlists/{id}/members"),
            json!({"userId": 3, "role": "viewer"}),
        ),
        (
            "POST",
            "/api/playlists".to_owned(),
            json!({"name": "q", "queue": "video", "rules": {"match": "all",
                   "criteria": [{"type": "favourite", "value": true}],
                   "sort": {"by": "title", "descending": false}, "limit": null}}),
        ),
    ] {
        let (status, body) = c.call(1, method, &uri, body).await;
        assert_eq!(
            (status, body["message"].as_str()),
            (400, Some("errors.playlist_queue_readonly")),
            "{method} {uri}"
        );
    }
    let plain = c
        .call(1, "POST", "/api/playlists", json!({"name": "p"}))
        .await
        .1;
    assert!(plain.get("queue").is_none());
}

#[sqlx::test(migrations = false)]
async fn the_queue_takes_films_and_unfinished_episodes(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(
        r#"INSERT INTO media (id, title, type, "libraryId") VALUES (10, 'album', 'album', 1);
           INSERT INTO editions (id, "mediaId", family) VALUES (10, 10, 'audio');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (20, 10, 10, 't');
           INSERT INTO item_groups (id, "number", "mediaId") VALUES (10, 0, 2);
           INSERT INTO items (id, "number", title, "groupId", "mediaId", "editionId") VALUES (21, 1, 'special', 10, 2, 2);
           INSERT INTO items (id, "number", title, "groupId", "mediaId", "editionId") VALUES (22, 3, 'missing', 2, 2, 2);
           INSERT INTO playback_states ("userId", "itemId", completed, "positionSeconds") VALUES (2, 1, true, 0)"#,
    )
    .await;
    c.files(&[1, 2, 3, 4, 21]).await;
    let uri = format!("/api/playlists/{}/items", c.queue(1).await.1["id"]);
    for body in [json!({"mediaId": 10}), json!({"itemId": 20})] {
        let (status, refused) = c.call(1, "POST", &uri, body).await;
        assert_eq!(
            (status, refused["message"].as_str()),
            (400, Some("errors.playlist_queue_kind"))
        );
    }
    let add = |body: Value| c.call(1, "POST", &uri, body);
    assert_eq!(
        add(json!({"mediaId": 2})).await.1,
        json!({"added": 2, "playable": 2})
    );
    assert_eq!(
        c.queued().await,
        [2, 3],
        "no finished episode, no special, none without a file"
    );

    c.sql(r#"DELETE FROM playlist_items;
             INSERT INTO playback_states ("userId", "itemId", completed, "positionSeconds") VALUES (2, 2, true, 0), (2, 3, true, 0)"#)
        .await;
    assert_eq!(
        add(json!({"mediaId": 2})).await.1,
        json!({"added": 3, "playable": 3})
    );
    assert_eq!(c.queued().await, [1, 2, 3], "all finished: a rewatch");

    c.sql("DELETE FROM playlist_items").await;
    assert_eq!(
        add(json!({"episodeId": 1})).await.1,
        json!({"added": 1, "playable": 1})
    );
    assert_eq!(
        add(json!({"mediaId": 1})).await.1,
        json!({"added": 1, "playable": 1})
    );
    assert_eq!(
        add(json!({"mediaId": 1})).await.1["message"],
        "errors.media_already_in_playlist"
    );
    assert_eq!(
        add(json!({"episodeId": 22})).await.1,
        json!({"added": 1, "playable": 1})
    );
    c.sql(
        r#"DELETE FROM playlist_items WHERE "itemId" = 22;
             DELETE FROM item_parts WHERE "itemId" IN (1, 2, 3)"#,
    )
    .await;
    assert_eq!(
        add(json!({"seasonId": 2})).await.1,
        json!({"added": 0, "playable": 0})
    );

    // One file holding the two episodes of season 1: only the first opens on it.
    c.sql(r#"DELETE FROM playlist_items; DELETE FROM playback_states"#)
        .await;
    c.sql(r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 1, 2, 0, 0), (2, 1, 2, 0, 0)"#)
        .await;
    assert_eq!(
        add(json!({"seasonId": 1})).await.1,
        json!({"added": 1, "playable": 1})
    );
    assert_eq!(c.queued().await, [1]);

    c.sql(r#"DELETE FROM library_user_access WHERE "userId" = 2"#)
        .await;
    assert_eq!(c.call(1, "GET", &uri, json!({})).await.1, json!([]));
    assert_eq!(c.queued().await, [1], "hidden, not removed");
}

#[sqlx::test(migrations = false)]
async fn nothing_added_says_whether_anything_was_playable(pool: PgPool) {
    let c = ctx(pool).await;
    let uri = format!("/api/playlists/{}/items", c.queue(1).await.1["id"]);
    let add = || async { c.call(1, "POST", &uri, json!({"mediaId": 2})).await.1 };
    assert_eq!(add().await, json!({"added": 0, "playable": 0}), "no file");
    c.files(&[1, 2, 3]).await;
    assert_eq!(add().await, json!({"added": 3, "playable": 3}));
    assert_eq!(
        add().await,
        json!({"added": 0, "playable": 3}),
        "already there"
    );
}

#[sqlx::test(migrations = false)]
async fn every_change_of_the_queue_is_announced_to_its_owner(pool: PgPool) {
    let c = ctx(pool).await;
    c.files(&[1, 2, 3, 4]).await;
    let (mut owner, mut other) = (c.events(1).await, c.events(2).await);
    let id = c.queue(1).await.1["id"].clone();
    let base = format!("/api/playlists/{id}");
    drain(&mut owner).await;

    let items = format!("{base}/items");
    c.call(1, "POST", &items, json!({"mediaId": 2})).await;
    assert_eq!(changes(&mut owner).await, std::slice::from_ref(&id), "add");
    c.call(1, "POST", &items, json!({"mediaId": 2})).await;
    assert!(changes(&mut owner).await.is_empty(), "nothing added");

    let rows: Vec<i32> = c.positions().await.into_iter().map(|r| r.0).rev().collect();
    let order = format!("{items}/order");
    c.call(1, "PUT", &order, json!({"itemIds": rows})).await;
    assert_eq!(
        changes(&mut owner).await,
        std::slice::from_ref(&id),
        "reorder"
    );
    c.call(1, "DELETE", &format!("{items}/{}", rows[0]), json!({}))
        .await;
    assert_eq!(
        changes(&mut owner).await,
        std::slice::from_ref(&id),
        "remove"
    );
    let by_media = format!("{items}/by-media/2");
    c.call(1, "DELETE", &by_media, json!({})).await;
    assert_eq!(
        changes(&mut owner).await,
        std::slice::from_ref(&id),
        "remove by media"
    );
    c.call(1, "DELETE", &by_media, json!({})).await;
    assert!(changes(&mut owner).await.is_empty(), "nothing removed");

    c.call(1, "POST", &items, json!({"mediaId": 1})).await;
    drain(&mut owner).await;
    let beat = json!({"sessionId": "s", "mediaFileId": 4, "positionSeconds": 3590, "durationSeconds": 3600});
    let (status, _) = c.call(1, "PUT", "/api/playback/media/1/state", beat).await;
    assert_eq!(status, 200);
    assert_eq!(
        changes(&mut owner).await,
        std::slice::from_ref(&id),
        "finished by a beat"
    );
    assert!(c.queued().await.is_empty());

    for (mark, body) in [
        ("toggle-watched", json!({"episodeId": 1})),
        ("toggle-series-watched", json!({"watched": true})),
        ("seasons/1/toggle-watched", json!({"watched": true})),
    ] {
        c.sql("DELETE FROM playback_states").await;
        c.call(1, "POST", &items, json!({"episodeId": 1})).await;
        drain(&mut owner).await;
        let uri = format!("/api/playback/media/2/{mark}");
        let (status, _) = c.call(1, "POST", &uri, body).await;
        assert_eq!(status, 201, "{mark}");
        assert_eq!(
            changes(&mut owner).await,
            std::slice::from_ref(&id),
            "{mark}"
        );
    }

    c.call(1, "DELETE", &base, json!({})).await;
    assert_eq!(changes(&mut owner).await, [id], "clear");
    assert!(changes(&mut other).await.is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_collection_adds_its_films_in_its_own_order(pool: PgPool) {
    let c = ctx(pool).await;
    c.sql(
        r#"INSERT INTO libraries (id, name) VALUES (9, 'closed');
           INSERT INTO media (id, title, type, "libraryId", year) VALUES
             (10, 'second', 'movie', 1, 2001), (11, 'first', 'movie', 1, 2000), (12, 'hidden', 'movie', 9, 1999),
             (13, 'missing', 'movie', 1, 2002);
           INSERT INTO editions (id, "mediaId", family) VALUES (10, 10, 'video'), (11, 11, 'video'), (12, 12, 'video'), (13, 13, 'video');
           INSERT INTO items (id, "mediaId", "editionId") VALUES (30, 10, 10), (31, 11, 11), (32, 12, 12), (33, 13, 13);
           INSERT INTO collections (id, name) VALUES (5, 'saga');
           INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES
             (5, 11, 1), (5, 10, 2), (5, 12, 3), (5, 13, 4), (5, 1, NULL), (5, 2, NULL);
           INSERT INTO playlists (id, name, "ownerId") VALUES (100, 'p', 2)"#,
    )
    .await;
    c.files(&[4, 30, 31, 32]).await;
    let ctx = &c;
    let add = |uri: String, id: i32| async move {
        ctx.call(1, "POST", &uri, json!({"collectionId": id}))
            .await
            .1
    };
    let plain = "/api/playlists/100/items".to_owned();
    assert_eq!(
        add(plain.clone(), 5).await,
        json!({"added": 4, "playable": 4})
    );
    assert_eq!(
        c.queued().await,
        [31, 30, 33, 4],
        "no series, nothing hidden"
    );
    assert_eq!(add(plain, 99).await, json!({"added": 0, "playable": 0}));

    c.sql(r#"DELETE FROM playlist_items;
             INSERT INTO playback_states ("userId", "itemId", completed, "positionSeconds") VALUES (2, 31, true, 0)"#)
        .await;
    let queue = format!("/api/playlists/{}/items", c.queue(1).await.1["id"]);
    assert_eq!(
        add(queue.clone(), 5).await,
        json!({"added": 2, "playable": 2})
    );
    assert_eq!(
        c.queued().await,
        [30, 4],
        "no finished film, none without a file"
    );

    c.sql(r#"DELETE FROM playlist_items;
             INSERT INTO playback_states ("userId", "itemId", completed, "positionSeconds") VALUES (2, 30, true, 0), (2, 4, true, 0)"#)
        .await;
    assert_eq!(add(queue, 5).await, json!({"added": 3, "playable": 3}));
    assert_eq!(c.queued().await, [31, 30, 4], "all finished: a rewatch");
}

#[sqlx::test(migrations = false)]
async fn an_offline_rewatch_leaves_the_queue_like_an_online_one(pool: PgPool) {
    let c = ctx(pool).await;
    c.files(&[4]).await;
    c.sql(r#"INSERT INTO playback_states ("userId", "itemId", completed, "positionSeconds", "lastPlayedAt")
             VALUES (2, 4, true, 0, now() - interval '1 day')"#)
        .await;
    let uri = format!("/api/playlists/{}/items", c.queue(1).await.1["id"]);
    c.call(1, "POST", &uri, json!({"mediaId": 1})).await;
    let replay = |position: i32, ago: i64| {
        let at = chrono::Utc::now().timestamp_millis() - ago;
        json!({"mediaFileId": 4, "positionSeconds": position, "durationSeconds": 3600, "playedAt": at})
    };
    let state = "/api/playback/media/1/state";
    assert_eq!(c.call(1, "PUT", state, replay(1800, 60_000)).await.0, 200);
    assert_eq!(c.queued().await, [4], "stopped halfway");
    let finish = replay(3590, 30_000);
    assert_eq!(c.call(1, "PUT", state, finish.clone()).await.0, 200);
    assert!(c.queued().await.is_empty());
    c.call(1, "POST", &uri, json!({"mediaId": 1})).await;
    assert_eq!(c.call(1, "PUT", state, finish).await.0, 200);
    assert_eq!(c.queued().await, [4], "resent, not watched again");
}

#[sqlx::test(migrations = false)]
async fn a_clear_during_a_create_still_answers_the_queue(pool: PgPool) {
    let c = ctx(pool).await;
    let first = c.queue(1).await.1["id"].clone();
    // Statement triggers fire after a conflicting insert too: the queue goes before the select.
    c.sql(r#"CREATE TABLE clear_once (x int); INSERT INTO clear_once VALUES (1);
             CREATE FUNCTION clear_once() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
               DELETE FROM clear_once;
               IF FOUND THEN DELETE FROM playlists WHERE queue = 'video'; END IF;
               RETURN NULL;
             END $$;
             CREATE TRIGGER clear_once AFTER INSERT ON playlists FOR EACH STATEMENT EXECUTE FUNCTION clear_once()"#)
        .await;
    let (status, made) = c.queue(1).await;
    assert_eq!(status, 201);
    assert_ne!(made["id"], first);
}
