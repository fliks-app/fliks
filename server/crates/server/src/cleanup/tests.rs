use super::{
    db::{self, Scope},
    dto, job, routes, rules,
};
use crate::{config::Config, http::kinds::Kinds, libraries::Visibility, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{fs, path::PathBuf};

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn exec(pool: &PgPool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .unwrap();
}

async fn scalar(pool: &PgPool, sql: &str) -> i32 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The item a play of `media` lands on: its movie item, or the first episode of a series.
async fn item_for(pool: &PgPool, media: i32) -> i32 {
    let found: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT id FROM items WHERE "mediaId" = {media} ORDER BY id LIMIT 1"#
    )))
    .fetch_optional(pool)
    .await
    .unwrap();
    if let Some(id) = found {
        return id;
    }
    scalar(
        pool,
        &format!(
            r#"WITH e AS (INSERT INTO editions ("mediaId", family) VALUES ({media}, 'video') RETURNING id),
                    g AS (INSERT INTO item_groups ("mediaId", "number")
                          SELECT {media}, 1 FROM media WHERE id = {media} AND type = 'series' RETURNING id)
               INSERT INTO items ("mediaId", "editionId", "groupId", "number")
               SELECT {media}, e.id, (SELECT id FROM g), (SELECT 1 FROM g) FROM e RETURNING id"#
        ),
    )
    .await
}

async fn ids(pool: &PgPool, c: Value) -> Vec<i32> {
    let mut v = vec![];
    for level in ["movie", "series"] {
        let m = rules::matched(pool, &c, &[level.to_owned()], "delete")
            .await
            .unwrap();
        v.extend(m.iter().map(|m| m.id));
    }
    v.sort();
    v
}

struct Seed {
    m1: i32,
    m2: i32,
    m3: i32,
    lib2: i32,
    user: i32,
}

