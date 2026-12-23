//! `watched.*` host calls (`plugins.md` rules 81-83, `playback-state.md`): consent, paging and the set resolution.
use super::harness::*;
use serde_json::{Value, json};
use sqlx::PgPool;

const PLUGIN: &str = "fliks.fixture";
const BOTH: [&str; 3] = ["config:rw", "watched:read", "watched:write"];

/// One call of the fixture's `/test/watched/<op>`, answered as JSON.
async fn call(h: &H, op: &str, q: &[(&str, &str)]) -> Value {
    test_call(h, &format!("watched/{op}"), q).await
}

/// One call of the fixture's `/test/<path>`, answered as JSON.
pub(super) async fn test_call(h: &H, path: &str, q: &[(&str, &str)]) -> Value {
    let rt = h.st.plugins.rt(PLUGIN).unwrap();
    let r = rt
        .http(
            fliks_server::plugins::HttpRequest {
                method: "GET".into(),
                path: format!("/test/{path}"),
                query: q.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
                body: vec![],
                principal: fliks_server::plugins::Principal::Delegated(1),
            },
            false,
        )
        .await
        .unwrap();
    serde_json::from_slice(&r.body).unwrap()
}

pub(super) async fn setup(tag: &str, scopes: &[&str]) -> Option<(Scratch, H)> {
    let (mut m, w) = fixture()?;
    let s = Scratch::create(tag).await?;
    let h = harness(&s, tag, |_| {}).await;
    allow_unsigned(&h).await;
    m["scopes"] = json!(scopes);
    assert_eq!(
        h.install(&pack(&m, "0.1.0", &w, None)).await["status"],
        "active"
    );
    Some((s, h))
}

pub(super) async fn done(s: Scratch, h: H) {
    h.finish().await;
    s.finish().await;
}

/// Users 101 (linked, library 1), 102 (not linked), 103 (linked, disabled), 104 (linked, age limit 12).
/// Media: 10 and 12 movies sharing imdb tt0133093 (library 1, 10 also holds tmdb 603), 13 the same title in library 2 (not granted), 14 the same
/// title rated 18, 15 a movie without external ids, 11 a series (tvdb 81189, tmdb 1396) whose S1E1 is item 21
/// (episode tmdb 5001) and S1E2 item 22 (episode tmdb 5002).
const SEED: &str = r#"
INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["movie","series"]'), (2, 'L2', '["movie","series"]');
INSERT INTO library_folders ("libraryId", path) VALUES (1, '/nonexistent/1'), (2, '/nonexistent/2');
INSERT INTO users (id, username, enabled, "maxAge", "unratedVisible") VALUES
  (101, 'u1', true, NULL, NULL), (102, 'u2', true, NULL, NULL), (103, 'u3', false, NULL, NULL), (104, 'u4', true, 12, true);
INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 101), (1, 102), (1, 103), (1, 104);
INSERT INTO media (id, title, type, "libraryId", "ageRating") VALUES
  (10, 'Alpha', 'movie', 1, NULL), (12, 'Alpha copy', 'movie', 1, NULL), (13, 'Alpha hidden', 'movie', 2, NULL),
  (14, 'Alpha adult', 'movie', 1, 18), (15, 'No ids', 'movie', 1, NULL), (11, 'Show', 'series', 1, NULL);
INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES
  (10, 'movie', 'tmdb', '603'), (10, 'movie', 'imdb', 'tt0133093'), (12, 'movie', 'imdb', 'tt0133093'),
  (13, 'movie', 'imdb', 'tt0133093'), (14, 'movie', 'imdb', 'tt0133093'),
  (11, 'series', 'tvdb', '81189'), (11, 'series', 'tmdb', '1396');
INSERT INTO editions (id, "mediaId", family) VALUES (1, 10, 'video'), (2, 12, 'video'), (3, 13, 'video'),
  (4, 14, 'video'), (5, 15, 'video'), (6, 11, 'video');
