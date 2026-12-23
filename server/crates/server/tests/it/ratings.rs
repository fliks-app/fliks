//! `/api/ratings` (`docs/spec/ratings.md`): one rating per user and target, private, cleared but kept.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SEED: &str = r#"
INSERT INTO users (id, username) VALUES (1, 'a'), (2, 'b');
INSERT INTO libraries (id, name) VALUES (1, 'open'), (2, 'closed');
INSERT INTO library_user_access ("userId", "libraryId") VALUES (1, 1), (2, 1);
INSERT INTO media (id, title, type, "libraryId") VALUES (1, 'Show', 'series', 1), (2, 'Hidden', 'movie', 2);
INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'video');
INSERT INTO item_groups (id, "mediaId", number) VALUES (1, 1, 1);
INSERT INTO items (id, "mediaId", "editionId", "groupId", number) VALUES (1, 1, 1, 1, 1);
"#;

async fn call(app: &Router, token: &str, method: &str, uri: &str, body: Value) -> (u16, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
}

#[sqlx::test(migrations = false)]
async fn a_rating_is_set_changed_and_cleared_at_every_level(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(SEED).execute(&pool).await.unwrap();
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    let (a, b) = (
        session::token(&st, 1, "a").await,
        session::token(&st, 2, "b").await,
    );
    let app = app::router(st, None, "/nonexistent".into(), None);
    let put = async |body: Value| call(&app, &a, "PUT", "/api/ratings", body).await.0;
    let mine = async |token: &str| {
        let (status, rows) = call(&app, token, "GET", "/api/ratings/1", json!({})).await;
        assert_eq!(status, 200, "{rows}");
        rows.as_array()
            .unwrap()
            .iter()
            .map(|r| {
                assert!(r["ratedAt"].is_string(), "{r}");
                json!([r["groupId"], r["itemId"], r["rating"]])
            })
            .collect::<Vec<_>>()
    };
    for body in [
        json!({"mediaId": 1, "rating": 7}),
        json!({"mediaId": 1, "groupId": 1, "rating": 8}),
        json!({"mediaId": 1, "itemId": 1, "rating": 9}),
        json!({"mediaId": 1, "rating": 10}),
    ] {
        assert_eq!(put(body.clone()).await, 200, "{body}");
    }
    assert_eq!(
        mine(&a).await,
        [
            json!([null, null, 10]),
            json!([null, 1, 9]),
            json!([1, null, 8])
        ]
    );
    assert!(mine(&b).await.is_empty(), "private to the user");

    for (body, want) in [
        (json!({"mediaId": 1, "rating": 0}), 400),
        (json!({"mediaId": 1, "rating": 11}), 400),
        (json!({"mediaId": 1, "rating": 5.5}), 400),
        (
            json!({"mediaId": 1, "groupId": 1, "itemId": 1, "rating": 5}),
            400,
        ),
        (json!({"mediaId": 1, "itemId": 99, "rating": 5}), 404),
        (json!({"mediaId": 2, "rating": 5}), 404),
    ] {
        assert_eq!(put(body.clone()).await, want, "{body}");
    }

    let revs = async || -> Vec<(i64, Option<i16>)> {
        sqlx::query_as("SELECT rev, rating FROM user_ratings ORDER BY rev")
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    let before = revs().await;
    assert_eq!(put(json!({"mediaId": 1, "rating": null})).await, 200);
    assert_eq!(
        mine(&a).await,
        [json!([null, 1, 9]), json!([1, null, 8])],
        "cleared"
    );
    let after = revs().await;
    assert_eq!(after.len(), 3, "the cleared row stays");
    assert_eq!(after[2].1, None);
    assert!(after[2].0 > before[2].0, "a change moves to the end");
    assert_eq!(put(json!({"mediaId": 1, "rating": null})).await, 200);
    assert_eq!(revs().await, after, "clearing twice changes nothing");
}
