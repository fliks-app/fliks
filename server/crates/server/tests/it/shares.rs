//! The share caller and its two routes (`docs/spec/shares.md`).
use crate::session;
use axum::{Router, body::Body, extract::ConnectInfo, http::Request, routing::get};
use fliks_server::{
    access::share::{self, Member, OrShare, Share, Viewer},
    app,
    auth_token::ShareScope,
    config::Config,
    http::auth::{FileBoundAuthed, StreamAuthed},
    state::AppState,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{future::IntoFuture, net::SocketAddr};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const ADMIN: i32 = 1;
const OWNER: i32 = 2;
const MEMBER: i32 = 3;

struct Ctx {
    app: Router,
    st: AppState,
}

/// Library 1 is the owner's: movie 10, series 11 (season 1: items 111, 112; season 2: 121), album 12,
/// book 13 (ebook 131, audiobook 132), comic 14, movie 16 rated 18. Movie 15 is in library 2. Files
/// carry the id of their item; file 900 of movie 10 belongs to no item.
async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "shareMembers", "sharePublic") VALUES
          (10, 'sharer', '["media.read"]', true, true), (11, 'reader', '["media.read"]', false, false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES
          (1, 'admin', true, NULL), (2, 'owner', false, 10), (3, 'member', false, 11);
        INSERT INTO libraries (id, name) VALUES (1, 'shared'), (2, 'other');
        INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/secret/one'), (2, 2, '/secret/two');
        INSERT INTO library_user_access ("userId", "libraryId") VALUES (2, 1);
        INSERT INTO media (id, title, type, "libraryId", "folderName", "ageRating") VALUES
          (10, 'Film', 'movie', 1, 'f', NULL), (11, 'Show', 'series', 1, 's', NULL),
          (12, 'Disc', 'album', 1, 'd', NULL), (13, 'Tome', 'book', 1, 't', NULL),
          (14, 'Strip', 'comic', 1, 'c', NULL), (15, 'Hidden', 'movie', 2, 'h', NULL),
          (16, 'Adult', 'movie', 1, 'a', 18);
        INSERT INTO movie_details ("mediaId", "originalLanguage") VALUES (10, 'fr');
        INSERT INTO persons (id, name, "sortName") VALUES (1, 'Ana', 'Ana');
        INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES
          (12, 1, 'artist', 0), (13, 1, 'author', 0);
        INSERT INTO item_groups (id, "mediaId", "number") VALUES (1, 11, 1), (2, 11, 2);
        INSERT INTO editions (id, "mediaId", family, format) VALUES
          (10, 10, 'video', NULL), (11, 11, 'video', NULL), (12, 12, 'audio', NULL), (13, 13, 'text', 'epub'),
          (14, 13, 'audio', 'm4b'), (15, 14, 'image', 'cbz'), (16, 15, 'video', NULL), (17, 16, 'video', NULL);
        INSERT INTO items (id, "mediaId", "editionId", "groupId", "number") VALUES
          (101, 10, 10, NULL, NULL), (111, 11, 11, 1, 1), (112, 11, 11, 1, 2), (121, 11, 11, 2, 1),
          (122, 12, 12, NULL, NULL), (123, 12, 12, NULL, NULL), (131, 13, 13, NULL, NULL),
          (132, 13, 14, NULL, NULL), (141, 14, 15, NULL, NULL), (151, 15, 16, NULL, NULL),
          (161, 16, 17, NULL, NULL);
        INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES
          (122, 12, 1, 1, 200000), (123, 12, 1, 2, 100000);
        INSERT INTO comic_issues ("itemId", "mediaId", kind, "sortNumber", label, "pageCount") VALUES
          (141, 14, 'issue', 1, '1', 24);
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo")
          SELECT i.id, i."mediaId", 1, i.id || CASE i."editionId" WHEN 13 THEN '.epub' WHEN 15 THEN '.cbz' ELSE '.mkv' END,
                 1, 'Q', '{"video": [], "probePath": "/secret/probe"}'::jsonb
          FROM items i;
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position)
          SELECT id, id, "mediaId", 0, 0 FROM items;
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo")
          VALUES (900, 10, 1, 'loose.mkv', 1, 'Q', '{}');
        INSERT INTO subtitle_files ("mediaId", "mediaFileId", language, status, "providerType", "filePath") VALUES
          (10, 101, 'fra', 'downloaded', 'disk', '/secret/one/f/101.fra.srt'), (11, 111, 'eng', 'embedded', 'embedded', '');
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = app::router(st.clone(), None, "/nonexistent".into(), None);
    Ctx { app, st }
}

