//! `/api/settings/*` and `/api/fs/browse` (`docs/spec/settings.md`) through the real router on a fresh database.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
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
    ctx_env(pool, |_| None).await
}

async fn ctx_env(pool: PgPool, env: impl Fn(&str) -> Option<String>) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let cfg = Config::from_lookup(env);
    let st = AppState::new(pool.clone(), cfg, SECRET);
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
    let app = app::router(st.clone(), None, "/nonexistent".into(), None);
    Ctx {
        app,
        st,
        plain: tokens.pop().unwrap(),
        admin: tokens.pop().unwrap(),
        pool,
    }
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
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn stored(pool: &PgPool, key: &str) -> Option<Option<String>> {
    sqlx::query_scalar(r#"SELECT "value" FROM app_settings WHERE "key" = $1"#)
        .bind(key)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn authz_on_every_route(pool: PgPool) {
    let c = ctx(pool).await;
    for (m, uri) in [
        ("GET", "/api/settings"),
        ("PUT", "/api/settings"),
        ("GET", "/api/settings/k"),
        ("PUT", "/api/settings/k"),
        ("GET", "/api/fs/browse"),
    ] {
        assert_eq!(
            call(&c.app, m, uri, None, json!({})).await.0,
            401,
            "{m} {uri}"
        );
        let (s, body) = call(&c.app, m, uri, Some(&c.plain), json!({})).await;
        assert_eq!(
            (s, body["message"].as_str()),
            (403, Some("Forbidden resource")),
            "{m} {uri}"
        );
    }
}

/// A non-admin holding `settings.access` only.
async fn limited_token(c: &Ctx) -> String {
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
    session::token(&c.st, id, "limited").await
}

/// `settings.access` alone reaches no key or route that decides who signs in or what code the host runs.
#[sqlx::test(migrations = false)]
async fn settings_access_alone_cannot_reach_the_host(pool: PgPool) {
    let c = ctx(pool).await;
    let l = Some(limited_token(&c).await);
    let l = l.as_deref();
    assert_eq!(
        call(&c.app, "GET", "/api/settings", l, json!({})).await.0,
        200
    );
    let a = Some(c.admin.as_str());
    for key in [
        "plugins.allow_unsigned",
        "password_login",
        "oidc_auto_launch",
        "trusted_proxies",
        "public_url",
        "smtp_host",
        "smtp_password",
    ] {
        let uri = format!("/api/settings/{key}");
        assert_eq!(
            call(&c.app, "PUT", &uri, l, json!({"value": "true"}))
                .await
                .0,
            403,
            "{key}"
        );
        let (s, _) = call(
            &c.app,
            "PUT",
            "/api/settings",
            l,
            json!({"data": {key: "true", "plain": "x"}}),
        )
        .await;
        assert_eq!(s, 403, "bulk {key}");
    }
    assert_eq!(
        stored(&c.pool, "plain").await,
        None,
        "a refused bulk writes nothing"
    );
    let save = |t, url: &str| {
        let body = json!({"data": {"public_url": url, "users_public_mode": "lan"}});
        call(&c.app, "PUT", "/api/settings", t, body)
    };
    assert_eq!(save(a, "https://fliks.test").await.0, 200);
    assert_eq!(save(l, "https://fliks.test/").await.0, 200, "unchanged");
    assert_eq!(save(l, "https://evil.test").await.0, 403);
    assert_eq!(save(l, "").await.0, 403);
    let (s, _) = call(
        &c.app,
        "PUT",
        "/api/settings/plugins.allow_unsigned",
        a,
        json!({"value": "true"}),
    )
    .await;
    assert_eq!(s, 200);
    for (m, uri) in [
        ("POST", "/api/plugins/import/inspect"),
        ("POST", "/api/plugins/import/confirm"),
        ("POST", "/api/plugins/acme.x/enable"),
        ("POST", "/api/plugins/acme.x/import"),
        ("POST", "/api/plugins/sources"),
        ("PUT", "/api/plugins/sources/1"),
        ("DELETE", "/api/plugins/sources/1"),
        ("POST", "/api/plugins/sources/1/refresh"),
        ("POST", "/api/plugins/sources/1/inspect"),
        ("PUT", "/api/engine/remote"),
        ("POST", "/api/engine/remote/test"),
    ] {
        let (s, b) = call(&c.app, m, uri, l, json!({})).await;
        assert_eq!(
            (s, b["message"].as_str()),
            (403, Some("Forbidden resource")),
            "{m} {uri}"
        );
        assert_ne!(
            call(&c.app, m, uri, a, json!({})).await.0,
            403,
            "admin {m} {uri}"
        );
    }
}

/// A host change drops the SMTP password unless the same write brings a new one.
#[sqlx::test(migrations = false)]
async fn smtp_password_does_not_follow_a_new_host(pool: PgPool) {
    let c = ctx(pool).await;
    let a = Some(c.admin.as_str());
    let put = |body: Value| call(&c.app, "PUT", "/api/settings", a, json!({"data": body}));
    assert_eq!(
        put(json!({"smtp_host": "mail.example.com", "smtp_password": "pw"}))
            .await
            .0,
        200
    );
    assert_eq!(
        stored(&c.pool, "smtp_password").await,
        Some(Some("pw".into()))
    );
    assert_eq!(
        put(json!({"smtp_host": "MAIL.example.com", "smtp_password": ""}))
            .await
            .0,
        200
    );
    assert_eq!(
        stored(&c.pool, "smtp_password").await,
        Some(Some("pw".into())),
        "same host"
    );
    assert_eq!(
        put(json!({"smtp_host": "other.example.com", "smtp_password": "pw2"}))
            .await
            .0,
        200
    );
    assert_eq!(
        stored(&c.pool, "smtp_password").await,
        Some(Some("pw2".into())),
        "new host, new secret"
    );
    assert_eq!(
        put(json!({"smtp_host": "third.example.com", "smtp_password": ""}))
            .await
            .0,
        200
    );
    assert_eq!(
        stored(&c.pool, "smtp_password").await,
        Some(None),
        "bulk, blank secret"
    );
    assert_eq!(put(json!({"smtp_password": "pw3"})).await.0, 200);
    let (s, _) = call(
        &c.app,
        "PUT",
        "/api/settings/smtp_host",
        a,
        json!({"value": "fourth.example.com"}),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        stored(&c.pool, "smtp_password").await,
        Some(None),
        "single PUT"
    );
}

#[sqlx::test(migrations = false)]
async fn crud_and_redaction(pool: PgPool) {
    let c = ctx(pool).await;
    let a = Some(c.admin.as_str());
    let (s, row) = call(
        &c.app,
        "PUT",
        "/api/settings/seerr_api_key",
        a,
        json!({"value": "sk"}),
    )
    .await;
    assert_eq!((s, &row["value"]), (200, &Value::Null));
    call(
        &c.app,
        "PUT",
        "/api/settings/plain",
        a,
        json!({"value": "v"}),
    )
    .await;
    let (_, all) = call(&c.app, "GET", "/api/settings", a, json!({})).await;
    assert_eq!(all, json!({"plain": "v", "secretsSet": ["seerr_api_key"]}));
    let (_, one) = call(&c.app, "GET", "/api/settings/seerr_api_key", a, json!({})).await;
    assert_eq!(
        one,
        json!({"key": "seerr_api_key", "value": null, "secretSet": true})
    );
    let (_, miss) = call(&c.app, "GET", "/api/settings/nope", a, json!({})).await;
    assert_eq!(miss, json!({"key": "nope", "value": null}));

    // blank and absent keep, null clears
    call(
        &c.app,
        "PUT",
        "/api/settings/seerr_api_key",
        a,
        json!({"value": ""}),
    )
    .await;
    call(&c.app, "PUT", "/api/settings/seerr_api_key", a, json!({})).await;
    assert_eq!(
        stored(&c.pool, "seerr_api_key").await,
        Some(Some("sk".into()))
    );
    call(
        &c.app,
        "PUT",
        "/api/settings",
        a,
        json!({"data": {"seerr_api_key": ""}}),
    )
    .await;
    assert_eq!(
        stored(&c.pool, "seerr_api_key").await,
        Some(Some("sk".into()))
    );
    call(
        &c.app,
        "PUT",
        "/api/settings/seerr_api_key",
        a,
        json!({"value": null}),
    )
    .await;
    assert_eq!(stored(&c.pool, "seerr_api_key").await, Some(None));

    // plain key: `{}` clears, non-string and extra property are 400
    call(&c.app, "PUT", "/api/settings/plain", a, json!({})).await;
    assert_eq!(stored(&c.pool, "plain").await, Some(None));
    let (s, b) = call(&c.app, "PUT", "/api/settings/plain", a, json!({"value": 5})).await;
    assert_eq!(
        (s, b["message"].clone()),
        (400, json!(["value must be a string"]))
    );
    let (s, _) = call(&c.app, "PUT", "/api/settings/plain", a, json!({"x": 1})).await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn plugin_secret_fields_from_the_manifest(pool: PgPool) {
    let c = ctx(pool).await;
    let manifest = json!({"ui": {"configPages": [{"id": "p", "fields": [
        {"key": "token", "secret": true}, {"key": "name"}]}]}});
    sqlx::query(
        r#"INSERT INTO plugin_packages ("pluginId", version, archive, origin, signature, manifest)
                   VALUES ('demo', '1', '\x00', 'manual', 's', $1)"#,
    )
    .bind(manifest)
    .execute(&c.pool)
    .await
    .unwrap();
    let a = Some(c.admin.as_str());
    call(
        &c.app,
        "PUT",
        "/api/settings",
        a,
        json!({"data": {"plugin.demo.token": "t", "plugin.demo.name": "n"}}),
    )
    .await;
    let (_, all) = call(&c.app, "GET", "/api/settings", a, json!({})).await;
    assert_eq!(
        all,
        json!({"plugin.demo.name": "n", "secretsSet": ["plugin.demo.token"]})
    );
}

#[sqlx::test(migrations = false)]
async fn bulk_validates_everything_before_writing(pool: PgPool) {
    let c = ctx(pool).await;
    let a = Some(c.admin.as_str());
    let (s, b) = call(
        &c.app,
        "PUT",
        "/api/settings",
        a,
        json!({"data": {"a": "1", "engine_url": "x"}}),
    )
    .await;
    assert_eq!(s, 400);
    assert_eq!(
        b["message"],
        "\"engine_url\" is managed by its own endpoint: PUT /engine/remote"
    );
    assert_eq!(stored(&c.pool, "a").await, None);
    for bad in [
        json!({}),
        json!({"data": []}),
        json!({"data": "x"}),
        json!({"data": null}),
    ] {
        let (s, b) = call(&c.app, "PUT", "/api/settings", a, bad).await;
        assert_eq!(
            (s, b["message"].clone()),
            (400, json!(["data must be an object"]))
        );
    }
    let (s, b) = call(
        &c.app,
        "PUT",
        "/api/settings",
        a,
        json!({"data": {"a": "1", "b": null, "c": 2, "d": false}}),
    )
    .await;
    assert_eq!((s, b), (200, json!({"ok": true})));
    assert_eq!(stored(&c.pool, "a").await, Some(Some("1".into())));
    assert_eq!(stored(&c.pool, "b").await, Some(None));
    assert_eq!(stored(&c.pool, "c").await, Some(Some("2".into())));
    assert_eq!(stored(&c.pool, "d").await, Some(Some("false".into())));
}

#[sqlx::test(migrations = false)]
async fn engine_values_the_engine_would_refuse_are_400_before_any_write(pool: PgPool) {
    let c = ctx(pool).await;
    let a = Some(c.admin.as_str());
    let bulk = json!({"data": {"a": "1", "streaming_ffmpeg_slots": 2.5}});
    let (s, b) = call(&c.app, "PUT", "/api/settings", a, bulk).await;
    assert_eq!(
        (s, b["message"].clone()),
        (
            400,
            json!(["streaming_ffmpeg_slots must be a positive integer number"])
        )
    );
    assert_eq!(stored(&c.pool, "a").await, None);
    let uri = "/api/settings/streaming_qsv_preset";
    let (s, _) = call(&c.app, "PUT", uri, a, json!({"value": "Fast"})).await;
    assert_eq!(s, 400);
    assert_eq!(stored(&c.pool, "streaming_qsv_preset").await, None);
    let (s, _) = call(&c.app, "PUT", uri, a, json!({"value": "slow"})).await;
    assert_eq!(s, 200);
}

#[cfg(unix)]
#[sqlx::test(migrations = false)]
async fn fs_browse_lists_sorted_directories_only(pool: PgPool) {
    let c = ctx(pool).await;
    let root = std::env::temp_dir().join(format!("fliks-fs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["b", "A", ".hid"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("file"), "").unwrap();
    std::os::unix::fs::symlink(root.join("b"), root.join("link")).unwrap();
    let a = Some(c.admin.as_str());
    let dir = root.to_str().unwrap();
    let (s, b) = call(
        &c.app,
        "GET",
        &format!("/api/fs/browse?path={dir}/b/../"),
        a,
        json!({}),
    )
    .await;
    assert_eq!(s, 200);
    let names: Vec<_> = b["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, [".hid", "A", "b"]);
    assert_eq!(b["current"], dir);
    assert_eq!(b["parent"], root.parent().unwrap().to_str().unwrap());
    assert_eq!(b["entries"][0]["isDirectory"], true);
    let (s, b) = call(&c.app, "GET", "/api/fs/browse", a, json!({})).await;
    assert_eq!(
        (s, &b["current"], &b["parent"]),
        (200, &json!("/"), &Value::Null)
    );
    let (s, b) = call(
        &c.app,
        "GET",
        &format!("/api/fs/browse?path={dir}/nope"),
        a,
        json!({}),
    )
    .await;
    assert_eq!(s, 400);
    assert!(
        b["message"]
            .as_str()
            .unwrap()
            .contains("ENOENT: no such file or directory, scandir")
    );
    std::fs::remove_dir_all(&root).unwrap();
}

/// Rule 21: `FLIKS_BROWSE_ROOT` is where the picker opens and stops going up; other paths still answer.
#[cfg(unix)]
#[sqlx::test(migrations = false)]
async fn fs_browse_opens_on_the_configured_root(pool: PgPool) {
    let root = std::env::temp_dir().join(format!("fliks-fs-root-{}", std::process::id()));
    std::fs::create_dir_all(root.join("usb/films")).unwrap();
    let dir = root.to_str().unwrap().to_owned();
    let c = ctx_env(pool, |k| {
        (k == "FLIKS_BROWSE_ROOT").then(|| format!("{dir}/"))
    })
    .await;
    let get = async |uri: String| call(&c.app, "GET", &uri, Some(&c.admin), json!({})).await.1;
    for uri in [
        "/api/fs/browse".to_owned(),
        format!("/api/fs/browse?path={dir}"),
    ] {
        let b = get(uri).await;
        assert_eq!((&b["current"], &b["parent"]), (&json!(dir), &Value::Null));
        assert_eq!(b["entries"][0]["name"], "usb");
    }
    let b = get(format!("/api/fs/browse?path={dir}/usb")).await;
    assert_eq!(b["parent"], dir);
    let b = get("/api/fs/browse?path=/".to_owned()).await;
    assert_eq!(b["current"], "/");
    std::fs::remove_dir_all(&root).unwrap();
}

/// Rules 12-13: one `settings.changed` domain event per written key, a kept secret included.
#[sqlx::test(migrations = false)]
async fn every_put_emits_settings_changed_per_key(pool: PgPool) {
    use fliks_server::events::{Bus, DomainEvent};
    let c = ctx(pool).await;
    let mut rx = c.st.hub.subscribe();
    let a = Some(c.admin.as_str());
    for (uri, body) in [
        ("/api/settings/seerr_api_key", json!({"value": "sk"})),
        ("/api/settings/seerr_api_key", json!({"value": ""})),
        (
            "/api/settings",
            json!({"data": {"seerr_api_key": "", "seerr_url": "http://s"}}),
        ),
    ] {
        let (status, b) = call(&c.app, "PUT", uri, a, body).await;
        assert!(status < 300, "{uri}: {b}");
    }
    let mut keys = vec![];
    while let Ok(bus) = rx.try_recv() {
        if let Bus::Domain(DomainEvent::SettingsChanged { key }) = &*bus {
            keys.push(key.clone());
        }
    }
    assert_eq!(
        keys,
        [
            "seerr_api_key",
            "seerr_api_key",
            "seerr_api_key",
            "seerr_url"
        ]
    );
}

/// `setup-checklist.md`: the nine items in order, dismissal stored compact, unknown keys 400.
#[sqlx::test(migrations = false)]
async fn setup_checklist_items_and_dismissal(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let (s, items) = call(
        &c.app,
        "GET",
        "/api/setup-checklist",
        Some(&c.admin),
        Value::Null,
    )
    .await;
    assert_eq!(s, 200);
    let keys: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "library",
            "quality-profile",
            "language-profile",
            "download-provider",
            "subtitle-provider",
            "notification",
            "non-admin-user",
            "auto-approval-rule",
            "data-import"
        ]
    );
    assert_eq!(
        items[6],
        json!({"key": "non-admin-user", "severity": "recommended", "done": true, "dismissed": false,
        "route": ["/admin", "settings", "users"]})
    );
    assert_eq!(
        call(
            &c.app,
            "GET",
            "/api/setup-checklist",
            Some(&c.plain),
            Value::Null
        )
        .await
        .0,
        403
    );
    assert_eq!(
        call(
            &c.app,
            "POST",
            "/api/setup-checklist/nope/dismiss",
            Some(&c.admin),
            Value::Null
        )
        .await,
        (
            400,
            json!({"message": "Unknown checklist key: nope", "error": "Bad Request", "statusCode": 400})
        )
    );
    for key in ["notification", "library", "notification"] {
        assert_eq!(
            call(
                &c.app,
                "POST",
                &format!("/api/setup-checklist/{key}/dismiss"),
                Some(&c.admin),
                Value::Null
            )
            .await,
            (201, json!({"ok": true}))
        );
    }
    assert_eq!(
        stored(&pool, "setup_checklist_dismissed_keys").await,
        Some(Some(r#"["notification","library"]"#.into()))
    );
    assert_eq!(
        call(
            &c.app,
            "DELETE",
            "/api/setup-checklist/notification/dismiss",
            Some(&c.admin),
            Value::Null
        )
        .await,
        (200, json!({"ok": true}))
    );
    sqlx::query(r#"UPDATE app_settings SET value = '["library", 3, "gone"]' WHERE key = 'setup_checklist_dismissed_keys'"#).execute(&pool).await.unwrap();
    let (_, items) = call(
        &c.app,
        "GET",
        "/api/setup-checklist",
        Some(&c.admin),
        Value::Null,
    )
    .await;
    let dismissed: Vec<bool> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["dismissed"] == true)
        .collect();
    assert_eq!(
        dismissed,
        [true, false, false, false, false, false, false, false, false]
    );
    sqlx::raw_sql(
        r#"INSERT INTO plugin_packages ("pluginId", version, archive, origin, signature, manifest)
             VALUES ('org.test.dl', '1.0.0', '\x00', 'manual', 'sig', '{"ui": {"releasePicker": {}}}');
           INSERT INTO tasks (id, "rootId", position, kind, lane, state, "originKind")
             SELECT i, i, i, 'ImportSeerrRequests', 'ImportSeerrRequests', 'failed', 'manual'
             FROM (SELECT nextval('tasks_id_seq') AS i) n;"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let done = |items: &Value, i: usize| items[i]["done"] == true;
    let (_, items) = call(
        &c.app,
        "GET",
        "/api/setup-checklist",
        Some(&c.admin),
        Value::Null,
    )
    .await;
    assert!(done(&items, 3) && !done(&items, 8));
    sqlx::query("INSERT INTO app_settings (key, value) VALUES ('data_import_done', 'true')")
        .execute(&pool)
        .await
        .unwrap();
    let (_, items) = call(
        &c.app,
        "GET",
        "/api/setup-checklist",
        Some(&c.admin),
        Value::Null,
    )
    .await;
    assert!(done(&items, 8));
}

/// An import recorded before the durable marker existed still shows the checklist item as done.
#[sqlx::test(migrations = false)]
async fn data_import_marker_is_backfilled_from_completed_imports(pool: PgPool) {
    let _c = ctx(pool.clone()).await;
    let marker = || {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM app_settings WHERE key = 'data_import_done')",
        )
    };
    let migration = include_str!("../../../../migrations/1789000001090_audit-2026-11-21.sql");
    let start = migration.find("-- The setup checklist reads").unwrap();
    let backfill = &migration[start..]
        [..migration[start..].find("DO NOTHING;").unwrap() + "DO NOTHING;".len()];
    // The replayed migration predates the drop of `commands`.
    sqlx::query("CREATE TABLE commands (name text, status text)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO commands (name, status) VALUES ('ImportSeerrRequests', 'failed')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(backfill).execute(&pool).await.unwrap();
    assert!(!marker().fetch_one(&pool).await.unwrap());
    sqlx::query("INSERT INTO commands (name, status) VALUES ('ImportWatchHistory', 'completed')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(backfill).execute(&pool).await.unwrap();
    sqlx::raw_sql(backfill).execute(&pool).await.unwrap();
    assert!(marker().fetch_one(&pool).await.unwrap());
}

/// `counts.md`: the three counters, each scoped by its own ability.
#[sqlx::test(migrations = false)]
async fn sidebar_counts(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'M', '["movie"]');
INSERT INTO library_folders ("libraryId", path) VALUES (1, '/nonexistent/m');
           INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (1, 'A', 'movie', 1, 'a'), (2, 'B', 'movie', 1, 'b');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (1, 'movie', 'tmdb', '1'), (2, 'movie', 'tmdb', '2');
           INSERT INTO requests ("userId", "mediaType", provider, "externalId", title, status)
             SELECT id, 'movie', 'tmdb', '9', 'R', 'pending' FROM users WHERE username = 'admin';"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        call(&c.app, "GET", "/api/counts", Some(&c.admin), Value::Null).await,
        (
            200,
            json!({"badgeCounts": {}, "pendingRequests": 1, "mediaByLibrary": {"1": 2}, "attention": 1, "openProblems": 0, "systemAttention": 0})
        )
    );
    assert_eq!(
        call(&c.app, "GET", "/api/counts", Some(&c.plain), Value::Null)
            .await
            .1["pendingRequests"],
        0
    );
    assert_eq!(
        call(&c.app, "GET", "/api/counts", None, Value::Null)
            .await
            .0,
        401
    );
}

#[sqlx::test(migrations = false)]
async fn users_public_mode_accepts_only_known_values(pool: PgPool) {
    let c = ctx(pool).await;
    for (v, want) in [
        ("lan", 200),
        ("hidden", 200),
        ("never", 200),
        ("everyone", 200),
        ("nobody", 400),
    ] {
        let (s, _) = call(
            &c.app,
            "PUT",
            "/api/settings/users_public_mode",
            Some(&c.admin),
            json!({"value": v}),
        )
        .await;
        assert_eq!(s, want, "{v}");
    }
}

#[sqlx::test(migrations = false)]
async fn trusted_proxies_accepts_a_json_list_of_ranges_only(pool: PgPool) {
    let c = ctx(pool).await;
    for (v, want) in [
        (r#"["127.0.0.1","192.168.1.0/24","fd00::/8"]"#, 200),
        ("[]", 200),
        ("", 200),
        (r#"["10.0.0.0/33"]"#, 400),
        (r#"["nope"]"#, 400),
        ("10.0.0.1", 400),
    ] {
        let (s, _) = call(
            &c.app,
            "PUT",
            "/api/settings/trusted_proxies",
            Some(&c.admin),
            json!({"value": v}),
        )
        .await;
        assert_eq!(s, want, "{v}");
    }
}

#[sqlx::test(migrations = false)]
async fn the_wan_upload_speed_is_a_positive_number(pool: PgPool) {
    let c = ctx(pool).await;
    for (v, want) in [
        ("100", 200),
        ("2.5", 200),
        ("", 200),
        ("0", 400),
        ("-1", 400),
        ("fast", 400),
    ] {
        let (s, _) = call(
            &c.app,
            "PUT",
            "/api/settings/wan_upload_mbps",
            Some(&c.admin),
            json!({"value": v}),
        )
        .await;
        assert_eq!(s, want, "{v}");
    }
}

#[sqlx::test(migrations = false)]
async fn the_acquisition_order_is_written_as_a_json_string(pool: PgPool) {
    let c = ctx(pool).await;
    let put = |body: Value| call(&c.app, "PUT", "/api/settings", Some(&c.admin), body);
    for (v, want) in [(json!("[\"a\",\"b\"]"), 200), (json!("a,b"), 400)] {
        let (s, _) = call(
            &c.app,
            "PUT",
            "/api/settings/acquisition.providerOrder",
            Some(&c.admin),
            json!({"value": v}),
        )
        .await;
        assert_eq!(s, want, "{v}");
    }
    // A JSON array in a bulk write reaches the store as a Postgres array literal.
    let (s, _) = put(json!({"data": {"acquisition.providerOrder": ["a", "b"]}})).await;
    assert_eq!(s, 400);
    let (s, _) = put(json!({"data": {"acquisition.providerOrder": "[\"a\"]"}})).await;
    assert_eq!(s, 200);
}
