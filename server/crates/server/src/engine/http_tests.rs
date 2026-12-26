//! The routes (`/api/engine/remote*`, `/engine/resolve`) and the DB-backed
//! parts of the glue through the real router; ports of `engine-resolver.spec.ts`.
use super::{
    testkit::{Fake, RUNTIME, hello_body},
    *,
};
use crate::auth::testing as session;
use crate::{app, config::Config, state::AppState};
use axum::{Router, body::Body, extract::Request};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{fs, path::PathBuf};
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
struct Ctx {
    app: Router,
    st: AppState,
    pool: PgPool,
    fake: Fake,
    dir: PathBuf,
}

impl Drop for Ctx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

async fn ctx(pool: PgPool, boot_engine: bool) -> Ctx {
    crate::db::migrate(&pool).await.unwrap();
    let fake = Fake::start().await;
    fake.hello(Some(hello_body(&RUNTIME, "x")));
    let env = [
        ("FLIKS_ENGINE_URL", fake.url.clone()),
        ("FLIKS_ENGINE_TOKEN", "tok".into()),
    ];
    let cfg = Config::from_lookup(|k| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()));
    let st = AppState::new(pool.clone(), cfg, SECRET);
    if boot_engine {
        st.engine.start(pool.clone(), 4849).await;
    }
    let app = app::router(st.clone(), None, "/nonexistent".into(), None);
    let dir = std::env::temp_dir().join(format!(
        "fliks-engine-test-{}",
        crate::config::random_hex(6)
    ));
    fs::create_dir_all(&dir).unwrap();
    Ctx {
        app,
        st,
        pool,
        fake,
        dir,
    }
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, String)],
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, v);
    }
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn user(pool: &PgPool, name: &str, admin: bool, enabled: bool) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO users (username, "isAdmin", enabled) VALUES ($1, $2, $3) RETURNING id"#,
    )
    .bind(name)
    .bind(admin)
    .bind(enabled)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn auth(token: &str) -> Vec<(&'static str, String)> {
    vec![("authorization", format!("Bearer {token}"))]
}

mod remote {
    use super::*;

    async fn admin_and_plain(c: &Ctx) -> (String, String) {
        let a = user(&c.pool, "admin", true, true).await;
        let p = user(&c.pool, "plain", false, true).await;
        (
            session::token(&c.st, a, "admin").await,
            session::token(&c.st, p, "plain").await,
        )
    }

