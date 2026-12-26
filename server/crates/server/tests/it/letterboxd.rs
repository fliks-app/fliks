//! `POST /api/imports/letterboxd` (`docs/spec/importers.md` rules 51-56): a user's own export, read twice.
use crate::{fakes::Scripted, session};
use axum::{Router, body::Body, http::Request};
use fliks_domain::external_id::Namespace;
use fliks_server::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::io::{Cursor, Write};
use tower::ServiceExt;
use zip::{ZipWriter, write::SimpleFileOptions};

const SEED: &str = r#"
INSERT INTO roles (id, name, permissions) VALUES (900, 'asker', '["media.read","requests.create"]');
INSERT INTO users (id, username, "roleId") VALUES (1, 'a', 900), (2, 'b', 900);
INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'open', '["movie"]'), (2, 'closed', '["movie"]');
INSERT INTO library_folders ("libraryId", path) VALUES (1, '/tmp/lb-open'), (2, '/tmp/lb-closed');
INSERT INTO library_user_access ("userId", "libraryId") VALUES (1, 1), (2, 1);
INSERT INTO media (id, title, "originalTitle", "alternativeTitles", year, type, "libraryId") VALUES
  (1, 'Le Premier', NULL, '["Älpha, the First"]', 2001, 'movie', 1),
  (2, 'Zwei', 'Bêta', '[]', 2002, 'movie', 1), (3, 'Beta', NULL, '[]', 1999, 'movie', 1),
  (4, 'Gamma', NULL, '[]', 2003, 'movie', 1), (5, 'Gamma', NULL, '[]', 2003, 'movie', 1),
  (6, 'Hidden', NULL, '[]', 2004, 'movie', 2), (7, 'Delta', NULL, '[]', 2005, 'movie', 1);
INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES
  (1, 'movie', 'tmdb', '11'), (2, 'movie', 'tmdb', '12'), (3, 'movie', 'tmdb', '13'),
  (4, 'movie', 'tmdb', '14'), (5, 'movie', 'tmdb', '15');
INSERT INTO editions (id, "mediaId", family) SELECT n, n, 'video' FROM generate_series(1, 7) n;
INSERT INTO items (id, "mediaId", "editionId") SELECT n * 10, n, n FROM generate_series(1, 7) n;
"#;

const WATCHED: &str = "Date,Name,Year,Letterboxd URI\n2024-05-01,\"Alpha, the First\",2001,u\n\
    2024-05-02,Beta,2002,u\n2024-05-02,Gamma,2003,u\n2024-05-02,Hidden,2004,u\n2024-05-02,Beta,1950,u\n";
const DIARY: &str = "Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date\n\
    2024-03-09,Beta,2002,u,4,Yes,,2024-03-08\n2020-01-02,Beta,2002,u,,,,2020-01-01\n";
const RATINGS: &str = "Date,Name,Year,Letterboxd URI,Rating\n2024-03-09,Beta,2002,u,3.5\n";
const WATCHLIST: &str = "Date,Name,Year,Letterboxd URI\n2024-01-01,Delta,2005,u\n2024-01-01,Wanted,2010,u\n\
    2024-01-01,Twin,2011,u\n2024-01-01,Gamma,2003,u\n";

fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut w = ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in files {
        w.start_file(*name, SimpleFileOptions::default()).unwrap();
        w.write_all(text.as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

async fn import(app: &Router, token: &str, query: &str, body: Vec<u8>) -> (u16, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/imports/letterboxd{query}"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/zip")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[sqlx::test(migrations = false)]
async fn an_export_is_matched_written_once_and_its_missing_films_requested(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(SEED).execute(&pool).await.unwrap();
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    let tmdb = Scripted::new(Namespace::TMDB);
    let film = |id: i32, title: &str, year: i32| json!({"provider": "tmdb", "tmdbId": id, "title": title, "year": year, "overview": "o", "status": "released"});
    tmdb.otherwise(move |key| {
        Some(Ok(match key {
            "search/movie" => json!([
                film(90, "Wanted", 2010),
                film(91, "Wanted", 1980),
                film(92, "Twin", 2011),
                film(93, "Twin", 2011),
            ]),
            "work/movie/90" => film(90, "Wanted", 2010),
            _ => return None,
        }))
    });
    st.metadata.add_plugin(tmdb);
    let token = session::token(&st, 1, "a").await;
    let app = app::router(st, None, "/nonexistent".into(), None);
    let export = zip(&[
        (
            "out/deleted/watched.csv",
            "Date,Name,Year\n2024-01-01,Delta,2005\n",
        ),
        ("out/watched.csv", WATCHED),
        ("out/diary.csv", DIARY),
        ("out/ratings.csv", RATINGS),
        ("out/watchlist.csv", WATCHLIST),
    ]);

    let (status, r) = import(&app, &token, "?requestMissing=true", export.clone()).await;
    assert_eq!(status, 201, "{r}");
    let title = |t: &str, y: i32| json!({"title": t, "year": y});
    let missing = json!([
        title("Hidden", 2004),
        title("Beta", 1950),
        title("Wanted", 2010),
        title("Twin", 2011)
    ]);
    let sorted = |v: &Value| {
        let mut v: Vec<String> = v.as_array().unwrap().iter().map(Value::to_string).collect();
        v.sort();
        v
    };
    assert_eq!(
        (&r["plays"], &r["ratings"], &r["watchlist"], &r["requested"]),
        (&json!(3), &json!(1), &json!(1), &json!(1)),
        "{r}"
    );
    assert_eq!(sorted(&r["missing"]), sorted(&missing));
    assert_eq!(r["ambiguous"], json!([title("Gamma", 2003)]));

    let plays: Vec<(i32, String, Option<String>)> = sqlx::query_as(
        r#"SELECT "itemId", to_char("playedAt" AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), source
           FROM playback_history WHERE "userId" = 1 ORDER BY "playedAt", "itemId""#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let play = |item: i32, at: &str| (item, at.to_owned(), Some("import:letterboxd".to_owned()));
    let want = [
        play(20, "2020-01-01 12:00"),
        play(20, "2024-03-08 12:00"),
        play(10, "2024-05-01 12:00"),
    ];
    assert_eq!(plays, want);
    let rated: Vec<(i32, i16)> = sqlx::query_as(
        r#"SELECT "mediaId", rating FROM user_ratings WHERE "userId" = 1 ORDER BY "mediaId""#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rated, [(2, 7)]);
    let listed: Vec<(String, i32, String)> = sqlx::query_as(
        r#"SELECT p.name, i."itemId", p.visibility::text FROM playlist_items i JOIN playlists p ON p.id = i."playlistId"
           WHERE p."ownerId" = 1"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        listed,
        [("Letterboxd watchlist".into(), 70, "private".into())]
    );
    let asked: Vec<(i32, String)> =
        sqlx::query_as(r#"SELECT "userId", "externalId" FROM requests"#)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(asked, [(1, "90".to_owned())]);

    // A rating given in Fliks on the day the export names is the newer one.
    sqlx::query(r#"UPDATE user_ratings SET rating = 2, "ratedAt" = '2024-03-09 09:00+00'"#)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE requests SET status = 'declined'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, again) = import(&app, &token, "?requestMissing=true", export).await;
    assert_eq!(status, 201, "{again}");
    assert_eq!(
        (&again["plays"], &again["ratings"], &again["requested"]),
        (&json!(0), &json!(0), &json!(0)),
        "a second import changes nothing, a declined film is not asked again"
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM playback_history")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 3);

    for bad in [
        b"not a zip".to_vec(),
        zip(&[("notes.txt", "x")]),
        zip(&[("watched.csv", "Title,Year\nBeta,2002\n")]),
    ] {
        let (status, r) = import(&app, &token, "", bad).await;
        assert_eq!(
            (status, &r["message"]),
            (400, &json!("errors.letterboxd_invalid"))
        );
    }
    let (status, _) = import(&app, "nope", "", vec![]).await;
    assert_eq!(status, 401);
}

#[sqlx::test(migrations = false)]
async fn an_oversized_file_is_refused(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(SEED).execute(&pool).await.unwrap();
    let st = AppState::new(
        pool,
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    let token = session::token(&st, 1, "a").await;
    let app = app::router(st, None, "/nonexistent".into(), None);
    let watched = format!("Date,Name,Year\n{}", "\n".repeat(4 << 20));
    let (status, r) = import(&app, &token, "", zip(&[("watched.csv", &watched)])).await;
    assert_eq!(
        (status, &r["message"]),
        (400, &json!("errors.letterboxd_invalid"))
    );
}
