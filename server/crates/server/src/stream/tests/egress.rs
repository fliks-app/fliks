//! Egress marking at open, the `remote` rows, the engine load route and the sampler's inputs.
use super::*;
use crate::{presence, sync::MutexExt, system::egress};
use axum::extract::ConnectInfo;
use std::net::SocketAddr;

async fn trust_loopback(c: &Ctx) {
    sqlx::query(
        r#"INSERT INTO app_settings (key, value) VALUES ('trusted_proxies', '["127.0.0.1"]')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
}

async fn open_from(c: &Ctx, peer: &str, forwarded: &str) {
    open_at(
        c,
        &format!("/api/stream/{}/playback-info", c.file),
        peer,
        forwarded,
    )
    .await;
}

async fn open_at(c: &Ctx, uri: &str, peer: &str, forwarded: &str) {
    let mut req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", format!("Bearer {}", c.token))
        .header("content-type", "application/json")
        .header("x-forwarded-for", forwarded)
        .body(Body::from(device().to_string()))
        .unwrap();
    let addr: SocketAddr = format!("{peer}:1234").parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let res = c.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status().as_u16(), 201);
}

fn session(c: &Ctx, sid: &str, tags: Value, bytes: f64) -> Value {
    json!({
        "sessionId": sid, "ownerId": c.user.to_string(), "mediaFileId": c.file, "kind": "transcode",
        "quality": "360p", "client": {}, "tags": tags, "openedAtMs": 1.0, "lastBeatMs": 5000.0,
        "positionS": 0, "state": "playing", "pinned": false, "configRevision": 1,
        "decision": golden().0["decision"], "bytesServed": bytes,
    })
}

fn live(sid: &str, tags: Value, bytes: f64) -> Value {
    json!({
        "sessionId": sid, "channelId": "7", "ownerId": "1", "tags": tags, "mode": "direct",
        "capacityToken": "t", "upstream": 0, "upstreamUrl": "http://h/a.ts", "upstreamPriority": 0,
        "openedAtMs": 1.0, "lastSeenMs": 1.0, "container": "mpegts", "viewersOnUpstream": 1,
        "restarts": 0, "bytesServed": bytes,
    })
}

fn node(egress: f64) -> Value {
    json!({
        "instanceId": "i1", "engineVersion": "9.9.9", "protocolVersion": 1,
        "devices": [{"id": "gpu0", "hwAccel": "qsv", "hostCaps": {}, "playbackReads": 1,
                     "optimizeRuns": 1, "saturated": false, "usable": true}],
        "cpu": {"hostCaps": {}, "playbackRuns": 2, "slotsUsed": 3, "ffmpegSlots": 4,
                "saturated": false},
        "cacheUsedBytes": 0, "egressBytes": egress, "ffmpegVersion": "7.1",
    })
}

fn node_status(id: &str, state: &str) -> Value {
    json!({"id": id, "name": id, "url": "http://n", "state": state, "sessions": 0, "transcodes": 0, "devices": []})
}

#[sqlx::test(migrations = false)]
async fn a_public_client_behind_a_trusted_proxy_opens_a_remote_session(pool: PgPool) {
    let c = ctx(pool, true).await;
    trust_loopback(&c).await;
    open_from(&c, "127.0.0.1", "8.8.8.8").await;
    open_from(&c, "127.0.0.1", "192.168.1.9").await;
    info(&c, "").await;
    let marks: Vec<Value> = c
        .fake
        .seen("POST", "/v1/sessions")
        .iter()
        .map(|r| r.body["tags"]["remote"].clone())
        .collect();
    assert_eq!(
        marks,
        [json!("1"), Value::Null, Value::Null],
        "public, private, unknown"
    );
}

#[sqlx::test(migrations = false)]
async fn the_item_route_marks_a_public_client_remote(pool: PgPool) {
    let c = ctx(pool, true).await;
    trust_loopback(&c).await;
    let b = audiobook(&c).await;
    let uri = format!("/api/items/{}/playback-info", b.audio);
    open_at(&c, &uri, "127.0.0.1", "8.8.8.8").await;
    open_at(&c, &uri, "127.0.0.1", "10.0.0.7").await;
    let marks: Vec<Value> = c
        .fake
        .seen("POST", "/v1/sessions")
        .iter()
        .map(|r| r.body["tags"]["remote"].clone())
        .collect();
    assert_eq!(marks, [json!("1"), Value::Null]);
}