INSERT INTO item_groups (id, "mediaId", number) VALUES (1, 11, 1);
INSERT INTO items (id, "mediaId", "editionId", "groupId", number) VALUES
  (1, 10, 1, NULL, NULL), (2, 12, 2, NULL, NULL), (3, 13, 3, NULL, NULL), (4, 14, 4, NULL, NULL),
  (5, 15, 5, NULL, NULL), (21, 11, 6, 1, 1), (22, 11, 6, 1, 2);
INSERT INTO item_external_ids ("itemId", provider, value) VALUES (21, 'tmdb', '5001'), (22, 'tmdb', '5002');
INSERT INTO plugin_user_links ("pluginId", "userId") VALUES ('fliks.fixture', 101), ('fliks.fixture', 103), ('fliks.fixture', 104)
"#;

pub(super) async fn seed(pool: &PgPool) {
    sqlx::raw_sql(SEED).execute(pool).await.unwrap();
}

/// A core history row of `user`; `age` is how long ago it was inserted.
async fn history(
    pool: &PgPool,
    user: i32,
    item: i32,
    at: &str,
    source: Option<&str>,
    age: &str,
) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO playback_history ("userId", "itemId", "playedAt", source, "createdAt")
           VALUES ($1, $2, $3::timestamptz, $4, now() - $5::interval) RETURNING id"#,
    )
    .bind(user)
    .bind(item)
    .bind(at)
    .bind(source)
    .bind(age)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn ms(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at)
        .unwrap()
        .timestamp_millis()
        .to_string()
}