type Target = (i32, Option<i32>, Option<i32>);

fn whole(media: i32) -> Target {
    (media, None, None)
}

/// A link share of `OWNER`, or a share with `MEMBER` when `token` is `None`.
async fn new_share(c: &Ctx, token: Option<&str>, targets: &[Target]) -> i32 {
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO shares ("ownerId", name, token, stamp) VALUES ($1, 'n', $2, 'st') RETURNING id"#,
    )
    .bind(OWNER)
    .bind(token)
    .fetch_one(&c.st.db)
    .await
    .unwrap();
    for (media, group, item) in targets {
        sqlx::query(
            r#"INSERT INTO share_targets ("shareId", "mediaId", "groupId", "itemId") VALUES ($1, $2, $3, $4)"#,
        )
        .bind(id)
        .bind(media)
        .bind(group)
        .bind(item)
        .execute(&c.st.db)
        .await
        .unwrap();
    }
    if token.is_none() {
        sqlx::query(r#"INSERT INTO share_members ("shareId", "userId") VALUES ($1, $2)"#)
            .bind(id)
            .bind(MEMBER)
            .execute(&c.st.db)
            .await
            .unwrap();
    }
    id
}

async fn open_share(c: &Ctx, id: i32, member: Option<Member>) -> Option<Share> {
    share::load(&c.st.db, id, "st", member).await.unwrap()
}

async fn link_token(c: &Ctx, id: i32, bound: Option<(u32, ShareScope)>) -> String {
    let share = open_share(c, id, None).await.unwrap();
    share.token(&c.st, "g", bound).unwrap().token
}

async fn run(c: &Ctx, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(&c.st.db)
        .await
        .unwrap();
}

struct Call<'a> {
    method: &'a str,
    uri: &'a str,
    bearer: Option<&'a str>,
    cookie: Option<&'a str>,
    body: Value,
    peer: &'a str,
}

impl Default for Call<'_> {
    fn default() -> Self {
        Self {
            method: "GET",
            uri: "/",
            bearer: None,
            cookie: None,
            body: Value::Null,
            peer: "203.0.113.1:1",
        }
    }
}

