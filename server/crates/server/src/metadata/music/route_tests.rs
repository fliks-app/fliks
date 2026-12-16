//! The album preview and the artist's popular list against a fake music provider (`docs/spec/music.md`).
use super::tests::{ARTIST, GROUP, MusicFake, RELEASE};
use crate::sync::MutexExt;
use crate::{auth::testing as session, config::Config, state::AppState};
use axum::{Router, body::Body, http::Request};
use fliks_domain::music::discovery::{SimilarArtist, TopTrack};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tower::ServiceExt;

const OWNED: &str = "11111111-1111-4111-8111-111111111111";
const CATALOG: &str = "fliks.sample:cat";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";

async fn ctx(pool: &PgPool, fake: MusicFake) -> (Router, String) {
    ctx_with(pool, fake, None).await
}

/// `extra` is a search-only provider in a plugin namespace.
async fn ctx_with(pool: &PgPool, fake: MusicFake, extra: Option<MusicFake>) -> (Router, String) {
    crate::db::migrate(pool).await.unwrap();
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    st.metadata.add_plugin(Arc::new(fake));
    if let Some(extra) = extra {
        st.plugins.namespaces.edit(|k| {
            k.declare(CATALOG, "Catalog", "^[0-9]+$", "preserve");
        });
        *extra.key.lock_clean() = st.namespaces().parse(CATALOG);
        st.metadata.add_plugin(Arc::new(extra));
    }
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true);
           INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'M', '["album"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
           INSERT INTO persons (id, name) VALUES (1, 'Ana');
           INSERT INTO person_external_ids ("personId", provider, value) VALUES (1, 'musicbrainz', '{ARTIST}');
           INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (10, 'Own', 'album', 1, 'a');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (10, 'album', 'musicbrainz', '{RELEASE}');
           INSERT INTO album_details ("mediaId", "releaseGroupMbid") VALUES (10, '{GROUP}');
           INSERT INTO editions (id, "mediaId", family) VALUES (1, 10, 'audio');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (1, 10, 1, 'One');
           INSERT INTO track_details ("itemId", "mediaId", position, "recordingMbid") VALUES (1, 10, 1, '{OWNED}');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo")
             VALUES (1, 10, 1, '1.flac', 1, 'FLAC', '{{}}');
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 1, 10, 0, 0)"#
    )))
    .execute(pool)
    .await
    .unwrap();
    let t = session::token(&st, 1, "admin").await;
    let app = crate::metadata::router()
        .merge(crate::persons::router())
        .merge(crate::music::router())
        .merge(crate::media::router())
        .with_state(st);
    (app, t)
}

