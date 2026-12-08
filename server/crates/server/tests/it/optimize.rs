//! `/api/optimize/*`: profile CRUD and validation, library assignment, preview and counter.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    admin: String,
}

async fn ctx(pool: &PgPool) -> Ctx {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO users (username, "isAdmin") VALUES ('admin', true) RETURNING id"#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let admin = session::token(&st, id, "admin").await;
    // Without a registered encoder nothing can be re-encoded.
    st.queue.register(
        "w".into(),
        fliks_server::queue::Worker {
            principal: fliks_server::queue::Principal::Local,
            engine_version: "test".into(),
            devices: vec![fliks_engine_core::api::WorkerDevice {
                id: "cpu".into(),
                name: None,
                encoders: vec!["libx265".into()],
                decoders: vec![],
                max_jobs: 1,
                pause: fliks_engine_core::api::PauseMode::Suspend,
                budget: None,
            }],
            features: vec![],
        },
    );
    Ctx {
        app: app::router(st, None, "/nonexistent".into(), None),
        admin,
    }
}

async fn call(c: &Ctx, method: &str, uri: &str, body: Value) -> (u16, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {}", c.admin))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = c.app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let b = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

async fn balanced(c: &Ctx) -> Value {
    let (_, presets) = call(c, "GET", "/api/optimize/presets", Value::Null).await;
    presets[0]["document"].clone()
}

#[sqlx::test(migrations = false)]
async fn presets_are_templates_and_profiles_validate(pool: PgPool) {
    let c = ctx(&pool).await;
    let (s, presets) = call(&c, "GET", "/api/optimize/presets", Value::Null).await;
    assert_eq!(s, 200);
    assert_eq!(presets.as_array().unwrap().len(), 3);
    let (_, list) = call(&c, "GET", "/api/optimize/profiles", Value::Null).await;
    assert_eq!(list, json!([]));

    let doc = balanced(&c).await;
    let (s, p) = call(
        &c,
        "POST",
        "/api/optimize/profiles",
        json!({"name": "Mine", "document": doc}),
    )
    .await;
    assert_eq!(s, 201);
    let id = p["id"].as_i64().unwrap();
    let mut bad = doc.clone();
    bad["guards"]["min_savings_pct"] = json!(120);
    let (s, _) = call(
        &c,
        "PUT",
        &format!("/api/optimize/profiles/{id}"),
        json!({"name": "Mine", "document": bad}),
    )
    .await;
    assert_eq!(s, 400);
    let mut unknown = doc.clone();
    unknown["video"]["nope"] = json!(1);
    let (s, _) = call(
        &c,
        "POST",
        "/api/optimize/profiles",
        json!({"name": "x", "document": unknown}),
    )
    .await;
    assert_eq!(s, 400);
    let (s, _) = call(
        &c,
        "DELETE",
        &format!("/api/optimize/profiles/{id}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, 204);
    let (s, _) = call(
        &c,
        "GET",
        &format!("/api/optimize/profiles/{id}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, 404);
}

#[sqlx::test(migrations = false)]
async fn library_assignment_and_preview(pool: PgPool) {
    let c = ctx(&pool).await;
    let (_, lib) = call(&c, "POST", "/api/libraries", json!({"name": "Films"})).await;
    let lib_id = lib["id"].as_i64().unwrap();
    assert_eq!(lib["optimizeProfileId"], Value::Null);
    let (s, _) = call(
        &c,
        "PATCH",
        &format!("/api/libraries/{lib_id}"),
        json!({"optimizeNewFiles": true}),
    )
    .await;
    assert_eq!(s, 400);
    let (s, _) = call(
        &c,
        "PATCH",
        &format!("/api/libraries/{lib_id}"),
        json!({"optimizeProfileId": 999}),
    )
    .await;
    assert_eq!(s, 400);

    let (_, p) = call(
        &c,
        "POST",
        "/api/optimize/profiles",
        json!({"name": "P", "document": balanced(&c).await}),
    )
    .await;
    let pid = p["id"].as_i64().unwrap();
    let (s, lib) = call(
        &c,
        "PATCH",
        &format!("/api/libraries/{lib_id}"),
        json!({"optimizeProfileId": pid, "optimizeNewFiles": true, "allowRename": true}),
    )
    .await;
    assert_eq!(
        (
            s,
            lib["optimizeProfileId"].as_i64(),
            lib["allowRename"].as_bool()
        ),
        (200, Some(pid), Some(true))
    );

    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", "folderName") VALUES ('m', 'movie', $1, 'm') RETURNING id"#,
    )
    .bind(lib_id as i32)
    .fetch_one(&pool)
    .await
    .unwrap();
    let folder: i32 = sqlx::query_scalar(
        r#"INSERT INTO library_folders ("libraryId", path, position) VALUES ($1, '/nonexistent/optimize', 0) RETURNING id"#,
    )
    .bind(lib_id as i32)
    .fetch_one(&pool)
    .await
    .unwrap();
    let info = json!({
        "video": [{"streamIndex": 0, "codec": "h264", "width": 1920, "height": 1080}],
        "audio": [{"streamIndex": 1, "codec": "eac3", "language": "eng", "channels": 6}],
        "subtitles": [], "schemaVersion": 5
    });
    sqlx::query(
        r#"INSERT INTO media_files ("mediaId", "relativePath", size, quality, "streamInfo", "probeVersion", "folderId", "createdAt")
           VALUES ($1, 'm/a.mkv', 1000, 'x', $2, $3, $4, now() - interval '30 days')"#,
    )
    .bind(media)
    .bind(info)
    .bind(fliks_server::ingest::rescan::PROBE_VERSION)
    .bind(folder)
    .execute(&pool)
    .await
    .unwrap();

    let (s, pv) = call(
        &c,
        "GET",
        &format!("/api/libraries/{lib_id}/optimize/preview"),
        Value::Null,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(pv["withDifference"], 1);
    assert_eq!(pv["perLevel"]["reencode"], 1);
    let file_id: i32 = sqlx::query_scalar(r#"SELECT id FROM media_files WHERE "mediaId" = $1"#)
        .bind(media)
        .fetch_one(&pool)
        .await
        .unwrap();
    let uri = format!("/api/libraries/{lib_id}/optimize/preview/file");
    let (s, o) = call(&c, "POST", &uri, json!({"fileId": file_id})).await;
    assert_eq!(
        (s, o["status"].as_str(), o["level"].as_str()),
        (200, Some("diff"), Some("reencode"))
    );
    let mut cleanup = balanced(&c).await;
    cleanup["video"]["enabled"] = json!(false);
    let (_, o) = call(
        &c,
        "POST",
        &uri,
        json!({"fileId": file_id, "profile": cleanup}),
    )
    .await;
    assert_ne!(o["level"].as_str(), Some("reencode"));
    let (s, _) = call(&c, "POST", &uri, json!({"fileId": file_id + 999})).await;
    assert_eq!(s, 404);
    let (_, sm) = call(
        &c,
        "GET",
        &format!("/api/libraries/{lib_id}/optimize/summary"),
        Value::Null,
    )
    .await;
    assert_eq!(sm["filesWithDifference"], 1);

    // A re-encode already done with the same codec, threshold and quality settles the video.
    sqlx::query(
        r#"INSERT INTO optimize_encodes ("jobId", kind, outcome, "mediaFileId", payload, "profileHash", "inPath", "outSize")
           VALUES (nextval('"worker_jobs_jobId_seq"'), 'optimize', 'done', $1,
                   '{"plan": {"codec": "hevc", "quality": "small", "minSavingsPct": 20}}', 'h', '/p', 1000)"#,
    )
    .bind(file_id)
    .execute(&pool)
    .await
    .unwrap();
    let preview = format!("/api/libraries/{lib_id}/optimize/preview");
    let (_, pv) = call(&c, "GET", &preview, Value::Null).await;
    assert_eq!(pv["perLevel"]["reencode"], 1);
    sqlx::query(
        r#"UPDATE optimize_encodes SET payload = jsonb_set(payload, '{plan,quality}', '"balanced"')"#,
    )
        .execute(&pool)
        .await
        .unwrap();
    let (_, pv) = call(&c, "GET", &preview, Value::Null).await;
    assert_eq!(pv["perLevel"]["reencode"], 0);
}

#[sqlx::test(migrations = false)]
async fn job_routes_follow_library_access(pool: PgPool) {
    let mut c = ctx(&pool).await;
    for q in [
        r#"INSERT INTO libraries (name) VALUES ('a'), ('b')"#,
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('in-a', 'movie', 1), ('in-b', 'movie', 2)"#,
        r#"INSERT INTO library_folders ("libraryId", path) VALUES (1, '/tmp/a'), (2, '/tmp/b')"#,
        r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality)
           SELECT m.id, f.id, 'x.mkv', 1, '{}'::jsonb FROM media m JOIN library_folders f ON f."libraryId" = m."libraryId""#,
        r#"WITH m AS (SELECT id AS fid, nextval(pg_get_serial_sequence('tasks', 'id')) AS tid FROM media_files),
                t AS (INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaFileId", state, position, "originKind")
                      SELECT tid, tid, 'optimize', 'optimize', 'file:' || fid, '{}'::jsonb, fid, 'queued', tid, 'system' FROM m)
           INSERT INTO worker_jobs ("taskId", "profileHash", "inPath") SELECT tid, 'h', '/tmp/p' FROM m"#,
        r#"INSERT INTO roles (name, permissions) VALUES ('s', '["settings.access"]')"#,
        r#"INSERT INTO users (username, "roleId") VALUES ('u', (SELECT id FROM roles))"#,
    ] {
        sqlx::query(q).execute(&pool).await.unwrap();
    }
    let uid: i32 = sqlx::query_scalar(r#"SELECT id FROM users WHERE username = 'u'"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") VALUES ($1, 1)"#)
        .bind(uid)
        .execute(&pool)
        .await
        .unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    c.admin = session::token(&st, uid, "u").await;
    let (s, jobs) = call(&c, "GET", "/api/optimize/jobs", Value::Null).await;
    assert_eq!((s, jobs.as_array().unwrap().len()), (200, 1));
    let other: i32 = sqlx::query_scalar(
        r#"SELECT f.id FROM media_files f JOIN media m ON m.id = f."mediaId" WHERE m."libraryId" = 2"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (s, _) = call(
        &c,
        "POST",
        "/api/optimize/jobs",
        json!({"mediaFileIds": [other]}),
    )
    .await;
    assert_eq!(s, 404);
    let (s, _) = call(
        &c,
        "POST",
        "/api/optimize/verify",
        json!({"mediaFileIds": [other]}),
    )
    .await;
    assert_eq!(s, 404);
    let job: i64 = sqlx::query_scalar(
        r#"SELECT w."jobId" FROM worker_jobs w JOIN tasks t ON t.id = w."taskId" WHERE t."mediaFileId" = $1"#,
    )
        .bind(other)
        .fetch_one(&pool)
        .await
        .unwrap();
    for op in ["cancel", "retry", "restore"] {
        let (s, _) = call(
            &c,
            "POST",
            &format!("/api/optimize/jobs/{job}/{op}"),
            Value::Null,
        )
        .await;
        assert_eq!(s, 404, "{op}");
    }
    let (s, _) = call(&c, "GET", &format!("/api/optimize/jobs/{job}"), Value::Null).await;
    assert_eq!(s, 404);
    let own = jobs[0]["id"].as_i64().unwrap();
    let (s, d) = call(&c, "GET", &format!("/api/optimize/jobs/{own}"), Value::Null).await;
    assert_eq!((s, d["output"].is_null()), (200, true));
    let (_, r) = call(
        &c,
        "POST",
        "/api/optimize/jobs/cancel",
        json!({"ids": [job]}),
    )
    .await;
    assert_eq!(r["cancelled"].as_array().unwrap().len(), 0);
}

#[sqlx::test(migrations = false)]
async fn saving_settings_never_flips_the_pause(pool: PgPool) {
    let c = ctx(&pool).await;
    let (_, mut conf) = call(&c, "GET", "/api/optimize/settings", Value::Null).await;
    call(&c, "POST", "/api/optimize/queue/pause", json!({})).await;
    conf["paused"] = false.into();
    let (s, saved) = call(&c, "PUT", "/api/optimize/settings", conf).await;
    assert_eq!(s, 200);
    assert_eq!(saved["paused"], true);
    let (_, jobs) = call(&c, "GET", "/api/optimize/jobs", Value::Null).await;
    assert!(jobs.as_array().unwrap().is_empty());
}

async fn as_worker(c: &Ctx, secret: &str, uri: &str, body: Value) -> (u16, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", format!("Bearer {secret}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = c.app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let b = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&b).unwrap_or_default())
}

fn hello_body() -> Value {
    json!({"instanceId": "i1", "engineVersion": "1.39.0", "devices": [
        {"id": "cpu", "encoders": ["libx265"], "decoders": [], "maxJobs": 1, "pause": "suspend"}]})
}

#[sqlx::test(migrations = false)]
async fn a_playback_token_is_a_node_and_never_takes_a_lease(pool: PgPool) {
    let c = ctx(&pool).await;
    let (s, t) = call(
        &c,
        "POST",
        "/api/optimize/workers/tokens",
        json!({"name": "gpu"}),
    )
    .await;
    assert_eq!(s, 201);
    let (id, secret) = (t["id"].as_i64().unwrap(), t["token"].as_str().unwrap());
    assert_eq!(
        (
            t["role"].clone(),
            t["playbackUrl"].clone(),
            t["nodeSettings"].clone()
        ),
        (json!("jobs"), Value::Null, json!({}))
    );
    let uri = format!("/api/optimize/workers/tokens/{id}");
    for (patch, code) in [
        (json!({"role": "playback"}), Some("playback_url_required")),
        (
            json!({"role": "both", "playbackUrl": "http://node.example.com"}),
            Some("playback_url_needs_https"),
        ),
        (
            json!({"role": "both", "playbackUrl": "https://n.example.com/?k=1"}),
            None,
        ),
        (json!({"nodeSettings": {"openclDevice": "gpu"}}), None),
        (json!({"role": "other"}), None),
        (json!({"maxSessions": 0}), None),
        (json!({"maxTranscodes": -1}), None),
        (json!({"nodeSettings": {"nope": 1}}), None),
        (json!({"nodeSettings": {"ffmpegSlots": "4"}}), None),
    ] {
        let (s, b) = call(&c, "PATCH", &uri, patch.clone()).await;
        assert_eq!(s, 400, "{patch}");
        if let Some(code) = code {
            assert_eq!(b["code"], code, "{patch}");
        }
    }
    let (s, _) = call(
        &c,
        "PATCH",
        "/api/optimize/workers/tokens/9999",
        json!({"role": "jobs"}),
    )
    .await;
    assert_eq!(s, 404);

    // A jobs token hears neither a node token nor a refusal to lease.
    let (s, h) = as_worker(&c, secret, "/engine/workers/hello", hello_body()).await;
    assert_eq!((s, h.get("nodeToken"), h.get("jobs")), (200, None, None));

    let node = json!({"role": "playback", "playbackUrl": "http://10.0.0.5:4850", "maxSessions": 3,
        "maxTranscodes": null, "nodeSettings": {"ffmpegSlots": 4}});
    assert_eq!(call(&c, "PATCH", &uri, node).await.0, 204);
    let (_, list) = call(&c, "GET", "/api/optimize/workers/tokens", Value::Null).await;
    let row = &list[0];
    assert_eq!(
        (
            row["role"].clone(),
            row["playbackUrl"].clone(),
            row["maxSessions"].clone()
        ),
        (json!("playback"), json!("http://10.0.0.5:4850"), json!(3))
    );
    assert_eq!(row["nodeSettings"], json!({"ffmpegSlots": 4}));

    let (s, h) = as_worker(&c, secret, "/engine/workers/hello", hello_body()).await;
    assert_eq!((s, h["jobs"].clone()), (200, json!(false)));
    let node_token = h["nodeToken"].as_str().unwrap().to_owned();
    assert!(node_token.starts_with("fkn_"));
    let lease = json!({"workerId": "i1", "deviceId": "cpu"});
    let (s, b) = as_worker(&c, secret, "/engine/jobs/lease", lease.clone()).await;
    assert_eq!(
        (s, b["message"].clone()),
        (404, json!("unknown worker: send hello first"))
    );

    // `both` leases and plays, with the same token; a role change sends the instance back to hello.
    assert_eq!(
        call(&c, "PATCH", &uri, json!({"role": "both"})).await.0,
        204
    );
    let (_, h) = as_worker(&c, secret, "/engine/workers/hello", hello_body()).await;
    assert_eq!(
        (h["nodeToken"].clone(), h.get("jobs")),
        (json!(node_token), None)
    );
    assert_eq!(
        call(&c, "PATCH", &uri, json!({"role": "jobs"})).await.0,
        204
    );
    let (s, b) = as_worker(&c, secret, "/engine/jobs/lease", lease).await;
    assert_eq!(
        (s, b["message"].clone()),
        (404, json!("unknown worker: send hello first"))
    );
    let (_, h) = as_worker(&c, secret, "/engine/workers/hello", hello_body()).await;
    assert!(h.get("nodeToken").is_none());

    assert_eq!(call(&c, "DELETE", &uri, Value::Null).await.0, 204);
    let (s, _) = as_worker(&c, secret, "/engine/workers/hello", hello_body()).await;
    assert_eq!(s, 401);
}

#[sqlx::test(migrations = false)]
async fn hello_carries_each_device_limit_and_gpu_pause_for_its_worker(pool: PgPool) {
    let c = ctx(&pool).await;
    let (_, t) = call(
        &c,
        "POST",
        "/api/optimize/workers/tokens",
        json!({"name": "w"}),
    )
    .await;
    let (id, secret) = (t["id"].as_i64().unwrap(), t["token"].as_str().unwrap());
    let (_, mut s) = call(&c, "GET", "/api/optimize/settings", Value::Null).await;
    s["deviceMaxJobs"] = json!({format!("t{id}/gpu0"): 3, "gpu0": 5, "cpu": 0});
    s["deviceGpuPlaybackBeforePause"] = json!({format!("t{id}/gpu0"): 2});
    s.as_object_mut().unwrap().remove("paused");
    assert_eq!(call(&c, "PUT", "/api/optimize/settings", s).await.0, 200);
    let body = json!({"instanceId": "i1", "engineVersion": "1.42.0", "devices": [
        {"id": "cpu", "encoders": ["libx265"], "decoders": [], "maxJobs": 2, "pause": "suspend"},
        {"id": "gpu0", "encoders": ["hevc_qsv"], "decoders": [], "maxJobs": 1, "pause": "suspend"}]});
    let (st, h) = as_worker(&c, secret, "/engine/workers/hello", body).await;
    assert_eq!(st, 200);
    assert_eq!(h["settings"]["deviceMaxJobs"], json!({"cpu": 2, "gpu0": 3}));
    assert_eq!(
        h["settings"]["deviceGpuPlaybackBeforePause"]["gpu0"],
        json!(2)
    );
}

#[sqlx::test(migrations = false)]
async fn a_token_belongs_to_the_machine_that_said_hello_last(pool: PgPool) {
    let c = ctx(&pool).await;
    let (_, t) = call(
        &c,
        "POST",
        "/api/optimize/workers/tokens",
        json!({"name": "box"}),
    )
    .await;
    let secret = t["token"].as_str().unwrap();
    let hello = |id: &str| {
        let mut b = hello_body();
        b["instanceId"] = json!(id);
        b
    };
    for id in ["old", "new", "new"] {
        let (s, _) = as_worker(&c, secret, "/engine/workers/hello", hello(id)).await;
        assert_eq!(s, 200, "{id}");
    }
    let (s, b) = as_worker(&c, secret, "/engine/workers/hello", hello("old")).await;
    assert_eq!((s, b["code"].clone()), (409, json!("token_in_use")));
    let lease = json!({"workerId": "old", "deviceId": "cpu"});
    assert_eq!(
        as_worker(&c, secret, "/engine/jobs/lease", lease).await.0,
        404
    );
    let (_, rows) = call(&c, "GET", "/api/optimize/workers", Value::Null).await;
    let instances: Vec<&Value> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["tokenId"] == t["id"])
        .map(|r| &r["instance"])
        .collect();
    assert_eq!(instances, [&json!(format!("t{}:new", t["id"]))]);

    // A token without library access needs an engine that reads from its worker URL.
    let needs_update = || async {
        let (_, rows) = call(&c, "GET", "/api/optimize/workers", Value::Null).await;
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["tokenId"] == t["id"])
            .cloned();
        row.unwrap()["needsUpdate"].clone()
    };
    assert_eq!(needs_update().await, json!(true));
    let mut b = hello("newer");
    b["features"] = json!(["relative-input-url"]);
    assert_eq!(
        as_worker(&c, secret, "/engine/workers/hello", b).await.0,
        200
    );
    assert_eq!(needs_update().await, json!(false));
}
