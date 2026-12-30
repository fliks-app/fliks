//! `/api/media` read routes and the library ACL on a small fixture.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{config::Config, media, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    st: AppState,
    app: Router,
    admin: String,
    plain: String,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    fliks_server::tasks::spawn(&st);
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["media.read"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL), (2, 'plain', false, 1);
        INSERT INTO libraries (id, name) VALUES (1, 'L1'), (2, 'L2');
INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m/one'), (2, '/m/two');
        INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 2);
        INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (1, 'P', 18, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items;
        INSERT INTO media (id, title, "originalTitle", overview, year, type, "libraryId", "folderName") VALUES
          (1, 'Alpha Alpha', NULL, NULL, 2000, 'movie', 1, 'a'),
          (2, 'Beta', 'Alpha', NULL, 2000, 'movie', 1, 'b'),
          (3, 'Aaa Gamma', NULL, 'alpha story', 2000, 'movie', 1, 'c'),
          (4, 'Delta', NULL, NULL, 2000, 'movie', 2, 'd');
        INSERT INTO wants ("mediaId", family, "qualityProfileId") SELECT id, 'video', 1 FROM media;
        INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId")
          SELECT v.mid, v.rel, 1, v.q, df."folderId"
            FROM (VALUES (1, 'a/f', 'WEBDL-720p'), (2, 'b/f', 'Bluray-1080p'), (3, 'c/f', 'HDTV-720p'), (4, 'd/f', 'CAM')) v(mid, rel, q)
            JOIN media m ON m.id = v.mid JOIN library_default_folders df ON df."libraryId" = m."libraryId";
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        plain: session::token(&st, 2, "plain").await,
        app: media::router().with_state(st.clone()),
        st,
    }
}

impl Ctx {
    async fn get(&self, token: &str, uri: &str) -> (u16, Value) {
        self.send("GET", token, uri, None).await
    }

    async fn send(
        &self,
        method: &str,
        token: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-fliks-kinds", "movie,series,book,comic,album")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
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
}

fn ids(v: &Value) -> Vec<i64> {
    v["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect()
}

#[sqlx::test(migrations = false)]
async fn cutoff_unmet_is_filtered_before_pagination(pool: PgPool) {
    let c = ctx(pool).await;
    // 2 meets Bluray-1080p; 1, 3 and 4 do not (title order: Alpha Alpha, Delta, Gamma)
    let (_, all) = c
        .get(&c.admin, "/api/media?cutoffUnmet=true&sortBy=title")
        .await;
    assert_eq!((ids(&all), all["total"].as_i64()), (vec![3, 1, 4], Some(3)));
    let (_, p2) = c
        .get(
            &c.admin,
            "/api/media?cutoffUnmet=true&sortBy=title&limit=1&page=2",
        )
        .await;
    assert_eq!(
        (p2["data"].as_array().unwrap().len(), p2["total"].as_i64()),
        (1, Some(3))
    );
}

#[sqlx::test(migrations = false)]
async fn search_without_sort_ranks_by_relevance_then_title(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.get(&c.admin, "/api/media?q=alpha").await;
    // 2 has the exact original title.
    assert_eq!(ids(&r), vec![2, 1, 3]);
    let (_, by_title) = c.get(&c.admin, "/api/media?q=alpha&sortBy=title").await;
    assert_eq!(ids(&by_title), vec![3, 1, 2]);
    let (_, desc) = c
        .get(&c.admin, "/api/media?q=alpha&sortBy=title&sortOrder=DESC")
        .await;
    assert_eq!(ids(&desc), vec![2, 1, 3]);
}

#[sqlx::test(migrations = false)]
async fn a_title_holding_the_query_leads_and_a_stem_is_no_prefix(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, "alternativeTitles", overview, year, type, "libraryId", "folderName") VALUES
          (30, 'Le Sens du quai', '[]', NULL, 2017, 'movie', 1, 'f30'),
          (31, 'Le Dernier Sensei', '["Lebte der Lehrer", "Legend of Dust", "Leaving Dune", "Level Deux Senses", "Les Sensations du destin"]', NULL, 2001, 'movie', 1, 'f31'),
          (32, 'Une fugue', '[]', 'Un senior commence à sentir le vent', 2002, 'movie', 1, 'f32'),
          (33, 'Un phare', '[]', 'Il cherche un sens à sa vie', 2003, 'movie', 1, 'f33')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_, r) = c.get(&c.admin, "/api/media?q=le%20sens%20du").await;
    assert_eq!(ids(&r), [30, 31, 33]);
}

