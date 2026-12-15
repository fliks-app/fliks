//! The album preview and the artist's popular list against a fake music provider (`docs/spec/music.md`).
use super::tests::{ARTIST, GROUP, MusicFake, RELEASE};
use crate::sync::MutexExt;
use crate::{auth::testing as session, config::Config, state::AppState};
use axum::{Router, body::Body, http::Request};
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
async fn popular_recordings_carry_the_owned_track(pool: PgPool) {
    let f = fake();
    *f.top.lock_clean() = vec![
        json!({"recordingId": OWNED, "title": "One", "listenCount": 9, "albumExternalId": GROUP}),
        json!({"recordingId": OTHER, "title": "Two", "listenCount": 5, "albumExternalId": GROUP}),
    ];
    let (app, t) = ctx(&pool, f).await;
    let (s, v) = get(&app, &t, "/api/persons/1/discography").await;
    assert_eq!(s, 200, "{v}");
    let p = v["popular"].as_array().unwrap();
    assert_eq!(p.len(), 2);
    assert_eq!(p[0]["track"]["itemId"], 1);
    assert!(p[1]["track"].is_null());
    assert_eq!(p[1]["albumExternalId"], GROUP);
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
async fn the_catalog_artist_lists_its_discography_marked_held_and_its_top_recordings(pool: PgPool) {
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
    *f.top.lock_clean() = vec![json!({"recordingId": OWNED, "title": "One", "listenCount": 9})];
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
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM persons")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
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