#[sqlx::test(migrations = false)]
async fn the_hours_of_the_egress_route_are_clamped_to_a_day(pool: PgPool) {
    let c = ctx(pool, true).await;
    let reading = |total| egress::Reading {
        instance_id: "i1".into(),
        total,
        remote: vec![],
    };
    {
        let mut ring = c.st.system.egress.lock_clean();
        let now = presence::now_ms();
        ring.record(now - 90_000_000.0, reading(1.0));
        ring.record(now - 88_000_000.0, reading(2.0));
        ring.record(now - 1_000.0, reading(3.0));
        ring.record(now, reading(4.0));
    }
    let count = |q: &'static str| {
        let c = &c;
        async move {
            let (_, b) = call(c, "GET", &format!("/api/system/egress{q}"), &c.token, None).await;
            b["points"].as_array().unwrap().len()
        }
    };
    assert_eq!(
        count("?hours=99").await,
        2,
        "a day at most: the 25 h old point is out"
    );
    assert_eq!(count("").await, 2);
    assert_eq!(count("?hours=0").await, 2, "at least an hour");
    assert_eq!(count("?hours=abc").await, 2);
}

#[sqlx::test(migrations = false)]
async fn the_streams_rows_read_remote_from_the_engine_tags(pool: PgPool) {
    let c = ctx(pool, true).await;
    let sid = golden().0["sessionId"].as_str().unwrap().to_owned();
    info(&c, "").await;
    c.fake.script(
        "GET",
        "/v1/sessions",
        vec![ok(json!([session(&c, &sid, json!({"remote": "1"}), 0.0)]))],
    );
    c.fake.script(
        "GET",
        "/v1/live",
        vec![ok(json!([
            live("lv-far", json!({"remote": "1"}), 0.0),
            live("lv-near", json!({}), 0.0)
        ]))],
    );
    let (_, body) = call(&c, "GET", "/api/system/streams", &c.token, None).await;
    let remote = |sid: &str| {
        body.as_array()
            .unwrap()
            .iter()
            .find(|r| r["sessionId"] == sid)
            .map(|r| r["remote"].clone())
    };
    assert_eq!(remote(&sid), Some(json!(true)));
    assert_eq!(remote("lv-far"), Some(json!(true)));
    assert_eq!(remote("lv-near"), Some(json!(false)));
    let groups = |sid: &str| {
        body.as_array()
            .unwrap()
            .iter()
            .find(|r| r["sessionId"] == sid)
            .map(|r| r["reasonGroups"].clone())
    };
    assert_eq!(
        groups("lv-far"),
        Some(json!([])),
        "a live row has no reasons"
    );
    assert!(groups(&sid).is_some_and(|g| g.is_array()));
    c.fake.script(
        "GET",
        "/v1/sessions",
        vec![ok(json!([session(&c, &sid, json!({}), 0.0)]))],
    );
    let (_, body) = call(&c, "GET", "/api/system/streams", &c.token, None).await;
    assert_eq!(body[0]["remote"], false);
}

#[sqlx::test(migrations = false)]
async fn the_engine_route_reads_load_versions_and_nodes(pool: PgPool) {
    let c = ctx(pool, true).await;
    c.fake.script("GET", "/v1/node", vec![ok(node(1000.0))]);
    c.fake.script(
        "GET",
        "/v1/nodes",
        vec![ok(json!([
            node_status("a", "up"),
            node_status("b", "down")
        ]))],
    );
    let (s, body) = call(&c, "GET", "/api/system/engine", &c.token, None).await;
    assert_eq!(s, 200);
    assert_eq!(
        body,
        json!({"state": "up", "version": "9.9.9", "ffmpegVersion": "7.1",
               "load": {"playbackRuns": 2, "slotsUsed": 3, "ffmpegSlots": 4, "saturated": false,
                        "devices": [{"name": "gpu0", "playbackReads": 1, "optimizeRuns": 1}]},
               "nodes": {"up": 1, "total": 2}})
    );
    call(&c, "GET", "/api/system/engine", &c.token, None).await;
    assert_eq!(
        (
            c.fake.seen("GET", "/v1/node").len(),
            c.fake.seen("GET", "/v1/nodes").len()
        ),
        (1, 1),
        "a polled route reads each engine route once per 5 s"
    );
}

#[sqlx::test(migrations = false)]
async fn the_engine_route_omits_nodes_when_there_is_none(pool: PgPool) {
    let c = ctx(pool, true).await;
    c.fake.script("GET", "/v1/node", vec![ok(node(1000.0))]);
    c.fake.script("GET", "/v1/nodes", vec![ok(json!([]))]);
    let (_, body) = call(&c, "GET", "/api/system/engine", &c.token, None).await;
    assert!(body.get("nodes").is_none(), "no node, no key");
}

