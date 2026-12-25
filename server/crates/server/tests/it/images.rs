//! Enforcement of image keys: the grace, its counts, rotation and the audiobook id reset (`docs/spec/images.md`).
use crate::{
    fakes::{Images, jpeg},
    session,
};
use axum::{Router, body::Body, http::Request};
use fliks_server::{
    app,
    config::Config,
    images::paths::{Size, Target, Variant},
    paths::data_dir,
    state::AppState,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    st: AppState,
    admin: String,
    plain: String,
    pool: PgPool,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let mut tokens = vec![];
    for (name, admin) in [("admin", true), ("plain", false)] {
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "isAdmin") VALUES ($1, $2) RETURNING id"#,
        )
        .bind(name)
        .bind(admin)
        .fetch_one(&pool)
        .await
        .unwrap();
        tokens.push(session::token(&st, id, name).await);
    }
    Ctx {
        app: app::router(st.clone(), None, "/nonexistent".into(), None),
        st,
        plain: tokens.pop().unwrap(),
        admin: tokens.pop().unwrap(),
        pool,
    }
}

async fn get(app: &Router, uri: &str, headers: &[(&str, &str)]) -> u16 {
    let mut r = Request::get(uri);
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    app.clone()
        .oneshot(r.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
        .as_u16()
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Value,
) -> (u16, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let req = req
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// A stored poster, removed when dropped.
struct Poster(Target);

impl Poster {
    fn new(id: i32) -> Self {
        let t = Target::media(id, Variant::Poster);
        let f = t.file(data_dir(), Size::Full);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, jpeg()).unwrap();
        Self(t)
    }
}

impl Drop for Poster {
    fn drop(&mut self) {
        std::fs::remove_file(self.0.file(data_dir(), Size::Full)).ok();
    }
}

async fn grace(c: &Ctx, until: &str) {
    sqlx::query(
        r#"INSERT INTO app_settings ("key", "value") VALUES ('images.keyless_until', $1)
           ON CONFLICT ("key") DO UPDATE SET "value" = EXCLUDED."value""#,
    )
    .bind(until)
    .execute(&c.pool)
    .await
    .unwrap();
    c.st.image_keys.reload().await.unwrap();
}

fn tomorrow() -> String {
    (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339()
}

#[sqlx::test(migrations = false)]
async fn keyless_is_served_and_counted_during_the_grace(pool: PgPool) {
    let c = ctx(pool).await;
    grace(&c, &tomorrow()).await;
    let p = Poster::new(990_000_101);
    let keyless = "/api/images/media/990000101/poster";
    let ua = [("user-agent", "old-app/1.0\t")];
    assert_eq!(get(&c.app, keyless, &ua).await, 200);
    // an authenticated hit is served the same way and not counted
    let auth = format!("Bearer {}", c.plain);
    assert_eq!(get(&c.app, keyless, &[("authorization", &auth)]).await, 200);
    // a keyed URL and a wrong key are not keyless hits
    let keyed = c.st.image_keys.ring().await.url(&p.0);
    assert_eq!(get(&c.app, &keyed, &[]).await, 200);
    assert_eq!(
        get(&c.app, &format!("{keyless}/AAAAAAAAAAAAAAAAAAAAAA"), &[]).await,
        404
    );

    let (s, body) = call(
        &c.app,
        "GET",
        "/api/settings/image-links",
        Some(&c.admin),
        json!({}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        body["keyless"]["last24h"],
        json!({"served": 1, "refused": 0})
    );
    assert_eq!(
        body["keyless"]["last7d"],
        json!({"served": 1, "refused": 0})
    );
    assert_eq!(body["keyless"]["agents"][0]["agent"], "old-app/1.0");
    assert_eq!(body["keyless"]["agents"][0]["hits"], 1);
    assert!(body["keyless"]["acceptedUntil"].is_string());
}

#[sqlx::test(migrations = false)]
async fn keyless_is_served_until_end_keyless(pool: PgPool) {
    let c = ctx(pool).await;
    let p = Poster::new(990_000_102);
    let keyless = "/api/images/media/990000102/poster";
    // no end set: served, fresh install included
    assert_eq!(get(&c.app, keyless, &[]).await, 200);
    let keyed = c.st.image_keys.ring().await.url(&p.0);
    assert_eq!(get(&c.app, &keyed, &[]).await, 200);

    grace(&c, &tomorrow()).await;
    assert_eq!(get(&c.app, keyless, &[]).await, 200);
    let (s, body) = call(
        &c.app,
        "POST",
        "/api/settings/image-links/end-keyless",
        Some(&c.admin),
        json!(null),
    )
    .await;
    assert_eq!(s, 200);
    assert!(body["keyless"]["acceptedUntil"].is_string());
    assert_eq!(get(&c.app, keyless, &[]).await, 404);
    assert_eq!(
        get(
            &c.app,
            "/api/images/remote?url=https%3A%2F%2Fimage.tmdb.org%2Fx.jpg",
            &[]
        )
        .await,
        404
    );
    assert_eq!(get(&c.app, &keyed, &[]).await, 200);
    let (_, body) = call(
        &c.app,
        "GET",
        "/api/settings/image-links",
        Some(&c.admin),
        json!({}),
    )
    .await;
    assert_eq!(
        body["keyless"]["last24h"],
        json!({"served": 2, "refused": 2})
    );
}

#[sqlx::test(migrations = false)]
async fn enumerating_ids_without_keys_finds_nothing(pool: PgPool) {
    let c = ctx(pool).await;
    let _p = Poster::new(990_000_103);
    for id in 1..=50 {
        for kind in ["media", "person", "season", "episode", "user"] {
            let path = if kind == "media" {
                format!("/api/images/media/{id}/poster")
            } else {
                format!("/api/images/{kind}/{id}")
            };
            assert_eq!(get(&c.app, &path, &[]).await, 404, "{path}");
        }
    }
}

#[sqlx::test(migrations = false)]
async fn the_agent_cap_and_control_characters(pool: PgPool) {
    let c = ctx(pool).await;
    let keys = &c.st.image_keys;
    for i in 0..51 {
        keys.count_keyless(true, Some(&format!("agent-{i}")));
    }
    keys.count_keyless(false, Some("bad\nagent\u{1b}[0m"));
    keys.count_keyless(true, None);
    keys.flush().await.unwrap();
    let agents: Vec<String> = sqlx::query_scalar("SELECT DISTINCT agent FROM image_keyless_hits")
        .fetch_all(&c.pool)
        .await
        .unwrap();
    assert_eq!(agents.len(), 50 + 1, "50 agents and `other`");
    assert!(agents.contains(&"other".to_owned()));
    assert!(
        !agents
            .iter()
            .any(|a| a.contains('\n') || a.contains('\u{1b}'))
    );
}

#[sqlx::test(migrations = false)]
async fn rotation_keeps_the_previous_key_for_the_overlap(pool: PgPool) {
    let c = ctx(pool).await;
    let p = Poster::new(990_000_104);
    let old = c.st.image_keys.ring().await.url(&p.0);
    let abs = c.st.image_keys.ring().await.abs_id(812);

    let (s, body) = call(
        &c.app,
        "POST",
        "/api/settings/image-links/rotate",
        Some(&c.admin),
        json!({"revokePrevious": false}),
    )
    .await;
    assert_eq!(s, 200);
    assert!(body["keys"]["previousAcceptedUntil"].is_string());
    // the key SQL issues right after the rotation verifies
    let sql: String = sqlx::query_scalar("SELECT image_url($1)")
        .bind(p.0.api_path())
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_ne!(sql, old);
    assert_eq!(get(&c.app, &sql, &[]).await, 200);
    assert_eq!(
        get(&c.app, &old, &[]).await,
        200,
        "the old key is valid during the overlap"
    );
    assert_eq!(
        c.st.image_keys.ring().await.abs_id(812),
        abs,
        "ABS ids do not change"
    );

    // the overlap ends
    sqlx::query(r#"UPDATE image_keys SET "retiresAt" = now() - interval '1 second' WHERE purpose = 'image' AND "retiresAt" IS NOT NULL"#)
        .execute(&c.pool)
        .await
        .unwrap();
    c.st.image_keys.reload().await.unwrap();
    assert_eq!(get(&c.app, &old, &[]).await, 404);
    assert_eq!(get(&c.app, &sql, &[]).await, 200);

    // revoking at once, and a third rotation keeps two rows at most
    let (s, _) = call(
        &c.app,
        "POST",
        "/api/settings/image-links/rotate",
        Some(&c.admin),
        json!({"revokePrevious": true}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(get(&c.app, &sql, &[]).await, 404, "revoked at once");
    let (s, _) = call(
        &c.app,
        "POST",
        "/api/settings/image-links/rotate",
        Some(&c.admin),
        json!({}),
    )
    .await;
    assert_eq!(s, 200);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM image_keys WHERE purpose = 'image'")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(rows, 2);
    assert_eq!(c.st.image_keys.ring().await.abs_id(812), abs);
}

#[sqlx::test(migrations = false)]
async fn a_reload_picks_up_a_restored_generation(pool: PgPool) {
    let c = ctx(pool).await;
    let p = Poster::new(990_000_105);
    let before = c.st.image_keys.ring().await.url(&p.0);
    assert_eq!(get(&c.app, &before, &[]).await, 200);
    sqlx::query("UPDATE image_keys SET generation = 5, ipad = repeat('a', 64)::bytea, opad = repeat('b', 64)::bytea WHERE purpose = 'image'")
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(
        get(&c.app, &before, &[]).await,
        200,
        "the process still holds the old keys"
    );
    c.st.image_keys.reload().await.unwrap();
    assert_eq!(get(&c.app, &before, &[]).await, 404);
    let after = c.st.image_keys.ring().await.url(&p.0);
    assert_eq!(get(&c.app, &after, &[]).await, 200);
}

#[sqlx::test(migrations = false)]
async fn resetting_abs_ids_changes_them_at_once(pool: PgPool) {
    let c = ctx(pool).await;
    let old = c.st.image_keys.ring().await.abs_id(812);
    let image = Poster::new(990_000_106);
    let url = c.st.image_keys.ring().await.url(&image.0);
    let (s, _) = call(
        &c.app,
        "POST",
        "/api/settings/image-links/reset-abs-ids",
        Some(&c.admin),
        json!(null),
    )
    .await;
    assert_eq!(s, 200);
    let ring = c.st.image_keys.ring().await;
    assert_ne!(ring.abs_id(812), old);
    assert_eq!(ring.abs_edition(&old), None);
    assert_eq!(ring.abs_edition(&ring.abs_id(812)), Some(812));
    assert_eq!(
        get(&c.app, &url, &[]).await,
        200,
        "image keys do not change"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM image_keys WHERE purpose = 'abs'")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

#[sqlx::test(migrations = false)]
async fn the_routes_need_the_right_permission(pool: PgPool) {
    let c = ctx(pool).await;
    let role: i32 = sqlx::query_scalar(
        r#"INSERT INTO roles (name, permissions) VALUES ('limited', '["settings.access"]') RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO users (username, "roleId") VALUES ('limited', $1) RETURNING id"#,
    )
    .bind(role)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let limited = session::token(&c.st, id, "limited").await;
    let read = "/api/settings/image-links";
    assert_eq!(call(&c.app, "GET", read, None, json!({})).await.0, 401);
    assert_eq!(
        call(&c.app, "GET", read, Some(&c.plain), json!({})).await.0,
        403
    );
    assert_eq!(
        call(&c.app, "GET", read, Some(&limited), json!({})).await.0,
        200
    );
    for action in ["end-keyless", "rotate", "reset-abs-ids"] {
        let uri = format!("{read}/{action}");
        assert_eq!(
            call(&c.app, "POST", &uri, Some(&limited), json!({}))
                .await
                .0,
            403,
            "{action}"
        );
        assert_eq!(
            call(&c.app, "POST", &uri, Some(&c.plain), json!({}))
                .await
                .0,
            403,
            "{action}"
        );
        assert_eq!(
            call(&c.app, "POST", &uri, None, json!({})).await.0,
            401,
            "{action}"
        );
    }
    let (s, body) = call(
        &c.app,
        "PUT",
        "/api/settings/images.keyless_until",
        Some(&c.admin),
        json!({"value": "2099-01-01T00:00:00Z"}),
    )
    .await;
    assert_eq!(s, 400);
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("/settings/image-links")
    );
    let (s, _) = call(
        &c.app,
        "PUT",
        "/api/settings",
        Some(&c.admin),
        json!({"data": {"images.keyless_until": "x"}}),
    )
    .await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn a_remote_url_needs_its_key(pool: PgPool) {
    let c = ctx(pool).await;
    grace(&c, &tomorrow()).await;
    let ring = c.st.image_keys.ring().await;
    let keyed = ring.wrap("https://image.example.org/x.jpg");
    let b64 = keyed.rsplit('/').next().unwrap();
    assert_eq!(
        get(
            &c.app,
            &format!("/api/images/remote/AAAAAAAAAAAAAAAAAAAAAA/{b64}"),
            &[]
        )
        .await,
        404
    );
}

/// An app whose image store reaches a loopback host standing for `image.tmdb.org`.
async fn with_remote(pool: PgPool) -> (Router, AppState, Arc<Images>) {
    fliks_server::db::migrate(&pool).await.unwrap();
    let mut st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    let img = Images::start(true).await;
    let data = std::env::temp_dir().join(format!(
        "fliks-remote-{}",
        fliks_server::config::random_hex(6)
    ));
    st.images = Arc::new(img.store(data));
    (
        app::router(st.clone(), None, "/nonexistent".into(), None),
        st,
        img,
    )
}

#[sqlx::test(migrations = false)]
async fn a_keyed_remote_url_serves_anonymously(pool: PgPool) {
    let (app, st, img) = with_remote(pool).await;
    let keyed = st
        .image_keys
        .ring()
        .await
        .wrap("http://image.tmdb.org/t/p/w500/keyed.jpg");
    assert!(keyed.starts_with("/api/images/remote/"), "{keyed}");
    assert_eq!(get(&app, &keyed, &[]).await, 200);
    assert!(!img.seen("/t/p/").is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_remote_thumb_fetch_also_makes_the_medium_rendition(pool: PgPool) {
    let (app, st, img) = with_remote(pool).await;
    let mut wide = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(1200, 1200)
        .write_to(&mut wide, image::ImageFormat::Jpeg)
        .unwrap();
    img.put("/cover/front.jpg", wide.into_inner());
    let keyed = st
        .image_keys
        .ring()
        .await
        .wrap("http://image.tmdb.org/cover/front.jpg");
    assert_eq!(get(&app, &format!("{keyed}?size=thumb"), &[]).await, 200);
    assert_eq!(get(&app, &format!("{keyed}?size=medium"), &[]).await, 200);
    assert_eq!(img.seen("/cover/").len(), 1, "one fetch for both sizes");
}

#[sqlx::test(migrations = false)]
async fn the_keyed_remote_route_keeps_the_host_list_and_the_redirect_guard(pool: PgPool) {
    let (app, st, img) = with_remote(pool).await;
    let ring = st.image_keys.ring().await;
    let unlisted = ring.wrap("http://unlisted.example/y.jpg");
    assert_eq!(get(&app, &unlisted, &[]).await, 404);
    assert!(img.seen("/y.jpg").is_empty(), "never dialled");
    let hop = ring.wrap("http://image.tmdb.org/to-other");
    assert_eq!(get(&app, &hop, &[]).await, 404);
    assert!(
        img.seen("/x.jpg").is_empty(),
        "the redirect is not followed"
    );
}

#[sqlx::test(migrations = false)]
async fn the_image_links_bodies_follow_the_wire_contract(pool: PgPool) {
    let c = ctx(pool).await;
    let read = "/api/settings/image-links";
    let (s, body) = call(&c.app, "GET", read, Some(&c.admin), json!({})).await;
    assert_eq!(s, 200);
    assert!(body["keyless"]["acceptedUntil"].is_null());
    for w in ["last24h", "last7d"] {
        assert_eq!(body["keyless"][w], json!({"served": 0, "refused": 0}));
    }
    assert!(body["keyless"]["lastAt"].is_null());
    assert_eq!(body["keyless"]["agents"], json!([]));
    assert!(body["keys"]["createdAt"].is_string());
    assert!(body["keys"]["previousAcceptedUntil"].is_null());
    assert!(body["absIds"]["createdAt"].is_string());

    let p = Poster::new(990_000_107);
    let old = c.st.image_keys.ring().await.url(&p.0);
    let created = body["keys"]["createdAt"].clone();
    let (s, rotated) = call(
        &c.app,
        "POST",
        &format!("{read}/rotate"),
        Some(&c.admin),
        json!({"revokePrevious": false}),
    )
    .await;
    assert_eq!(s, 200);
    assert_ne!(rotated["keys"]["createdAt"], created);
    assert!(rotated["keys"]["previousAcceptedUntil"].is_string());
    assert_eq!(rotated["absIds"], body["absIds"]);
    assert_eq!(
        get(&c.app, &old, &[]).await,
        200,
        "the old key still verifies"
    );

    let (s, ended) = call(
        &c.app,
        "POST",
        &format!("{read}/end-keyless"),
        Some(&c.admin),
        json!(null),
    )
    .await;
    assert_eq!(s, 200);
    assert!(ended["keyless"]["acceptedUntil"].is_string());
    for k in ["keyless", "keys", "absIds"] {
        assert!(ended[k].is_object(), "{k}");
    }

    let ids: Vec<String> = {
        let ring = c.st.image_keys.ring().await;
        (1..=3).map(|e| ring.abs_id(e)).collect()
    };
    let (s, reset) = call(
        &c.app,
        "POST",
        &format!("{read}/reset-abs-ids"),
        Some(&c.admin),
        json!(null),
    )
    .await;
    assert_eq!(s, 200);
    assert_ne!(reset["absIds"]["createdAt"], body["absIds"]["createdAt"]);
    let ring = c.st.image_keys.ring().await;
    for (e, id) in (1..=3).zip(&ids) {
        assert_ne!(&ring.abs_id(e), id, "edition {e}");
    }
}

#[sqlx::test(migrations = false)]
async fn the_hub_guard_counts_a_keyless_image_and_ignores_a_keyed_one(pool: PgPool) {
    let c = ctx(pool).await;
    let ring = c.st.image_keys.ring().await;
    let keyless = "/api/images/media/1/poster";
    let before = fliks_server::images::guard::violations();
    fliks_server::images::guard::deny_json("a test event", &json!({"image": ring.wrap(keyless)}));
    assert_eq!(fliks_server::images::guard::violations(), before);
    fliks_server::images::guard::deny_json("a test event", &json!({"image": keyless}));
    assert!(fliks_server::images::guard::violations() > before);
}

#[sqlx::test(migrations = false)]
async fn size_large_makes_a_1280_backdrop_on_first_ask(pool: PgPool) {
    let c = ctx(pool).await;
    grace(&c, &tomorrow()).await;
    let t = Target::media(990_000_102, Variant::Fanart);
    let full = t.file(data_dir(), Size::Full);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    image::RgbImage::new(1920, 1080).save(&full).unwrap();
    let uri = "/api/images/media/990000102/fanart?size=large";
    assert_eq!(get(&c.app, uri, &[]).await, 200);
    let large = t.file(data_dir(), Size::Large);
    assert_eq!(image::image_dimensions(&large).unwrap(), (1280, 720));
    std::fs::remove_dir_all(full.parent().unwrap()).ok();
}
