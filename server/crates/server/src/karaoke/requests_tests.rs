//! A sing request of a user who cannot add media waits for an approver (`karaoke.md` rule 46).
use crate::{
    karaoke,
    karaoke::requests,
    metadata::music::tests::{GROUP, RELEASE},
    requests::track_tests::ctx,
};
use axum::{Router, body::Body, http::Request};
use serde_json::{Value, json};
use std::time::Duration;
use tower::ServiceExt;

const ONE: &str = "11111111-1111-4111-8111-111111111111";

async fn call(app: &Router, tok: &str, method: &str, uri: &str, body: Value) -> (u16, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {tok}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let b = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&b).unwrap_or_default())
}

async fn row(app: &Router, tok: &str, id: i64, until: impl Fn(&Value) -> bool) -> Value {
    let mut last = Value::Null;
    for _ in 0..150 {
        let (_, list) = call(app, tok, "GET", "/api/karaoke/requests", json!(null)).await;
        let r = list["data"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["id"] == id))
            .cloned()
            .unwrap_or_default();
        if until(&r) {
            return r;
        }
        last = r;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("request {id} never reached the state: {last}");
}

#[sqlx::test(migrations = false)]
async fn a_catalog_hit_without_media_create_waits_for_approval_then_goes_on(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    sqlx::query("INSERT INTO app_settings (key, value) VALUES ('karaoke.enabled', 'true')")
        .execute(&c.pool)
        .await
        .unwrap();
    let app = c
        .app
        .clone()
        .merge(karaoke::router().with_state(c.st.clone()));
    let hit = json!({"provider": "musicbrainz", "externalId": ONE, "albumExternalId": GROUP,
                     "releaseId": RELEASE, "title": "One"});
    let (s, made) = call(&app, &c.user, "POST", "/api/karaoke/requests", hit).await;
    assert_eq!(s, 202, "{made}");
    let id = made["id"].as_i64().unwrap();
    let waiting = row(&app, &c.user, id, |r| r["state"] == "approval").await;
    let approval = waiting["approvalId"].as_i64().expect("the request's id");
    let (s, _) = call(
        &app,
        &c.admin,
        "POST",
        &format!("/api/requests/{approval}/approve"),
        json!({}),
    )
    .await;
    assert_eq!(s, 201);
    let after = row(&app, &c.user, id, |r| r["itemId"].is_i64()).await;
    assert!(
        after["itemId"].is_i64(),
        "the approved track is found: {after}"
    );
}

#[sqlx::test(migrations = false)]
async fn a_library_track_without_a_file_waits_for_approval_like_a_catalog_hit(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO app_settings (key, value) VALUES ('karaoke.enabled', 'true');
           INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (910, 'Alpha', 1999, 'album', 1, 'a');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (910, 'album', 'musicbrainz', '5b11f4ce-a62d-471e-81fc-a69a8278c7da');
           INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (910, 910, 'audio', 1, 1);
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (911, 910, 910, 'One');
           UPDATE items SET monitored = false WHERE id = 911;
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "recordingMbid") VALUES (911, 910, 1, 1, '11111111-1111-4111-8111-111111111111');"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let app = c
        .app
        .clone()
        .merge(karaoke::router().with_state(c.st.clone()));
    let (s, made) = call(
        &app,
        &c.user,
        "POST",
        "/api/karaoke/requests",
        json!({"itemId": 911}),
    )
    .await;
    assert_eq!(s, 202, "{made}");
    let id = made["id"].as_i64().unwrap();
    let waiting = row(&app, &c.user, id, |r| r["state"] == "approval").await;
    assert!(waiting["approvalId"].is_i64(), "{waiting}");
}

#[sqlx::test(migrations = false)]
async fn a_pending_request_that_covers_the_recording_is_the_one_to_wait_on(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    let app = c.app.clone();
    let body = json!({"mediaType": "album", "externalId": GROUP, "title": "Alpha", "recordings": [ONE],
                      "wants": [{"family": "audio", "qualityProfileId": 1}]});
    let (s, made) = call(&app, &c.user, "POST", "/api/requests", body).await;
    assert_eq!(s, 201, "{made}");
    let key = crate::requests::TitleKey {
        media_type: fliks_domain::media::kind::MediaKind::Album,
        provider: fliks_domain::external_id::Namespace::MUSICBRAINZ,
        external_id: GROUP.into(),
    };
    let found = crate::requests::flow::pending_cover(&c.st, &key, ONE).await;
    assert_eq!(found.unwrap(), made["id"].as_i64().map(|i| i as i32));
    let other =
        crate::requests::flow::pending_cover(&c.st, &key, "22222222-2222-4222-8222-222222222222")
            .await;
    assert_eq!(other.unwrap(), None);
}