async fn completed(pool: &PgPool, user: i32, item: i32) -> Option<(bool, f64, i64)> {
    sqlx::query_as(
        r#"SELECT completed, "positionSeconds", (extract(epoch FROM "lastPlayedAt") * 1000)::bigint
           FROM playback_states WHERE "userId" = $1 AND "itemId" = $2"#,
    )
    .bind(user)
    .bind(item)
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn plugin_rows(pool: &PgPool, user: i32, item: i32) -> i64 {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM playback_history
           WHERE "userId" = $1 AND "itemId" = $2 AND source = 'plugin:fliks.fixture'"#,
    )
    .bind(user)
    .bind(item)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn consent_is_checked_on_every_call_and_linked_users_lists_enabled_links() {
    let Some((s, h)) = setup("watched_consent", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    let r = call(&h, "linked-users", &[]).await;
    assert_eq!(r["ok"], json!([101, 104]), "enabled linked users only: {r}");
    for op in ["list", "set"] {
        let r = call(
            &h,
            op,
            &[("user", "102"), ("imdb", "tt0133093"), ("at", "1")],
        )
        .await;
        assert_eq!(r["error"], "ERR_DENIED", "{op}: {r}");
        assert!(
            r["message"].as_str().unwrap().contains("has not linked"),
            "{r}"
        );
        let r = call(
            &h,
            op,
            &[("user", "103"), ("imdb", "tt0133093"), ("at", "1")],
        )
        .await;
        assert_eq!(r["error"], "ERR_DENIED", "disabled user {op}: {r}");
    }
    assert_eq!(plugin_rows(&s.pool, 102, 1).await, 0);
    sqlx::query(r#"DELETE FROM plugin_user_links WHERE "userId" = 101"#)
        .execute(&s.pool)
        .await
        .unwrap();
    let r = call(&h, "list", &[("user", "101"), ("limit", "10")]).await;
    assert_eq!(r["error"], "ERR_DENIED", "withdrawn consent: {r}");
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scopes_gate_each_call_and_linked_users_takes_either() {
    let cases: [(&str, &[&str], [&str; 3]); 3] = [
        ("watched_s0", &["config:rw"], ["denied", "denied", "denied"]),
        (
            "watched_s1",
            &["config:rw", "watched:read"],
            ["ok", "ok", "denied"],
        ),
        (
            "watched_s2",
            &["config:rw", "watched:write"],
            ["ok", "denied", "ok"],
        ),
    ];
    for (tag, scopes, want) in cases {
        let Some((s, h)) = setup(tag, scopes).await else {
            return;
        };
        seed(&s.pool).await;
        let got = [
            call(&h, "linked-users", &[]).await,
            call(&h, "list", &[("user", "101"), ("limit", "5")]).await,
            call(
                &h,
                "set",
                &[("user", "101"), ("imdb", "tt0133093"), ("at", "1")],
            )
            .await,
        ];
        for ((r, w), name) in got.iter().zip(want).zip(["linked-users", "list", "set"]) {
            if w == "ok" {
                assert!(r.get("ok").is_some(), "{tag} {name}: {r}");
            } else {
                assert_eq!(r["error"], "ERR_DENIED", "{tag} {name}: {r}");
            }
        }
        done(s, h).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_pages_by_id_with_ties_and_stops_before_the_unsettled_tail() {
    let Some((s, h)) = setup("watched_list", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    let t = "2026-01-01T10:00:00Z";
    let h1 = history(&s.pool, 101, 1, t, None, "1 hour").await;
    history(
        &s.pool,
        101,
        1,
        "2026-01-01T10:30:00Z",
        Some("plugin:other"),
        "1 hour",
    )
    .await;
    let h3 = history(&s.pool, 101, 21, t, None, "1 hour").await;
    history(&s.pool, 101, 5, t, None, "1 hour").await;
    let h5 = history(&s.pool, 101, 22, t, None, "1 hour").await;
    history(&s.pool, 102, 1, t, None, "1 hour").await;
    let mut cursor = 0;
    let mut seen = vec![];
    for _ in 0..6 {
        let r = call(
            &h,
            "list",
            &[
                ("user", "101"),
                ("limit", "1"),
                ("after", &cursor.to_string()),
            ],
        )
        .await;
        let page = &r["ok"];
        let plays = page["plays"].as_array().unwrap();
        if plays.is_empty() {
            assert_eq!(page["next"], cursor, "an empty page keeps the cursor: {r}");
            break;
        }
        assert_eq!(plays.len(), 1, "{r}");
        seen.push(plays[0].clone());
        cursor = page["next"].as_i64().unwrap();
    }
    assert_eq!(
        cursor,
        i64::from(h5),
        "plugin rows, rows without ids and other users never appear"
    );
    assert!(h1 < h3 && h3 < h5);
    assert_eq!(seen.len(), 3, "{seen:?}");
    let at = ms("2026-01-01T10:00:00Z").parse::<i64>().unwrap();
    assert_eq!(
        seen[0],
        json!({"ids": [["imdb", "tt0133093"], ["tmdb", "603"]], "episodeIds": [], "season": null, "episode": null, "playedAtMs": at})
    );
    assert_eq!(
        seen[1],
        json!({"ids": [["tmdb", "1396"], ["tvdb", "81189"]], "episodeIds": [["tmdb", "5001"]], "season": 1, "episode": 1, "playedAtMs": at})
    );
    assert_eq!(seen[2]["episodeIds"], json!([["tmdb", "5002"]]));
    let r = call(&h, "list", &[("user", "101"), ("limit", "500")]).await;
    assert_eq!(r["ok"]["plays"].as_array().unwrap().len(), 3, "{r}");

    // A row inserted a moment ago holds back every later row, even one that committed longer ago.
    let recent = history(&s.pool, 101, 2, t, None, "1 second").await;
    let later = history(&s.pool, 101, 21, "2026-01-02T10:00:00Z", None, "1 hour").await;
    let r = call(
        &h,
        "list",
        &[("user", "101"), ("after", &h5.to_string()), ("limit", "10")],
    )
    .await;
    assert_eq!(r["ok"]["plays"], json!([]), "tail is unsettled: {r}");
    assert_eq!(r["ok"]["next"], h5);
    sqlx::query(
        r#"UPDATE playback_history SET "createdAt" = now() - interval '1 minute' WHERE id = $1"#,
    )
    .bind(recent)
    .execute(&s.pool)
    .await
    .unwrap();
    let r = call(
        &h,
        "list",
        &[("user", "101"), ("after", &h5.to_string()), ("limit", "10")],
    )
    .await;
    assert_eq!(
        r["ok"]["plays"].as_array().unwrap().len(),
        2,
        "settled: {r}"
    );
    assert_eq!(r["ok"]["next"], later);
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_marks_every_visible_copy_once_and_never_a_hidden_one() {
    let Some((s, h)) = setup("watched_set", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    let pl: i32 = sqlx::query_scalar(
        r#"INSERT INTO playlists (name, "ownerId", "autoRemoveWatched") VALUES ('auto', 101, true) RETURNING id"#,
    )
    .fetch_one(&s.pool)
    .await
    .unwrap();
    let keep: i32 = sqlx::query_scalar(
        r#"INSERT INTO playlists (name, "ownerId", "autoRemoveWatched") VALUES ('manual', 101, false) RETURNING id"#,
    )
    .fetch_one(&s.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO playlist_items ("playlistId", "itemId", position) VALUES ($1, 1, 0), ($1, 5, 1), ($2, 1, 0)"#)
        .bind(pl)
        .bind(keep)
        .execute(&s.pool)
        .await
        .unwrap();
    let at = ms("2026-02-01T20:00:00Z");
    let a = [("user", "101"), ("imdb", "tt0133093"), ("at", at.as_str())];
    let r = call(&h, "set", &a).await;
    assert_eq!(r["ok"], true, "{r}");
    let want = at.parse::<i64>().unwrap();
    for item in [1, 2, 4] {
        assert_eq!(
            completed(&s.pool, 101, item).await,
            Some((true, 0.0, want)),
            "item {item}"
        );
        assert_eq!(plugin_rows(&s.pool, 101, item).await, 1, "item {item}");
    }
    assert_eq!(
        completed(&s.pool, 101, 3).await,
        None,
        "the copy in a library the user cannot open"
    );
    assert_eq!(plugin_rows(&s.pool, 101, 3).await, 0);
    let left: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "itemId" FROM playlist_items WHERE "playlistId" = $1 ORDER BY 1"#,
    )
    .bind(pl)
    .fetch_all(&s.pool)
    .await
    .unwrap();
    assert_eq!(left, [5], "auto playlist loses the watched item only");
    let left: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM playlist_items WHERE "playlistId" = $1"#)
            .bind(keep)
            .fetch_one(&s.pool)
            .await
            .unwrap();
    assert_eq!(left, 1, "a playlist without auto-remove keeps it");

    // No-op: an earlier play, and any play within 12 hours of the one logged.
    let half_day = 43_200_000;
    for near in [
        want,
        want - 2 * half_day,
        want - 1000,
        want + 1000,
        want + half_day - 1,
    ]
    .map(|t| t.to_string())
    {
        let r = call(
            &h,
            "set",
            &[("user", "101"), ("imdb", "tt0133093"), ("at", &near)],
        )
        .await;
        assert_eq!(r["ok"], false, "{near}: {r}");
    }
    assert_eq!(plugin_rows(&s.pool, 101, 1).await, 1, "no row for a no-op");
    let r = call(
        &h,
        "set",
        &[
            ("user", "101"),
            ("imdb", "tt0133093"),
            ("at", &(want + half_day).to_string()),
        ],
    )
    .await;
    assert_eq!(r["ok"], true, "a later play is news: {r}");
    assert_eq!(
        completed(&s.pool, 101, 1).await,
        Some((true, 0.0, want + half_day))
    );
    assert_eq!(plugin_rows(&s.pool, 101, 1).await, 2);
    let r = call(&h, "set", &[("user", "101"), ("tmdb", "9999"), ("at", &at)]).await;
    assert_eq!(r["ok"], false, "unknown title: {r}");
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_play_only_adds_history() {
    let Some((s, h)) = setup("watched_older", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    sqlx::query(
        r#"INSERT INTO playback_states ("userId", "itemId", "positionSeconds", completed, "lastPlayedAt")
           VALUES (101, 1, 120, false, '2026-03-01T00:00:00Z')"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let last = ms("2026-03-01T00:00:00Z").parse::<i64>().unwrap();
    let r = call(
        &h,
        "set",
        &[
            ("user", "101"),
            ("imdb", "tt0133093"),
            ("at", &ms("2026-02-01T00:00:00Z")),
        ],
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        completed(&s.pool, 101, 1).await,
        Some((false, 120.0, last)),
        "state and resume point stay"
    );
    assert_eq!(plugin_rows(&s.pool, 101, 1).await, 1);
    assert_eq!(
        completed(&s.pool, 101, 2).await.map(|c| c.0),
        Some(true),
        "the other copy had no state"
    );
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_never_marks_a_title_over_the_age_limit() {
    let Some((s, h)) = setup("watched_age", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    let at = ms("2026-02-01T20:00:00Z");
    let r = call(
        &h,
        "set",
        &[("user", "104"), ("imdb", "tt0133093"), ("at", &at)],
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(completed(&s.pool, 104, 1).await.map(|c| c.0), Some(true));
    assert_eq!(completed(&s.pool, 104, 2).await.map(|c| c.0), Some(true));
    assert_eq!(
        completed(&s.pool, 104, 4).await,
        None,
        "rated 18 against a limit of 12"
    );
    assert_eq!(completed(&s.pool, 104, 3).await, None);
    let r = call(
        &h,
        "set",
        &[("user", "104"), ("imdb", "tt0133093"), ("at", &at)],
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_resolves_an_episode_by_its_ids_first_then_by_series_ids_and_numbers() {
    let Some((s, h)) = setup("watched_resolve", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    let at = ms("2026-02-01T20:00:00Z");
    let set = async |q: &[(&str, &str)]| {
        let mut p = vec![("user", "101"), ("at", at.as_str())];
        p.extend_from_slice(q);
        call(&h, "set", &p).await
    };
    // Episode ids win over series ids and numbers, which may be absent or disagree.
    let r = set(&[
        ("etmdb", "5001"),
        ("tvdb", "81189"),
        ("season", "1"),
        ("episode", "2"),
    ])
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(completed(&s.pool, 101, 21).await.map(|c| c.0), Some(true));
    assert_eq!(completed(&s.pool, 101, 22).await, None);
    let r = set(&[("etmdb", "5002")]).await;
    assert_eq!(r["ok"], true, "episode ids alone: {r}");
    assert_eq!(completed(&s.pool, 101, 22).await.map(|c| c.0), Some(true));
    // Series ids and numbers when no episode id names an item.
    sqlx::query("DELETE FROM playback_states WHERE \"userId\" = 101")
        .execute(&s.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM playback_history WHERE \"userId\" = 101")
        .execute(&s.pool)
        .await
        .unwrap();
    let r = set(&[
        ("etmdb", "404"),
        ("tvdb", "81189"),
        ("season", "1"),
        ("episode", "2"),
    ])
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(completed(&s.pool, 101, 22).await.map(|c| c.0), Some(true));
    assert_eq!(completed(&s.pool, 101, 21).await, None);
    let r = set(&[("tmdb", "1396"), ("season", "1"), ("episode", "7")]).await;
    assert_eq!(r["ok"], false, "no such episode: {r}");
    let r = set(&[("tvdb", "81189"), ("season", "1")]).await;
    assert_eq!(r["error"], "ERR_VALIDATION", "one number alone: {r}");
    let r = set(&[("tvdb", "81189")]).await;
    assert_eq!(
        r["ok"], false,
        "a series id without numbers names no movie: {r}"
    );
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn uninstalling_the_plugin_deletes_its_consent_rows() {
    let Some((s, h)) = setup("watched_uninstall", &BOTH).await else {
        return;
    };
    seed(&s.pool).await;
    sqlx::query(
        r#"INSERT INTO plugin_user_links ("pluginId", "userId") VALUES ('other.plugin', 101)"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let (st, _) = h
        .call("DELETE", "/api/plugins/fliks.fixture", Some(&h.admin), None)
        .await;
    assert_eq!(st, 204);
    let rows: Vec<String> =
        sqlx::query_scalar(r#"SELECT "pluginId" FROM plugin_user_links ORDER BY 1"#)
            .fetch_all(&s.pool)
            .await
            .unwrap();
    assert_eq!(rows, ["other.plugin"]);
    done(s, h).await;
}