    async fn setting(pool: &PgPool, key: &str) -> Option<String> {
        sqlx::query_scalar(r#"SELECT "value" FROM app_settings WHERE "key" = $1"#)
            .bind(key)
            .fetch_optional(pool)
            .await
            .unwrap()
            .flatten()
    }

    #[sqlx::test(migrations = false)]
    async fn the_three_routes_need_manage_settings(pool: PgPool) {
        let c = ctx(pool, false).await;
        let (_, plain) = admin_and_plain(&c).await;
        for (m, uri) in [
            ("GET", "/api/engine/remote"),
            ("PUT", "/api/engine/remote"),
            ("POST", "/api/engine/remote/test"),
        ] {
            let body = (m != "GET").then(|| json!({"url": "", "token": "", "pathMappings": []}));
            let (s, b) = call(&c.app, m, uri, &[], body.clone()).await;
            assert_eq!(
                (s, b),
                (401, json!({"statusCode": 401, "message": "Unauthorized"})),
                "{m}"
            );
            let (s, b) = call(&c.app, m, uri, &auth(&plain), body).await;
            assert_eq!(
                (s, b["message"].clone()),
                (403, json!("Forbidden resource")),
                "{m}"
            );
        }
    }

    #[sqlx::test(migrations = false)]
    async fn get_never_returns_the_token_and_says_whether_one_is_saved(pool: PgPool) {
        let c = ctx(pool, true).await;
        let (admin, _) = admin_and_plain(&c).await;
        let (s, b) = call(&c.app, "GET", "/api/engine/remote", &auth(&admin), None).await;
        assert_eq!(s, 200);
        assert_eq!(
            b,
            json!({"url": "", "pathMappings": [], "status": "up", "processUrl": c.fake.url})
        );
        store::write_engine_settings(
            &c.pool,
            "http://elsewhere",
            store::TokenWrite::Set(Some("secret".into())),
            &[],
        )
        .await
        .unwrap();
        let (_, b) = call(&c.app, "GET", "/api/engine/remote", &auth(&admin), None).await;
        assert_eq!(b["secretsSet"], json!(["engine_token"]));
        assert!(b.get("token").is_none());
        assert_eq!(
            (b["mismatch"].clone(), b["url"].clone()),
            (json!(true), json!("http://elsewhere"))
        );
    }

    #[sqlx::test(migrations = false)]
    async fn get_reports_down_with_an_error_when_the_engine_stops_answering(pool: PgPool) {
        let c = ctx(pool, true).await;
        let (admin, _) = admin_and_plain(&c).await;
        c.fake.hello(None);
        let epoch = c.st.engine.state().epoch;
        c.st.engine.tick(epoch).await;
        let (_, b) = call(&c.app, "GET", "/api/engine/remote", &auth(&admin), None).await;
        assert_eq!(
            (b["status"].clone(), b["error"].clone()),
            (json!("down"), json!("The streaming engine is unreachable"))
        );
    }

    #[sqlx::test(migrations = false)]
    async fn put_saves_the_three_keys_and_reconnects(pool: PgPool) {
        let c = ctx(pool, true).await;
        let (admin, _) = admin_and_plain(&c).await;
        let other = Fake::start().await;
        other.hello(Some(hello_body(&RUNTIME, "other")));
        let body = json!({"url": other.url, "token": "other-token", "pathMappings": [{"from": " /nas ", "to": "/data"}, {"from": "", "to": "x"}]});
        let (s, b) = call(
            &c.app,
            "PUT",
            "/api/engine/remote",
            &auth(&admin),
            Some(body),
        )
        .await;
        assert_eq!(s, 200, "{b}");
        assert_eq!(b["status"], "up");
        assert_eq!(b["secretsSet"], json!(["engine_token"]));
        assert_eq!(b["pathMappings"], json!([{"from": "/nas", "to": "/data"}]));
        assert_eq!(
            setting(&c.pool, "engine_url").await.as_deref(),
            Some(other.url.as_str())
        );
        assert_eq!(
            setting(&c.pool, "engine_token").await.as_deref(),
            Some("other-token")
        );
        assert_eq!(other.seen("GET", "/v1/hello")[0].auth, "Bearer other-token");
        assert_eq!(
            other.seen("PUT", "/v1/config")[0].body["pathMappings"],
            json!([{"from": "/nas", "to": "/data"}])
        );
    }

    #[sqlx::test(migrations = false)]
    async fn put_keeps_the_token_on_blank_or_absent_and_clears_it_on_null(pool: PgPool) {
        let c = ctx(pool, true).await;
        let (admin, _) = admin_and_plain(&c).await;
        let mut rx = c.st.hub.subscribe();
        let put = |token: Option<Value>| {
            let mut body = json!({"url": c.fake.url, "pathMappings": []});
            if let Some(t) = token {
                body["token"] = t;
            }
            let (app, admin) = (c.app.clone(), admin.clone());
            async move { call(&app, "PUT", "/api/engine/remote", &auth(&admin), Some(body)).await }
        };
        put(Some(json!("saved"))).await;
        for keep in [Some(json!("")), None] {
            put(keep).await;
            assert_eq!(
                setting(&c.pool, "engine_token").await.as_deref(),
                Some("saved")
            );
        }
        let (_, b) = put(Some(Value::Null)).await;
        assert_eq!(setting(&c.pool, "engine_token").await, None);
        assert!(b.get("secretsSet").is_none());
        let mut keys = vec![];
        while let Ok(bus) = rx.try_recv() {
            if let crate::events::Bus::Domain(crate::events::DomainEvent::SettingsChanged { key }) =
                &*bus
            {
                keys.push(key.clone());
            }
        }
        let token_writes = keys.iter().filter(|k| *k == "engine_token").count();
        assert_eq!(
            (keys.len(), token_writes),
            (10, 2),
            "a kept token is not announced as written"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn put_clears_everything_with_an_empty_form_and_no_env_engine(pool: PgPool) {
        let c = ctx(pool, true).await;
        let (admin, _) = admin_and_plain(&c).await;
        let (s, b) = call(
            &c.app,
            "PUT",
            "/api/engine/remote",
            &auth(&admin),
            Some(json!({"url": "", "token": null, "pathMappings": []})),
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(b["status"], "up", "the process engine takes over");
        assert_eq!(setting(&c.pool, "engine_path_mappings").await, None);
        assert_eq!(setting(&c.pool, "engine_url").await.as_deref(), Some(""));
    }

    #[sqlx::test(migrations = false)]
    async fn bodies_are_validated_with_the_pipes_messages(pool: PgPool) {
        let c = ctx(pool, false).await;
        let (admin, _) = admin_and_plain(&c).await;
        let bad = |msgs: Value| json!({"statusCode": 400, "message": msgs, "error": "Bad Request"});
        for (method, uri, body, msgs) in [
            (
                "PUT",
                "/api/engine/remote",
                json!({"url": 5, "token": "", "pathMappings": []}),
                json!(["url must be a string"]),
            ),
            (
                "PUT",
                "/api/engine/remote",
                json!({"url": "", "token": "", "pathMappings": [{"from": 1}]}),
                json!([
                    "pathMappings.0.from must be a string",
                    "pathMappings.0.to must be a string"
                ]),
            ),
            (
                "POST",
                "/api/engine/remote/test",
                json!({"url": "x", "token": 1}),
                json!(["token must be a string"]),
            ),
            (
                "POST",
                "/api/engine/remote/test",
                json!({"token": "t"}),
                json!(["url must be a string"]),
            ),
        ] {
            let (s, b) = call(&c.app, method, uri, &auth(&admin), Some(body)).await;
            assert_eq!((s, b), (400, bad(msgs)));
        }
        assert_eq!(
            setting(&c.pool, "engine_url").await,
            None,
            "nothing written on a 400"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn test_answers_201_and_never_adopts(pool: PgPool) {
        let c = ctx(pool, false).await;
        let (admin, _) = admin_and_plain(&c).await;
        let (s, b) = call(
            &c.app,
            "POST",
            "/api/engine/remote/test",
            &auth(&admin),
            Some(json!({"url": "http://127.0.0.1:9", "token": "x"})),
        )
        .await;
        assert_eq!(s, 201);
        assert_eq!(
            b,
            json!({"ok": false, "error": "The streaming engine at http://127.0.0.1:9 did not answer"})
        );
        let other = Fake::start().await;
        let (_, b) = call(
            &c.app,
            "POST",
            "/api/engine/remote/test",
            &auth(&admin),
            Some(json!({"url": other.url, "token": "t"})),
        )
        .await;
        assert_eq!(
            (
                b["ok"].clone(),
                b["engineVersion"].clone(),
                b["protocolVersion"].clone()
            ),
            (json!(true), json!("0.2.0"), json!(1))
        );
        assert!(!c.st.engine.enabled());
        let (_, b) = call(
            &c.app,
            "POST",
            "/api/engine/remote/test",
            &auth(&admin),
            Some(json!({"url": c.fake.url})),
        )
        .await;
        assert_eq!(b["ok"], true, "no token: the configured one");
    }

    #[sqlx::test(migrations = false)]
    async fn the_boot_reads_the_saved_engine_and_its_path_mappings_and_reconfigure_rereads_them(
        pool: PgPool,
    ) {
        crate::db::migrate(&pool).await.unwrap();
        let fake = Fake::start().await;
        let map = |to: &str| {
            vec![PathMapping {
                from: "/nas".into(),
                to: to.into(),
            }]
        };
        store::write_engine_settings(
            &pool,
            &fake.url,
            store::TokenWrite::Set(Some("saved".into())),
            &map("/data"),
        )
        .await
        .unwrap();
        let e = Engine::new("http://127.0.0.1:1", "env");
        e.start(pool.clone(), 4849).await;
        assert!(e.enabled());
        assert_eq!(fake.seen("GET", "/v1/hello")[0].auth, "Bearer saved");
        assert_eq!(
            fake.seen("PUT", "/v1/config")[0].body["pathMappings"],
            json!([{"from": "/nas", "to": "/data"}])
        );
        store::write_engine_settings(&pool, &fake.url, store::TokenWrite::Keep, &map("/other"))
            .await
            .unwrap();
        e.reconfigure().await;
        let last = fake.seen("PUT", "/v1/config").pop().unwrap().body;
        assert_eq!(
            last["pathMappings"],
            json!([{"from": "/nas", "to": "/other"}])
        );
        assert_eq!(
            *e.adoptions().borrow(),
            3,
            "boot adoption, the drop and the new adoption"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn the_push_assembles_streaming_from_the_settings_and_a_write_repushes(pool: PgPool) {
        let c = ctx(pool, true).await;
        let set = |k: &'static str, v: &'static str| {
            let pool = c.pool.clone();
            async move {
                sqlx::query(r#"INSERT INTO app_settings ("key", "value") VALUES ($1, $2) ON CONFLICT ("key") DO UPDATE SET "value" = $2"#)
                    .bind(k)
                    .bind(v)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        };
        assert_eq!(
            c.fake.seen("PUT", "/v1/config")[0].body["streaming"]["cacheMaxBytes"],
            21_474_836_480.0
        );
        set("streaming_cache_max_gb", "1").await;
        set("streaming_qsv_preset", "slow").await;
        c.st.engine
            .settings_changed(&["streaming_cache_max_gb".into()])
            .await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].body["streaming"]["cacheMaxBytes"], 1_073_741_824.0);
        assert_eq!(sent[1].body["streaming"]["qsvPreset"], "slow");
        assert_eq!(sent[1].body["revision"], 9);
    }

    #[sqlx::test(migrations = false)]
    async fn the_live_tv_settings_go_to_the_engine_and_a_write_repushes(pool: PgPool) {
        let c = ctx(pool, true).await;
        let set = |k: &'static str, v: &'static str| {
            let pool = c.pool.clone();
            async move {
                sqlx::query(r#"INSERT INTO app_settings ("key", "value") VALUES ($1, $2) ON CONFLICT ("key") DO UPDATE SET "value" = $2"#)
                    .bind(k)
                    .bind(v)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        };
        assert_eq!(
            c.fake.seen("PUT", "/v1/config")[0].body["livetv"],
            json!({"segmentSeconds": 2, "timeshiftMinutes": 15, "probeSeconds": 3, "channelIdleSeconds": 30})
        );
        assert_eq!(c.st.engine.livetv_segment_seconds(), 2);
        set("livetv_segment_seconds", "4").await;
        set("livetv_fast_zap", "true").await;
        c.st.engine
            .settings_changed(&["livetv_segment_seconds".into()])
            .await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(sent.len(), 2);
        assert_eq!(
            sent[1].body["livetv"],
            json!({"segmentSeconds": 4, "timeshiftMinutes": 15, "probeSeconds": 3, "channelIdleSeconds": 30, "fastZap": true})
        );
        assert_eq!(sent[1].body["revision"], 9);
        assert_eq!(c.st.engine.livetv_segment_seconds(), 4);
        c.st.engine.settings_changed(&["unrelated".into()]).await;
        assert_eq!(c.fake.seen("PUT", "/v1/config").len(), 2);
    }

    #[sqlx::test(migrations = false)]
    async fn the_push_carries_the_playback_nodes_and_their_policy(pool: PgPool) {
        let c = ctx(pool, true).await;
        let set = |k: &'static str, v: &'static str| {
            let pool = c.pool.clone();
            async move {
                sqlx::query(r#"INSERT INTO app_settings ("key", "value") VALUES ($1, $2) ON CONFLICT ("key") DO UPDATE SET "value" = $2"#)
                    .bind(k)
                    .bind(v)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        };
        let node = |name: &'static str, role: &'static str, url: Option<&'static str>| {
            let pool = c.pool.clone();
            async move {
                sqlx::query_scalar::<_, i32>(
                    r#"INSERT INTO worker_tokens (name, "tokenHash", role, "playbackUrl", "maxSessions", "pathAccess")
                       VALUES ($1, $1, $2, $3, 2, 'shared') RETURNING id"#,
                )
                .bind(name)
                .bind(role)
                .bind(url)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        assert!(c.fake.seen("PUT", "/v1/config")[0].body["nodes"].is_null());
        node("plain", "jobs", None).await;
        c.st.engine.nodes_changed().await;
        assert_eq!(
            c.fake.seen("PUT", "/v1/config").len(),
            1,
            "a jobs token is no member"
        );
        let id = node("gpu", "both", Some("https://gpu.example.com")).await;
        c.st.engine.nodes_changed().await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(
            sent[1].body["nodes"],
            json!({"policy": "local", "members": [{
                "id": format!("t{id}"), "name": "gpu", "url": "https://gpu.example.com",
                "token": crate::queue::node::token(&c.st.node_key, id), "pathAccess": "shared",
                "pathMappings": [], "maxSessions": 2, "settings": {}
            }]})
        );
        // Mappings travel only to a node that reads by path.
        let mappings = || async {
            sqlx::query(r#"UPDATE worker_tokens SET "pathMappings" = '[{"from":"/a","to":"/b"}]' WHERE id = $1"#)
                .bind(id)
                .execute(&c.pool)
                .await
                .unwrap();
        };
        mappings().await;
        c.st.engine.nodes_changed().await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(
            sent[2].body["nodes"]["members"][0]["pathMappings"],
            json!([{"from": "/a", "to": "/b"}])
        );
        sqlx::query(r#"UPDATE worker_tokens SET "pathAccess" = 'none' WHERE id = $1"#)
            .bind(id)
            .execute(&c.pool)
            .await
            .unwrap();
        c.st.engine.nodes_changed().await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(
            sent[3].body["nodes"]["members"][0]["pathMappings"],
            json!([])
        );
        set("streaming_nodes_policy", "only").await;
        set("public_url", "https://fliks.example.com/").await;
        c.st.engine
            .settings_changed(&["streaming_nodes_policy".into()])
            .await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(sent[4].body["nodes"]["policy"], "only");
        assert_eq!(
            sent[4].body["nodes"]["sourceUrl"],
            "https://fliks.example.com"
        );
        sqlx::query(r#"UPDATE worker_tokens SET "revokedAt" = now() WHERE id = $1"#)
            .bind(id)
            .execute(&c.pool)
            .await
            .unwrap();
        c.st.engine.nodes_changed().await;
        let sent = c.fake.seen("PUT", "/v1/config");
        assert_eq!(
            sent[5].body["nodes"]["members"],
            json!([]),
            "only with no member still pushes"
        );
        set("streaming_nodes_policy", "bogus").await;
        c.st.engine
            .settings_changed(&["streaming_nodes_policy".into()])
            .await;
        assert!(c.fake.seen("PUT", "/v1/config")[6].body["nodes"].is_null());
    }
}

mod nodes {
    use super::*;
    use crate::engine::testkit::{ok, status};

    const LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../engine.lock"));

    fn pinned(key: &str) -> String {
        LOCK.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .unwrap()
            .to_owned()
    }

    /// A token with the role and a playback URL, and its secret.
    async fn token(c: &Ctx, role: &str) -> (i32, String) {
        let (row, secret) = crate::queue::tokens::create(&c.pool, role).await.unwrap();
        sqlx::query(r#"UPDATE worker_tokens SET role = $2, "playbackUrl" = 'https://gpu.example.com' WHERE id = $1"#)
            .bind(row.id)
            .bind(role)
            .execute(&c.pool)
            .await
            .unwrap();
        (row.id, secret)
    }

    async fn hello(c: &Ctx, secret: &str, version: &str, platform: &str, pack: Value) -> Value {
        let body = json!({"instanceId": "i1", "engineVersion": version, "platform": platform, "pack": pack,
            "devices": [{"id": "cpu", "encoders": ["libx264"], "decoders": [], "maxJobs": 1, "pause": "suspend"}]});
        let (s, b) = call(
            &c.app,
            "POST",
            "/engine/workers/hello",
            &auth(secret),
            Some(body),
        )
        .await;
        assert_eq!(s, 200);
        b
    }

    #[sqlx::test(migrations = false)]
    async fn a_node_on_another_version_gets_the_offer_or_the_reason(pool: PgPool) {
        let version = pinned("version");
        let c = ctx(pool, false).await;
        let mut front = hello_body(&RUNTIME, "x");
        front["engineVersion"] = version.clone().into();
        c.fake.hello(Some(front));
        c.st.engine.start(c.pool.clone(), 4849).await;
        let (_, node) = token(&c, "playback").await;
        let (_, jobs) = {
            let (row, secret) = crate::queue::tokens::create(&c.pool, "plain")
                .await
                .unwrap();
            (row.id, secret)
        };
        let b = hello(&c, &node, "0.0.1", "linux-x64", json!([])).await;
        assert_eq!(b["update"]["version"], version.as_str());
        assert_eq!(b["update"]["sha256"], pinned("sha256_linux_x64").as_str());
        assert!(b.get("updateUnavailable").is_none());
        let b = hello(
            &c,
            &node,
            "0.0.1",
            "windows-x64",
            json!(["tools", "karaoke"]),
        )
        .await;
        assert_eq!(
            b["update"]["toolsSha256"],
            pinned("sha256_tools_windows_x64").as_str()
        );
        assert_eq!(
            b["update"]["karaokeSha256"],
            pinned("sha256_karaoke_windows_x64").as_str()
        );
        let b = hello(&c, &node, "0.0.1", "linux-x64", json!(["tools"])).await;
        assert_eq!(b["updateUnavailable"], "no_artefact");
        let b = hello(&c, &node, "0.0.1", "../x", json!([])).await;
        assert_eq!(b["updateUnavailable"], "no_artefact");
        let b = hello(&c, &node, &version, "linux-x64", json!([])).await;
        assert!(b.get("update").is_none() && b.get("updateUnavailable").is_none());
        let b = hello(&c, &jobs, "0.0.1", "linux-x64", json!([])).await;
        assert!(b.get("update").is_none() && b.get("updateUnavailable").is_none());
    }

    #[sqlx::test(migrations = false)]
    async fn a_front_off_the_pinned_release_offers_nothing(pool: PgPool) {
        let c = ctx(pool, true).await;
        let (_, node) = token(&c, "both").await;
        let b = hello(&c, &node, "0.0.1", "linux-x64", json!([])).await;
        assert_eq!(b["updateUnavailable"], "front_version_unpinned");
        assert!(b.get("update").is_none());
    }

    #[sqlx::test(migrations = false)]
    async fn a_front_adoption_drops_the_instances_of_both_tokens(pool: PgPool) {
        let c = ctx(pool, true).await;
        crate::queue::node::spawn(&c.st);
        let (both, both_secret) = token(&c, "both").await;
        let (plain, plain_secret) = crate::queue::tokens::create(&c.pool, "plain")
            .await
            .map(|(r, s)| (r.id, s))
            .unwrap();
        hello(&c, &both_secret, "0.2.0", "linux-x64", json!([])).await;
        hello(&c, &plain_secret, "0.2.0", "linux-x64", json!([])).await;
        let (b, p) = (format!("t{both}:i1"), format!("t{plain}:i1"));
        assert!(c.st.queue.worker(&b).is_some() && c.st.queue.worker(&p).is_some());
        c.st.engine.reconfigure().await;
        let gone = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while c.st.queue.worker(&b).is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await;
        assert!(gone.is_ok(), "the node is told to say hello again");
        assert!(
            c.st.queue.worker(&p).is_some(),
            "a jobs worker keeps its instance"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn the_tokens_list_and_the_metrics_read_the_front_per_request(pool: PgPool) {
        let c = ctx(pool, true).await;
        let a = user(&c.pool, "admin", true, true).await;
        let admin = auth(&session::token(&c.st, a, "admin").await);
        let (id, _) = token(&c, "playback").await;
        let (plain, _) = crate::queue::tokens::create(&c.pool, "plain")
            .await
            .map(|(r, s)| (r.id, s))
            .unwrap();
        let entry = json!({"id": format!("t{id}"), "name": "gpu", "url": "https://gpu.example.com",
            "state": "up", "sessions": 2, "transcodes": 1,
            "devices": [{"id": "gpu0", "hwAccel": "nvenc", "encoders": ["hevc_nvenc"],
                "playbackReads": 1, "saturated": true, "usable": true}],
            "cpu": {"playbackRuns": 0, "ffmpegSlots": 4, "saturated": false}});
        c.fake.script("GET", "/v1/nodes", vec![ok(json!([entry]))]);
        let (s, list) = call(&c.app, "GET", "/api/optimize/workers/tokens", &admin, None).await;
        assert_eq!(s, 200);
        let row = |n: i32| {
            list.as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == n)
                .unwrap()
                .clone()
        };
        assert_eq!(
            (
                row(id)["node"]["state"].clone(),
                row(id)["node"]["sessions"].clone()
            ),
            (json!("up"), json!(2))
        );
        assert!(
            row(id)["node"].get("url").is_none(),
            "the URL stays admin-side"
        );
        assert!(row(plain)["node"].is_null());
        let res = c
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/system/metrics")
                    .header("authorization", &admin[0].1)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let text = String::from_utf8(
            axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        for line in [
            format!("fliks_playback_node_up{{node=\"t{id}\"}} 1"),
            format!("fliks_playback_node_sessions{{node=\"t{id}\"}} 2"),
            format!("fliks_playback_node_transcodes{{node=\"t{id}\"}} 1"),
            format!("fliks_playback_node_reads{{node=\"t{id}\",device=\"gpu0\"}} 1"),
            format!("fliks_playback_node_saturated{{node=\"t{id}\",device=\"gpu0\"}} 1"),
        ] {
            assert!(text.contains(&line), "{line}");
        }
        c.fake.script("GET", "/v1/nodes", vec![status(503)]);
        let (_, list) = call(&c.app, "GET", "/api/optimize/workers/tokens", &admin, None).await;
        assert!(
            list[0]["node"].is_null(),
            "a front that does not answer gives no node"
        );
    }
}

mod resolve {
    use super::*;
    use std::os::unix::fs::symlink;

    struct World {
        c: Ctx,
        /// A user with access to the library, one without, an admin.
        member: (i32, String),
        outsider: (i32, String),
        admin: (i32, String),
        file: i32,
        loose: i32,
        subtitle: i32,
        linked: i32,
        missing: i32,
    }

    async fn world(pool: PgPool) -> World {
        let c = ctx(pool, true).await;
        let p = &c.pool;
        let root = c.dir.join("lib");
        let movie = root.join("Movie");
        fs::create_dir_all(&movie).unwrap();
        fs::write(movie.join("a.mkv"), b"x").unwrap();
        fs::write(movie.join("a.fr.SRT"), b"1").unwrap();
        fs::write(c.dir.join("secret.mkv"), b"s").unwrap();
        symlink(c.dir.join("secret.mkv"), movie.join("link.mkv")).unwrap();
        let lib: i32 = sqlx::query_scalar(
            r#"WITH l AS (INSERT INTO libraries (name) VALUES ('L') RETURNING id), f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, $1 FROM l) SELECT id FROM l"#,
        )
        .bind(root.to_str().unwrap())
        .fetch_one(p)
        .await
        .unwrap();
        let media: i32 = sqlx::query_scalar(r#"INSERT INTO media (title, type, "libraryId", "folderName") VALUES ('M', 'movie', $1, 'Movie') RETURNING id"#)
            .bind(lib)
            .fetch_one(p)
            .await
            .unwrap();
        let orphan: i32 = sqlx::query_scalar(
            r#"INSERT INTO media (title, type) VALUES ('O', 'movie') RETURNING id"#,
        )
        .fetch_one(p)
        .await
        .unwrap();
        let file = |media: i32, rel: &'static str| {
            let p = p.clone();
            async move {
                sqlx::query_scalar::<_, i32>(r#"INSERT INTO media_files ("relativePath", size, quality, "mediaId", "folderId") VALUES ($1, 1, 'x', $2, (SELECT min(id) FROM library_folders)) RETURNING id"#)
                    .bind(rel)
                    .bind(media)
                    .fetch_one(&p)
                    .await
                    .unwrap()
            }
        };
        let (ok_file, loose, linked, missing) = (
            file(media, "Movie/a.mkv").await,
            file(orphan, "orphan.mkv").await,
            file(media, "Movie/link.mkv").await,
            file(media, "Movie/gone.mkv").await,
        );
        let sub = |rel: Option<&'static str>| {
            let p = p.clone();
            async move {
                sqlx::query_scalar::<_, i32>(r#"INSERT INTO subtitle_files (language, "providerType", "filePath", "mediaId") VALUES ('fr', 'disk', $1, $2) RETURNING id"#)
                    .bind(rel)
                    .bind(media)
                    .fetch_one(&p)
                    .await
                    .unwrap()
            }
        };
        let subtitle = sub(Some("Movie/a.fr.SRT")).await;
        let mut users = vec![];
        for (name, admin) in [("member", false), ("outsider", false), ("admin", true)] {
            let id = user(p, name, admin, true).await;
            users.push((id, session::token(&c.st, id, name).await));
        }
        sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") VALUES ($1, $2)"#)
            .bind(users[0].0)
            .bind(lib)
            .execute(p)
            .await
            .unwrap();
        World {
            member: users[0].clone(),
            outsider: users[1].clone(),
            admin: users[2].clone(),
            file: ok_file,
            loose,
            subtitle,
            linked,
            missing,
            c,
        }
    }

    fn host(w: &World) -> Vec<(&'static str, String)> {
        vec![(
            "authorization",
            format!("Bearer {}", w.c.st.engine.host_token()),
        )]
    }

    async fn resolve(w: &World, body: Value) -> (u16, Value) {
        call(&w.c.app, "POST", "/engine/resolve", &host(w), Some(body)).await
    }

    fn denied() -> Value {
        json!({"allow": false, "ttlS": 60.0})
    }

    fn path_of(w: &World, rel: &str) -> String {
        w.c.dir
            .join("lib/Movie")
            .join(rel)
            .to_str()
            .unwrap()
            .to_owned()
    }

    #[sqlx::test(migrations = false)]
    async fn allows_stream_with_every_credential_form(pool: PgPool) {
        let w = world(pool).await;
        let token = w.member.1.clone();
        let scoped = session::stream(&w.c.st, w.member.0, "member").await;
        for (name, credential) in [
            ("bearer", format!("Bearer {token}")),
            ("bare ?token=", token.clone()),
            ("cookie", format!("x=1; fliks_access={token}")),
            ("stream-scoped token", scoped.clone()),
            ("scoped as bearer", format!("Bearer {scoped}")),
        ] {
            let (s, b) = resolve(
                &w,
                json!({"mediaId": w.file, "credential": credential, "purpose": "stream"}),
            )
            .await;
            assert_eq!(s, 200, "{name}");
            assert_eq!(
                b,
                json!({"allow": true, "ownerId": w.member.0.to_string(), "path": path_of(&w, "a.mkv"), "ttlS": 60.0}),
                "{name}"
            );
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_file_bound_stream_token_opens_only_its_file(pool: PgPool) {
        let w = world(pool).await;
        let jwt = &w.c.st.jwt;
        let sid = session::new(&w.c.st, w.member.0).await;
        let bound = |file: i32| {
            jwt.sign_stream_for(w.member.0, "member", sid, file as u32)
                .unwrap()
                .token
        };
        let ask = |credential: String, media: i32, purpose: &str| {
            resolve(
                &w,
                json!({"mediaId": media, "credential": credential, "purpose": purpose}),
            )
        };
        let (_, own) = ask(bound(w.file), w.file, "stream").await;
        assert_eq!(own["allow"], true);
        for purpose in ["stream", "download", "sprite"] {
            assert_eq!(
                ask(bound(w.file), w.loose, purpose).await.1,
                denied(),
                "{purpose}"
            );
        }
        assert_eq!(
            ask(bound(w.loose), w.file, "stream").await.1["allow"],
            false
        );
        // Legacy unbound stream token and the access token still open any readable file.
        let legacy = jwt.sign_stream(w.member.0, "member", sid).unwrap().token;
        assert_eq!(ask(legacy, w.file, "stream").await.1["allow"], true);
        assert_eq!(
            ask(w.member.1.clone(), w.file, "stream").await.1["allow"],
            true
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_probe_needs_a_user_credential_and_no_file(pool: PgPool) {
        let w = world(pool).await;
        let ask = |credential: String, media: i32| {
            resolve(
                &w,
                json!({"mediaId": media, "credential": credential, "purpose": "probe"}),
            )
        };
        let (_, body) = ask(w.member.1.clone(), 0).await;
        assert_eq!(body["allow"], true);
        assert!(body["path"].is_null());
        assert_eq!(ask("not-a-token".into(), 0).await.1, denied());
    }

    #[sqlx::test(migrations = false)]
    async fn a_download_token_opens_the_stream_and_download_of_its_file_only(pool: PgPool) {
        let w = world(pool).await;
        let jwt = &w.c.st.jwt;
        let sid = session::new(&w.c.st, w.member.0).await;
        let token = |file: i32| {
            jwt.sign_download(w.member.0, "member", sid, file as u32)
                .unwrap()
                .token
        };
        let ask = |credential: String, media: i32, purpose: &str| {
            resolve(
                &w,
                json!({"mediaId": media, "credential": credential, "purpose": purpose, "streamIndex": 3}),
            )
        };
        for purpose in ["stream", "download"] {
            assert_eq!(ask(token(w.file), w.file, purpose).await.1["allow"], true);
            assert_eq!(
                ask(token(w.file), w.loose, purpose).await.1,
                denied(),
                "another file, {purpose}"
            );
        }
        for purpose in ["sprite", "live", "probe"] {
            assert_eq!(
                ask(token(w.file), w.file, purpose).await.1,
                denied(),
                "{purpose}"
            );
        }
        assert_eq!(
            ask(token(w.file), w.file, "subtitle").await.1["format"],
            "embedded"
        );
        assert_eq!(
            ask(token(w.file), w.loose, "subtitle").await.1,
            denied(),
            "another file, subtitle"
        );
        a_bound_token_reads_the_subtitles_of_its_file_only(&w, token(w.file)).await;
        let now = chrono::Utc::now().timestamp();
        let forged = |claims: serde_json::Value| {
            jsonwebtoken::encode(
                &jsonwebtoken::Header::default(),
                &claims,
                &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
            )
            .unwrap()
        };
        let claims = |sub: i32, sid: i32, mf: Option<i32>, exp: i64| json!({"sub": sub, "sid": sid, "scope": "download", "mf": mf, "exp": exp});
        let expired = forged(claims(w.member.0, sid, Some(w.file), now - 1));
        assert_eq!(ask(expired, w.file, "stream").await.1, denied());
        let unbound = forged(claims(w.member.0, sid, None, now + 60));
        assert_eq!(ask(unbound, w.file, "stream").await.1, denied());
        let foreign = session::new(&w.c.st, w.outsider.0).await;
        let borrowed = jwt
            .sign_download(w.member.0, "member", foreign, w.file as u32)
            .unwrap()
            .token;
        assert_eq!(ask(borrowed, w.file, "stream").await.1, denied());
        sqlx::query(r#"UPDATE sessions SET "revokedAt" = now() WHERE id = $1"#)
            .bind(sid)
            .execute(&w.c.pool)
            .await
            .unwrap();
        assert_eq!(ask(token(w.file), w.file, "download").await.1, denied());
    }

    /// Its own file's subtitle and its media's file-less one open; another file's or media's do not.
    async fn a_bound_token_reads_the_subtitles_of_its_file_only(w: &World, token: String) {
        let lib: i32 = sqlx::query_scalar("SELECT id FROM libraries")
            .fetch_one(&w.c.pool)
            .await
            .unwrap();
        let other: i32 = sqlx::query_scalar(r#"INSERT INTO media (title, type, "libraryId", "folderName") VALUES ('N', 'movie', $1, 'Movie') RETURNING id"#)
            .bind(lib)
            .fetch_one(&w.c.pool)
            .await
            .unwrap();
        let add = |media: Option<i32>, file: Option<i32>| {
            sqlx::query_scalar::<_, i32>(
                r#"INSERT INTO subtitle_files (language, "providerType", "filePath", "mediaId", "mediaFileId")
                   VALUES ('en', 'disk', 'Movie/a.fr.SRT', COALESCE($1, (SELECT "mediaId" FROM media_files WHERE id = $3)), $2) RETURNING id"#,
            )
            .bind(media)
            .bind(file)
            .bind(w.file)
            .fetch_one(&w.c.pool)
        };
        let cases = [
            (w.subtitle, true),
            (add(None, Some(w.file)).await.unwrap(), true),
            (add(None, Some(w.missing)).await.unwrap(), false),
            (add(Some(other), None).await.unwrap(), false),
        ];
        for (id, own) in cases {
            for (credential, allowed) in [(token.as_str(), own), (w.member.1.as_str(), true)] {
                let body = json!({"mediaId": w.file, "credential": credential, "purpose": "subtitle", "subtitleId": id});
                assert_eq!(resolve(w, body).await.1["allow"], allowed, "subtitle {id}");
            }
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_file_whose_edition_sits_in_a_hidden_library_is_denied(pool: PgPool) {
        let w = world(pool).await;
        let p = &w.c.pool;
        let media: i32 = sqlx::query_scalar(r#"SELECT "mediaId" FROM media_files WHERE id = $1"#)
            .bind(w.file)
            .fetch_one(p)
            .await
            .unwrap();
        let mut conn = p.acquire().await.unwrap();
        crate::media::items::create_shell(
            &mut conn,
            media,
            fliks_domain::media::kind::MediaKind::Movie,
            Default::default(),
        )
        .await
        .unwrap();
        drop(conn);
        let link = crate::media::items::Link {
            file: w.file,
            owner: None,
            last: None,
        };
        crate::media::items::attach(p, media, &[link])
            .await
            .unwrap();
        let ask = |token: &str, purpose: &str| {
            resolve(
                &w,
                json!({"mediaId": w.file, "credential": token, "purpose": purpose, "streamIndex": 3}),
            )
        };
        for purpose in ["stream", "download", "sprite", "subtitle"] {
            let (_, b) = ask(&w.member.1, purpose).await;
            assert_eq!(b["allow"], true, "{purpose}");
        }
    }

    async fn device_token(w: &World, user: i32, kind: crate::device_tokens::Kind) -> String {
        let (token, hash) = crate::device_tokens::issue(kind);
        sqlx::query(
            r#"INSERT INTO device_tokens ("userId", name, kind, hash) VALUES ($1, 'r', $2::text::device_token_kind, $3)"#,
        )
        .bind(user)
        .bind(kind.as_str())
        .bind(hash)
        .execute(&w.c.pool)
        .await
        .unwrap();
        token
    }

    /// Makes the world's file the part of an item of an edition of `family`.
    async fn in_edition(w: &World, family: &str) {
        sqlx::query(
            r#"WITH e AS (INSERT INTO editions ("mediaId", family) SELECT "mediaId", $2 FROM media_files WHERE id = $1 RETURNING id, "mediaId"),
                    i AS (INSERT INTO items ("mediaId", "editionId") SELECT "mediaId", id FROM e RETURNING id, "mediaId")
               INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) SELECT id, $1, "mediaId", 0, 0 FROM i"#,
        )
        .bind(w.file)
        .bind(family)
        .execute(&w.c.pool)
        .await
        .unwrap();
    }

    fn basic(identifier: &str, password: &str) -> String {
        use base64::{Engine, engine::general_purpose::STANDARD};
        format!(
            "Basic {}",
            STANDARD.encode(format!("{identifier}:{password}"))
        )
    }

    async fn ask_basic(w: &World, id: &str, token: &str) -> Value {
        ask_device(w, &basic(id, token), Some("basic"), "stream").await
    }

    async fn ask_device(w: &World, credential: &str, source: Option<&str>, purpose: &str) -> Value {
        let mut body = json!({"mediaId": w.file, "credential": credential, "purpose": purpose, "streamIndex": 1});
        if let Some(s) = source {
            body["credentialSource"] = json!(s);
        }
        resolve(w, body).await.1
    }

    #[sqlx::test(migrations = false)]
    async fn a_device_token_reads_files_through_basic_with_a_short_ttl(pool: PgPool) {
        let w = world(pool).await;
        in_edition(&w, "text").await;
        let token = device_token(&w, w.member.0, crate::device_tokens::Kind::Opds).await;
        for purpose in ["stream", "download", "sprite", "subtitle"] {
            let b = ask_device(&w, &basic("anything", &token), Some("basic"), purpose).await;
            assert_eq!(b["allow"], true, "{purpose}");
            assert_eq!(b["ownerId"], w.member.0.to_string(), "{purpose}");
            assert_eq!(b["ttlS"], 30.0, "{purpose}");
        }
        let b = ask_device(&w, &basic("", &token), Some("basic"), "stream").await;
        assert_eq!(b["path"], path_of(&w, "a.mkv"));
        let last: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar(r#"SELECT "lastUsedAt" FROM device_tokens"#)
                .fetch_one(&w.c.pool)
                .await
                .unwrap();
        assert!(last.is_some());
    }

    #[sqlx::test(migrations = false)]
    async fn a_device_token_opens_only_what_its_kind_and_source_allow(pool: PgPool) {
        let w = world(pool).await;
        let opds = device_token(&w, w.member.0, crate::device_tokens::Kind::Opds).await;
        let kosync = device_token(&w, w.member.0, crate::device_tokens::Kind::Kosync).await;
        let kobo = device_token(&w, w.member.0, crate::device_tokens::Kind::Kobo).await;
        for (name, credential, source) in [
            ("no source", basic("x", &opds), None),
            ("in the query", opds.clone(), Some("query")),
            ("in the path", opds.clone(), Some("path")),
            ("as a bearer", format!("Bearer {opds}"), Some("bearer")),
            (
                "as a cookie",
                format!("fliks_access={opds}"),
                Some("cookie"),
            ),
            ("kosync token", basic("x", &kosync), Some("basic")),
            ("kobo token as basic", basic("x", &kobo), Some("basic")),
            (
                "kobo token as bearer",
                format!("Bearer {kobo}"),
                Some("bearer"),
            ),
            ("kobo token in the query", kobo.clone(), Some("query")),
            (
                "kosync key",
                basic("x", &crate::device_tokens::hash(&kosync)),
                Some("basic"),
            ),
            ("a password", basic("x", "hunter2"), Some("basic")),
            ("no password", "Basic eA==".to_owned(), Some("basic")),
            ("garbage", "Basic !!!".to_owned(), Some("basic")),
        ] {
            assert_eq!(
                ask_device(&w, &credential, source, "stream").await,
                denied(),
                "{name}"
            );
        }
        let live = resolve(
            &w,
            json!({"mediaId": "sid", "credential": basic("x", &opds), "credentialSource": "basic", "purpose": "live"}),
        )
        .await
        .1;
        assert_eq!(live, denied(), "live is out of scope");
        assert_eq!(
            ask_device(&w, &kobo, Some("path"), "download").await,
            denied(),
            "a kobo token never reads a file that is not a text edition"
        );
        in_edition(&w, "text").await;
        let b = ask_device(&w, &kobo, Some("path"), "download").await;
        assert_eq!(
            b["allow"], true,
            "a kobo token downloads a text edition from the path"
        );
        for purpose in ["stream", "sprite", "subtitle"] {
            assert_eq!(
                ask_device(&w, &kobo, Some("path"), purpose).await,
                denied(),
                "{purpose} is outside the purposes of a kobo token"
            );
        }
        let jwt = w.member.1.clone();
        assert_eq!(
            ask_device(&w, &format!("Bearer {jwt}"), Some("basic"), "stream").await,
            denied(),
            "a basic credential is never a JWT"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn an_opds_token_reads_every_family_its_catalogue_serves(pool: PgPool) {
        let w = world(pool).await;
        let token = device_token(&w, w.member.0, crate::device_tokens::Kind::Opds).await;
        let credential = basic("r", &token);
        let asks = |purpose: &'static str| ask_device(&w, &credential, Some("basic"), purpose);
        assert_eq!(asks("stream").await, denied(), "a file with no edition");
        in_edition(&w, "video").await;
        for (family, allowed) in [
            ("video", false),
            ("audio", true),
            ("text", true),
            ("image", true),
        ] {
            sqlx::query("UPDATE editions SET family = $1")
                .bind(family)
                .execute(&w.c.pool)
                .await
                .unwrap();
            for purpose in ["stream", "download"] {
                assert_eq!(asks(purpose).await["allow"], allowed, "{family} {purpose}");
            }
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_device_token_never_reads_more_than_its_owner(pool: PgPool) {
        let w = world(pool).await;
        let p = &w.c.pool;
        in_edition(&w, "text").await;
        let kind = crate::device_tokens::Kind::Opds;
        let member = device_token(&w, w.member.0, kind).await;
        let outsider = device_token(&w, w.outsider.0, kind).await;
        let admin = device_token(&w, w.admin.0, kind).await;
        assert_eq!(ask_basic(&w, "r", &member).await["allow"], true);
        assert_eq!(
            ask_basic(&w, "r", &outsider).await,
            json!({"allow": false, "ttlS": 60.0})
        );
        assert_eq!(ask_basic(&w, "r", &admin).await["allow"], true);

        sqlx::query(r#"UPDATE users SET enabled = false WHERE id = $1"#)
            .bind(w.admin.0)
            .execute(p)
            .await
            .unwrap();
        assert_eq!(
            ask_basic(&w, "r", &admin).await,
            denied(),
            "a disabled owner"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_revoked_or_renewed_device_token_stops_resolving(pool: PgPool) {
        let w = world(pool).await;
        in_edition(&w, "text").await;
        let token = device_token(&w, w.member.0, crate::device_tokens::Kind::Opds).await;
        assert_eq!(ask_basic(&w, "r", &token).await["allow"], true);
        let (_, hash) = crate::device_tokens::issue(crate::device_tokens::Kind::Opds);
        sqlx::query(r#"UPDATE device_tokens SET hash = $1"#)
            .bind(hash)
            .execute(&w.c.pool)
            .await
            .unwrap();
        assert_eq!(ask_basic(&w, "r", &token).await, denied(), "renewed");
        let again = device_token(&w, w.member.0, crate::device_tokens::Kind::Opds).await;
        assert_eq!(ask_basic(&w, "r", &again).await["allow"], true);
        sqlx::query("DELETE FROM device_tokens")
            .execute(&w.c.pool)
            .await
            .unwrap();
        assert_eq!(ask_basic(&w, "r", &again).await, denied(), "revoked");
    }

    #[sqlx::test(migrations = false)]
    async fn a_subsonic_stream_credential_follows_its_row_and_its_file(pool: PgPool) {
        let w = world(pool).await;
        let kind = crate::device_tokens::Kind::Subsonic;
        device_token(&w, w.member.0, kind).await;
        let row: i32 = sqlx::query_scalar("SELECT id FROM device_tokens")
            .fetch_one(&w.c.pool)
            .await
            .unwrap();
        let stamp = crate::device_tokens::stream_stamp(&w.c.pool, row)
            .await
            .unwrap()
            .unwrap();
        let sign = |user: i32, file: i32| {
            w.c.st
                .jwt
                .sign_stream_for_device(user, "x", row, &stamp, file as u32, 60)
                .unwrap()
                .token
        };
        let ask = |credential: String, file: i32, purpose: &'static str| {
            let w = &w;
            async move {
                resolve(
                    w,
                    json!({"mediaId": file, "credential": credential, "purpose": purpose, "credentialSource": "query"}),
                )
                .await
                .1
            }
        };
        let own = sign(w.member.0, w.file);
        for purpose in ["stream", "download"] {
            let b = ask(own.clone(), w.file, purpose).await;
            assert_eq!(b["allow"], true, "{purpose}");
            assert_eq!(b["ttlS"], 30.0, "{purpose}");
        }
        assert_eq!(
            ask(own.clone(), w.file, "sprite").await,
            denied(),
            "purpose"
        );
        assert_eq!(
            ask(own.clone(), w.loose, "stream").await,
            denied(),
            "another file"
        );
        assert_eq!(
            ask(sign(w.admin.0, w.file), w.file, "stream").await,
            denied(),
            "another owner"
        );
        let (token, _) = crate::device_tokens::issue(kind);
        assert_eq!(
            ask_device(&w, &basic("x", &token), Some("basic"), "stream").await,
            denied(),
            "the token itself opens nothing"
        );
        sqlx::query(r#"UPDATE device_tokens SET "hash" = $1"#)
            .bind(crate::device_tokens::hash("renewed"))
            .execute(&w.c.pool)
            .await
            .unwrap();
        assert_eq!(
            ask(own.clone(), w.file, "stream").await,
            denied(),
            "renewed"
        );
        sqlx::query("DELETE FROM device_tokens")
            .execute(&w.c.pool)
            .await
            .unwrap();
        assert_eq!(ask(own, w.file, "stream").await, denied(), "revoked");
    }

    /// A book of an audio item (two parts, then a one-file item) and a text item, in the movie's library.
    async fn book(w: &World) -> (i32, [i32; 4]) {
        let p = &w.c.pool;
        let dir = w.c.dir.join("lib/Book");
        fs::create_dir_all(&dir).unwrap();
        let names = ["p1.mp3", "p2.mp3", "solo.m4b", "b.epub"];
        for n in names {
            fs::write(dir.join(n), b"x").unwrap();
        }
        let media: i32 = sqlx::query_scalar(r#"INSERT INTO media (title, type, "libraryId", "folderName") SELECT 'B', 'book', "libraryId", 'Book' FROM media WHERE id = (SELECT "mediaId" FROM media_files WHERE id = $1) RETURNING id"#)
            .bind(w.file)
            .fetch_one(p)
            .await
            .unwrap();
        let mut files = [0; 4];
        for (i, n) in names.into_iter().enumerate() {
            let family = if n == "b.epub" { "text" } else { "audio" };
            let item: i32 = if i == 1 {
                sqlx::query_scalar(r#"SELECT "itemId" FROM item_parts WHERE "mediaFileId" = $1"#)
                    .bind(files[0])
                    .fetch_one(p)
                    .await
                    .unwrap()
            } else {
                sqlx::query_scalar(r#"WITH e AS (INSERT INTO editions ("mediaId", family) VALUES ($1, $2) RETURNING id) INSERT INTO items ("mediaId", "editionId") SELECT $1, id FROM e RETURNING id"#)
                    .bind(media)
                    .bind(family)
                    .fetch_one(p)
                    .await
                    .unwrap()
            };
            files[i] = sqlx::query_scalar(r#"WITH f AS (INSERT INTO media_files ("relativePath", size, quality, "streamInfo", "mediaId", "folderId") VALUES ($1, 1, 'x', $2, $3, (SELECT min(id) FROM library_folders)) RETURNING id), q AS (INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) SELECT $4, id, $3, 0, $5 FROM f RETURNING 1) SELECT id FROM f"#)
                .bind(format!("Book/{n}"))
                .bind(json!({"durationSeconds": 12.5}))
                .bind(media)
                .bind(item)
                .bind(i32::from(i == 1))
                .fetch_one(p)
                .await
                .unwrap();
        }
        (media, files)
    }

    #[sqlx::test(migrations = false)]
    async fn an_audio_item_answers_its_parts_and_a_text_file_its_mime(pool: PgPool) {
        let w = world(pool).await;
        let (_, f) = book(&w).await;
        let ask = |file: i32, token: &str, purpose: &str| {
            resolve(
                &w,
                json!({"mediaId": file, "credential": token, "purpose": purpose}),
            )
        };
        let dir = |n: &str| {
            w.c.dir
                .join("lib/Book")
                .join(n)
                .to_str()
                .unwrap()
                .to_owned()
        };
        let part = |n: &str| json!({"path": dir(n), "durationS": 12.5, "format": "audio/mpeg"});
        let owner = w.member.0.to_string();
        for (file, own) in [(f[0], "p1.mp3"), (f[1], "p2.mp3")] {
            for purpose in ["stream", "download"] {
                let (_, b) = ask(file, &w.member.1, purpose).await;
                let mut want = json!({"allow": true, "ownerId": owner, "ttlS": 60.0, "path": dir(own), "format": "audio/mpeg",
                           "parts": [part("p1.mp3"), part("p2.mp3")]});
                if purpose == "download" {
                    want["rateBps"] = 0.into();
                    want["maxConcurrent"] = 0.into();
                }
                assert_eq!(b, want, "{file} {purpose}");
            }
        }
        let (_, b) = ask(f[2], &w.member.1, "stream").await;
        let solo = json!([{"path": dir("solo.m4b"), "durationS": 12.5, "format": "audio/mp4"}]);
        assert_eq!(b["parts"], solo, "an item of one file still answers parts");
        assert_eq!(b["path"], dir("solo.m4b"), "the file route reads the path");
        let (_, b) = ask(f[3], &w.member.1, "download").await;
        assert_eq!(
            b,
            json!({"allow": true, "ownerId": owner, "ttlS": 60.0, "path": dir("b.epub"), "format": "application/epub+zip",
                   "rateBps": 0, "maxConcurrent": 0})
        );
        let (_, b) = ask(w.file, &w.member.1, "stream").await;
        assert!(
            b.get("format").is_none() && b.get("parts").is_none(),
            "video is as before"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn an_abs_stream_credential_opens_audio_files_and_never_a_text_edition(pool: PgPool) {
        let w = world(pool).await;
        let (_, f) = book(&w).await;
        device_token(&w, w.member.0, crate::device_tokens::Kind::Abs).await;
        let row: i32 = sqlx::query_scalar("SELECT id FROM device_tokens")
            .fetch_one(&w.c.pool)
            .await
            .unwrap();
        let stamp = crate::device_tokens::stream_stamp(&w.c.pool, row)
            .await
            .unwrap()
            .unwrap();
        let ask = |file: i32| {
            let credential =
                w.c.st
                    .jwt
                    .sign_stream_for_device(w.member.0, "x", row, &stamp, file as u32, 60)
                    .unwrap()
                    .token;
            let w = &w;
            async move {
                resolve(
                    w,
                    json!({"mediaId": file, "credential": credential, "purpose": "stream", "credentialSource": "query"}),
                )
                .await
                .1
            }
        };
        assert_eq!(ask(f[0]).await["allow"], true, "an audio part");
        assert_eq!(ask(f[3]).await, denied(), "a text edition");
    }

    #[sqlx::test(migrations = false)]
    async fn a_live_token_opens_only_its_own_viewer(pool: PgPool) {
        let w = world(pool).await;
        let sid = session::new(&w.c.st, w.member.0).await;
        let live =
            w.c.st
                .jwt
                .sign_live(w.member.0, "member", sid, "sid-x")
                .unwrap()
                .token;
        let ask = |media: Value, purpose: &str| {
            resolve(
                &w,
                json!({"mediaId": media, "credential": live, "purpose": purpose}),
            )
        };
        let (_, own) = ask(json!("sid-x"), "live").await;
        assert_eq!(
            own,
            json!({"allow": false, "ownerId": w.member.0.to_string(), "ttlS": 60.0}),
            "its own sid reaches the viewer lookup (unknown to the fake engine)"
        );
        assert_eq!(ask(json!("sid-y"), "live").await.1, denied());
        assert_eq!(ask(json!(w.file), "stream").await.1, denied());
    }

    #[sqlx::test(migrations = false)]
    async fn a_live_denial_names_a_known_user_and_never_an_unknown_one(pool: PgPool) {
        let w = world(pool).await;
        let ask = |credential: String, purpose: &str| {
            resolve(
                &w,
                json!({"mediaId": "sid-x", "credential": credential, "purpose": purpose}),
            )
        };
        let (s, b) = ask(format!("Bearer {}", w.member.1), "live").await;
        assert_eq!(s, 200);
        assert_eq!(
            b,
            json!({"allow": false, "ownerId": w.member.0.to_string(), "ttlS": 60.0})
        );
        for credential in ["Bearer garbage".to_owned(), "x=1; y=2".to_owned()] {
            assert_eq!(ask(credential, "live").await.1, denied());
        }
        let (_, b) = resolve(
            &w,
            json!({"mediaId": w.loose, "credential": format!("Bearer {}", w.outsider.1), "purpose": "stream"}),
        )
        .await;
        assert_eq!(b, denied(), "only a live denial names its owner");
    }

    #[sqlx::test(migrations = false)]
    async fn download_sprite_and_the_subtitle_purposes(pool: PgPool) {
        let w = world(pool).await;
        let cred = format!("Bearer {}", w.member.1);
        let ask = |extra: Value| {
            let mut body = json!({"mediaId": w.file, "credential": cred});
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            resolve(&w, body)
        };
        let (_, b) = ask(json!({"purpose": "download"})).await;
        assert_eq!(b["path"], path_of(&w, "a.mkv"));
        let (_, b) = ask(json!({"purpose": "sprite"})).await;
        assert!(b["allow"].as_bool().unwrap() && b["path"].is_null(), "{b}");
        let (_, b) = ask(json!({"purpose": "subtitle", "subtitleId": w.subtitle})).await;
        assert_eq!(
            (b["format"].clone(), b["path"].clone()),
            (json!("srt"), json!(path_of(&w, "a.fr.SRT")))
        );
        let (_, b) = ask(json!({"purpose": "subtitle", "streamIndex": 2})).await;
        assert_eq!(
            (b["format"].clone(), b["path"].clone()),
            (json!("embedded"), json!(path_of(&w, "a.mkv")))
        );
        assert_eq!(ask(json!({"purpose": "subtitle"})).await.1, denied());
        assert_eq!(
            ask(json!({"purpose": "subtitle", "subtitleId": 99999}))
                .await
                .1,
            denied()
        );
    }

    #[sqlx::test(migrations = false)]
    async fn the_library_acl_decides(pool: PgPool) {
        let w = world(pool).await;
        let ask = |token: &str, id: i32, extra: Value| {
            let mut body = json!({"mediaId": id, "credential": format!("Bearer {token}"), "purpose": "stream"});
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            resolve(&w, body)
        };
        assert_eq!(ask(&w.member.1, w.file, json!({})).await.1["allow"], true);
        assert_eq!(ask(&w.admin.1, w.file, json!({})).await.1["allow"], true);
        assert_eq!(ask(&w.outsider.1, w.file, json!({})).await.1, denied());
        let sub = json!({"purpose": "subtitle", "subtitleId": w.subtitle});
        assert_eq!(ask(&w.outsider.1, w.file, sub.clone()).await.1, denied());
        assert_eq!(ask(&w.admin.1, w.file, sub).await.1["format"], "srt");
        assert_eq!(
            ask(&w.admin.1, w.loose, json!({})).await.1,
            denied(),
            "no library: a 404 for admins too"
        );
        assert_eq!(ask(&w.admin.1, 999_999, json!({})).await.1, denied());
    }

    #[sqlx::test(migrations = false)]
    async fn paths_that_leave_the_media_root_or_the_disk_are_denied(pool: PgPool) {
        let w = world(pool).await;
        for id in [w.linked, w.missing] {
            let (s, b) = resolve(&w, json!({"mediaId": id, "credential": format!("Bearer {}", w.admin.1), "purpose": "stream"})).await;
            assert_eq!((s, b), (200, denied()), "file {id}");
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_subtitle_without_a_path_or_outside_the_root_is_denied(pool: PgPool) {
        let w = world(pool).await;
        let media: i32 = sqlx::query_scalar(r#"SELECT "mediaId" FROM media_files WHERE id = $1"#)
            .bind(w.file)
            .fetch_one(&w.c.pool)
            .await
            .unwrap();
        for rel in [None, Some("../secret.mkv"), Some("nope.srt"), Some("  ")] {
            let id: i32 = sqlx::query_scalar(r#"INSERT INTO subtitle_files (language, "providerType", "filePath", "mediaId") VALUES ('en', 'disk', $1, $2) RETURNING id"#)
                .bind(rel)
                .bind(media)
                .fetch_one(&w.c.pool)
                .await
                .unwrap();
            let body = json!({"mediaId": w.file, "credential": format!("Bearer {}", w.admin.1), "purpose": "subtitle", "subtitleId": id});
            assert_eq!(resolve(&w, body).await.1, denied(), "{rel:?}");
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bad_users_and_bad_credentials_are_denied(pool: PgPool) {
        let w = world(pool).await;
        let off = user(&w.c.pool, "off", false, false).await;
        let off_token = session::token(&w.c.st, off, "off").await;
        let sid = session::new(&w.c.st, w.member.0).await;
        let forged =
            crate::auth_token::Jwt::new("another-secret-of-32-bytes-or-more!!", 3600, 3600)
                .sign_access(w.member.0, "member", sid)
                .unwrap()
                .token;
        let gone = w.c.st.jwt.sign_access(999_999, "gone", sid).unwrap().token;
        let revoked = session::new(&w.c.st, w.member.0).await;
        let on_revoked =
            w.c.st
                .jwt
                .sign_stream(w.member.0, "member", revoked)
                .unwrap()
                .token;
        sqlx::query(r#"UPDATE sessions SET "revokedAt" = now() WHERE id = $1"#)
            .bind(revoked)
            .execute(&w.c.pool)
            .await
            .unwrap();
        for (name, credential) in [
            ("a revoked session", format!("Bearer {on_revoked}")),
            ("a disabled user", format!("Bearer {off_token}")),
            ("an unknown user", format!("Bearer {gone}")),
            ("a forged token", format!("Bearer {forged}")),
            ("garbage", "Bearer nope".to_owned()),
            ("an empty credential", String::new()),
            ("a cookie without the token", "a=b".to_owned()),
            ("an empty cookie token", "fliks_access=".to_owned()),
        ] {
            let (s, b) = resolve(
                &w,
                json!({"mediaId": w.file, "credential": credential, "purpose": "stream"}),
            )
            .await;
            assert_eq!((s, b), (200, denied()), "{name}");
        }
    }

    #[sqlx::test(migrations = false)]
    async fn media_ids_that_are_not_file_ids_are_denied_and_strings_are_parsed(pool: PgPool) {
        let w = world(pool).await;
        let cred = format!("Bearer {}", w.member.1);
        for bad in [
            json!("abc"),
            json!(0),
            json!(-3),
            json!(1.5),
            json!(true),
            json!(["1"]),
            json!(1e12),
        ] {
            let (s, b) = resolve(
                &w,
                json!({"mediaId": bad, "credential": cred, "purpose": "stream"}),
            )
            .await;
            assert_eq!((s, b), (200, denied()), "{bad}");
        }
        let (_, b) = resolve(
            &w,
            json!({"mediaId": w.file.to_string(), "credential": cred, "purpose": "stream"}),
        )
        .await;
        assert_eq!(b["allow"], true);
    }

    #[sqlx::test(migrations = false)]
    async fn only_the_engines_host_token_gets_in_and_bodies_are_validated(pool: PgPool) {
        let w = world(pool).await;
        let body = json!({"mediaId": 1, "credential": "x", "purpose": "stream"});
        let unauthorized = json!({"statusCode": 401, "message": "Unauthorized"});
        for headers in [
            vec![],
            vec![("authorization", String::new())],
            vec![("authorization", "Bearer".into())],
            vec![("authorization", "Bearer wrong".into())],
            vec![("authorization", w.c.st.engine.host_token().to_owned())],
            vec![("authorization", format!("Bearer {}", w.admin.1))],
        ] {
            let (s, b) = call(
                &w.c.app,
                "POST",
                "/engine/resolve",
                &headers,
                Some(body.clone()),
            )
            .await;
            assert_eq!((s, b), (401, unauthorized.clone()), "{headers:?}");
        }
        let bad = |msgs: Value| {
            (
                400,
                json!({"statusCode": 400, "message": msgs, "error": "Bad Request"}),
            )
        };
        assert_eq!(
            resolve(&w, json!({})).await,
            bad(json!([
                "mediaId should not be null or undefined",
                "credential must be a string",
                "purpose must be one of the following values: stream, download, sprite, subtitle, live, probe"
            ]))
        );
        assert_eq!(
            resolve(
                &w,
                json!({"mediaId": 1, "credential": "x", "purpose": "stream", "extra": 1})
            )
            .await,
            bad(json!(["property extra should not exist"]))
        );
        assert_eq!(
            resolve(
                &w,
                json!({"mediaId": 1, "credential": "x", "purpose": "stream", "subtitleId": -1})
            )
            .await,
            bad(json!(["subtitleId must not be less than 0"]))
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_database_fault_surfaces_as_a_5xx_instead_of_a_cached_denial(pool: PgPool) {
        let w = world(pool).await;
        sqlx::query("ALTER TABLE media_files RENAME TO media_files_gone")
            .execute(&w.c.pool)
            .await
            .unwrap();
        let (s, _) = resolve(&w, json!({"mediaId": w.file, "credential": format!("Bearer {}", w.member.1), "purpose": "stream"})).await;
        assert_eq!(s, 500);
    }
}