#[sqlx::test(migrations = false)]
async fn search_ranks_the_exact_title_then_a_word_start(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, "originalTitle", "alternativeTitles", overview, type, "libraryId", "folderName") VALUES
          (40, 'Aliens', NULL, '["Alien 2"]', 'alien alien alien', 'movie', 1, 'f40'),
          (41, 'Alien', NULL, '[]', NULL, 'movie', 1, 'f41'),
          (42, 'Spring Tide', NULL, '[]', NULL, 'movie', 1, 'f42'),
          (43, 'Lord of the Rings', NULL, '[]', NULL, 'movie', 1, 'f43'),
          (44, 'Le Cercle', NULL, '["The Ring"]', NULL, 'movie', 1, 'f44'),
          (45, 'Dune Drifter', NULL, '[]', 'dune dune', 'movie', 1, 'f45'),
          (46, 'Dune', NULL, '[]', NULL, 'movie', 1, 'f46'),
          (47, '[REC] 2', NULL, '[]', NULL, 'movie', 1, 'f47'),
          (48, 'Zz', '[REC]', '[]', NULL, 'movie', 1, 'f48'),
          (49, '千と千尋の神隠し', NULL, '[]', NULL, 'movie', 1, 'f49'),
          (50, 'Aa', NULL, '["千尋"]', NULL, 'movie', 1, 'f50'),
          (51, 'Une nuit', NULL, '[]', 'Des vampires chez Dracula', 'movie', 1, 'f51')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    for (q, want) in [
        ("alien", &[41, 40][..]),
        ("ring", &[43, 44, 42]),
        ("dune%20", &[46, 45]),
        ("%5Brec%5D", &[48, 47]),
        ("%E5%8D%83%E5%B0%8B", &[49, 50]),
        ("vampires%20dracu", &[51]),
    ] {
        let (_, r) = c.get(&c.admin, &format!("/api/media?q={q}")).await;
        assert_eq!(ids(&r), want, "{q}");
    }
}

#[sqlx::test(migrations = false)]
async fn search_folds_accents_in_every_library_language(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, "originalTitle", "alternativeTitles", overview, year, type, "libraryId", "folderName") VALUES
          (10, 'Amélie', 'Le Fabuleux Destin d''Amélie Poulain', '["Amelie from Montmartre"]', 'Une jeune serveuse aide ses voisins', 2001, 'movie', 1, 'f10'),
          (11, 'Café Society', NULL, '[]', 'A story of ambitious hearts', 2016, 'movie', 1, 'f11'),
          (12, '100% Wolf', NULL, '[]', NULL, 2020, 'movie', 1, 'f12'),
          (13, 'a_b Wolves', NULL, '[]', NULL, 2020, 'movie', 1, 'f13'),
          (14, 'Œuvre', NULL, '[]', NULL, 2020, 'movie', 1, 'f14')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let find = |q: &'static str| {
        let c = &c;
        async move {
            let mut ids = ids(&c.get(&c.admin, &format!("/api/media?q={q}")).await.1);
            ids.sort();
            ids
        }
    };
    for q in ["amelie", "AM%C3%89LIE", "am%C3%A9lie"] {
        assert_eq!(find(q).await, [10], "{q}");
    }
    assert_eq!(find("cafe").await, [11]);
    assert_eq!(find("caf%C3%A9").await, [11]);
    assert_eq!(find("montmartre").await, [10], "an alternative title");
    assert_eq!(
        find("serveuses").await,
        [10],
        "the overview keeps its French stems"
    );
    assert_eq!(find("hearts").await, [11], "an English overview");
    assert_eq!(find("oeuvre").await, [14]);
    assert_eq!(find("%25").await, [12], "a percent sign is not a wildcard");
    assert_eq!(find("_").await, [13], "an underscore is not a wildcard");
    sqlx::query("UPDATE media SET title = 'Zoé' WHERE id = 11")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        find("zoe").await,
        [11],
        "a retitled row is re-indexed folded"
    );
}