#[sqlx::test(migrations = false)]
async fn the_engine_route_omits_what_the_engine_does_not_answer(pool: PgPool) {
    let c = ctx(pool, true).await;
    let (_, body) = call(&c, "GET", "/api/system/engine", &c.token, None).await;
    assert_eq!(body, json!({"state": "up"}));
}

#[sqlx::test(migrations = false)]
async fn the_kpi_the_sampler_and_the_metrics_share_one_node_read(pool: PgPool) {
    let c = ctx(pool, true).await;
    c.fake.script("GET", "/v1/node", vec![ok(node(1000.0))]);
    c.fake.script("GET", "/v1/sessions", vec![ok(json!([]))]);
    c.fake.script("GET", "/v1/live", vec![ok(json!([]))]);
    call(&c, "GET", "/api/system/engine", &c.token, None).await;
    egress::sample(&c.st).await;
    let res = c
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/metrics")
                .header("authorization", format!("Bearer {}", c.token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200);
    let text = String::from_utf8(
        axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(
        text.contains("fliks_media_egress_bytes_total 1000\n"),
        "{text}"
    );
    assert_eq!(c.fake.seen("GET", "/v1/node").len(), 1);
}

#[sqlx::test(migrations = false)]
async fn the_sampler_reads_the_remote_sessions_of_both_snapshots(pool: PgPool) {
    let c = ctx(pool, true).await;
    c.fake.script("GET", "/v1/node", vec![ok(node(1000.0))]);
    c.fake.script(
        "GET",
        "/v1/sessions",
        vec![ok(json!([
            session(&c, "far", json!({"remote": "1"}), 100.0),
            session(&c, "near", json!({}), 50.0)
        ]))],
    );
    c.fake.script(
        "GET",
        "/v1/live",
        vec![ok(json!([
            live("lv-far", json!({"remote": "1"}), 10.0),
            live("lv-near", json!({}), 5.0)
        ]))],
    );
    assert_eq!(
        egress::read(&c.st).await,
        Some(egress::Reading {
            instance_id: "i1".into(),
            total: 1000.0,
            remote: vec![("far".into(), 100.0), ("lv-far".into(), 10.0)],
        })
    );
}

#[sqlx::test(migrations = false)]
async fn an_engine_without_the_counter_is_unknown_and_a_zero_counter_is_a_baseline(pool: PgPool) {
    let c = ctx(pool, true).await;
    let mut old = node(0.0);
    old.as_object_mut().unwrap().remove("egressBytes");
    c.fake.script("GET", "/v1/node", vec![ok(old)]);
    c.fake.script("GET", "/v1/sessions", vec![ok(json!([]))]);
    c.fake.script("GET", "/v1/live", vec![ok(json!([]))]);
    assert_eq!(egress::read(&c.st).await, None);
    egress::sample(&c.st).await;
    assert!(c.st.system.egress.lock_clean().points_since(0.0).is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_zero_counter_is_a_real_reading(pool: PgPool) {
    let c = ctx(pool, true).await;
    c.fake.script("GET", "/v1/node", vec![ok(node(0.0))]);
    c.fake.script("GET", "/v1/sessions", vec![ok(json!([]))]);
    c.fake.script("GET", "/v1/live", vec![ok(json!([]))]);
    assert_eq!(egress::read(&c.st).await.map(|r| r.total), Some(0.0));
}

#[sqlx::test(migrations = false)]
async fn the_egress_route_serves_the_ring_and_the_upload_setting(pool: PgPool) {
    let c = ctx(pool, true).await;
    let reading = |total| egress::Reading {
        instance_id: "i1".into(),
        total,
        remote: vec![],
    };
    {
        let mut ring = c.st.system.egress.lock_clean();
        ring.record(presence::now_ms() - 120_000.0, reading(100.0));
        ring.record(presence::now_ms() - 60_000.0, reading(400.0));
        ring.record(presence::now_ms(), reading(450.0));
    }
    let (s, body) = call(&c, "GET", "/api/system/egress", &c.token, None).await;
    assert_eq!(s, 200);
    assert_eq!(body["intervalSeconds"], 60);
    assert!(body["since"].is_number() && body.get("uploadMbps").is_none());
    let totals: Vec<f64> = body["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["totalBytes"].as_f64().unwrap())
        .collect();
    assert_eq!(totals, [300.0, 50.0]);
    sqlx::query(r#"INSERT INTO app_settings (key, value) VALUES ('wan_upload_mbps', '40.5')"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, body) = call(&c, "GET", "/api/system/egress?hours=1", &c.token, None).await;
    assert_eq!(body["uploadMbps"], 40.5);
    assert_eq!(body["points"].as_array().unwrap().len(), 2);
}
