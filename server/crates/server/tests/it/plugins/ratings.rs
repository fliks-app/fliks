//! `ratings.*` host calls (`plugins.md` rule 85): what is listed, what a rating names and which one wins.
use super::harness::*;
use super::watched::{done, seed, setup, test_call};
use serde_json::{Value, json};
use sqlx::PgPool;

/// On top of the watched seed: an album (20) of library 1 with two discs of one track, one with an ISRC and a recording
/// id, and a comic (30) with an issue and an annual of the same number.
const SEED: &str = r#"
INSERT INTO media (id, title, type, "libraryId") VALUES (20, 'Record', 'album', 1), (30, 'Strip', 'comic', 1);
INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES
  (20, 'album', 'musicbrainz', '11111111-1111-4111-8111-111111111111'), (30, 'comic', 'isbn', '9780306406157');
INSERT INTO editions (id, "mediaId", family) VALUES (20, 20, 'audio'), (30, 30, 'image');
INSERT INTO items (id, "mediaId", "editionId") VALUES (201, 20, 20), (202, 20, 20), (301, 30, 30), (302, 30, 30);
INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "trackNumber", isrc, "recordingMbid") VALUES
  (201, 20, 1, 1, 1, 'FRZ039800212', '22222222-2222-4222-8222-222222222222'), (202, 20, 2, 1, 1, NULL, NULL);
INSERT INTO comic_issues ("itemId", "mediaId", kind, "sortNumber", label) VALUES
  (301, 30, 'annual', 1, '1'), (302, 30, 'issue', 1, '1');
"#;

type Param<'a> = (&'a str, &'a str);

const MBID: &str = "musicbrainz:11111111-1111-4111-8111-111111111111";

async fn rate(
    pool: &PgPool,
    target: (i32, Option<i32>, Option<i32>),
    rating: Option<i16>,
    source: Option<&str>,
) {
    sqlx::query(
        r#"INSERT INTO user_ratings ("userId", "mediaId", "groupId", "itemId", rating, source, "ratedAt", "updatedAt")
           VALUES (101, $1, $2, $3, $4, $5, '2026-01-01T10:00:00Z', now() - interval '1 hour')"#,
    )
    .bind(target.0)
    .bind(target.1)
    .bind(target.2)
    .bind(rating)
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
}