async fn send(app: &Router, call: Call<'_>) -> (u16, Value) {
    let mut req = Request::builder()
        .method(call.method)
        .uri(call.uri)
        .extension(ConnectInfo(call.peer.parse::<SocketAddr>().unwrap()));
    if let Some(t) = call.bearer {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(t) = call.cookie {
        req = req.header("cookie", format!("fliks_access={t}"));
    }
    if !call.body.is_null() {
        req = req.header("content-type", "application/json");
    }
    let body = if call.body.is_null() {
        Body::empty()
    } else {
        Body::from(call.body.to_string())
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status().as_u16();
    // The event stream of an account never ends.
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        axum::body::to_bytes(res.into_body(), usize::MAX),
    )
    .await
    .map_or_else(|_| Default::default(), Result::unwrap);
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn content(c: &Ctx, token: &str, query: &str) -> (u16, Value) {
    let uri = format!("/api/share/content{query}");
    send(
        &c.app,
        Call {
            uri: &uri,
            bearer: Some(token),
            ..Default::default()
        },
    )
    .await
}

async fn open(c: &Ctx, link: &str, password: Option<&str>, peer: &str) -> (u16, Value) {
    let mut body = json!({ "token": link });
    if let Some(p) = password {
        body["password"] = p.into();
    }
    send(
        &c.app,
        Call {
            method: "POST",
            uri: "/api/share/open",
            body,
            peer,
            ..Default::default()
        },
    )
    .await
}

async fn covered(c: &Ctx, share: &Share, items: &[i32]) {
    for item in [101, 111, 112, 121, 122, 123, 131, 132, 141, 151, 161] {
        let expected = items.contains(&item);
        let db = &c.st.db;
        assert_eq!(
            share.covers_item(db, item).await.unwrap(),
            expected,
            "item {item}"
        );
        assert_eq!(
            share.covers_file(db, item).await.unwrap(),
            expected,
            "file {item}"
        );
    }
    assert!(
        !share.covers_file(&c.st.db, 900).await.unwrap(),
        "a file of no item"
    );
}

#[sqlx::test(migrations = false)]
async fn a_share_covers_exactly_its_targets(pool: PgPool) {
    let c = ctx(pool).await;
    let cases: [(Target, &[i32]); 8] = [
        (whole(10), &[101]),
        (whole(11), &[111, 112, 121]),
        ((11, Some(1), None), &[111, 112]),
        ((11, None, Some(112)), &[112]),
        (whole(12), &[122, 123]),
        ((12, None, Some(123)), &[123]),
        ((13, None, Some(132)), &[132]),
        (whole(14), &[141]),
    ];
    for (i, (target, items)) in cases.iter().enumerate() {
        let id = new_share(&c, Some(&format!("t{i}")), &[*target]).await;
        covered(&c, &open_share(&c, id, None).await.unwrap(), items).await;
    }
    let book = new_share(&c, Some("book"), &[whole(13)]).await;
    covered(&c, &open_share(&c, book, None).await.unwrap(), &[131, 132]).await;

    // Targets are live: a later episode of a shared season is covered.
    let season = new_share(&c, Some("season"), &[(11, Some(1), None)]).await;
    run(&c, r#"INSERT INTO items (id, "mediaId", "editionId", "groupId", "number") VALUES (113, 11, 11, 1, 3)"#).await;
    let share = open_share(&c, season, None).await.unwrap();
    assert!(share.covers_item(&c.st.db, 113).await.unwrap());
    assert!(!share.covers_whole_media(&c.st.db, 11).await.unwrap());
}

#[sqlx::test(migrations = false)]
async fn rights_are_read_at_every_call(pool: PgPool) {
    let c = ctx(pool).await;
    let link = new_share(&c, Some("l"), &[whole(10)]).await;
    let members = new_share(&c, None, &[whole(10)]).await;
    let member = (MEMBER, session::new(&c.st, MEMBER).await);
    for role in [false, true] {
        for user in [None, Some(false), Some(true)] {
            let value = user.map_or("NULL".to_owned(), |v| v.to_string());
            let expected = user.unwrap_or(role);
            // Each right alone opens its own kind of share and not the other.
            for (column, id, who) in [
                ("sharePublic", link, None),
                ("shareMembers", members, Some(member)),
            ] {
                run(
                    &c,
                    &format!(
                        r#"UPDATE roles SET "shareMembers" = false, "sharePublic" = false WHERE id = 10;
                           UPDATE users SET "shareMembers" = false, "sharePublic" = false WHERE id = 2;
                           UPDATE roles SET "{column}" = {role} WHERE id = 10;
                           UPDATE users SET "{column}" = {value} WHERE id = 2"#
                    ),
                )
                .await;
                assert_eq!(
                    open_share(&c, id, who).await.is_some(),
                    expected,
                    "{column} {role} {user:?}"
                );
                let (other, other_who) = if who.is_none() {
                    (members, Some(member))
                } else {
                    (link, None)
                };
                assert!(
                    open_share(&c, other, other_who).await.is_none(),
                    "{column} opens the other kind"
                );
            }
        }
    }
    // An admin always may, and loses it with the admin flag.
    run(&c, r#"UPDATE users SET "isAdmin" = true, "shareMembers" = false, "sharePublic" = false WHERE id = 2"#).await;
    assert!(open_share(&c, link, None).await.is_some());
    run(&c, r#"UPDATE users SET "isAdmin" = false WHERE id = 2"#).await;
    assert!(open_share(&c, link, None).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_closed_share_ends_its_tokens(pool: PgPool) {
    let c = ctx(pool).await;
    let id = new_share(&c, Some("l"), &[whole(10)]).await;
    let token = link_token(&c, id, None).await;
    let cases = [
        (
            r#"UPDATE shares SET stamp = 'new'"#,
            r#"UPDATE shares SET stamp = 'st'"#,
        ),
        (
            r#"UPDATE shares SET "expiresAt" = now() - interval '1 second'"#,
            r#"UPDATE shares SET "expiresAt" = NULL"#,
        ),
        (
            r#"UPDATE users SET "enabled" = false WHERE id = 2"#,
            r#"UPDATE users SET "enabled" = true WHERE id = 2"#,
        ),
        (
            r#"UPDATE roles SET permissions = '[]' WHERE id = 10"#,
            r#"UPDATE roles SET permissions = '["media.read"]' WHERE id = 10"#,
        ),
        (
            r#"DELETE FROM library_user_access WHERE "userId" = 2"#,
            r#"INSERT INTO library_user_access ("userId", "libraryId") VALUES (2, 1)"#,
        ),
    ];
    for (close, reopen) in cases {
        assert_eq!(content(&c, &token, "").await.0, 200);
        run(&c, close).await;
        assert_eq!(content(&c, &token, "").await.0, 401, "{close}");
        run(&c, reopen).await;
    }
}

#[sqlx::test(migrations = false)]
async fn a_file_bound_viewer_is_refused_the_other_files(pool: PgPool) {
    let c = ctx(pool).await;
    let id = new_share(&c, Some("l"), &[whole(11)]).await;
    let token = link_token(&c, id, Some((111, ShareScope::Stream))).await;
    let claims = c.st.jwt.verify_share(&token).unwrap();
    let viewer = share::viewer(&c.st.db, claims).await.unwrap().unwrap();
    let viewer = Viewer::Share(Box::new(viewer));
    assert!(viewer.check_file(&c.st.db, 111).await.is_ok());
    assert!(viewer.check_file(&c.st.db, 112).await.is_err());
}

#[sqlx::test(migrations = false)]
async fn a_member_share_follows_the_member(pool: PgPool) {
    let c = ctx(pool).await;
    let id = new_share(&c, None, &[whole(16)]).await;
    let sid = session::new(&c.st, MEMBER).await;
    let share = open_share(&c, id, Some((MEMBER, sid))).await.unwrap();
    let token = share.token(&c.st, "g", None).unwrap().token;
    let (status, body) = content(&c, &token, "").await;
    assert_eq!(
        (status, &body["share"]["from"]["username"]),
        (200, &json!("owner"))
    );
    assert!(open_share(&c, id, None).await.is_none(), "no link share");
    assert!(
        open_share(&c, id, Some((ADMIN, session::new(&c.st, ADMIN).await)))
            .await
            .is_none()
    );
    for close in [
        r#"UPDATE users SET "maxAge" = 12 WHERE id = 3"#,
        r#"UPDATE users SET "maxAge" = NULL, "shareDisabled" = true WHERE id = 3"#,
        r#"UPDATE users SET "shareDisabled" = false WHERE id = 3; UPDATE users SET "shareDisabled" = true WHERE id = 2"#,
        r#"UPDATE users SET "shareDisabled" = false WHERE id = 2; UPDATE users SET "enabled" = false WHERE id = 3"#,
        r#"UPDATE users SET "enabled" = true WHERE id = 3; UPDATE roles SET permissions = '[]' WHERE id = 11"#,
        r#"UPDATE roles SET permissions = '["media.read"]' WHERE id = 11; DELETE FROM sessions WHERE "userId" = 3"#,
    ] {
        run(&c, close).await;
        assert_eq!(content(&c, &token, "").await.0, 401, "{close}");
    }
    let sid = session::new(&c.st, MEMBER).await;
    assert!(open_share(&c, id, Some((MEMBER, sid))).await.is_some());
    // The member's age limit hides a file, not only its title in the list.
    let both = new_share(&c, None, &[whole(10), whole(16)]).await;
    run(
        &c,
        r#"UPDATE users SET "maxAge" = 12, "unratedVisible" = true WHERE id = 3"#,
    )
    .await;
    let share = open_share(&c, both, Some((MEMBER, sid))).await.unwrap();
    assert!(share.covers_file(&c.st.db, 101).await.unwrap());
    assert!(!share.covers_file(&c.st.db, 161).await.unwrap());
    assert!(!share.covers_item(&c.st.db, 161).await.unwrap());
    run(&c, "DELETE FROM share_members").await;
    assert!(open_share(&c, id, Some((MEMBER, sid))).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn open_answers_one_404_and_checks_a_password_last(pool: PgPool) {
    let c = ctx(pool).await;
    let peer = "203.0.113.1:1";
    // A hash bcrypt cannot read: reaching it would answer 500.
    let expired = new_share(&c, Some("expired"), &[whole(10)]).await;
    let closed = new_share(&c, Some("closed"), &[whole(15)]).await;
    run(
        &c,
        &format!(
            r#"UPDATE shares SET "passwordHash" = 'broken' WHERE id IN ({expired}, {closed});
               UPDATE shares SET "expiresAt" = now() - interval '1 second' WHERE id = {expired}"#
        ),
    )
    .await;
    let unknown = open(&c, "nope", None, peer).await;
    assert_eq!(unknown.0, 404);
    assert_eq!(open(&c, "\0", None, peer).await, unknown);
    for link in ["expired", "closed"] {
        assert_eq!(open(&c, link, Some("pw"), peer).await, unknown, "{link}");
    }

    let id = new_share(&c, Some("locked"), &[whole(10)]).await;
    let hash = fliks_server::auth::hash_password("secret".into())
        .await
        .unwrap();
    sqlx::query(r#"UPDATE shares SET "passwordHash" = $1 WHERE id = $2"#)
        .bind(hash)
        .bind(id)
        .execute(&c.st.db)
        .await
        .unwrap();
    for _ in 0..8 {
        let (status, body) = open(&c, "locked", None, peer).await;
        assert_eq!(
            (status, &body["message"]),
            (401, &json!("share_password_required"))
        );
    }
    let long = "x".repeat(73);
    for wrong in ["a", "b", "c", "d", &long] {
        let (status, body) = open(&c, "locked", Some(wrong), peer).await;
        assert_eq!(
            (status, &body["message"]),
            (401, &json!("share_password_wrong"))
        );
    }
    assert_eq!(open(&c, "locked", Some("secret"), peer).await.0, 429);
    let (status, body) = open(&c, "locked", Some("secret"), "203.0.113.2:1").await;
    assert_eq!(status, 200);
    assert!(body["share"].get("from").is_none());
    assert_eq!(body["features"], json!([]), "no engine here");
    let token = body["token"].as_str().unwrap();
    assert_eq!(content(&c, token, "").await.0, 200);
    let opens: i32 = sqlx::query_scalar("SELECT opens FROM shares WHERE id = $1")
        .bind(id)
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    assert_eq!(opens, 1);

    // 50 wrong tries across networks close the password to every network.
    for n in 0..45 {
        let peer = format!("198.51.100.{n}:1");
        assert_eq!(open(&c, "locked", Some("a"), &peer).await.0, 401, "try {n}");
    }
    assert_eq!(
        open(&c, "locked", Some("secret"), "192.0.2.9:1").await.0,
        429
    );

    // Links that open nothing are counted too, per network.
    let guesser = "192.0.2.10:1";
    for _ in 0..60 {
        assert_eq!(open(&c, "nope", None, guesser).await.0, 404);
    }
    assert_eq!(open(&c, "nope", None, guesser).await.0, 429);
}

#[sqlx::test(migrations = false)]
async fn content_shows_only_what_is_covered(pool: PgPool) {
    let c = ctx(pool).await;
    let targets = [
        whole(10),
        (11, Some(1), None),
        (12, None, Some(123)),
        whole(13),
        whole(14),
        whole(15),
    ];
    let id = new_share(&c, Some("l"), &targets).await;
    let token = link_token(&c, id, None).await;
    let (status, list) = content(&c, &token, "").await;
    assert_eq!(status, 200);
    let ids: Vec<_> = list["titles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    assert_eq!(
        json!(ids),
        json!([10, 11, 12, 13, 14]),
        "a title of another library is left out"
    );
    assert!(list["titles"][1].get("seasons").is_none());

    let mut all = list.to_string();
    let mut titles = vec![];
    for media in [10, 11, 12, 13, 14] {
        let (status, body) = content(&c, &token, &format!("?mediaId={media}")).await;
        assert_eq!(status, 200, "{media}: {body}");
        all.push_str(&body.to_string());
        titles.push(body["titles"][0].clone());
    }
    assert!(
        !all.contains("secret") && !all.contains("relativePath"),
        "{all}"
    );
    let movie = &titles[0];
    assert_eq!(
        movie["files"].as_array().unwrap().len(),
        1,
        "a file of no item is left out"
    );
    assert_eq!(
        movie["files"][0]["subtitles"][0]["streamIndex"],
        Value::Null
    );
    assert_eq!(movie["files"][0]["subtitles"][0]["external"], true);
    assert_eq!(movie["metadata"], json!({ "originalLanguage": "fr" }));
    assert_eq!(titles[1]["files"][0]["subtitles"][0]["external"], false);
    assert_eq!(titles[2]["metadata"], json!({ "originalLanguage": null }));
    let series = &titles[1];
    assert_eq!(series["seasons"].as_array().unwrap().len(), 1);
    assert_eq!(
        series["seasons"][0]["episodes"].as_array().unwrap().len(),
        2
    );
    assert_eq!(series["files"][0]["episodeId"], 111);
    assert_eq!(titles[2]["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(titles[2]["tracks"][0]["mediaFileId"], 123);
    assert_eq!(titles[2]["tracks"][0]["artist"], "Ana");
    let editions = titles[3]["editions"].as_array().unwrap();
    assert_eq!(editions[0]["fileIds"], json!([131]));
    assert_eq!(editions[1]["fileIds"], json!([132]));
    assert_eq!(titles[4]["issues"][0]["format"], "cbz");
    for other in ["?mediaId=15", "?mediaId=16", "?mediaId=x"] {
        assert_eq!(content(&c, &token, other).await.0, 404, "{other}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_share_reads_the_lyrics_of_its_tracks_only(pool: PgPool) {
    let c = ctx(pool).await;
    run(
        &c,
        r#"INSERT INTO lyrics ("itemId", kind, lang, sync, source, "sourceRef", doc)
           SELECT i, 'main', 'und', 'none', 'provider:musicbrainz', 'ref-' || i, '{"agents":[],"lines":[]}'::jsonb
           FROM unnest(ARRAY[122, 123]) i"#,
    )
    .await;
    // Track 123, and a movie: covered, but no track.
    let id = new_share(&c, Some("l"), &[(12, None, Some(123)), whole(10)]).await;
    let token = link_token(&c, id, None).await;
    let get = async |item: i32, bearer: &str| {
        let uri = format!("/api/items/{item}/lyrics");
        let call = Call {
            uri: &uri,
            bearer: Some(bearer),
            ..Default::default()
        };
        send(&c.app, call).await
    };
    let account = session::token(&c.st, OWNER, "owner").await;
    let (_, own) = get(123, &account).await;
    assert_eq!(own["structuredLyrics"][0]["sourceLabel"], "MusicBrainz");
    assert_eq!(own["structuredLyrics"][0]["sourceRef"], "ref-123");
    let (status, body) = get(123, &token).await;
    assert_eq!(status, 200, "{body}");
    let entry = &body["structuredLyrics"][0];
    assert_eq!(entry["source"], "provider");
    assert!(entry.get("sourceLabel").is_none() && entry.get("sourceRef").is_none());
    for item in [122, 101, 999] {
        assert_eq!(get(item, &token).await.0, 404, "item {item}");
    }
    for (method, uri) in [
        ("PUT", "/api/items/123/lyrics"),
        ("POST", "/api/items/123/lyrics/fetch"),
        ("PATCH", "/api/lyrics/1"),
        ("DELETE", "/api/lyrics/1"),
    ] {
        let call = Call {
            method,
            uri,
            bearer: Some(&token),
            body: json!({}),
            ..Default::default()
        };
        assert_eq!(send(&c.app, call).await.0, 401, "{method} {uri}");
    }
    run(&c, "DELETE FROM shares").await;
    assert_eq!(get(123, &token).await.0, 401);
}

/// Correction 9: a share token decides alone, and only a file-bound one is read from the URL.
#[sqlx::test(migrations = false)]
async fn a_share_token_never_falls_back_to_the_account(pool: PgPool) {
    let c = ctx(pool).await;
    let id = new_share(&c, Some("l"), &[whole(10)]).await;
    let unbound = link_token(&c, id, None).await;
    let bound = link_token(&c, id, Some((101, ShareScope::Stream))).await;
    let account = session::token(&c.st, OWNER, "owner").await;
    let app = Router::new()
        .route(
            "/checked",
            get(|a: OrShare<FileBoundAuthed>| async move {
                format!(
                    "{:?}",
                    (
                        a.viewer.share().is_some(),
                        a.covers(101).is_ok(),
                        a.covers(111).is_ok()
                    )
                )
            }),
        )
        .route("/unchecked", get(|_: OrShare<StreamAuthed>| async { "" }))
        .with_state(c.st.clone());
    let status = async |uri: &str, bearer: Option<&str>, cookie: Option<&str>| {
        let call = Call {
            uri,
            bearer,
            cookie,
            ..Default::default()
        };
        send(&app, call).await.0
    };
    let in_url = |path: &str, token: &str| format!("{path}?token={token}");

    assert_eq!(status("/unchecked", Some(&unbound), None).await, 200);
    assert_eq!(status("/unchecked", Some(&bound), None).await, 401);
    assert_eq!(status("/checked", Some(&bound), None).await, 200);
    assert_eq!(status(&in_url("/checked", &bound), None, None).await, 200);
    assert_eq!(status(&in_url("/checked", &unbound), None, None).await, 401);
    // With a valid account cookie beside it, a bad share token is still refused.
    let broken = format!("{unbound}x");
    assert_eq!(status("/checked", Some(&broken), Some(&account)).await, 401);
    assert_eq!(
        status(&in_url("/checked", &unbound), None, Some(&account)).await,
        401
    );
    // A share token in a cookie is never read.
    assert_eq!(status("/checked", None, Some(&bound)).await, 401);
    assert_eq!(status("/checked", Some(&account), None).await, 200);

    // Only an unbound share token lists, and an account token never does.
    assert_eq!(content(&c, &unbound, "").await.0, 200);
    assert_eq!(content(&c, &bound, "").await.0, 401);
    assert_eq!(content(&c, &account, "").await.0, 401);
}

/// Routes that answer anyone: a share token gets there exactly what no credential gets.
const PUBLIC: &[&str] = &[
    "get /api/auth/branding",
    "post /api/auth/login",
    "post /api/auth/logout",
    "get /api/auth/oidc",
    "post /api/auth/oidc/exchange",
    "post /api/auth/oidc/{id}/backchannel-logout",
    "get /api/auth/oidc/{id}/callback",
    "post /api/auth/oidc/{id}/start",
    "post /api/auth/pairing/request",
    "get /api/auth/pairing/status",
    "post /api/auth/pairing/{id}/cancel",
    "post /api/auth/passkeys/ceremony",
    "post /api/auth/passkeys/ceremony/finish",
    "post /api/auth/passkeys/login/exchange",
    "post /api/auth/passkeys/login/start",
    "post /api/auth/password-reset",
    "post /api/auth/password-reset/confirm",
    "get /api/auth/setup",
    "post /api/auth/setup",
    "get /api/auth/users-public",
    // Artwork: the key in the URL is the credential.
    "get /api/images/remote",
    "get /api/images/remote/{key}/{url}",
    "get /api/images/{kind}/{id}",
    "get /api/images/{kind}/{id}/{variant}",
    "get /api/images/{kind}/{id}/{variant}/{key}",
    // The CORS layer answers every `OPTIONS`.
    "options /api/plugins/{pluginId}/{*splat}",
    "get /api/system/liveness",
];

/// Asked over a real connection: a websocket cannot be upgraded through `oneshot`.
const WEBSOCKETS: &[&str] = &["get /api/parties/{id}/karaoke/ws"];

/// Routes a share token opens. A new one is added here and nowhere else.
const SHARE: &[&str] = &[
    "get /api/share/content",
    "post /api/share/open",
    "post /api/share/stream-token",
    "post /api/share/cast-info",
    "put /api/share/sessions/{sid}/beat",
    "post /api/stream/{mediaFileId}/playback-info",
    "post /api/items/{itemId}/playback-info",
    "get /api/stream/{mediaFileId}/keyframes",
    "get /api/stream/{mediaFileId}/timeline",
    "delete /api/stream/sessions/{sessionId}",
    "get /api/books/{itemId}/pub/{path}",
    "get /api/comics/{itemId}/pages",
    "get /api/comics/{itemId}/pages/{index}",
    "get /api/items/{itemId}/lyrics",
];

/// The status an upgrade request of `uri` gets.
async fn upgrade(app: &Router, uri: &str, credential: &str) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(axum::serve(listener, app.clone()).into_future());
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET {uri} HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{credential}\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut status = [0u8; 12];
    stream.read_exact(&mut status).await.unwrap();
    server.abort();
    std::str::from_utf8(&status[9..]).unwrap().parse().unwrap()
}

#[sqlx::test(migrations = false)]
async fn every_other_route_is_closed_to_a_share_token(pool: PgPool) {
    let c = ctx(pool).await;
    // The widest share there is, of an owner who may do everything.
    run(&c, r#"UPDATE users SET "isAdmin" = true WHERE id = 2"#).await;
    let targets = [whole(10), whole(11), whole(12), whole(13), whole(14)];
    let id = new_share(&c, Some("l"), &targets).await;
    let unbound = link_token(&c, id, None).await;
    let bound = link_token(&c, id, Some((101, ShareScope::Stream))).await;
    let doc = serde_json::to_value(app::openapi()).unwrap();
    let mut open_routes = vec![];
    let mut network = 0u32;
    for (path, ops) in doc["paths"].as_object().unwrap() {
        for method in ops.as_object().unwrap().keys() {
            let route = format!("{method} {path}");
            if SHARE.contains(&route.as_str()) {
                continue;
            }
            // `101` is an item and its file, both shared.
            let uri = path
                .split('/')
                .map(|s| if s.starts_with('{') { "101" } else { s })
                .collect::<Vec<_>>()
                .join("/");
            let method = method.to_uppercase();
            if WEBSOCKETS.contains(&route.as_str()) {
                for token in [&unbound, &bound] {
                    let in_url = format!("{uri}?token={token}");
                    for (uri, credential) in [
                        (&uri, format!("Authorization: Bearer {token}\r\n")),
                        (&in_url, String::new()),
                        (&uri, format!("Cookie: fliks_access={token}\r\n")),
                    ] {
                        assert_eq!(upgrade(&c.app, uri, &credential).await, 401, "{route}");
                    }
                }
                continue;
            }
            // A network of its own per request, so no throttle answers for the route.
            let mut ask = async |uri: &str, bearer: Option<&str>, cookie: Option<&str>| {
                network += 1;
                let [_, _, high, low] = network.to_be_bytes();
                let peer = format!("198.18.{high}.{low}:1");
                let call = Call {
                    method: &method,
                    uri,
                    bearer,
                    cookie,
                    body: json!({}),
                    peer: &peer,
                };
                send(&c.app, call).await.0
            };
            let expected = if PUBLIC.contains(&route.as_str()) {
                ask(&uri, None, None).await
            } else {
                401
            };
            for token in [&unbound, &bound] {
                let in_url = format!("{uri}?token={token}");
                for status in [
                    ask(&uri, Some(token), None).await,
                    ask(&in_url, None, None).await,
                    ask(&uri, None, Some(token)).await,
                ] {
                    if status != expected {
                        open_routes.push(format!("{route} -> {status}"));
                    }
                }
            }
        }
    }
    open_routes.dedup();
    assert!(open_routes.is_empty(), "{}", open_routes.join("\n"));

    // Protocols outside the OpenAPI document: a share token is nobody there.
    for (peer, uri) in [
        "/api/me",
        "/api/libraries",
        "/kosync/users/auth",
        "/api/opds",
        "/kobo/TOKEN/v1/library/sync",
        "/rest/ping?f=json&v=1.16.1&c=t&apiKey=TOKEN",
    ]
    .iter()
    .enumerate()
    {
        let ask = async |token: Option<&str>, host: usize| {
            let peer = format!("198.51.{host}.{peer}:1");
            let uri = uri.replace("TOKEN", token.unwrap_or("nope"));
            let call = Call {
                uri: &uri,
                bearer: token,
                peer: &peer,
                ..Call::default()
            };
            send(&c.app, call).await
        };
        assert_eq!(ask(Some(&unbound), 1).await, ask(None, 2).await, "{uri}");
    }

    // The routes a share opens: never by cookie or an unbound URL token, never past the share.
    let id = new_share(&c, Some("narrow"), &[whole(10)]).await;
    let narrow = link_token(&c, id, None).await;
    for route in SHARE.iter().filter(|r| **r != "post /api/share/open") {
        let (method, path) = route.split_once(' ').unwrap();
        // `122` is a track and its file, which the owner sees and `narrow` does not cover.
        let uri = path
            .split('/')
            .map(|s| if s.starts_with('{') { "122" } else { s })
            .collect::<Vec<_>>()
            .join("/");
        let method = method.to_uppercase();
        let in_url = format!("{uri}?token={narrow}");
        let ask = async |uri: &str, bearer: Option<&str>, cookie: Option<&str>| {
            let call = Call {
                method: &method,
                uri,
                bearer,
                cookie,
                body: json!({"mediaFileId": 122}),
                ..Call::default()
            };
            send(&c.app, call).await.0
        };
        assert_eq!(ask(&uri, None, Some(&narrow)).await, 401, "{route}");
        assert_eq!(ask(&in_url, None, None).await, 401, "{route}");
        // The others need an engine to get that far: `stream::tests::share`.
        if method == "GET" && path.contains('{') {
            assert_eq!(ask(&uri, Some(&narrow), None).await, 404, "{route}");
        }
    }
}