async fn get(app: &Router, t: &str, uri: &str) -> (u16, Value) {
    let req = Request::builder()
        .uri(uri)
        .header("x-fliks-kinds", "album")
        .header("authorization", format!("Bearer {t}"))
        .body(Body::empty())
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

fn fake() -> MusicFake {
    let f = MusicFake::default();
    f.works.lock_clean().insert(
        GROUP.into(),
        json!({"externalId": GROUP, "title": "Alpha", "primaryType": "album", "year": 1999, "mediaType": "album",
               "artists": [{"name": "Ana", "id": ARTIST, "joinPhrase": " & "}]}),
    );
    f.children.lock_clean().insert(
        GROUP.into(),
        vec![json!({"externalId": RELEASE, "title": "Alpha", "country": "FR", "status": "official", "trackCount": 2})],
    );
    f.editions.lock_clean().insert(
        RELEASE.into(),
        json!({"externalId": RELEASE, "releaseGroupId": GROUP, "title": "Alpha", "country": "FR",
               "status": "official", "media": "cd", "trackCount": 2, "tracks": [
            {"title": "One", "discNumber": 1, "position": 1, "number": 1, "durationMs": 100000, "recordingId": OWNED},
            {"title": "Two", "discNumber": 1, "position": 2, "number": 2, "durationMs": 50000, "recordingId": OTHER}]}),
    );
    f
}

#[sqlx::test(migrations = false)]
async fn the_preview_lists_a_release_or_the_one_a_group_picks_and_marks_an_owned_album(
    pool: PgPool,
) {
    let (app, t) = ctx(&pool, fake()).await;
    let (s, v) = get(
        &app,
        &t,
        &format!("/api/metadata/musicbrainz/album/{GROUP}"),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (
            v["title"].as_str(),
            v["trackCount"].as_i64(),
            v["durationMs"].as_i64()
        ),
        (Some("Alpha"), Some(2), Some(150_000))
    );
    assert_eq!(v["release"]["externalId"], RELEASE);
    assert_eq!(v["artists"][0]["externalId"], ARTIST);
    assert_eq!(v["tracks"][1]["recordingId"], OTHER);
    assert_eq!(v["existingMediaId"], 10, "a release of the group is held");
    assert_eq!(v["releaseGroupId"], GROUP);
    let (s, v) = get(
        &app,
        &t,
        &format!("/api/metadata/musicbrainz/album/{RELEASE}"),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v["externalId"].as_str(), v["existingMediaId"].as_i64()),
        (Some(RELEASE), Some(10))
    );
    assert_eq!(v["tracks"].as_array().unwrap().len(), 2);
    let (s, _) = get(&app, &t, "/api/metadata/tmdb/album/x").await;
    assert_eq!(s, 400);
    let missing = "33333333-3333-4333-8333-333333333333";
    let (s, _) = get(
        &app,
        &t,
        &format!("/api/metadata/musicbrainz/album/{missing}"),
    )
    .await;
    assert_eq!(s, 404);
}

#[sqlx::test(migrations = false)]
async fn without_top_recordings_the_owned_tracks_by_popularity_stand_in(pool: PgPool) {
    let (app, t) = ctx(&pool, fake()).await;
    sqlx::raw_sql(
        r#"INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (10, 1, 'artist', 0);
           UPDATE track_details SET popularity = 3 WHERE "itemId" = 1"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_, v) = get(&app, &t, "/api/persons/1/discography").await;
    let p = v["popular"].as_array().unwrap();
    assert_eq!((p.len(), p[0]["title"].as_str()), (1, Some("One")));
    assert_eq!(p[0]["track"]["itemId"], 1);
}

#[sqlx::test(migrations = false)]
async fn the_picker_lists_the_release_a_group_or_a_release_would_be(pool: PgPool) {
    let (app, t) = ctx(&pool, fake()).await;
    for id in [GROUP, RELEASE] {
        let uri =
            format!("/api/music/albums/tracks?provider=musicbrainz&externalId={id}&libraryId=1");
        let (s, v) = get(&app, &t, &uri).await;
        assert_eq!(s, 200, "{v}");
        assert_eq!(v.as_array().unwrap().len(), 2);
        assert_eq!(v[1]["recordingId"], OTHER);
    }
    let uri = format!(
        "/api/music/albums/tracks?provider=musicbrainz&externalId={GROUP}&libraryId=1&recordingId={OTHER}"
    );
    assert_eq!(
        get(&app, &t, &uri).await.0,
        400,
        "the recordings are no longer a parameter"
    );
    let missing = "33333333-3333-4333-8333-333333333333";
    let uri =
        format!("/api/music/albums/tracks?provider=musicbrainz&externalId={missing}&libraryId=1");
    assert_eq!(get(&app, &t, &uri).await.0, 404);
}

#[sqlx::test(migrations = false)]
async fn the_album_detail_lists_its_release_its_versions_and_the_tracks_it_shares(pool: PgPool) {
    let f = fake();
    let deluxe = "44444444-4444-4444-8444-444444444444";
    f.children.lock_clean().insert(
        GROUP.into(),
        vec![
            json!({"externalId": RELEASE, "title": "Alpha", "country": "FR", "status": "official", "trackCount": 2}),
            json!({"externalId": deluxe, "title": "Alpha", "country": "GB", "status": "official",
                   "trackCount": 3, "disambiguation": "Deluxe"}),
        ],
    );
    let (app, t) = ctx(&pool, f).await;
    // A second album that plays the first one's file for the same recording.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (11, 'Deluxe', 'album', 1, 'b');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (11, 'album', 'musicbrainz', '{deluxe}');
           INSERT INTO album_details ("mediaId", "releaseGroupMbid") VALUES (11, '{GROUP}');
           INSERT INTO editions (id, "mediaId", family, "disambiguation") VALUES (2, 11, 'audio', 'Deluxe');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (2, 11, 2, 'One');
           INSERT INTO track_details ("itemId", "mediaId", position, "recordingMbid") VALUES (2, 11, 1, '{OWNED}')"#
    )))
    .execute(&pool)
    .await
    .unwrap();
    let (s, v) = get(&app, &t, "/api/media/10").await;
    assert_eq!(s, 200, "{v}");
    let album = &v["album"];
    assert_eq!(album["releaseGroupId"], GROUP);
    assert_eq!(album["sharedTracks"], 1);
    let versions = album["versions"].as_array().unwrap();
    assert_eq!(
        versions
            .iter()
            .map(|v| (v["releaseId"].as_str().unwrap(), v["mediaId"].as_i64()))
            .collect::<Vec<_>>(),
        [(deluxe, Some(11)), (RELEASE, Some(10))],
        "the held ones with their album, none repeated from the provider"
    );
    let (_, v) = get(&app, &t, "/api/media/11").await;
    let track = &v["album"]["tracks"][0];
    assert_eq!(
        (&track["hasFile"], &track["mediaFileId"]),
        (&json!(true), &json!(1))
    );
}