/// `(media, group, item, rating, source)` of user 101, by target.
async fn stored(
    pool: &PgPool,
) -> Vec<(i32, Option<i32>, Option<i32>, Option<i16>, Option<String>)> {
    sqlx::query_as(
        r#"SELECT "mediaId", "groupId", "itemId", rating, source FROM user_ratings
           WHERE "userId" = 101 ORDER BY 1, 2 NULLS FIRST, 3 NULLS FIRST"#,
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn set(h: &H, q: &[(&str, &str)]) -> Value {
    let mut all = vec![("user", "101")];
    all.extend_from_slice(q);
    test_call(h, "ratings/set", &all).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_names_every_level_and_skips_what_a_plugin_wrote() {
    let Some((s, h)) = setup("ratings_list", &["config:rw", "ratings:read"]).await else {
        return;
    };
    seed(&s.pool).await;
    sqlx::raw_sql(SEED).execute(&s.pool).await.unwrap();
    rate(&s.pool, (10, None, None), Some(8), None).await;
    rate(&s.pool, (11, Some(1), None), Some(7), None).await;
    rate(&s.pool, (11, None, Some(21)), None, None).await;
    rate(&s.pool, (12, None, None), Some(1), Some("plugin:other")).await;
    rate(&s.pool, (15, None, None), Some(2), None).await;
    rate(&s.pool, (10, None, Some(1)), Some(2), None).await;
    rate(&s.pool, (20, None, Some(201)), Some(9), None).await;
    rate(&s.pool, (30, None, Some(301)), Some(6), None).await;

    let linked = test_call(&h, "watched/linked-users", &[]).await;
    assert_eq!(linked["ok"], json!([101, 104]), "{linked}");
    let (mut after, mut seen) = ("0".to_owned(), vec![]);
    loop {
        let q = [("user", "101"), ("limit", "2"), ("after", after.as_str())];
        let r = test_call(&h, "ratings/list", &q).await;
        let page = r["ok"]["ratings"].as_array().expect("a page").clone();
        after = r["ok"]["next"].to_string();
        let end = page.len() < 2;
        seen.extend(page);
        if end {
            break;
        }
    }
    let at = 1_767_261_600_000_i64;
    let show = json!([["tmdb", "1396"], ["tvdb", "81189"]]);
    assert_eq!(
        seen,
        [
            json!({"kind": "movie", "ids": [["imdb", "tt0133093"], ["tmdb", "603"]], "itemIds": [],
                   "group": null, "number": null, "label": null, "value": 8, "ratedAtMs": at}),
            json!({"kind": "series", "ids": show, "itemIds": [],
                   "group": 1, "number": null, "label": null, "value": 7, "ratedAtMs": at}),
            json!({"kind": "series", "ids": show, "itemIds": [["tmdb", "5001"]],
                   "group": 1, "number": 1.0, "label": null, "value": null, "ratedAtMs": at}),
            json!({"kind": "album", "ids": [["musicbrainz", "11111111-1111-4111-8111-111111111111"]],
                   "itemIds": [["isrc", "FRZ039800212"], ["musicbrainz", "22222222-2222-4222-8222-222222222222"]],
                   "group": 1, "number": 1.0, "label": null, "value": 9, "ratedAtMs": at}),
            json!({"kind": "comic", "ids": [["isbn", "9780306406157"]], "itemIds": [],
                   "group": null, "number": 1.0, "label": "annual 1", "value": 6, "ratedAtMs": at}),
        ]
    );
    let r = test_call(&h, "ratings/list", &[("user", "102")]).await;
    assert_eq!(r["error"], "ERR_DENIED", "not linked: {r}");
    let r = set(&h, &[("id", "tmdb:603"), ("value", "5"), ("at", "1")]).await;
    assert_eq!(r["error"], "ERR_DENIED", "no write scope: {r}");
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_rates_what_it_names_and_the_newest_wins() {
    let Some((s, h)) = setup("ratings_set", &["config:rw", "ratings:write"]).await else {
        return;
    };
    seed(&s.pool).await;
    sqlx::raw_sql(SEED).execute(&s.pool).await.unwrap();
    let show = [("kind", "series"), ("id", "tvdb:81189"), ("at", "1000")];
    let album = [("kind", "album"), ("id", MBID), ("at", "1000")];
    let comic = [
        ("kind", "comic"),
        ("id", "isbn:9780306406157"),
        ("at", "1000"),
    ];
    let cases: Vec<(&[Param], Vec<Param>, bool)> = vec![
        (
            &[("id", "imdb:tt0133093"), ("at", "1000")],
            vec![("value", "8")],
            true,
        ),
        (&show, vec![("value", "7")], true),
        (&show, vec![("group", "1"), ("value", "6")], true),
        (
            &show,
            vec![("group", "1"), ("number", "2"), ("value", "5")],
            true,
        ),
        (&show, vec![("itemId", "tmdb:5001"), ("value", "4")], true),
        (&show, vec![("itemId", "tmdb:404"), ("value", "4")], false),
        (&show, vec![("group", "9"), ("value", "4")], false),
        (
            &album,
            vec![("group", "2"), ("number", "1"), ("value", "3")],
            true,
        ),
        (
            &album,
            vec![("itemId", "isrc:FRZ039800212"), ("value", "2")],
            true,
        ),
        (
            &comic,
            vec![("number", "1"), ("label", "annual 1"), ("value", "9")],
            true,
        ),
    ];
    for (base, more, want) in cases {
        let q = [base, &more].concat();
        assert_eq!(set(&h, &q).await["ok"], want, "{q:?}");
    }
    let by = Some("plugin:fliks.fixture".to_owned());
    let row = |m, g, i, r| (m, g, i, Some(r), by.clone());
    assert_eq!(
        stored(&s.pool).await,
        [
            row(10, None, None, 8),
            row(11, None, None, 7),
            row(11, None, Some(21), 4),
            row(11, None, Some(22), 5),
            row(11, Some(1), None, 6),
            row(12, None, None, 8),
            row(14, None, None, 8),
            row(20, None, Some(201), 2),
            row(20, None, Some(202), 3),
            row(30, None, Some(301), 9),
        ],
        "every copy in the user's libraries"
    );
    let limited = [
        ("user", "104"),
        ("id", "imdb:tt0133093"),
        ("value", "5"),
        ("at", "1"),
    ];
    assert_eq!(test_call(&h, "ratings/set", &limited).await["ok"], true);
    let media: Vec<i32> =
        sqlx::query_scalar(r#"SELECT "mediaId" FROM user_ratings WHERE "userId" = 104 ORDER BY 1"#)
            .fetch_all(&s.pool)
            .await
            .unwrap();
    assert_eq!(media, [10, 12], "never the one over the age limit");

    let movie =
        |value: &'static str, at: &'static str| [("id", "tmdb:603"), ("value", value), ("at", at)];
    assert_eq!(set(&h, &movie("1", "1000")).await["ok"], false, "as recent");
    assert_eq!(set(&h, &movie("9", "2000")).await["ok"], true, "newer");
    let cleared = [("id", "tmdb:603"), ("at", "3000")];
    assert_eq!(set(&h, &cleared).await["ok"], true);
    assert_eq!(
        stored(&s.pool).await[0],
        (10, None, None, None, by.clone()),
        "a cleared rating keeps its row"
    );
    assert_eq!(set(&h, &movie("9", "2500")).await["ok"], false);
    for q in [
        movie("11", "4000").to_vec(),
        vec![("kind", "nothing"), ("value", "5"), ("at", "4000")],
        [
            &show[..],
            &[("number", "1"), ("value", "5"), ("group", "x")],
        ]
        .concat(),
    ] {
        assert_eq!(set(&h, &q).await["error"], "ERR_VALIDATION", "{q:?}");
    }
    let r = test_call(&h, "ratings/list", &[("user", "101")]).await;
    assert_eq!(r["error"], "ERR_DENIED", "no read scope: {r}");
    done(s, h).await;
}