#[sqlx::test(migrations = false)]
async fn a_pending_request_on_another_id_of_the_album_is_adopted(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (910, 'Alpha', 1999, 'album', 1, 'a');
           INSERT INTO album_details ("mediaId", "primaryType", "releaseGroupMbid") VALUES (910, 'album', '5b11f4ce-a62d-471e-81fc-a69a8278c7da');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (910, 'album', 'musicbrainz', 'b10bbbfc-cf9e-42e0-be17-e2c3e1d2600d');"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let body = json!({"mediaType": "album", "externalId": GROUP, "title": "Alpha", "recordings": [ONE],
                      "wants": [{"family": "audio", "qualityProfileId": 1}]});
    let (s, made) = call(&c.app, &c.user, "POST", "/api/requests", body).await;
    assert_eq!(s, 201, "{made}");
    let release = crate::requests::TitleKey {
        media_type: fliks_domain::media::kind::MediaKind::Album,
        provider: fliks_domain::external_id::Namespace::MUSICBRAINZ,
        external_id: RELEASE.into(),
    };
    let found = crate::requests::flow::pending_cover(&c.st, &release, ONE).await;
    assert_eq!(found.unwrap(), made["id"].as_i64().map(|i| i as i32));
}

#[sqlx::test(migrations = false)]
async fn a_failed_transfer_older_than_the_request_does_not_end_it(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (910, 'Alpha', 1999, 'album', 1, 'a');
           INSERT INTO acquisition_queue ("pluginId", "ref", "mediaId", "itemIds", "sourceId", "sourceName", title, quality,
             method, state, "updatedAt") VALUES ('p', 'old', 910, NULL, 's', 'S', 't', 'FLAC', 'manual', 'import_failed',
             now() - interval '1 day')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let start = chrono::Utc::now() - chrono::Duration::minutes(1);
    assert!(
        requests::transfer(&c.st, 910, 911, start)
            .await
            .unwrap()
            .is_none()
    );
    sqlx::query(r#"UPDATE acquisition_queue SET "updatedAt" = now()"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let hit = requests::transfer(&c.st, 910, 911, start).await.unwrap();
    assert_eq!(hit.map(|t| t.0).as_deref(), Some("import_failed"));
}

#[sqlx::test(migrations = false)]
async fn a_transfer_of_the_whole_album_or_the_track_covers_it_but_not_another_track(
    pool: sqlx::PgPool,
) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (91, 'L91', '["album"]');
           INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (910, 'Sample Album', 1973, 'album', 91, 'a');
           INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (910, 910, 'audio', 2, 1);
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (911, 910, 910, 'A'), (912, 910, 910, 'B');"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let since = chrono::Utc::now() - chrono::Duration::minutes(1);
    let held = |ids: Option<Vec<i32>>| {
        sqlx::query(
            r#"INSERT INTO acquisition_queue ("pluginId", "ref", "mediaId", "itemIds", "sourceId", "sourceName",
                 title, quality, method, state) VALUES ('p', 'r', 910, $1, 's', 'S', 't', 'FLAC', 'manual', 'active')"#,
        )
        .bind(ids)
        .execute(&c.pool)
    };
    let probe = |item| requests::transfer(&c.st, 910, item, since);
    held(Some(vec![911])).await.unwrap();
    assert!(probe(911).await.unwrap().is_some());
    assert!(probe(912).await.unwrap().is_none());
    sqlx::query("DELETE FROM acquisition_queue")
        .execute(&c.pool)
        .await
        .unwrap();
    held(None).await.unwrap();
    assert!(probe(912).await.unwrap().is_some());
}

const TWO: &str = "22222222-2222-4222-8222-222222222222";

/// An album whose track Two is on disk and track One (recording `ONE`) is missing and unmonitored.
async fn half_held_album(c: &crate::requests::track_tests::Ctx, release_id: bool) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO app_settings (key, value) VALUES ('karaoke.enabled', 'true');
           INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (910, 'Alpha', 1999, 'album', 1, 'a');
           INSERT INTO album_details ("mediaId", "primaryType", "releaseGroupMbid") VALUES (910, 'album', '{GROUP}');
           {ids}
           INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (910, 910, 'audio', 2, 1);
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (911, 910, 910, 'One'), (912, 910, 910, 'Two');
           UPDATE items SET monitored = false WHERE id = 911;
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "recordingMbid") VALUES
             (911, 910, 1, 1, '{ONE}'), (912, 910, 1, 2, '{TWO}');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality) VALUES (910, 910, (SELECT min(id) FROM library_folders), '2.flac', 1, 'FLAC');
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (912, 910, 910, 0, 0);"#,
        ids = if release_id {
            format!(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (910, 'album', 'musicbrainz', '{RELEASE}');"#)
        } else {
            String::new()
        },
    )))
    .execute(&c.pool)
    .await
    .unwrap();
}

/// The request waits for an approver, and nothing was grabbed meanwhile.
async fn assert_waits_for_approval(c: &crate::requests::track_tests::Ctx, app: &Router, id: i64) {
    let waiting = row(app, &c.user, id, |r| r["state"] == "approval").await;
    assert!(waiting["approvalId"].is_i64(), "{waiting}");
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM acquisition_queue")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(queued, 0);
}

fn sing(c: &crate::requests::track_tests::Ctx) -> Router {
    c.app
        .clone()
        .merge(karaoke::router().with_state(c.st.clone()))
}

