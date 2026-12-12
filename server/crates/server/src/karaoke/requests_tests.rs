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
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("request {id} never reached the state");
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