#[sqlx::test(migrations = false)]
async fn search_survives_characters_the_fold_expands(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, year, type, "libraryId", "folderName")
           VALUES (20, '8½', 1963, 'movie', 1, 'f20')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    for q in ["8%C2%BD", "%E2%91%B4"] {
        let (s, _) = c.get(&c.admin, &format!("/api/media?q={q}")).await;
        assert_eq!(s, 200, "{q}");
    }
    let (_, r) = c.get(&c.admin, "/api/media?q=8%C2%BD").await;
    assert_eq!(ids(&r), [20]);
}

#[sqlx::test(migrations = false)]
async fn equal_sort_keys_page_by_id(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, p1) = c.get(&c.admin, "/api/media?sortBy=year&limit=2").await;
    let (_, p2) = c
        .get(&c.admin, "/api/media?sortBy=year&limit=2&page=2")
        .await;
    assert_eq!((ids(&p1), ids(&p2)), (vec![1, 2], vec![3, 4]));
}

#[sqlx::test(migrations = false)]
async fn paths_and_libraries_follow_the_caller(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, admin) = c.get(&c.admin, "/api/media/1").await;
    assert_eq!(admin["path"], "/m/one/a");
    assert_eq!(admin["library"]["path"], "/m/one");
    let (_, plain) = c.get(&c.plain, "/api/media/1").await;
    assert!(plain.get("path").is_none() && plain["library"].get("path").is_none());
    let (s, body) = c.get(&c.plain, "/api/media/4").await;
    assert_eq!(
        (s, body["message"].as_str()),
        (404, Some("Media #4 not found"))
    );
    let (_, list) = c.get(&c.plain, "/api/media").await;
    assert_eq!(
        (ids(&list), list["total"].as_i64()),
        (vec![3, 1, 2], Some(3))
    );
    let (s, _) = c.get(&c.plain, "/api/media?page=0").await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn stream_info_tracks_carry_their_markers(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"UPDATE media_files SET "streamInfo" = $1 WHERE "mediaId" = 1"#)
        .bind(
            serde_json::json!({"video": [{}], "audio": [{"title": "Commentary"}, {}],
            "subtitles": [{"forced": true, "hearingImpaired": false}]}),
        )
        .execute(&pool)
        .await
        .unwrap();
    let (_, m) = c.get(&c.admin, "/api/media/1").await;
    let info = &m["files"][0]["streamInfo"];
    assert_eq!(
        info["audio"][0]["trackMarkers"],
        serde_json::json!(["commentary"])
    );
    assert_eq!(info["audio"][1]["trackMarkers"], serde_json::json!([]));
    assert_eq!(
        info["subtitles"][0]["trackMarkers"],
        serde_json::json!(["forced"])
    );
    let (_, other) = c.get(&c.admin, "/api/media/2").await;
    assert!(other["files"][0]["streamInfo"].is_null());
}