#[sqlx::test(migrations = false)]
async fn a_missing_track_of_an_album_holding_a_file_still_needs_approval(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    half_held_album(&c, true).await;
    let app = sing(&c);
    let (s, made) = call(
        &app,
        &c.user,
        "POST",
        "/api/karaoke/requests",
        json!({"itemId": 911}),
    )
    .await;
    assert_eq!(s, 202, "{made}");
    assert_waits_for_approval(&c, &app, made["id"].as_i64().unwrap()).await;
}

#[sqlx::test(migrations = false)]
async fn a_catalog_hit_of_such_a_track_needs_approval_too(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    half_held_album(&c, true).await;
    let app = sing(&c);
    let hit = json!({"provider": "musicbrainz", "externalId": ONE, "albumExternalId": GROUP,
                     "releaseId": RELEASE, "title": "One"});
    let (s, made) = call(&app, &c.user, "POST", "/api/karaoke/requests", hit).await;
    assert_eq!(s, 202, "{made}");
    assert_waits_for_approval(&c, &app, made["id"].as_i64().unwrap()).await;
}

#[sqlx::test(migrations = false)]
async fn an_album_known_by_its_release_group_alone_is_requested_too(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    half_held_album(&c, false).await;
    let app = sing(&c);
    let (s, made) = call(
        &app,
        &c.user,
        "POST",
        "/api/karaoke/requests",
        json!({"itemId": 911}),
    )
    .await;
    assert_eq!(s, 202, "{made}");
    assert_waits_for_approval(&c, &app, made["id"].as_i64().unwrap()).await;
}

#[sqlx::test(migrations = false)]
async fn an_own_pending_request_in_another_library_still_waits_for_approval(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    half_held_album(&c, true).await;
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (2, 'Music 2', '["album"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (2, '/m/two');
           INSERT INTO library_user_access ("libraryId", "userId") VALUES (2, 2);"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let app = sing(&c);
    let body = json!({"mediaType": "album", "externalId": GROUP, "title": "Alpha", "recordings": [ONE],
                      "libraryId": 1, "wants": [{"family": "audio", "qualityProfileId": 1}]});
    let (s, made) = call(&app, &c.user, "POST", "/api/requests", body).await;
    assert_eq!(s, 201, "{made}");
    let hit = json!({"provider": "musicbrainz", "externalId": ONE, "albumExternalId": GROUP,
                     "releaseId": RELEASE, "title": "One", "libraryId": 2});
    let (s, made) = call(&app, &c.user, "POST", "/api/karaoke/requests", hit).await;
    assert_eq!(s, 202, "{made}");
    assert_waits_for_approval(&c, &app, made["id"].as_i64().unwrap()).await;
}

#[sqlx::test(migrations = false)]
async fn a_requester_disabled_during_the_approval_wait_does_not_go_on(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    half_held_album(&c, true).await;
    let app = sing(&c);
    let (_, made) = call(
        &app,
        &c.user,
        "POST",
        "/api/karaoke/requests",
        json!({"itemId": 911}),
    )
    .await;
    let id = made["id"].as_i64().unwrap();
    let waiting = row(&app, &c.user, id, |r| r["state"] == "approval").await;
    sqlx::query("UPDATE users SET enabled = false WHERE id = 2")
        .execute(&c.pool)
        .await
        .unwrap();
    let approval = waiting["approvalId"].as_i64().unwrap();
    let (s, _) = call(
        &app,
        &c.admin,
        "POST",
        &format!("/api/requests/{approval}/approve"),
        json!({}),
    )
    .await;
    assert_eq!(s, 201);
    let state: String = {
        let mut state = String::new();
        for _ in 0..100 {
            state = sqlx::query_scalar("SELECT state::text FROM tasks WHERE id = $1")
                .bind(id)
                .fetch_one(&c.pool)
                .await
                .unwrap();
            if state == "failed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        state
    };
    assert_eq!(state, "failed");
}

#[sqlx::test(migrations = false)]
async fn approving_a_sing_track_request_starts_no_search_of_its_own(pool: sqlx::PgPool) {
    let c = ctx(pool).await;
    half_held_album(&c, true).await;
    let app = sing(&c);
    let mut events = c.st.hub.subscribe();
    let (_, made) = call(
        &app,
        &c.user,
        "POST",
        "/api/karaoke/requests",
        json!({"itemId": 911}),
    )
    .await;
    let waiting = row(&app, &c.user, made["id"].as_i64().unwrap(), |r| {
        r["state"] == "approval"
    })
    .await;
    let approval = waiting["approvalId"].as_i64().unwrap();
    let (s, _) = call(
        &app,
        &c.admin,
        "POST",
        &format!("/api/requests/{approval}/approve"),
        json!({}),
    )
    .await;
    assert_eq!(s, 201);
    while let Ok(e) = events.try_recv() {
        if let crate::events::Bus::Domain(crate::events::DomainEvent::MediaAcquisitionRequested {
            reason,
            ..
        }) = &*e
        {
            assert_ne!(reason, "request-approved");
        }
    }
}