async fn post(app: &Router, t: &str, uri: &str, body: Value) -> (u16, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("x-fliks-kinds", "album")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {t}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let v = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, v)
}

fn search_only() -> MusicFake {
    let f = MusicFake::default();
    f.no_work.store(true, std::sync::atomic::Ordering::SeqCst);
    *f.targeted.lock_clean() = vec![
        json!({"hitType": "album", "externalId": "5", "title": "Own (Deluxe)", "artists": [{"name": "Ana"}]}),
        json!({"hitType": "artist", "externalId": "7", "name": "Ana", "imageUrl": "https://img.example/a.jpg"}),
        json!({"hitType": "recording", "externalId": "9", "title": "One", "artists": ["Ana"],
               "album": {"externalId": "5", "title": "Own (Deluxe)"}}),
    ];
    f
}

async fn credit_ana(pool: &PgPool) {
    sqlx::raw_sql(
        r#"INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (10, 1, 'artist', 0);
           INSERT INTO item_credits ("itemId", "personId", role, position) VALUES (1, 1, 'artist', 0)"#,
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn the_music_search_answers_the_library_and_one_catalog_call_with_marks_by_title(
    pool: PgPool,
) {
    let (app, t) = ctx_with(&pool, fake(), Some(search_only())).await;
    credit_ana(&pool).await;
    let (s, v) = get(&app, &t, "/api/music/search?q=own").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["library"]["albums"][0]["id"], 10);
    assert!(v["library"]["artists"].is_array() && v["library"]["tracks"].is_array());
    assert_eq!(v["catalogFailed"], false);
    assert_eq!(v["provider"], CATALOG);
    let c = &v["catalog"];
    assert_eq!(
        (
            c["albums"][0]["resolve"].as_bool(),
            c["albums"][0]["existingMediaId"].as_i64()
        ),
        (Some(true), Some(10))
    );
    assert_eq!(c["artists"][0]["personId"], 1);
    assert!(c["artists"][0]["imageUrl"].is_string());
    let (hit, stats) = (&c["albums"][0], &v["library"]["albums"][0]["episodeStats"]);
    assert!(
        hit["trackCount"].is_i64() && hit["ownedTrackCount"].is_i64(),
        "{hit}"
    );
    assert_eq!(
        (
            stats["totalEpisodes"].clone(),
            stats["downloadedEpisodes"].clone()
        ),
        (hit["trackCount"].clone(), hit["ownedTrackCount"].clone()),
        "one definition for both"
    );
    assert_eq!(
        (
            c["recordings"][0]["trackId"].as_i64(),
            c["recordings"][0]["state"].as_str()
        ),
        (Some(1), Some("owned"))
    );
    let (_, v) = get(&app, &t, "/api/music/search?q=own&catalog=0").await;
    assert_eq!(
        v["catalog"],
        json!({"albums": [], "artists": [], "recordings": []})
    );
    assert_eq!(v["library"]["albums"][0]["id"], 10);
}

#[sqlx::test(migrations = false)]
async fn resolve_moves_a_search_only_hit_to_the_namespace_that_serves_the_page(pool: PgPool) {
    let f = fake();
    *f.found.lock_clean() = vec![
        json!({"externalId": GROUP, "title": "Own", "mediaType": "album", "artists": [{"name": "Ana"}]}),
    ];
    let (app, t) = ctx_with(&pool, f, Some(search_only())).await;
    let body = |kind: &str, title: &str| json!({"kind": kind, "provider": CATALOG, "externalId": "5", "title": title, "artist": "Ana"});
    let (s, v) = post(
        &app,
        &t,
        "/api/music/resolve",
        body("album", "Own (Deluxe)"),
    )
    .await;
    assert_eq!(
        (s, &v),
        (
            200,
            &json!({"provider": "musicbrainz", "externalId": GROUP})
        ),
        "{v}"
    );
    let (s, v) = post(&app, &t, "/api/music/resolve", body("album", "Nothing")).await;
    assert_eq!((s, v["message"].as_str()), (404, Some("Not found")));
    let (s, _) = post(&app, &t, "/api/music/resolve", body("sing", "Own")).await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn the_catalog_artist_lists_its_discography_marked_held_and_its_top_tracks(pool: PgPool) {
    let single = "6c1e4f20-b4a2-4a53-9d0e-5a1c1f7a2b01";
    let f = fake();
    *f.person.lock_clean() = Some(crate::metadata::PersonDetails {
        name: Some("Ana".into()),
        biography: Some("Bio".into()),
        sort_name: Some("Ana".into()),
        ..Default::default()
    });
    *f.albums.lock_clean() = vec![
        json!({"externalId": GROUP, "title": "Alpha", "primaryType": "album", "firstReleaseDate": "1999-05-01"}),
        json!({"externalId": single, "title": "Beta", "primaryType": "single", "firstReleaseDate": "2001"}),
    ];
    *f.top_tracks.lock_clean() = Some(vec![TopTrack {
        title: "One".into(),
        recording_id: Some(OWNED.into()),
        isrc: None,
        external_id: None,
        duration_ms: None,
        album_title: Some("Alpha".into()),
        cover_url: None,
        listen_count: Some(9),
    }]);
    let (app, t) = ctx(&pool, f).await;
    let uri = format!("/api/metadata/musicbrainz/artist/{ARTIST}");
    let (s, v) = get(&app, &t, &uri).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (
            v["artist"]["name"].as_str(),
            v["artist"]["personId"].as_i64()
        ),
        (Some("Ana"), Some(1))
    );
    assert!(v["albums"].is_null() && v["popular"].is_null());
    let (s, v) = get(&app, &t, &format!("{uri}/discography")).await;
    assert_eq!(s, 200, "{v}");
    assert!(v["artist"].is_null());
    let al = v["albums"].as_array().unwrap();
    assert_eq!(al.len(), 2);
    assert_eq!(
        (al[0]["externalId"].as_str(), al[0]["owned"].as_bool()),
        (Some(single), Some(false))
    );
    assert!(al[0]["mediaId"].is_null());
    assert_eq!(
        (
            al[1]["mediaId"].as_i64(),
            al[1]["owned"].as_bool(),
            al[1]["releaseGroupId"].as_str()
        ),
        (Some(10), Some(true), Some(GROUP))
    );
    assert_eq!(v["popular"][0]["track"]["itemId"], 1);
    assert_eq!(v["popular"][0]["albumExternalId"], GROUP);
    assert_eq!(v["popular"][0]["resolve"], false);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM persons")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    let (s, _) = get(&app, &t, "/api/metadata/tmdb/artist/1/discography").await;
    assert_eq!(s, 400);
    let (s, _) = get(&app, &t, "/api/metadata/tmdb/artist/1").await;
    assert_eq!(s, 400);
    let (s, _) = get(&app, &t, "/api/metadata/musicbrainz/artist/nope").await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn the_catalog_artist_is_a_404_when_the_provider_does_not_know_it(pool: PgPool) {
    let (app, t) = ctx(&pool, fake()).await;
    let missing = "33333333-3333-4333-8333-333333333333";
    let (s, _) = get(
        &app,
        &t,
        &format!("/api/metadata/musicbrainz/artist/{missing}"),
    )
    .await;
    assert_eq!(s, 404);
}

#[sqlx::test(migrations = false)]
async fn the_catalog_person_refuses_a_provider_it_does_not_serve_and_an_author_without_a_name(
    pool: PgPool,
) {
    let (app, t) = ctx(&pool, fake()).await;
    for uri in [
        format!("/api/metadata/musicbrainz/person/{ARTIST}"),
        "/api/metadata/openlibrary/person/OL1A".to_owned(),
    ] {
        assert_eq!(get(&app, &t, &uri).await.0, 400, "{uri}");
    }
}

fn only(hits: Vec<Value>) -> MusicFake {
    let f = search_only();
    *f.targeted.lock_clean() = hits;
    f
}

fn album_hit(id: &str, title: &str, artists: Value) -> Value {
    let artists: Vec<Value> = artists
        .as_array()
        .unwrap()
        .iter()
        .map(|n| json!({"name": n}))
        .collect();
    json!({"hitType": "album", "externalId": id, "title": title, "artists": artists})
}

async fn bob_token(pool: &PgPool) -> String {
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["media.read"]', false);
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (2, 'bob', false, 1)"#,
    )
        .execute(pool)
        .await
        .unwrap();
    session::token(&st, 2, "bob").await
}

#[sqlx::test(migrations = false)]
async fn marks_need_the_artist_and_prefer_the_exact_title(pool: PgPool) {
    let hits = vec![
        album_hit("1", "Own", json!(["Ana"])),
        album_hit("2", "Own", json!(["Zed"])),
        album_hit("3", "Own", json!([])),
        album_hit("4", "Own (Deluxe)", json!(["Ana"])),
        album_hit("5", "Strasse", json!(["Ana"])),
        json!({"hitType": "recording", "externalId": "6", "title": "One", "artists": ["Zed"],
               "album": {"externalId": "1", "title": "Own"}}),
        json!({"hitType": "recording", "externalId": "7", "title": "One", "artists": [],
               "album": {"externalId": "1", "title": "Own"}}),
        json!({"hitType": "artist", "externalId": "8", "name": "Bjork"}),
    ];
    let (app, t) = ctx_with(&pool, fake(), Some(only(hits))).await;
    credit_ana(&pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES
             (11, 'Own (Deluxe)', 'album', 1, 'b'), (12, 'Straße', 'album', 1, 'c');
           INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (11, 1, 'artist', 0), (12, 1, 'artist', 0);
           INSERT INTO persons (id, name) VALUES (2, 'Björk');
           INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (12, 2, 'artist', 1)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (s, v) = get(&app, &t, "/api/music/search?q=own").await;
    assert_eq!(s, 200, "{v}");
    let c = &v["catalog"];
    let marks: Vec<_> = c["albums"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["existingMediaId"].as_i64())
        .collect();
    assert_eq!(marks, [Some(10), None, None, Some(11), Some(12)]);
    let tracks: Vec<_> = c["recordings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["trackId"].as_i64())
        .collect();
    assert_eq!(tracks, [None, None]);
    assert_eq!(c["artists"][0]["personId"], 2);
}

#[sqlx::test(migrations = false)]
async fn a_user_without_the_library_gets_no_marks(pool: PgPool) {
    let hits = vec![album_hit("1", "Own", json!(["Ana"]))];
    let (app, _) = ctx_with(&pool, fake(), Some(only(hits))).await;
    credit_ana(&pool).await;
    let t = bob_token(&pool).await;
    let (s, v) = get(&app, &t, "/api/music/search?q=own").await;
    assert_eq!(s, 200, "{v}");
    assert!(
        v["catalog"]["albums"][0]["existingMediaId"].is_null(),
        "{v}"
    );
}

#[sqlx::test(migrations = false)]
async fn resolve_prefers_the_recording_on_the_named_album_and_checks_the_id(pool: PgPool) {
    let f = fake();
    let rec = |id: &str, album: &str, title: &str| {
        json!({"externalId": id, "title": "One", "artists": ["Ana"], "hitType": "recording",
               "album": {"externalId": album, "title": title, "primaryType": "album"}})
    };
    *f.targeted.lock_clean() = vec![
        rec(
            "44444444-4444-4444-8444-444444444441",
            "55555555-5555-4555-8555-555555555551",
            "Compilation",
        ),
        rec(
            "44444444-4444-4444-8444-444444444442",
            "55555555-5555-4555-8555-555555555552",
            "Alpha",
        ),
    ];
    let (app, t) = ctx_with(&pool, f, Some(search_only())).await;
    let body = |album: Value, id: &str| json!({"kind": "recording", "provider": CATALOG, "externalId": id, "title": "One", "artist": "Ana", "album": album});
    let (s, v) = post(
        &app,
        &t,
        "/api/music/resolve",
        body(json!({"title": "Alpha", "primaryType": "album"}), "9"),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["externalId"], "44444444-4444-4444-8444-444444444442",
        "{v}"
    );
    assert_eq!(v["album"]["title"], "Alpha", "{v}");
    let (s, _) = post(&app, &t, "/api/music/resolve", body(json!(null), "nope")).await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn kinds_skip_the_buckets_not_asked(pool: PgPool) {
    let (app, t) = ctx_with(&pool, fake(), Some(search_only())).await;
    credit_ana(&pool).await;
    let (s, v) = get(&app, &t, "/api/music/search?q=own&kinds=tracks").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["library"]["albums"], json!([]));
    assert_eq!(v["library"]["artists"], json!([]));
    assert!(
        !v["library"]["tracks"].as_array().unwrap().is_empty(),
        "{v}"
    );
    let c = &v["catalog"];
    assert_eq!(
        (
            c["albums"].as_array().unwrap().len(),
            c["artists"].as_array().unwrap().len()
        ),
        (0, 0)
    );
    assert_eq!(c["recordings"].as_array().unwrap().len(), 1);
}

#[sqlx::test(migrations = false)]
async fn without_a_music_search_provider_only_the_asked_walks_run(pool: PgPool) {
    let f = fake();
    *f.found.lock_clean() = vec![
        json!({"externalId": GROUP, "title": "Own", "mediaType": "album", "artists": [{"name": "Ana"}]}),
    ];
    let (app, t) = ctx_with(&pool, f, None).await;
    let (s, v) = get(&app, &t, "/api/music/search?q=own&kinds=tracks").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["catalog"]["albums"], json!([]), "{v}");
    let (_, v) = get(&app, &t, "/api/music/search?q=own&kinds=albums").await;
    assert_eq!(v["catalog"]["albums"][0]["externalId"], GROUP, "{v}");
}

fn neighbours() -> Vec<SimilarArtist> {
    vec![
        SimilarArtist {
            name: "Mbid Neighbour".into(),
            mbid: Some(OTHER.into()),
            external_id: None,
            image_url: None,
            score: Some(0.9),
        },
        SimilarArtist {
            name: "Id Neighbour".into(),
            mbid: None,
            external_id: Some("x9".into()),
            image_url: None,
            score: None,
        },
    ]
}

fn named_fake() -> MusicFake {
    let f = fake();
    *f.person.lock_clean() = Some(crate::metadata::PersonDetails {
        name: Some("Ana".into()),
        ..Default::default()
    });
    f
}

#[sqlx::test(migrations = false)]
async fn similar_artists_resolve_unless_they_carry_a_musicbrainz_id(pool: PgPool) {
    let f = named_fake();
    *f.similar.lock_clean() = Some(neighbours());
    let (app, t) = ctx(&pool, f).await;
    let (s, v) = get(
        &app,
        &t,
        &format!("/api/metadata/musicbrainz/artist/{ARTIST}/similar"),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let l = v.as_array().unwrap();
    assert_eq!(
        (
            l[0]["provider"].as_str(),
            l[0]["externalId"].as_str(),
            l[0]["resolve"].as_bool()
        ),
        (Some("musicbrainz"), Some(OTHER), Some(false))
    );
    assert_eq!(
        (l[1]["externalId"].as_str(), l[1]["resolve"].as_bool()),
        (Some("x9"), Some(true))
    );
    let (s, _) = get(&app, &t, "/api/metadata/musicbrainz/artist/nope/similar").await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn a_similar_artist_with_no_id_held_is_marked_by_name(pool: PgPool) {
    let f = named_fake();
    *f.similar.lock_clean() = Some(vec![SimilarArtist {
        name: "ana".into(),
        mbid: None,
        external_id: Some("x9".into()),
        image_url: None,
        score: None,
    }]);
    let (app, t) = ctx(&pool, f).await;
    credit_ana(&pool).await;
    let uri = format!("/api/metadata/musicbrainz/artist/{ARTIST}/similar");
    let (s, v) = get(&app, &t, &uri).await;
    assert_eq!((s, &v[0]["personId"]), (200, &json!(1)), "{v}");
}

#[sqlx::test(migrations = false)]
async fn without_a_discovery_provider_the_sections_are_empty(pool: PgPool) {
    let (app, t) = ctx(&pool, named_fake()).await;
    let uri = format!("/api/metadata/musicbrainz/artist/{ARTIST}");
    let (s, v) = get(&app, &t, &format!("{uri}/similar")).await;
    assert_eq!((s, v), (200, json!([])));
    let (s, v) = get(&app, &t, &format!("{uri}/discography")).await;
    assert_eq!((s, &v["popular"]), (200, &json!([])));
}

#[sqlx::test(migrations = false)]
async fn a_failing_discovery_provider_leaves_the_sections_empty(pool: PgPool) {
    let f = named_fake();
    *f.similar.lock_clean() = Some(neighbours());
    *f.top_tracks.lock_clean() = Some(vec![]);
    f.discovery_down
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (app, t) = ctx(&pool, f).await;
    let uri = format!("/api/metadata/musicbrainz/artist/{ARTIST}");
    let (s, v) = get(&app, &t, &format!("{uri}/similar")).await;
    assert_eq!((s, v), (200, json!([])));
    let (s, v) = get(&app, &t, &format!("{uri}/discography")).await;
    assert_eq!((s, &v["popular"]), (200, &json!([])));
}

#[sqlx::test(migrations = false)]
async fn a_top_track_without_a_recording_id_is_resolved_at_click(pool: PgPool) {
    let f = named_fake();
    *f.top_tracks.lock_clean() = Some(vec![TopTrack {
        title: "Elsewhere".into(),
        recording_id: None,
        isrc: None,
        external_id: Some("t7".into()),
        duration_ms: None,
        album_title: None,
        cover_url: None,
        listen_count: None,
    }]);
    let (app, t) = ctx(&pool, f).await;
    let (_, v) = get(
        &app,
        &t,
        &format!("/api/metadata/musicbrainz/artist/{ARTIST}/discography"),
    )
    .await;
    let p = &v["popular"][0];
    assert_eq!(
        (
            p["resolve"].as_bool(),
            p["externalId"].as_str(),
            p["provider"].as_str(),
            p["recordingId"].is_null()
        ),
        (Some(true), Some("t7"), Some("musicbrainz"), true)
    );
}

#[sqlx::test(migrations = false)]
async fn no_trends_without_a_discovery_provider(pool: PgPool) {
    let (app, t) = ctx(&pool, fake()).await;
    let (_, v) = get(&app, &t, "/api/metadata/trending/album").await;
    assert_eq!(v, json!([]));
}

#[sqlx::test(migrations = false)]
async fn trends_come_from_a_discovery_provider(pool: PgPool) {
    let f = fake();
    *f.trends.lock_clean() = Some(vec![
        json!({"externalId": GROUP, "title": "Alpha", "primaryType": "album"}),
    ]);
    let (app, t) = ctx(&pool, f).await;
    let (s, v) = get(&app, &t, "/api/metadata/trending/album").await;
    assert_eq!((s, v.as_array().map(Vec::len)), (200, Some(1)), "{v}");
}

#[sqlx::test(migrations = false)]
async fn the_popularity_a_provider_gives_is_stored_on_the_tracks(pool: PgPool) {
    let _ = ctx(&pool, fake()).await;
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    let f = MusicFake::default();
    *f.popularity.lock_clean() = Some(vec![Some(42.0)]);
    st.metadata.add_plugin(Arc::new(f));
    super::discovery::fill_popularity(&st, 10).await;
    let got: Option<f64> =
        sqlx::query_scalar(r#"SELECT popularity FROM track_details WHERE "itemId" = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(got, Some(42.0));
}

#[sqlx::test(migrations = false)]
async fn the_popularity_migration_rescales_smart_rule_bounds(pool: PgPool) {
    let _ = ctx(&pool, fake()).await;
    sqlx::raw_sql(
        r#"INSERT INTO playlists (id, name, "ownerId", rules) VALUES (7, 'Smart', 1,
             '{"match":"all","criteria":[{"type":"favourite","value":true},
               {"type":"popularity","min":9,"max":null},{"type":"popularity","max":99999999}],
               "sort":{"by":"title","descending":false},"limit":null}')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../../migrations/1789000001530_music-popularity-scale.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    let c: Value = sqlx::query_scalar(r#"SELECT rules->'criteria' FROM playlists WHERE id = 7"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(c[0], json!({"type": "favourite", "value": true}));
    assert_eq!(c[1]["min"], json!(12.5), "12.5 * log10(10)");
    assert!(c[1]["max"].is_null());
    assert_eq!(c[2]["max"].as_f64(), Some(100.0));
}

#[sqlx::test(migrations = false)]
async fn the_admin_switches_a_discovery_provider_off(pool: PgPool) {
    let f = named_fake();
    *f.similar.lock_clean() = Some(neighbours());
    let (app, t) = ctx(&pool, f).await;
    let uri = format!("/api/metadata/musicbrainz/artist/{ARTIST}/similar");
    let (_, v) = get(&app, &t, &uri).await;
    assert_eq!(v.as_array().map(Vec::len), Some(2));
    sqlx::query(
        r#"INSERT INTO app_settings (key, value) VALUES ('music.discovery_disabled', '["musicbrainz"]')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_, v) = get(&app, &t, &uri).await;
    assert_eq!(v, json!([]));
}