/// A media with files starts the move of its files (a failure leaves it put), an empty one changes library at once.
#[sqlx::test(migrations = false)]
async fn moving_a_media_with_files_starts_the_move(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (5, 'Empty', 2000, 'movie', 1, 'e')"#)
        .execute(&pool)
        .await
        .unwrap();
    let to = |id: i32, lib: i32| {
        (
            format!("/api/media/{id}/library"),
            json!({"libraryId": lib}),
        )
    };
    let (u, b) = to(1, 2);
    let (s, r) = c.send("PATCH", &c.admin, &u, Some(b)).await;
    assert_eq!((s, r["ok"].as_bool()), (202, Some(true)));
    let (_, m) = c.get(&c.admin, "/api/media/1").await;
    assert_eq!(m["libraryId"], 1);
    let (u, b) = to(1, 1);
    assert_eq!(
        c.send("PATCH", &c.admin, &u, Some(b)).await.0,
        200,
        "same library moves nothing"
    );
    let (u, b) = to(5, 2);
    let (s, r) = c.send("PATCH", &c.admin, &u, Some(b)).await;
    assert_eq!((s, r["libraryId"].clone()), (200, json!(2)));
}

#[sqlx::test(migrations = false)]
async fn grid_view_keeps_the_first_file_and_counts_the_rest(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId") VALUES (1, 'g', 1, 'CAM', (SELECT min(id) FROM library_folders))"#)
        .execute(&pool)
        .await
        .unwrap();
    let (_, grid) = c.get(&c.admin, "/api/media?view=grid&limit=0").await;
    let first = grid["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == 1)
        .unwrap();
    assert_eq!(
        (
            first["files"].as_array().unwrap().len(),
            first["fileCount"].as_i64()
        ),
        (1, Some(2))
    );
    assert_eq!(
        (grid["total"].as_i64(), first["sizeOnDisk"].as_i64()),
        (Some(4), Some(2))
    );
    let (_, full) = c.get(&c.admin, "/api/media/1").await;
    assert!(full.get("fileCount").is_none() && full["files"].as_array().unwrap().len() == 2);
    let (s, _) = c.get(&c.admin, "/api/media?view=nope").await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn put_sets_clears_and_scopes_the_external_ids(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let put = async |id: i32, body: Value| {
        c.send("PUT", &c.admin, &format!("/api/media/{id}"), Some(body))
            .await
    };
    let (s, m) = put(1, json!({"tmdbId": 603, "imdbId": "tt0133093"})).await;
    assert_eq!(
        (s, &m["tmdbId"], &m["imdbId"], &m["tvdbId"]),
        (200, &json!(603), &json!("tt0133093"), &Value::Null)
    );
    // The same number names a title of another kind, never a second one of the same kind.
    assert_eq!(put(2, json!({"tmdbId": 603})).await.0, 409);
    assert_eq!(
        put(2, json!({"tmdbId": 604, "type": "series"})).await.0,
        200
    );
    assert_eq!(
        put(3, json!({"tmdbId": 603, "type": "series"})).await.0,
        200
    );
    // An IMDb id is not unique.
    assert_eq!(put(2, json!({"imdbId": "tt0133093"})).await.0, 200);
    // A type change moves the ids with the media: it clashes with media 3's 603.
    assert_eq!(put(1, json!({"type": "series"})).await.0, 409);
    let (s, m) = put(1, json!({"tmdbId": null, "imdbId": null})).await;
    assert_eq!(
        (s, &m["tmdbId"], &m["imdbId"]),
        (200, &Value::Null, &Value::Null)
    );
    let left: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM media_external_ids WHERE "mediaId" = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
    // An empty IMDb id clears the id.
    assert_eq!(put(1, json!({"imdbId": "tt9"})).await.1["imdbId"], "tt9");
    let (s, m) = put(1, json!({"imdbId": ""})).await;
    assert_eq!((s, &m["imdbId"]), (200, &Value::Null));
    assert_eq!(put(1, json!({"type": "series"})).await.0, 200);
}

#[sqlx::test(migrations = false)]
async fn put_unmonitors_the_seasons_and_keeps_following_new_ones(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, type, "libraryId") VALUES (5, 'Show', 'series', 1);
           INSERT INTO item_groups ("mediaId", "number", monitored) VALUES (5, 1, true), (5, 2, true);"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let body = json!({"monitored": false, "monitorNewSeasons": true});
    let (s, m) = c.send("PUT", &c.admin, "/api/media/5", Some(body)).await;
    assert_eq!(
        (s, &m["monitoring"], &m["monitorNewSeasons"]),
        (200, &json!("none"), &json!(true))
    );
}

#[sqlx::test(migrations = false)]
async fn removing_a_media_removes_its_external_ids(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    c.send("PUT", &c.admin, "/api/media/4", Some(json!({"tmdbId": 9})))
        .await;
    let (s, _) = c.send("DELETE", &c.admin, "/api/media/4", None).await;
    assert_eq!(s, 200);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM media_external_ids")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrations = false)]
async fn a_media_with_two_items_lists_with_its_watched_state(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"
        INSERT INTO media (id, title, year, type, "libraryId") VALUES (5, 'Third', 2001, 'movie', 1);
        INSERT INTO editions (id, "mediaId", family) VALUES (50, 5, 'video');
        INSERT INTO items (id, "mediaId", "editionId") VALUES (500, 5, 50), (501, 5, 50);
        INSERT INTO playback_states ("userId", "itemId", completed, "positionSeconds", "durationSeconds")
          VALUES (1, 500, false, 30, 120);
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let find = |v: &Value| {
        v["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == 5)
            .cloned()
    };
    let (s, list) = c.get(&c.admin, "/api/media?sortBy=year").await;
    let m = find(&list).unwrap();
    assert_eq!(
        (s, &m["watched"], &m["progressPercent"]),
        (200, &json!(false), &json!(25))
    );
    sqlx::query("UPDATE playback_states SET completed = true WHERE \"itemId\" = 500")
        .execute(&pool)
        .await
        .unwrap();
    let (_, list) = c.get(&c.admin, "/api/media?onlyWatched=true").await;
    assert_eq!(ids(&list), vec![5]);
    let (_, list) = c.get(&c.admin, "/api/media").await;
    assert_eq!(find(&list).unwrap()["watched"], true);
}

#[sqlx::test(migrations = false)]
async fn external_ids_list_declared_plugin_namespaces_only(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO provider_namespaces (name, "pluginId", "idPattern", "case", label)
             VALUES ('org.live:a', 'org.live', '^[0-9]+$', 'preserve', 'A');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value)
             VALUES (1, 'movie', 'org.live:a', '7'), (1, 'movie', 'org.gone:a', '8');"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (s, m) = c.get(&c.admin, "/api/media/1").await;
    assert_eq!(s, 200, "{m}");
    assert_eq!(
        m["externalIds"],
        json!([{"provider": "org.live:a", "value": "7"}])
    );
}

/// Identify is a new identity: plugin pins of the media and its seasons go, with the id of the
/// media pin's namespace, except what an explicit `preferredProvider` names.
async fn identify_with_pins(pool: PgPool, body: Value) -> Vec<(Option<String>, Vec<String>)> {
    let c = ctx(pool.clone()).await;
    for n in ["aid", "bid"] {
        let name = format!("org.idpin:{n}");
        let d = fliks_server::plugins::namespaces::Declared {
            name: &name,
            label: n,
            id_pattern: "^[1-9][0-9]*$",
            case: "preserve",
        };
        let known = &c.st.plugins.namespaces;
        fliks_server::plugins::namespaces::claim(&pool, known, "org.idpin", None, &[d])
            .await
            .unwrap()
            .unwrap();
    }
    sqlx::raw_sql(
        r#"UPDATE media SET "preferredProvider" = 'org.idpin:aid' WHERE id = 1;
           INSERT INTO media_external_ids ("mediaId", kind, provider, value)
             VALUES (1, 'movie', 'org.idpin:aid', '7'), (1, 'movie', 'org.idpin:bid', '8');
           INSERT INTO item_groups ("mediaId", "number", "preferredProvider", monitored)
             VALUES (1, 1, 'org.idpin:aid', true), (1, 2, 'org.idpin:bid', true);"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = c
        .send("POST", &c.admin, "/api/media/1/identify", Some(body))
        .await;
    assert_eq!(status, 201);
    let media: Option<String> =
        sqlx::query_scalar(r#"SELECT "preferredProvider" FROM media WHERE id = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT provider FROM media_external_ids WHERE "mediaId" = 1 AND provider LIKE '%:%' ORDER BY provider"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let seasons: Vec<Option<String>> = sqlx::query_scalar(
        r#"SELECT "preferredProvider" FROM item_groups WHERE "mediaId" = 1 ORDER BY number"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut out = vec![(media, ids)];
    out.extend(seasons.into_iter().map(|p| (p, vec![])));
    out
}

#[sqlx::test(migrations = false)]
async fn identify_without_a_provider_clears_plugin_pins(pool: PgPool) {
    let got = identify_with_pins(pool, json!({"tmdbId": 603})).await;
    assert_eq!(
        got,
        [
            (None, vec!["org.idpin:bid".into()]),
            (None, vec![]),
            (None, vec![])
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn identify_keeps_the_namespace_an_explicit_provider_names(pool: PgPool) {
    let got = identify_with_pins(
        pool,
        json!({"tmdbId": 603, "preferredProvider": "org.idpin:bid"}),
    )
    .await;
    assert_eq!(
        got,
        [
            (Some("org.idpin:bid".into()), vec!["org.idpin:bid".into()]),
            (None, vec![]),
            (Some("org.idpin:bid".into()), vec![])
        ]
    );
}

const OLD_VALUES: &str = r#"UPDATE media SET overview = 'old', rating = 7.5, runtime = 100, year = 1999,
         "originalTitle" = 'kept', "fanartUrl" = 'old', "additionalFanartUrls" = '{old}',
         "alternativeTitles" = '["old"]' WHERE id = 1;
       INSERT INTO movie_details ("mediaId", tagline) VALUES (1, 'old tagline');
       INSERT INTO media_release_dates ("mediaId", kind, date) VALUES (1, 'digital', '2000-01-01');
       INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES
         (1, 'overview', 'tmdb', false), (1, 'rating', 'tmdb', true),
         (1, 'details', 'tmdb', false), (1, 'releaseDates', 'tmdb', false),
         (1, 'fanartUrl', 'tmdb', false), (1, 'alternativeTitles', 'tmdb', false),
         (1, 'year', NULL, false), (1, 'runtime', 'file', false);"#;

type Kept = (
    Option<String>,
    Option<f64>,
    Option<i32>,
    Option<i32>,
    Option<String>,
    i64,
);

/// Identifies media 1 against TVDB 5 (no provider is configured, so the refresh fails), waits for
/// the detached task to settle and reads what is left.
async fn identify_then_read(pool: PgPool, held_id: bool) -> Kept {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(OLD_VALUES).execute(&pool).await.unwrap();
    if held_id {
        sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (1, 'movie', 'tvdb', '5')"#)
            .execute(&pool)
            .await
            .unwrap();
    }
    let (status, _) = c
        .send(
            "POST",
            &c.admin,
            "/api/media/1/identify",
            Some(json!({"tvdbId": 5})),
        )
        .await;
    assert_eq!(status, 201);
    for _ in 0..100 {
        if crate::fakes::active_tasks(&c.st.db).await == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        crate::fakes::active_tasks(&c.st.db).await,
        0,
        "the identify task settled"
    );
    type Row = (
        Option<String>,
        Option<f64>,
        Option<i32>,
        Option<i32>,
        Option<String>,
    );
    let (a, b, d, e, f): Row = sqlx::query_as(
        r#"SELECT overview, rating, runtime, year, "originalTitle" FROM media WHERE id = 1"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let left: i64 = sqlx::query_scalar(
        r#"SELECT (SELECT count(*) FROM movie_details WHERE "mediaId" = 1)
                + (SELECT count(*) FROM media_release_dates WHERE "mediaId" = 1)
                + (SELECT ("fanartUrl" IS NOT NULL)::int + cardinality("additionalFanartUrls")
                     + jsonb_array_length("alternativeTitles") FROM media WHERE id = 1)"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    (a, b, d, e, f, left)
}

#[sqlx::test(migrations = false)]
async fn a_failed_identify_clears_the_old_identity_but_keeps_locks_and_hand_edits(pool: PgPool) {
    assert_eq!(
        identify_then_read(pool, false).await,
        (
            None,
            Some(7.5),
            Some(100),
            Some(1999),
            Some("kept".into()),
            0
        )
    );
}

#[sqlx::test(migrations = false)]
async fn identifying_with_the_same_id_clears_nothing(pool: PgPool) {
    assert_eq!(
        identify_then_read(pool, true).await,
        (
            Some("old".into()),
            Some(7.5),
            Some(100),
            Some(1999),
            Some("kept".into()),
            5
        )
    );
}

#[sqlx::test(migrations = false)]
async fn type_lists_several_kinds(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES
          (5, 'Series', 2000, 'series', 1, 's'), (6, 'Book', 2000, 'book', 1, 'b')"#,
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    for uri in [
        "/api/media?type=movie,series&sortBy=title",
        "/api/media?type=movie&type=series&sortBy=title",
    ] {
        let (s, v) = c.get(&c.admin, uri).await;
        assert_eq!((s, v["total"].as_i64()), (200, Some(5)), "{uri}");
        assert!(!ids(&v).contains(&6), "{uri}");
    }
    for uri in [
        "/api/media?type=movie,bogus",
        "/api/media?type=",
        "/api/media?type=book,movie&format=pdf",
    ] {
        assert_eq!(c.get(&c.admin, uri).await.0, 400, "{uri}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_file_names_its_media_within_the_caller_libraries(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let file = |m: i32| {
        sqlx::query_scalar::<_, i32>(r#"SELECT id FROM media_files WHERE "mediaId" = $1"#)
            .bind(m)
            .fetch_one(&pool)
    };
    let own = file(1).await.unwrap();
    let (s, body) = c.get(&c.plain, &format!("/api/media-files/{own}")).await;
    assert_eq!((s, body), (200, json!({"mediaId": 1, "episodeId": null})));
    let other = file(4).await.unwrap();
    let (s, body) = c.get(&c.plain, &format!("/api/media-files/{other}")).await;
    assert_eq!(
        (s, body["message"].as_str()),
        (404, Some(format!("MediaFile #{other} not found").as_str()))
    );
    let (s, _) = c.get(&c.admin, "/api/media-files/x").await;
    assert_eq!(s, 400);
}

#[sqlx::test]
async fn advanced_filters_match_any_value_and_facets_count_media(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"
        UPDATE media SET runtime = 100, "ageRating" = 12 WHERE id = 1;
        UPDATE media SET runtime = 150, "ageRating" = 16 WHERE id = 2;
        INSERT INTO movie_details ("mediaId", "originalLanguage", "productionCountries", "productionCompanies", keywords) VALUES
          (1, 'ja', '["JP"]', '["Studio A"]', '["anime"]'),
          (2, 'en', '["US", "JP"]', '["Studio B"]', '["heist"]'),
          (3, 'eng', '"United States"', '["Studio C, Inc."]', NULL);
        UPDATE media_files SET "streamInfo" = '{"video": [{"hdrFormat": "HDR10"}], "audio": [{"language": "jpn"}]}' WHERE "mediaId" = 1;
        UPDATE media_files SET "streamInfo" = '{"video": [{"dvProfile": 8}], "audio": [{"language": "fre"}, {"language": "und"}]}' WHERE "mediaId" = 2;
        UPDATE media_files SET "streamInfo" = '{"audio": [{"language": "pt_BR"}, {"language": "nob"}]}' WHERE "mediaId" = 3;
        INSERT INTO subtitle_files ("mediaId", language, "providerType", status) VALUES
          (1, 'fr', 'embedded', 'embedded'), (1, 'und', 'embedded', 'embedded'), (2, 'fr', 'opensubtitles', 'failed');
        INSERT INTO persons (id, name) VALUES (1, 'Person One');
        INSERT INTO media_credits ("mediaId", "personId", role, character) VALUES (2, 1, 'cast', 'Role One');
        "#,
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    for (query, want) in [
        ("countries=JP", vec![1, 2]),
        ("countries=us", vec![2]),
        ("countries=JP&originalLanguages=en", vec![2]),
        ("originalLanguages=jpn", vec![1]),
        ("studios=Studio%20B", vec![2]),
        ("keywords=anime&keywords=heist", vec![1, 2]),
        ("keywords=anime,heist", vec![]),
        ("personId=1", vec![2]),
        ("runtimeMin=120", vec![2]),
        ("runtimeMax=120", vec![1]),
        ("ageRatingMax=12", vec![1]),
        ("resolutions=1080", vec![2]),
        ("resolutions=720&resolutions=1080", vec![1, 2, 3]),
        ("hdrFormats=dv", vec![2]),
        ("hdrFormats=hdr10,hlg", vec![1]),
        ("audioLanguages=fr", vec![2]),
        ("audioLanguages=pt,no", vec![3]),
        ("studios=Studio%20C,%20Inc.", vec![3]),
        ("originalLanguages=en", vec![2]),
        ("subtitleLanguages=fr", vec![1]),
    ] {
        let (s, r) = c
            .get(&c.admin, &format!("/api/media?{query}&sortBy=title"))
            .await;
        assert_eq!(s, 200, "{query}: {r}");
        let mut got = ids(&r);
        got.sort();
        assert_eq!(got, want, "{query}");
    }
    for query in [
        "countries=Japan",
        "resolutions=900",
        "hdrFormats=HDR10",
        "audioLanguages=und",
    ] {
        assert_eq!(
            c.get(&c.admin, &format!("/api/media?{query}")).await.0,
            400,
            "{query}"
        );
    }

    let (s, f) = c.get(&c.admin, "/api/media/facets").await;
    assert_eq!(s, 200);
    assert_eq!(
        f["countries"],
        json!([{"value": "JP", "count": 2}, {"value": "US", "count": 1}])
    );
    assert_eq!(
        f["originalLanguages"],
        json!([{"value": "en", "count": 1}, {"value": "ja", "count": 1}])
    );
    assert_eq!(
        f["resolutions"],
        json!([{"value": 720, "count": 2}, {"value": 1080, "count": 1}])
    );
    assert_eq!(
        f["hdrFormats"],
        json!([{"value": "dv", "count": 1}, {"value": "hdr10", "count": 1}])
    );
    assert_eq!(
        f["audioLanguages"],
        json!([
            {"value": "fr", "count": 1},
            {"value": "ja", "count": 1},
            {"value": "no", "count": 1},
            {"value": "pt", "count": 1}
        ])
    );
    assert_eq!(
        f["studios"][2],
        json!({"value": "Studio C, Inc.", "count": 1})
    );
    assert_eq!(f["subtitleLanguages"], json!([{"value": "fr", "count": 1}]));
    assert_eq!(
        f["ageRatings"],
        json!([{"value": 12, "count": 1}, {"value": 16, "count": 1}])
    );
    assert_eq!(f["runtime"], json!({"min": 100, "max": 150}));
    let (_, other) = c.get(&c.admin, "/api/media/facets?libraryId=2").await;
    assert_eq!(
        (other["countries"].clone(), other["year"].clone()),
        (json!([]), json!({"min": 2000, "max": 2000}))
    );
}
