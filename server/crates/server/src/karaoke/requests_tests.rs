//! A sing request of a user who cannot add media waits for an approver (`karaoke.md` rule 46).
use crate::{
    karaoke,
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