/// m1: old movie, rated 3, 2 GB, never played, requested (not liked); m2: fresh ended series, rated 9,
/// played and liked; m3: old movie with an unknown rating and no genres.
async fn seed(pool: &PgPool) -> Seed {
    crate::db::migrate(pool).await.unwrap();
    let dir = tmp();
    let lib1 = scalar(
        pool,
        &format!(
            r#"WITH l AS (INSERT INTO libraries (name) VALUES ('one') RETURNING id), f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, '{}' FROM l) SELECT id FROM l"#,
            dir.display()
        ),
    )
    .await;
    let lib2 = scalar(
        pool,
        r#"INSERT INTO libraries (name) VALUES ('two') RETURNING id"#,
    )
    .await;
    let user = scalar(
        pool,
        r#"INSERT INTO users (username) VALUES ('u') RETURNING id"#,
    )
    .await;
    let m1 = scalar(
        pool,
        &format!(
            r#"INSERT INTO media (title, type, "libraryId", "createdAt", rating, genres)
            VALUES ('a', 'movie', {lib1}, now() - interval '100 days', 3, '["Drama"]') RETURNING id"#
        ),
    )
    .await;
    exec(
        pool,
        &format!(
            r#"INSERT INTO media_release_dates ("mediaId", kind, date) VALUES ({m1}, 'release', '2000-01-01')"#
        ),
    )
    .await;
    let m2 = scalar(
        pool,
        &format!(
            r#"INSERT INTO media (title, type, "libraryId", rating, genres, status)
            VALUES ('b', 'series', {lib2}, 9, '["Comedy"]', 'ended') RETURNING id"#
        ),
    )
    .await;
    let m3 = scalar(
        pool,
        &format!(
            r#"INSERT INTO media (title, type, "libraryId", "createdAt", rating)
            VALUES ('c', 'movie', {lib1}, now() - interval '100 days', 0) RETURNING id"#
        ),
    )
    .await;
    exec(
        pool,
        &format!(
            r#"INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId") VALUES ({m1}, 'a.mkv', 2147483648, 'x', (SELECT min(id) FROM library_folders))"#
        ),
    )
    .await;
    let m2_item = item_for(pool, m2).await;
    exec(
        pool,
        &format!(
            r#"INSERT INTO playback_states ("userId", "itemId", completed, "lastPlayedAt")
            VALUES ({user}, {m2_item}, true, now() - interval '1 day')"#
        ),
    )
    .await;
    exec(
        pool,
        &format!(r#"INSERT INTO likes ("userId", "mediaId") VALUES ({user}, {m2})"#),
    )
    .await;
    exec(
        pool,
        &format!(
            r#"INSERT INTO requests ("mediaType", provider, "externalId", title, "userId", "mediaId")
            VALUES ('movie', 'tmdb', '1', 'a', {user}, {m1}), ('series', 'tmdb', '2', 'b', {user}, {m2})"#
        ),
    )
    .await;
    Seed {
        m1,
        m2,
        m3,
        lib2,
        user,
    }
}

fn tmp() -> PathBuf {
    let d = PathBuf::from("/tmp/fliks-parity/cleanup").join(crate::config::random_hex(6));
    fs::create_dir_all(&d).unwrap();
    d
}

#[sqlx::test]
async fn each_criterion_filters(pool: PgPool) {
    let s = seed(&pool).await;
    let (a, b, c) = (s.m1, s.m2, s.m3);
    let cases = [
        (json!({}), vec![a, b, c]),
        (json!({"libraryIds": [s.lib2]}), vec![b]),
        (json!({"addedOlderThanDays": 30}), vec![a, c]),
        (json!({"releasedOlderThanDays": 365}), vec![a]),
        (json!({"lastPlayedOlderThanDays": 30}), vec![a, c]),
        (json!({"neverPlayed": true}), vec![a, c]),
        (json!({"watchedByRequester": true}), vec![]),
        (json!({"ratingBelow": 5}), vec![a]),
        (json!({"ratingBelow": 5, "minVotes": 100}), vec![]),
        (json!({"sizeAboveGb": 1}), vec![a]),
        (json!({"genres": ["Drama", "Other"]}), vec![a]),
        (json!({"excludeGenres": ["Drama"]}), vec![b, c]),
        (json!({"seriesEnded": true}), vec![b]),
        (json!({"notLiked": true}), vec![a, c]),
        (json!({"likedByFewerThan": 1}), vec![a, c]),
        (json!({"likedByFewerThan": 2}), vec![a, b, c]),
        (json!({"notLikedByRequester": true}), vec![a, c]),
        (json!({"diskFreeBelowPercent": 101}), vec![a, c]),
    ];
    for (criteria, want) in cases {
        assert_eq!(ids(&pool, criteria.clone()).await, want, "{criteria}");
    }
    exec(
        &pool,
        &format!(r#"INSERT INTO movie_details ("mediaId", "voteCount") VALUES ({a}, 500)"#),
    )
    .await;
    assert_eq!(
        ids(&pool, json!({"ratingBelow": 5, "minVotes": 100})).await,
        vec![a]
    );
    exec(
        &pool,
        &format!(r#"INSERT INTO series_details ("mediaId", "voteCount") VALUES ({b}, 50)"#),
    )
    .await;
    exec(
        &pool,
        &format!("UPDATE media SET rating = 1 WHERE id = {b}"),
    )
    .await;
    assert_eq!(
        ids(&pool, json!({"ratingBelow": 5, "minVotes": 100})).await,
        vec![a],
        "a series' votes come from its own table"
    );
    assert_eq!(
        ids(&pool, json!({"ratingBelow": 5, "minVotes": 10})).await,
        vec![a, b]
    );
    exec(
        &pool,
        &format!(r#"UPDATE media SET rating = 9 WHERE id = {b}"#),
    )
    .await;
    exec(
        &pool,
        &format!(r#"INSERT INTO cleanup_exclusions ("mediaId") VALUES ({a})"#),
    )
    .await;
    assert_eq!(ids(&pool, json!({})).await, vec![b, c]);
    exec(
        &pool,
        &format!(
            r#"INSERT INTO requests ("mediaType", provider, "externalId", title, "userId", "mediaId") VALUES ('movie', 'tmdb', '3', 'c', {u}, {c})"#,
            u = s.user
        ),
    )
    .await;
    let c_item = item_for(&pool, c).await;
    exec(
        &pool,
        &format!(
            r#"INSERT INTO playback_states ("userId", "itemId", completed) VALUES ({}, {c_item}, true)"#,
            s.user
        ),
    )
    .await;
    assert_eq!(
        ids(&pool, json!({"watchedByRequester": true})).await,
        vec![c]
    );
    exec(
        &pool,
        &format!(r#"UPDATE requests SET status = 'declined' WHERE "mediaId" = {c}"#),
    )
    .await;
    assert!(
        ids(&pool, json!({"watchedByRequester": true}))
            .await
            .is_empty()
    );
}

#[test]
fn unknown_keys_and_wrong_types_are_rejected() {
    let ok = json!({"name": "r", "criteria": {"neverPlayed": true, "ratingBelow": 4.5}});
    assert!(dto::rule(ok).is_ok());
    assert!(dto::rule(json!({"name": "r", "criteria": {"addedOlderThanDays": 36_500}})).is_ok());
    let history =
        json!({"playCountBelow": 3, "playCountByUsersBelow": 2, "notPlayedInLastDays": 0});
    assert!(dto::rule(json!({"name": "r", "criteria": history})).is_ok());
    for criteria in [
        json!({"nope": 1}),
        json!({"neverPlayed": "yes"}),
        json!({"addedOlderThanDays": -1}),
        json!({"genres": [1]}),
        json!({"mediaType": "series"}),
        json!({"diskFreeBelowPercent": 0}),
        json!({"minVotes": 10}),
        json!({"playCountBelow": 0}),
        json!({"playCountByUsersBelow": 0}),
        json!({"notPlayedInLastDays": -1}),
        json!({"addedOlderThanDays": 36_501}),
        json!({"releasedOlderThanDays": 2_000_000_000}),
        json!({"lastPlayedOlderThanDays": 36_501}),
        json!({"notPlayedInLastDays": 36_501}),
    ] {
        let r = dto::rule(json!({"name": "r", "criteria": criteria}));
        assert!(r.is_err(), "{criteria}");
    }
    assert!(dto::rule(json!({"name": "r", "criteria": {}, "extra": 1})).is_err());
    assert!(dto::rule(json!({"name": "r", "criteria": {}, "action": "burn"})).is_err());
}

fn no_scope() -> routes::ScopeQuery {
    routes::ScopeQuery {
        season_id: None,
        episode_id: None,
    }
}

async fn state(pool: &PgPool) -> AppState {
    AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET)
}

async fn rule(pool: &PgPool, criteria: Value, action: &str, grace: Option<i32>) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO cleanup_rules (name, criteria, action, "graceDays") VALUES ('r', $1, $2, $3) RETURNING id"#,
    )
    .bind(criteria)
    .bind(action)
    .bind(grace)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn candidates(pool: &PgPool) -> Vec<i32> {
    sqlx::query_scalar(r#"SELECT "mediaId" FROM cleanup_candidates ORDER BY "mediaId""#)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn media_ids(pool: &PgPool) -> Vec<i32> {
    sqlx::query_scalar("SELECT id FROM media ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn due_now(pool: &PgPool) {
    exec(
        pool,
        r#"UPDATE cleanup_candidates SET "deleteAt" = now() - interval '1 hour'"#,
    )
    .await;
}

#[sqlx::test]
async fn nothing_is_deleted_before_the_grace_period_ends(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    rule(&pool, json!({"neverPlayed": true}), "delete", Some(7)).await;
    job::run(&st).await.unwrap();
    assert_eq!(candidates(&pool).await, vec![s.m1, s.m3]);
    let days: f64 = sqlx::query_scalar(
        r#"SELECT (EXTRACT(EPOCH FROM ("deleteAt" - now())) / 86400)::float8 FROM cleanup_candidates LIMIT 1"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((6.9..=7.0).contains(&days), "{days}");
    assert_eq!(media_ids(&pool).await.len(), 3);
    due_now(&pool).await;
    job::run(&st).await.unwrap();
    assert_eq!(media_ids(&pool).await, vec![s.m2]);
}

#[sqlx::test]
async fn an_excluded_media_is_never_flagged(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    exec(
        &pool,
        &format!(
            r#"INSERT INTO cleanup_exclusions ("mediaId") VALUES ({})"#,
            s.m1
        ),
    )
    .await;
    rule(&pool, json!({"neverPlayed": true}), "delete", Some(0)).await;
    job::run(&st).await.unwrap();
    assert_eq!(media_ids(&pool).await, vec![s.m1, s.m2]);
}

#[sqlx::test]
async fn max_per_run_caps_the_deletions(pool: PgPool) {
    seed(&pool).await;
    let st = state(&pool).await;
    exec(
        &pool,
        r#"INSERT INTO app_settings (key, value) VALUES ('cleanup_max_per_run', '1')"#,
    )
    .await;
    rule(&pool, json!({}), "delete", Some(0)).await;
    job::run(&st).await.unwrap();
    assert_eq!(media_ids(&pool).await.len(), 2);
    job::run(&st).await.unwrap();
    assert_eq!(media_ids(&pool).await.len(), 1);
}

#[sqlx::test]
async fn a_media_that_stops_matching_is_unflagged(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    let id = rule(&pool, json!({"neverPlayed": true}), "delete", Some(7)).await;
    job::run(&st).await.unwrap();
    assert_eq!(candidates(&pool).await, vec![s.m1, s.m3]);
    let m1_item = item_for(&pool, s.m1).await;
    exec(
        &pool,
        &format!(
            r#"INSERT INTO playback_states ("userId", "itemId") VALUES ({}, {m1_item})"#,
            s.user
        ),
    )
    .await;
    job::run(&st).await.unwrap();
    assert_eq!(candidates(&pool).await, vec![s.m3]);
    exec(
        &pool,
        &format!("UPDATE cleanup_rules SET enabled = false WHERE id = {id}"),
    )
    .await;
    job::run(&st).await.unwrap();
    assert!(candidates(&pool).await.is_empty());
}

#[sqlx::test]
async fn a_disabled_rule_hides_its_dates_before_the_next_run(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    let id = rule(&pool, json!({"neverPlayed": true}), "delete", Some(7)).await;
    job::run(&st).await.unwrap();
    let lib1: i32 = scalar(
        &pool,
        &format!(r#"SELECT "libraryId" FROM media WHERE id = {}"#, s.m1),
    )
    .await;
    assert!(db::delete_at(&pool, s.m1).await.unwrap().is_some());
    assert!(
        !db::leaving_soon(
            &pool,
            &Visibility::in_libs(vec![lib1]),
            &Kinds::all().names()
        )
        .await
        .unwrap()
        .is_empty()
    );
    exec(
        &pool,
        &format!("UPDATE cleanup_rules SET enabled = false WHERE id = {id}"),
    )
    .await;
    assert_eq!(db::delete_at(&pool, s.m1).await.unwrap(), None);
    assert!(
        db::leaving_soon(
            &pool,
            &Visibility::in_libs(vec![lib1]),
            &Kinds::all().names()
        )
        .await
        .unwrap()
        .is_empty()
    );
}

#[sqlx::test]
async fn the_none_action_flags_but_never_acts(pool: PgPool) {
    seed(&pool).await;
    let st = state(&pool).await;
    rule(&pool, json!({}), "none", Some(0)).await;
    job::run(&st).await.unwrap();
    assert_eq!(candidates(&pool).await.len(), 2);
    due_now(&pool).await;
    job::run(&st).await.unwrap();
    assert_eq!(media_ids(&pool).await.len(), 3);
}

#[sqlx::test]
async fn the_lowest_rule_id_wins_a_media(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    let first = rule(&pool, json!({}), "none", None).await;
    exec(
        &pool,
        &format!(r#"UPDATE cleanup_rules SET levels = '{{series}}' WHERE id = {first}"#),
    )
    .await;
    rule(&pool, json!({}), "none", None).await;
    job::run(&st).await.unwrap();
    let owner: i32 =
        sqlx::query_scalar(r#"SELECT "ruleId" FROM cleanup_candidates WHERE "mediaId" = $1"#)
            .bind(s.m2)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(owner, first);
    let dates: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM cleanup_candidates WHERE "deleteAt" IS NOT NULL"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dates, 0, "a null graceDays never schedules a deletion");
}

#[sqlx::test]
async fn unmonitor_removes_the_files_and_keeps_the_media(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    let lib: String = sqlx::query_scalar(
        r#"SELECT df.path FROM media m JOIN library_default_folders df ON df."libraryId" = m."libraryId" WHERE m.id = $1"#,
    )
    .bind(s.m1)
    .fetch_one(&pool)
    .await
    .unwrap();
    exec(
        &pool,
        &format!(
            r#"WITH m AS (UPDATE media SET "folderName" = 'A' WHERE id = {} RETURNING id)
               UPDATE media_files SET "relativePath" = 'A/a.mkv' WHERE "mediaId" IN (SELECT id FROM m)"#,
            s.m1
        ),
    )
    .await;
    fs::create_dir_all(format!("{lib}/A")).unwrap();
    fs::write(format!("{lib}/A/a.mkv"), b"x").unwrap();
    exec(
        &pool,
        &format!(
            r#"UPDATE requests SET status = 'available' WHERE "mediaId" = {}"#,
            s.m1
        ),
    )
    .await;
    rule(
        &pool,
        json!({"sizeAboveGb": 1}),
        "delete_files_unmonitor",
        Some(0),
    )
    .await;
    job::run(&st).await.unwrap();
    let req: (String, Option<i32>) =
        sqlx::query_as(r#"SELECT status::text, "mediaId" FROM requests WHERE title = 'a'"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(req, ("removed".into(), None));
    assert!(!PathBuf::from(format!("{lib}/A/a.mkv")).exists());
    assert_eq!(media_ids(&pool).await.len(), 3);
    let monitored: bool = sqlx::query_scalar("SELECT monitored FROM media WHERE id = $1")
        .bind(s.m1)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!monitored);
    assert!(candidates(&pool).await.is_empty());
}

struct Show {
    media: i32,
    dir: PathBuf,
    /// seasons 1, 2
    seasons: [i32; 2],
    /// S1E1, S1E2, S2E1, S2E2, aired in that order
    eps: [i32; 4],
}

/// A series with two seasons of two episodes, one 1 GB file each, written on disk.
async fn show(pool: &PgPool) -> Show {
    crate::db::migrate(pool).await.unwrap();
    let dir = tmp();
    let lib = scalar(
        pool,
        &format!(
            r#"WITH l AS (INSERT INTO libraries (name) VALUES ('tv') RETURNING id), f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, '{}' FROM l) SELECT id FROM l"#,
            dir.display()
        ),
    )
    .await;
    let media = scalar(
        pool,
        &format!(
            r#"INSERT INTO media (title, type, "libraryId", "folderName") VALUES ('Show', 'series', {lib}, 'Show') RETURNING id"#
        ),
    )
    .await;
    fs::create_dir_all(dir.join("Show")).unwrap();
    exec(
        pool,
        &format!(r#"INSERT INTO editions ("mediaId", family) VALUES ({media}, 'video')"#),
    )
    .await;
    let mut seasons = [0; 2];
    let mut eps = [0; 4];
    for (i, season) in seasons.iter_mut().enumerate() {
        *season = scalar(
            pool,
            &format!(
                r#"INSERT INTO item_groups ("number", "mediaId") VALUES ({}, {media}) RETURNING id"#,
                i + 1
            ),
        )
        .await;
        for n in 0..2 {
            let k = i * 2 + n;
            let ep = scalar(
                pool,
                &format!(
                    r#"INSERT INTO items ("number", "groupId", "airDate", "mediaId", "editionId")
                    VALUES ({}, {season}, '2020-01-0{}', {media}, (SELECT id FROM editions WHERE "mediaId" = {media}))
                    RETURNING id"#,
                    n + 1,
                    k + 1
                ),
            )
            .await;
            let name = format!("S0{}E0{}.mkv", i + 1, n + 1);
            fs::write(dir.join("Show").join(&name), b"x").unwrap();
            exec(
                pool,
                &format!(
                    r#"WITH f AS (INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId")
                      VALUES ({media}, 'Show/{name}', 1073741824, 'x', (SELECT min(id) FROM library_folders)) RETURNING id)
                    INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", "version") SELECT {ep}, id, {media}, 0 FROM f"#
                ),
            )
            .await;
            eps[k] = ep;
        }
    }
    Show {
        media,
        dir,
        seasons,
        eps,
    }
}

async fn matched_ids(pool: &PgPool, level: &str, c: Value) -> Vec<i32> {
    let mut v: Vec<i32> = rules::matched(pool, &c, &[level.to_owned()], "delete")
        .await
        .unwrap()
        .iter()
        .map(|m| m.episode_id.or(m.season_id).unwrap())
        .collect();
    v.sort();
    v
}

async fn played(pool: &PgPool, ep: i32, days_ago: i32) {
    let user = scalar(
        pool,
        &format!(r#"INSERT INTO users (username) VALUES ('p{ep}') RETURNING id"#),
    )
    .await;
    exec(
        pool,
        &format!(
            r#"INSERT INTO playback_states ("userId", "itemId", completed, "lastPlayedAt")
            VALUES ({user}, {ep}, true, now() - interval '{days_ago} days')"#
        ),
    )
    .await;
}

async fn files_left(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar(r#"SELECT "relativePath" FROM media_files ORDER BY id"#)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn season_level_reads_the_episodes_of_the_season(pool: PgPool) {
    let s = show(&pool).await;
    played(&pool, s.eps[0], 100).await;
    played(&pool, s.eps[2], 1).await;
    let [s1, s2] = s.seasons;
    let cases = [
        (json!({}), vec![s1, s2]),
        (json!({"neverPlayed": true}), vec![]),
        (json!({"lastPlayedOlderThanDays": 30}), vec![s1]),
        (json!({"watchedByRequester": true}), vec![]),
        (json!({"sizeAboveGb": 1.5}), vec![s1, s2]),
        (json!({"sizeAboveGb": 2.5}), vec![]),
        (json!({"addedOlderThanDays": 1}), vec![]),
        (json!({"releasedOlderThanDays": 1}), vec![s1, s2]),
        (json!({"ratingBelow": 5}), vec![]),
    ];
    for (criteria, want) in cases {
        assert_eq!(
            matched_ids(&pool, "season", criteria.clone()).await,
            want,
            "{criteria}"
        );
    }
}

#[sqlx::test]
async fn episode_level_matches_one_episode(pool: PgPool) {
    let s = show(&pool).await;
    played(&pool, s.eps[0], 100).await;
    played(&pool, s.eps[1], 1).await;
    let [a, b, c, d] = s.eps;
    assert_eq!(
        matched_ids(&pool, "episode", json!({})).await,
        vec![a, b, c, d]
    );
    assert_eq!(
        matched_ids(&pool, "episode", json!({"neverPlayed": true})).await,
        vec![c, d]
    );
    assert_eq!(
        matched_ids(&pool, "episode", json!({"lastPlayedOlderThanDays": 30})).await,
        vec![a, c, d]
    );
    assert_eq!(
        matched_ids(&pool, "episode", json!({"sizeAboveGb": 0.5})).await,
        vec![a, b, c, d]
    );
    exec(
        &pool,
        &format!(r#"DELETE FROM media_files WHERE id IN (SELECT "mediaFileId" FROM item_parts WHERE "itemId" = {a})"#),
    )
    .await;
    assert_eq!(
        matched_ids(&pool, "episode", json!({})).await,
        vec![b, c, d]
    );
}

#[sqlx::test]
async fn keep_latest_episodes_keeps_the_newest_on_disk(pool: PgPool) {
    let s = show(&pool).await;
    let [a, b, c, d] = s.eps;
    assert_eq!(
        matched_ids(&pool, "episode", json!({"keepLatestEpisodes": 1})).await,
        vec![a, b, c]
    );
    assert_eq!(
        matched_ids(&pool, "episode", json!({"keepLatestEpisodes": 3})).await,
        vec![a]
    );
    exec(
        &pool,
        &format!(r#"DELETE FROM media_files WHERE id IN (SELECT "mediaFileId" FROM item_parts WHERE "itemId" = {d})"#),
    )
    .await;
    assert_eq!(
        matched_ids(&pool, "episode", json!({"keepLatestEpisodes": 3})).await,
        Vec::<i32>::new()
    );
}

async fn scoped_rule(pool: &PgPool, level: &str, c: Value, action: &str, empty: bool) {
    sqlx::query(
        r#"INSERT INTO cleanup_rules (name, levels, criteria, action, "graceDays", "deleteSeriesWhenEmpty")
        VALUES ('r', ARRAY[$1], $2, $3, 0, $4)"#,
    )
    .bind(level)
    .bind(c)
    .bind(action)
    .bind(empty)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test]
async fn a_season_is_deleted_and_unmonitored_but_the_series_stays(pool: PgPool) {
    let s = show(&pool).await;
    let st = state(&pool).await;
    played(&pool, s.eps[0], 1).await;
    exec(
        &pool,
        &format!(
            r#"INSERT INTO requests (kind, "mediaType", provider, "externalId", title, status, "mediaId", seasons, "userId")
            VALUES ('add', 'series', 'tmdb', '1', 'Show', 'available', {0}, '[1,2]', (SELECT min(id) FROM users)),
                   ('add', 'series', 'tmdb', '1', 'Show', 'available', {0}, '[2]', (SELECT min(id) FROM users))"#,
            s.media
        ),
    )
    .await;
    scoped_rule(
        &pool,
        "season",
        json!({"neverPlayed": true}),
        "delete",
        false,
    )
    .await;
    job::run(&st).await.unwrap();
    let reqs: Vec<(String, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT status::text, seasons FROM requests WHERE title = 'Show' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        reqs,
        [
            ("available".into(), Some(json!([1]))),
            ("removed".into(), Some(json!([2])))
        ]
    );
    assert_eq!(
        files_left(&pool).await,
        ["Show/S01E01.mkv", "Show/S01E02.mkv"]
    );
    assert!(!s.dir.join("Show/S02E01.mkv").exists());
    assert!(s.dir.join("Show/S01E01.mkv").exists());
    let m: Vec<bool> = sqlx::query_scalar("SELECT monitored FROM items ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(m, [true, true, false, false]);
    let sm: Vec<bool> = sqlx::query_scalar("SELECT monitored FROM item_groups ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(sm, [true, false]);
    assert_eq!(media_ids(&pool).await, vec![s.media]);
    assert!(candidates(&pool).await.is_empty());
    job::run(&st).await.unwrap();
    assert_eq!(
        files_left(&pool).await.len(),
        2,
        "a cleaned season is not flagged again"
    );
}

#[sqlx::test]
async fn an_episode_is_deleted_alone(pool: PgPool) {
    let s = show(&pool).await;
    let st = state(&pool).await;
    scoped_rule(
        &pool,
        "episode",
        json!({"keepLatestEpisodes": 3}),
        "delete_files_unmonitor",
        false,
    )
    .await;
    job::run(&st).await.unwrap();
    assert_eq!(
        files_left(&pool).await,
        ["Show/S01E02.mkv", "Show/S02E01.mkv", "Show/S02E02.mkv"]
    );
    let m: Vec<bool> = sqlx::query_scalar("SELECT monitored FROM items ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(m, [false, true, true, true]);
    let season_monitored: bool =
        sqlx::query_scalar("SELECT monitored FROM item_groups WHERE id = $1")
            .bind(s.seasons[0])
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(season_monitored);
    assert_eq!(media_ids(&pool).await, vec![s.media]);
}

#[sqlx::test]
async fn delete_series_when_empty_removes_the_series_with_its_last_file(pool: PgPool) {
    let s = show(&pool).await;
    let st = state(&pool).await;
    scoped_rule(&pool, "episode", json!({}), "delete", true).await;
    job::run(&st).await.unwrap();
    assert!(files_left(&pool).await.is_empty());
    assert!(media_ids(&pool).await.is_empty());
    assert!(!s.dir.join("Show").exists());
}

#[sqlx::test]
async fn the_series_stays_without_the_option(pool: PgPool) {
    let s = show(&pool).await;
    let st = state(&pool).await;
    scoped_rule(&pool, "episode", json!({}), "delete", false).await;
    job::run(&st).await.unwrap();
    assert!(files_left(&pool).await.is_empty());
    assert_eq!(media_ids(&pool).await, vec![s.media]);
}

#[sqlx::test]
async fn an_excluded_episode_protects_itself_and_its_season(pool: PgPool) {
    let s = show(&pool).await;
    let st = state(&pool).await;
    let [a, b, c, d] = s.eps;
    let [s1, s2] = s.seasons;
    let user = scalar(
        &pool,
        r#"INSERT INTO users (username) VALUES ('admin') RETURNING id"#,
    )
    .await;
    let one = Scope {
        season: Some(s1),
        episode: Some(a),
    };
    db::exclude(&pool, s.media, one, user).await.unwrap();
    assert_eq!(
        matched_ids(&pool, "episode", json!({})).await,
        vec![b, c, d]
    );
    assert_eq!(matched_ids(&pool, "season", json!({})).await, vec![s2]);
    scoped_rule(&pool, "episode", json!({}), "none", false).await;
    job::run(&st).await.unwrap();
    assert_eq!(scoped_candidates(&pool).await.len(), 3);
    let scope = Scope {
        season: Some(s2),
        episode: None,
    };
    db::exclude(&pool, s.media, scope, user).await.unwrap();
    job::run(&st).await.unwrap();
    assert_eq!(scoped_candidates(&pool).await, vec![(Some(s1), Some(b))]);
    assert!(db::unexclude(&pool, s.media, scope).await.unwrap());
}

async fn scoped_candidates(pool: &PgPool) -> Vec<(Option<i32>, Option<i32>)> {
    sqlx::query_as(r#"SELECT "groupId", "itemId" FROM cleanup_candidates ORDER BY id"#)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn candidates_of_one_media_are_unique_per_scope(pool: PgPool) {
    let s = show(&pool).await;
    let r = scalar(
        &pool,
        r#"INSERT INTO cleanup_rules (name, criteria) VALUES ('r', '{}') RETURNING id"#,
    )
    .await;
    let insert = |season: String, ep: String| {
        format!(
            r#"INSERT INTO cleanup_candidates ("mediaId", "groupId", "itemId", "ruleId") VALUES ({}, {season}, {ep}, {r})"#,
            s.media
        )
    };
    exec(&pool, &insert("NULL".into(), "NULL".into())).await;
    assert!(
        sqlx::query(sqlx::AssertSqlSafe(insert("NULL".into(), "NULL".into())))
            .execute(&pool)
            .await
            .is_err()
    );
    exec(&pool, &insert(s.seasons[0].to_string(), "NULL".into())).await;
    exec(
        &pool,
        &insert(s.seasons[0].to_string(), s.eps[0].to_string()),
    )
    .await;
    assert_eq!(scoped_candidates(&pool).await.len(), 3);
}

#[test]
fn level_rules_are_validated() {
    let level = |level: &str, criteria: Value| {
        dto::rule(json!({"name": "r", "levels": [level], "criteria": criteria}))
    };
    assert!(
        level(
            "episode",
            json!({"keepLatestEpisodes": 3, "neverPlayed": true})
        )
        .is_ok()
    );
    assert!(level("season", json!({"lastPlayedOlderThanDays": 5})).is_ok());
    for (l, c) in [
        ("season", json!({"keepLatestEpisodes": 3})),
        ("movie", json!({"keepLatestEpisodes": 3})),
        ("movie", json!({"mediaType": "movie"})),
        ("season", json!({"mediaType": "series"})),
        ("episode", json!({"keepLatestEpisodes": 0})),
        ("shot", json!({})),
    ] {
        assert!(level(l, c.clone()).is_err(), "{l} {c}");
    }
    let rule = |v: Value| {
        let mut body = json!({"name": "r", "criteria": {}});
        body.as_object_mut()
            .unwrap()
            .extend(v.as_object().unwrap().clone());
        dto::rule(body)
    };
    assert!(rule(json!({"levels": ["season"], "deleteSeriesWhenEmpty": true})).is_ok());
    assert!(rule(json!({"levels": ["movie", "season"], "deleteSeriesWhenEmpty": true})).is_ok());
    assert!(rule(json!({"levels": ["movie"], "deleteSeriesWhenEmpty": true})).is_err());
    assert!(rule(json!({"deleteSeriesWhenEmpty": "yes"})).is_err());
    assert_eq!(rule(json!({})).unwrap().levels, ["movie"]);
    assert_eq!(
        rule(json!({"levels": ["episode", "movie"]}))
            .unwrap()
            .levels,
        ["movie", "episode"]
    );
}

#[test]
fn levels_are_validated_together() {
    let body = |levels: Value, criteria: Value| {
        dto::rule(json!({"name": "r", "levels": levels, "criteria": criteria}))
    };
    for ok in [
        json!(["movie"]),
        json!(["series"]),
        json!(["season"]),
        json!(["episode"]),
        json!(["movie", "series"]),
        json!(["movie", "season"]),
        json!(["movie", "episode"]),
    ] {
        assert!(body(ok.clone(), json!({})).is_ok(), "{ok}");
    }
    for bad in [
        json!([]),
        json!("movie"),
        json!(["shot"]),
        json!(["movie", "movie"]),
        json!(["series", "season"]),
        json!(["series", "episode"]),
        json!(["season", "episode"]),
    ] {
        assert!(body(bad.clone(), json!({})).is_err(), "{bad}");
    }
    let err = |l: Value, c: Value| body(l, c).unwrap_err().text();
    assert!(
        err(
            json!(["movie", "episode"]),
            json!({"keepLatestEpisodes": 2})
        )
        .contains("only available at episode level")
    );
    assert!(body(json!(["episode"]), json!({"keepLatestEpisodes": 2})).is_ok());
    assert!(
        err(json!(["movie", "season"]), json!({"playCountBelow": 2}))
            .contains("not available at season level")
    );
    assert!(body(json!(["movie", "series"]), json!({"playCountBelow": 2})).is_ok());
    let both = err(json!(["series", "season"]), json!({}));
    assert!(both.contains("at most one of series, season and episode"));
    assert!(
        dto::rule(json!({"name": "r", "level": "movie", "criteria": {}}))
            .unwrap_err()
            .text()
            .contains("property level should not exist")
    );
}

#[sqlx::test]
async fn movie_and_series_levels_select_their_media_type(pool: PgPool) {
    let s = seed(&pool).await;
    let at = |levels: &[&str]| {
        let levels: Vec<String> = levels.iter().map(|l| (*l).to_owned()).collect();
        let pool = pool.clone();
        async move {
            let m = rules::matched(&pool, &json!({}), &levels, "delete").await;
            let mut v: Vec<i32> = m.unwrap().iter().map(|m| m.id).collect();
            v.sort();
            v
        }
    };
    assert_eq!(at(&["series"]).await, vec![s.m2]);
    assert_eq!(at(&["movie"]).await, vec![s.m1, s.m3]);
    assert_eq!(at(&["movie", "series"]).await, vec![s.m1, s.m2, s.m3]);
}

#[sqlx::test]
async fn play_history_criteria(pool: PgPool) {
    let s = seed(&pool).await;
    let u2 = scalar(
        &pool,
        r#"INSERT INTO users (username) VALUES ('v') RETURNING id"#,
    )
    .await;
    for (u, m, ago) in [
        (s.user, s.m1, 40),
        (s.user, s.m1, 50),
        (u2, s.m1, 60),
        (s.user, s.m2, 1),
    ] {
        let item = item_for(&pool, m).await;
        exec(
            &pool,
            &format!(
                r#"INSERT INTO playback_history ("userId", "itemId", "playedAt") VALUES ({u}, {item}, now() - interval '{ago} days')"#
            ),
        )
        .await;
    }
    let (a, b, c) = (s.m1, s.m2, s.m3);
    let cases = [
        (json!({"playCountBelow": 1}), vec![c]),
        (json!({"playCountBelow": 2}), vec![b, c]),
        (json!({"playCountBelow": 4}), vec![a, b, c]),
        (json!({"playCountByUsersBelow": 2}), vec![b, c]),
        (json!({"playCountByUsersBelow": 3}), vec![a, b, c]),
        (json!({"notPlayedInLastDays": 30}), vec![a, c]),
        (json!({"notPlayedInLastDays": 0}), vec![a, b, c]),
        (json!({"notPlayedInLastDays": 45}), vec![c]),
    ];
    for (criteria, want) in cases {
        assert_eq!(ids(&pool, criteria.clone()).await, want, "{criteria}");
    }
}

async fn last_reminder(pool: &PgPool) -> Vec<Option<i32>> {
    sqlx::query_scalar(r#"SELECT "lastReminderDays" FROM cleanup_candidates ORDER BY "mediaId""#)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn deadline(pool: &PgPool, interval: &str) {
    exec(
        pool,
        &format!(r#"UPDATE cleanup_candidates SET "deleteAt" = now() + interval '{interval}'"#),
    )
    .await;
}

#[sqlx::test]
async fn reminders_follow_the_thresholds(pool: PgPool) {
    seed(&pool).await;
    let st = state(&pool).await;
    rule(&pool, json!({"neverPlayed": true}), "none", Some(30)).await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![None, None]);
    deadline(&pool, "10 days").await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![None, None]);
    deadline(&pool, "6 days 12 hours").await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![Some(7), Some(7)]);
    deadline(&pool, "3 days").await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![Some(7), Some(7)]);
    deadline(&pool, "23 hours").await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![Some(1), Some(1)]);
}

#[sqlx::test]
async fn a_late_flag_records_the_smallest_crossed_threshold(pool: PgPool) {
    seed(&pool).await;
    let st = state(&pool).await;
    let id = rule(&pool, json!({"neverPlayed": true}), "none", Some(3)).await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![Some(7), Some(7)]);
    exec(&pool, "DELETE FROM cleanup_candidates").await;
    exec(&pool, &format!(r#"UPDATE cleanup_rules SET "graceDays" = 1, "reminderDays" = '{{14,7,1}}' WHERE id = {id}"#)).await;
    job::run(&st).await.unwrap();
    assert_eq!(last_reminder(&pool).await, vec![Some(1), Some(1)]);
}

#[test]
fn reminder_days_are_validated_and_sorted() {
    let rule = |v: Value| dto::rule(json!({"name": "r", "criteria": {}, "reminderDays": v}));
    assert_eq!(
        rule(json!([1, 14, 7])).unwrap().reminder_days,
        vec![14, 7, 1]
    );
    assert_eq!(rule(Value::Null).unwrap().reminder_days, vec![7, 1]);
    assert!(rule(json!([])).unwrap().reminder_days.is_empty());
    for bad in [
        json!([0]),
        json!([-1]),
        json!([7, 7]),
        json!([1, 2, 3, 4, 5, 6]),
        json!(["a"]),
        json!(7),
    ] {
        assert!(rule(bad.clone()).is_err(), "{bad}");
    }
    assert_eq!(
        dto::rule(json!({"name": "r", "criteria": {}}))
            .unwrap()
            .reminder_days,
        vec![7, 1]
    );
}

#[sqlx::test]
async fn export_then_import_round_trips_library_names(pool: PgPool) {
    let s = seed(&pool).await;
    let one: i32 = scalar(&pool, "SELECT id FROM libraries WHERE name = 'one'").await;
    let criteria = json!({"libraryIds": [one], "excludeLibraryIds": [s.lib2], "neverPlayed": true});
    let id = rule(&pool, criteria.clone(), "none", Some(30)).await;
    let stored = db::rule_find(&pool, id).await.unwrap().unwrap();
    let libs = db::library_names(&pool).await.unwrap();
    let out = routes::export(&stored, &libs);
    assert_eq!(out["fliksCleanupRule"], 2);
    assert_eq!(out["criteria"]["libraryIds"], json!(["one"]));
    assert_eq!(out["criteria"]["excludeLibraryIds"], json!(["two"]));
    let r = dto::import(out, &libs).unwrap();
    assert!(!r.enabled);
    assert_eq!(r.criteria, criteria);
    assert_eq!((r.action.as_str(), r.grace_days), ("none", Some(30)));
}

#[sqlx::test]
async fn import_rejects_unknown_library_version_and_keys(pool: PgPool) {
    seed(&pool).await;
    let libs = db::library_names(&pool).await.unwrap();
    let base = |extra: Value| {
        let mut v = json!({"fliksCleanupRule": 1, "name": "r", "criteria": {}});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        v
    };
    let err = |v: Value| dto::import(v, &libs).unwrap_err().text();
    assert!(
        err(base(json!({"criteria": {"libraryIds": ["nope"]}}))).contains("unknown library nope")
    );
    assert!(err(base(json!({"fliksCleanupRule": 3}))).contains("fliksCleanupRule must be 1 or 2"));
    assert!(err(json!({"name": "r", "criteria": {}})).contains("fliksCleanupRule must be 1 or 2"));
    assert!(err(base(json!({"extra": 1}))).contains("property extra should not exist"));
    assert!(dto::import(base(json!({"enabled": true})), &libs).is_ok_and(|r| !r.enabled));
    let v1 = |extra: Value, c: Value| {
        let mut v = base(extra);
        v["fliksCleanupRule"] = json!(1);
        v["criteria"] = c;
        v
    };
    let legacy = json!({"mediaType": "series", "neverPlayed": true});
    let r = dto::import(v1(json!({}), legacy.clone()), &libs).unwrap();
    assert_eq!(r.levels, ["series"]);
    assert_eq!(r.criteria, json!({"neverPlayed": true}));
    let r = dto::import(v1(json!({"level": "season"}), json!({})), &libs).unwrap();
    assert_eq!(r.levels, ["season"]);
    assert_eq!(
        dto::import(v1(json!({}), json!({})), &libs).unwrap().levels,
        ["movie"]
    );
    assert!(dto::import(v1(json!({"level": "series"}), legacy.clone()), &libs).is_ok());
    assert!(err(v1(json!({"level": "movie"}), legacy)).contains("contradicts level movie"));
    assert!(err(v1(json!({"levels": ["movie"]}), json!({}))).contains("levels should not exist"));
    let v2 = base(json!({"fliksCleanupRule": 2, "levels": ["movie", "season"]}));
    assert_eq!(dto::import(v2, &libs).unwrap().levels, ["movie", "season"]);
    assert!(
        err(base(json!({"fliksCleanupRule": 2, "level": "movie"})))
            .contains("property level should not exist")
    );
}

#[sqlx::test]
async fn exclude_library_ids_is_the_opposite_of_library_ids(pool: PgPool) {
    let s = seed(&pool).await;
    assert_eq!(
        ids(&pool, json!({"excludeLibraryIds": [s.lib2]})).await,
        vec![s.m1, s.m3]
    );
    assert_eq!(
        ids(&pool, json!({"excludeLibraryIds": []})).await,
        vec![s.m1, s.m2, s.m3]
    );
}

#[test]
fn bulk_body_is_validated() {
    assert!(
        dto::bulk(
            json!({"action": "keep", "items": [{"mediaId": 1}, {"mediaId": 2, "seasonId": 3}]})
        )
        .is_ok()
    );
    assert!(
        dto::bulk(json!({"action": "delete-now", "items": [{"mediaId": 1}]}))
            .is_ok_and(|b| b.delete_now)
    );
    assert!(dto::bulk(json!({"action": "keep", "items": []})).is_err());
    assert!(dto::bulk(json!({"action": "keep", "items": [{"seasonId": 1}]})).is_err());
    assert!(dto::bulk(json!({"action": "burn", "items": [{"mediaId": 1}]})).is_err());
    let many: Vec<Value> = (1..=201).map(|i| json!({"mediaId": i})).collect();
    assert!(dto::bulk(json!({"action": "keep", "items": many})).is_err());
}

#[sqlx::test]
async fn bulk_keep_and_delete_now_report_each_item(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    rule(&pool, json!({}), "none", None).await;
    job::run(&st).await.unwrap();
    exec(
        &pool,
        &format!(
            r#"WITH m AS (UPDATE media SET "folderName" = 'A' WHERE id = {} RETURNING id)
               UPDATE media_files SET "relativePath" = 'A/a.mkv' WHERE "mediaId" IN (SELECT id FROM m)"#,
            s.m1
        ),
    )
    .await;
    let lib: String = sqlx::query_scalar(r#"SELECT df.path FROM libraries l JOIN library_default_folders df ON df."libraryId" = l.id WHERE l.name = 'one'"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    fs::create_dir_all(format!("{lib}/A")).unwrap();
    // m2 is outside the allowed libraries, 999999 does not exist
    let allowed = Visibility::in_libs(vec![
        scalar(&pool, "SELECT id FROM libraries WHERE name = 'one'").await,
    ]);
    assert!(
        routes::delete_one(&st, &allowed, s.m1, no_scope())
            .await
            .is_ok()
    );
    assert!(
        routes::delete_one(&st, &allowed, s.m2, no_scope())
            .await
            .is_err()
    );
    assert!(
        routes::delete_one(&st, &allowed, 999_999, no_scope())
            .await
            .is_err()
    );
    assert!(!PathBuf::from(format!("{lib}/A")).exists());
    assert_eq!(media_ids(&pool).await, vec![s.m2, s.m3]);
    routes::keep_one(
        &st,
        s.user,
        &Visibility::in_libs(vec![allowed.libs[0], s.lib2]),
        s.m2,
        no_scope(),
    )
    .await
    .unwrap();
    assert!(
        routes::keep_one(&st, s.user, &allowed, s.m2, no_scope())
            .await
            .is_err()
    );
    assert_eq!(candidates(&pool).await, vec![s.m3]);
    let excluded: i64 =
        sqlx::query_scalar(r#"SELECT COUNT(*) FROM cleanup_exclusions WHERE "mediaId" = $1"#)
            .bind(s.m2)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(excluded, 1);
}

#[sqlx::test]
async fn export_carries_levels_scope_flag_and_new_criteria(pool: PgPool) {
    seed(&pool).await;
    let criteria = json!({"playCountBelow": 2, "notPlayedInLastDays": 10});
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO cleanup_rules (name, levels, criteria) VALUES ('m', '{movie}', $1) RETURNING id"#,
    )
    .bind(&criteria)
    .fetch_one(&pool)
    .await
    .unwrap();
    let scoped: i32 = sqlx::query_scalar(
        r#"INSERT INTO cleanup_rules (name, levels, "deleteSeriesWhenEmpty", criteria)
        VALUES ('s', '{season}', true, '{}') RETURNING id"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for (id, level, empty) in [(id, "movie", false), (scoped, "season", true)] {
        let stored = db::rule_find(&pool, id).await.unwrap().unwrap();
        let out = routes::export(&stored, &[]);
        assert_eq!(
            (&out["levels"], &out["deleteSeriesWhenEmpty"]),
            (&json!([level]), &json!(empty))
        );
        let r = dto::import(out, &[]).unwrap();
        assert_eq!(
            (r.levels[0].as_str(), r.delete_series_when_empty),
            (level, empty)
        );
        assert!(!r.enabled);
    }
}

#[sqlx::test]
async fn recommendations_merge_reasons_and_skip_kept_and_flagged(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    let titles = |v: &Value| -> Vec<(i64, Vec<String>)> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                let r = i["reasons"].as_array().unwrap();
                (
                    i["mediaId"].as_i64().unwrap(),
                    r.iter().map(|x| x.as_str().unwrap().to_owned()).collect(),
                )
            })
            .collect()
    };
    let lib = scalar(&pool, "SELECT id FROM libraries WHERE name = 'one'").await;
    let all = rules::recommendations(&pool, &Visibility::in_libs(vec![lib, s.lib2]))
        .await
        .unwrap();
    assert_eq!(all["reasons"].as_array().unwrap().len(), 4);
    let never = vec!["never_played".to_owned()];
    assert_eq!(
        titles(&all),
        vec![
            (i64::from(s.m1), never.clone()),
            (i64::from(s.m3), never.clone())
        ]
    );
    let m1_lib = scalar(
        &pool,
        &format!(r#"SELECT "libraryId" FROM media WHERE id = {}"#, s.m1),
    )
    .await;
    assert_eq!(all["items"][0]["libraryId"], json!(m1_lib));
    routes::keep_one(
        &st,
        s.user,
        &Visibility::in_libs(vec![lib]),
        s.m3,
        no_scope(),
    )
    .await
    .unwrap();
    assert_eq!(
        titles(
            &rules::recommendations(&pool, &Visibility::in_libs(vec![lib]))
                .await
                .unwrap()
        )
        .len(),
        1
    );
    rule(&pool, json!({"neverPlayed": true}), "none", None).await;
    job::run(&st).await.unwrap();
    assert!(
        titles(
            &rules::recommendations(&pool, &Visibility::in_libs(vec![lib]))
                .await
                .unwrap()
        )
        .is_empty()
    );
}

#[sqlx::test]
async fn recommendations_and_candidates_stay_in_the_allowed_libraries(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    assert!(
        rules::recommendations(&pool, &Visibility::in_libs(vec![s.lib2]))
            .await
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    rule(&pool, json!({}), "none", None).await;
    both_levels(&pool).await;
    job::run(&st).await.unwrap();
    let lib = scalar(&pool, "SELECT id FROM libraries WHERE name = 'one'").await;
    let seen = |rows: Vec<Value>| -> Vec<i64> {
        rows.iter()
            .map(|r| r["mediaId"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(
        seen(
            db::candidates(&pool, &Visibility::in_libs(vec![s.lib2]))
                .await
                .unwrap()
        ),
        vec![i64::from(s.m2)]
    );
    assert_eq!(
        seen(
            db::candidates(&pool, &Visibility::in_libs(vec![lib]))
                .await
                .unwrap()
        ),
        vec![i64::from(s.m1), i64::from(s.m3)]
    );
    assert!(
        db::candidates(&pool, &Visibility::in_libs(vec![]))
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test]
async fn a_failing_rule_does_not_stop_the_others(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    rule(
        &pool,
        json!({"addedOlderThanDays": 2_000_000_000}),
        "none",
        None,
    )
    .await;
    rule(&pool, json!({"libraryIds": [s.lib2]}), "none", None).await;
    both_levels(&pool).await;
    job::flag(&st).await.unwrap();
    assert_eq!(candidates(&pool).await, vec![s.m2]);
}

#[sqlx::test]
async fn act_skips_a_candidate_that_is_gone_or_not_due(pool: PgPool) {
    let s = seed(&pool).await;
    let st = state(&pool).await;
    rule(&pool, json!({}), "delete", Some(0)).await;
    both_levels(&pool).await;
    job::flag(&st).await.unwrap();
    due_now(&pool).await;
    let due = db::due(&pool, 10).await.unwrap();
    assert_eq!(due.len(), 3);
    // after the due read: m2 is kept, m1 gets a later deadline
    routes::keep_one(
        &st,
        s.user,
        &Visibility::in_libs(vec![s.lib2]),
        s.m2,
        no_scope(),
    )
    .await
    .unwrap();
    exec(
        &pool,
        &format!(
            r#"UPDATE cleanup_candidates SET "deleteAt" = now() + interval '1 day' WHERE "mediaId" = {}"#,
            s.m1
        ),
    )
    .await;
    let mut acted = vec![];
    for d in &due {
        if job::act(&st, d.media, d.scope(), false).await.unwrap() {
            acted.push(d.media);
        }
    }
    assert_eq!(acted, vec![s.m3]);
    assert_eq!(media_ids(&pool).await, vec![s.m1, s.m2]);
}

async fn both_levels(pool: &PgPool) {
    exec(pool, "UPDATE cleanup_rules SET levels = '{movie,series}'").await;
}

#[test]
fn leaving_soon_dates_follow_the_id_when_a_media_vanished() {
    let rows = vec![
        (1, "2026-11-01".to_owned()),
        (2, "2026-11-02".to_owned()),
        (3, "2026-11-03".to_owned()),
    ];
    let mut items = vec![json!({"id": 1}), json!({"id": 3})];
    routes::with_delete_at(&mut items, &rows);
    assert_eq!(items[0]["deleteAt"], "2026-11-01");
    assert_eq!(items[1]["deleteAt"], "2026-11-03");
}
