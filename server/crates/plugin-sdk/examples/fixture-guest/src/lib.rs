//! Test fixture: each route exercises one host behaviour.

use fliks_plugin_sdk::bindings::fliks::plugin::types as t;
use fliks_plugin_sdk::bindings::wasi::http::types::Method;
use fliks_plugin_sdk::db::{self, Param, Value};
use fliks_plugin_sdk::router::{Request, Response, Router, not_found};
use fliks_plugin_sdk::{HealthReport, HttpRequest, HttpResponse, Plugin, host, http, info, rt};
use serde_json::{Value as Json, json};
use std::hint::black_box;
use std::io::Write;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const MIGRATIONS: [(&str, &str); 8] = [
    (
        "0001_initial_schema",
        include_str!("../migrations/0001_initial_schema.sql"),
    ),
    (
        "0002_indexer_caps_probed_at",
        include_str!("../migrations/0002_indexer_caps_probed_at.sql"),
    ),
    (
        "0003_download_history_size",
        include_str!("../migrations/0003_download_history_size.sql"),
    ),
    (
        "0004_download_history_info_url",
        include_str!("../migrations/0004_download_history_info_url.sql"),
    ),
    (
        "0005_indexer_sources",
        include_str!("../migrations/0005_indexer_sources.sql"),
    ),
    (
        "0006_indexer_interactive_search",
        include_str!("../migrations/0006_indexer_interactive_search.sql"),
    ),
    (
        "0007_indexer_caps_supported_params",
        include_str!("../migrations/0007_indexer_caps_supported_params.sql"),
    ),
    (
        "0008_download_history_coverage",
        include_str!("../migrations/0008_download_history_coverage.sql"),
    ),
];

struct Fixture;

/// A behaviour switch set through `plugin.fliks.fixture.<key>`.
fn mode(key: &str) -> String {
    host::config_get(Some(&[key.to_owned()]))
        .ok()
        .and_then(|v| v.into_iter().find(|(k, _)| k == key).map(|(_, v)| v))
        .unwrap_or_default()
}

fn pg_sleep(secs: f64) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while let Some(left) = end
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
    {
        let s = left.as_secs_f64().min(50.0);
        db::query("SELECT 1 AS slept FROM pg_sleep($1)", &[Param::Float(s)])
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
    }
    Ok(())
}

fn spin(secs: f64) {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    let mut n = 0u64;
    while Instant::now() < end {
        for _ in 0..10_000 {
            n = black_box(n.wrapping_mul(31).wrapping_add(7));
        }
    }
}

fn param(v: &Json) -> Param {
    let x = &v["v"];
    match v["t"].as_str().unwrap_or("") {
        "bool" => Param::Boolean(x.as_bool().unwrap_or(false)),
        "int" => Param::Int(x.as_i64().unwrap_or(0)),
        "float" => Param::Float(x.as_f64().unwrap_or(0.0)),
        "text" => Param::Text(x.as_str().unwrap_or("").into()),
        "bytes" => Param::Bytes(x.as_array().map_or(vec![], |a| {
            a.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect()
        })),
        "json" => Param::Json(x.to_string()),
        "text-list" => Param::TextList(x.as_array().map_or(vec![], |a| {
            a.iter()
                .map(|s| s.as_str().unwrap_or("").to_owned())
                .collect()
        })),
        "int-list" => Param::IntList(x.as_array().map_or(vec![], |a| {
            a.iter().map(|s| s.as_i64().unwrap_or(0)).collect()
        })),
        _ => Param::Null,
    }
}

fn value(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Boolean(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Float(f) => json!(f),
        Value::Text(t) => json!(t),
        Value::Bytes(b) => json!(b),
        Value::Json(t) => json!({ "json": t }),
    }
}

fn run_query(body: &[u8]) -> Json {
    let q: Json = serde_json::from_slice(body).unwrap_or_default();
    let params: Vec<Param> = q["params"]
        .as_array()
        .map_or(vec![], |a| a.iter().map(param).collect());
    match db::query(q["sql"].as_str().unwrap_or(""), &params) {
        Ok(rows) => json!({
            "columns": rows.0.columns,
            "rows": rows.0.rows.iter().map(|r| Json::Array(r.iter().map(value).collect())).collect::<Vec<_>>(),
        }),
        Err(e) => json!({ "error": e.code, "message": e.message }),
    }
}

fn ok(body: Json) -> Result<Response, String> {
    Ok(Response::json(200, &body))
}

fn host_result<T: serde::Serialize>(r: Result<T, t::HostError>) -> Result<Response, String> {
    match r {
        Ok(v) => ok(json!({ "ok": v })),
        Err(e) => ok(json!({ "error": e.code, "message": e.message })),
    }
}

/// `kind:provider:value`.
fn watch_title(s: &str) -> Option<fliks_plugin_sdk::watchlist::WatchTitle> {
    let mut p = s.splitn(3, ':');
    let (kind, provider, value) = (p.next()?, p.next()?, p.next()?);
    Some(fliks_plugin_sdk::watchlist::WatchTitle {
        kind: kind.into(),
        ids: vec![t::ExternalId {
            provider: provider.into(),
            value: value.into(),
        }],
        title: format!("Title {value}"),
    })
}

fn hello(req: &Request) -> Result<Response, String> {
    ok(json!({ "hello": "world", "path": req.path }))
}

fn headers(_: &Request) -> Result<Response, String> {
    Ok(Response::json(200, &json!({ "headers": true }))
        .with_header("set-cookie", "a=b")
        .with_header("x-custom", "1")
        .with_header("ETag", "\"v1\"")
        .with_header("cache-control", "max-age=60")
        .with_header("location", "/elsewhere"))
}

fn echo(req: &Request) -> Result<Response, String> {
    let body: Json = req.json().unwrap_or(Json::Null);
    let query: Vec<Json> = req.query.iter().map(|(k, v)| json!([k, v])).collect();
    ok(json!({ "method": req.method, "body": body, "query": query }))
}

/// A release picker's `search`: the releases set in the `releases` setting, as JSON; the item it
/// was asked for is appended to `searched`, and `cooling` (an RFC 3339 instant) makes it answer 503.
fn search(req: &Request) -> Result<Response, String> {
    // Read before the search is logged: a test that sees the log may change `cooling` at once.
    let until = mode("cooling");
    let item = req.param("itemId").unwrap_or_else(|| "-".into());
    let seen = mode("searched");
    host::config_set("searched", Some(&format!("{seen}{item};"))).map_err(|e| e.message)?;
    if !until.is_empty() {
        let body = json!({ "error": { "cooldownUntil": until } });
        return Ok(Response::json(503, &body));
    }
    ok(serde_json::from_str::<Json>(&mode("releases")).unwrap_or(json!([])))
}

/// A release picker's `grab`: keeps the request body in the `grabbed.<id>` setting (`.<item>` for an
/// item) and answers the `ref` setting; a media grab puts the whole media in flight, an item's does not.
fn grab(req: &Request) -> Result<Response, String> {
    let body = String::from_utf8_lossy(&req.body).into_owned();
    let answer = Some(mode("ref")).filter(|r| !r.is_empty());
    let mut key = format!("grabbed.{}", req.param("id").unwrap_or_default());
    let item = req.param("itemId");
    if let Some(item) = &item {
        key = format!("{key}.{item}");
    }
    if let Some(media_id) = req
        .param("id")
        .and_then(|v| v.parse().ok())
        .filter(|_| item.is_none())
    {
        host_result(host::events_publish(&[t::AcquisitionEvent::Grabbed(
            t::Grabbed {
                media_id,
                family: t::Family::Video,
                unit: None,
            },
        )]))?;
    }
    // Recorded last: a test that sees the grab may retire the hold it put in flight.
    host::config_set(&key, Some(&body)).map_err(|e| e.message)?;
    ok(answer.map_or(json!({}), |r| json!({ "ref": r })))
}

/// A queue action route: keeps the request body in the `qaction.<name>` setting, or fails when `qfail` is set.
fn qaction(req: &Request) -> Result<Response, String> {
    if !mode("qfail").is_empty() {
        return Ok(Response::json(500, &json!({ "error": "qfail" })));
    }
    let body = String::from_utf8_lossy(&req.body).into_owned();
    let key = format!("qaction.{}", req.param("name").unwrap_or_default());
    host::config_set(&key, Some(&body)).map_err(|e| e.message)?;
    ok(json!({}))
}

fn config(_: &Request) -> Result<Response, String> {
    match host::config_get(None) {
        Ok(v) => ok(Json::Object(
            v.into_iter().map(|(k, v)| (k, Json::String(v))).collect(),
        )),
        Err(e) => ok(json!({ "error": e.code })),
    }
}

fn status(req: &Request) -> Result<Response, String> {
    let code = req
        .param("code")
        .and_then(|c| c.parse().ok())
        .unwrap_or(500);
    Ok(Response::json(code, &json!({ "status": true })))
}

fn path(req: &Request) -> Result<Response, String> {
    ok(json!({ "path": req.path }))
}

fn media(req: &Request) -> Result<Response, String> {
    ok(json!({ "media": req.param("id") }))
}

static ROUTES: LazyLock<Router> = LazyLock::new(|| {
    Router::new()
        .route("GET", "/hello", hello)
        .route("GET", "/admin", hello)
        .route("GET", "/queue", hello)
        .route("GET", "/media/:id", media)
        .route("GET", "/status/:code", status)
        .route("GET", "/headers", headers)
        .route("POST", "/echo", echo)
        .route("GET", "/path/:p", path)
        .route("GET", "/config", config)
        .route("GET", "/search/:id", search)
        .route("POST", "/grab/:id", grab)
        .route("GET", "/search/:id/items/:itemId", search)
        .route("POST", "/grab/:id/items/:itemId", grab)
        .route("POST", "/qaction/:name", qaction)
        .route("GET", "/test/*rest", test_route)
        .route("POST", "/test/*rest", test_route)
});

/// The `family` query of a route: `video`, `audio` or `text`.
fn family_of(req: &Request) -> Option<t::Family> {
    match req.query("family")? {
        "audio" => Some(t::Family::Audio),
        "text" => Some(t::Family::Text),
        _ => Some(t::Family::Video),
    }
}

fn language_of(req: &Request) -> Option<&str> {
    req.query("language")
}

fn test_route(req: &Request) -> Result<Response, String> {
    let rest = req.param("rest").unwrap_or_default();
    match rest.as_str() {
        "loop" => loop {
            black_box(());
        },
        "trap" => panic!("asked to trap"),
        "spin" => {
            spin(
                req.query("s")
                    .map(str::to_owned)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1.0),
            );
            ok(json!({ "spun": true }))
        }
        "deadline" => ok(json!({ "remaining": host::deadline_remaining_ms() })),
        "grow" => {
            let mb: usize = req
                .query("mb")
                .map(str::to_owned)
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let v = vec![1u8; mb << 20];
            ok(json!({ "len": black_box(v).len() }))
        }
        "sock" => {
            let r = std::net::TcpStream::connect("93.184.216.34:80");
            ok(json!({ "connected": r.is_ok() }))
        }
        "fetch" => {
            let url = req.query("url").map(str::to_owned).unwrap_or_default();
            match http::Request::new(Method::Get, url)
                .timeout(Duration::from_secs(10))
                .send()
            {
                Ok(r) => ok(
                    json!({ "status": r.status, "location": r.header("location"), "body": String::from_utf8_lossy(&r.body) }),
                ),
                Err(e) => ok(json!({ "error": format!("{e:?}") })),
            }
        }
        "post" => {
            let url = req.query("url").map(str::to_owned).unwrap_or_default();
            let kb: usize = req.query("kb").and_then(|v| v.parse().ok()).unwrap_or(1);
            match http::Request::new(Method::Post, url)
                .timeout(Duration::from_secs(10))
                .body(vec![b'x'; kb << 10])
                .send()
            {
                Ok(r) => ok(json!({ "status": r.status })),
                Err(e) => ok(json!({ "error": format!("{e:?}") })),
            }
        }
        "fanout" => {
            let urls = req.query("urls").map(str::to_owned).unwrap_or_default();
            let started = Instant::now();
            let sends = urls.split(',').map(|u| {
                let r = http::Request::new(Method::Get, u).timeout(Duration::from_secs(10));
                rt::spawn_local(r.send_async())
            });
            // Tasks spawn on the running reactor, so inside `block_on`.
            let statuses: Vec<Json> = rt::block_on(async { rt::join_all(sends).await })
                .into_iter()
                .map(|r| r.map_or_else(|e| json!(format!("{e:?}")), |r| json!(r.status)))
                .collect();
            ok(json!({ "statuses": statuses, "ms": started.elapsed().as_millis() as u64 }))
        }
        "abandon" => {
            let url = req.query("url").map(str::to_owned).unwrap_or_default();
            let send = http::Request::new(Method::Get, url).send_async();
            let r = rt::block_on(rt::timeout(Duration::from_millis(200), send));
            ok(json!({ "timedOut": r.is_none() }))
        }
        "drip" => {
            let url = req.query("url").map(str::to_owned).unwrap_or_default();
            let get = || http::Request::new(Method::Get, &url).timeout(Duration::from_secs(2));
            let started = Instant::now();
            let blocking = get().deadline(Duration::from_millis(400)).send();
            let blocking_ms = started.elapsed().as_millis() as u64;
            let b = rt::Budget::new(Duration::from_millis(400));
            let started = Instant::now();
            let budgeted = rt::block_on(get().budget(&b).send_async());
            ok(json!({
                "blocking": blocking.err().map(|e| format!("{e:?}")),
                "blockingMs": blocking_ms,
                "budgeted": budgeted.err().map(|e| format!("{e:?}")),
                "budgetedMs": started.elapsed().as_millis() as u64,
            }))
        }
        "budget" => {
            let url = req.query("url").map(str::to_owned).unwrap_or_default();
            let b = rt::Budget::new(Duration::from_millis(300));
            let started = Instant::now();
            let r = http::Request::new(Method::Get, url)
                .timeout(b.cap(Duration::from_secs(60)))
                .send();
            ok(json!({
                "error": r.err().map(|e| format!("{e:?}")),
                "expired": b.expired(),
                "ms": started.elapsed().as_millis() as u64,
                "hostMs": rt::Budget::host().remaining().as_millis() as u64,
            }))
        }
        "spam" => {
            let kb: usize = req
                .query("kb")
                .map(str::to_owned)
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let line = "x".repeat(1023);
            for i in 0..kb {
                if i % 2 == 0 {
                    let _ = writeln!(std::io::stdout(), "{line}");
                } else {
                    let _ = writeln!(std::io::stderr(), "{line}");
                }
            }
            info!("spam done");
            ok(json!({ "kb": kb }))
        }
        "db/sleep" => {
            let s: f64 = req
                .query("s")
                .map(str::to_owned)
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0);
            match db::query("SELECT 1 AS slept FROM pg_sleep($1)", &[Param::Float(s)]) {
                Ok(_) => ok(json!({ "slept": s })),
                Err(e) => ok(json!({ "error": e.code, "message": e.message })),
            }
        }
        "db/set-timeout" => {
            ok(json!({ "ok": db::execute("SET statement_timeout = 1", &[]).is_ok() }))
        }
        "db/show-timeout" => {
            let r = db::query("SHOW statement_timeout", &[]).map_err(|e| e.message)?;
            ok(json!({ "statement_timeout": r.text(0, "statement_timeout") }))
        }
        "db/migrate" => match db::migrate(&MIGRATIONS) {
            Ok(applied) => ok(json!({ "applied": applied })),
            Err(e) => ok(json!({ "error": e.code, "message": e.message })),
        },
        "db/script" => {
            let up = String::from_utf8_lossy(&req.body).into_owned();
            let name = req
                .query("name")
                .map(str::to_owned)
                .unwrap_or_else(|| "script".into());
            match db::migrate(&[(name.as_str(), up.as_str())]) {
                Ok(applied) => ok(json!({ "applied": applied })),
                Err(e) => ok(json!({ "error": e.code, "message": e.message })),
            }
        }
        "db/query" => ok(run_query(&req.body)),
        "schedule" => {
            let key = req.query("key").map(str::to_owned).unwrap_or_default();
            let delay = req
                .query("delay")
                .map(str::to_owned)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let payload = String::from_utf8_lossy(&req.body).into_owned();
            host_result(host::schedule_call(&key, delay, &payload))
        }
        "cancel" => host_result(host::cancel_call(
            &req.query("key").map(str::to_owned).unwrap_or_default(),
        )),
        "counts" => host_result(host::counts_set(
            &req.query("key").map(str::to_owned).unwrap_or_default(),
            req.query("v")
                .map(str::to_owned)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
        )),
        "config-set" => {
            let v = req.query("value").map(str::to_owned);
            host_result(host::config_set(
                &req.query("key").map(str::to_owned).unwrap_or_default(),
                v.as_deref(),
            ))
        }
        "sources" => {
            let kinds: Vec<String> = req
                .query("kinds")
                .unwrap_or_default()
                .split(',')
                .filter(|k| !k.is_empty())
                .map(str::to_owned)
                .collect();
            let list: Vec<t::Source> = req
                .query("ids")
                .unwrap_or_default()
                .split(',')
                .filter(|i| !i.is_empty())
                .map(|id| t::Source {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    kinds: kinds.clone(),
                })
                .collect();
            host_result(host::acquisition_sources_set(&list))
        }
        "queueset" => {
            let media = req.query("media").and_then(|v| v.parse().ok()).unwrap_or(1);
            let state = match req.query("state").unwrap_or("active") {
                "queued" => t::QueueState::Queued,
                "paused" => t::QueueState::Paused,
                "importing" => t::QueueState::Importing,
                "import-failed" => t::QueueState::ImportFailed,
                "imported" => t::QueueState::Imported,
                "failed" => t::QueueState::Failed,
                _ => t::QueueState::Active,
            };
            let list: Vec<t::QueueEntry> = req
                .query("refs")
                .unwrap_or_default()
                .split(',')
                .filter(|r| !r.is_empty())
                .map(|r| t::QueueEntry {
                    ref_: r.to_owned(),
                    media_id: media,
                    unit: None,
                    source_id: "s1".into(),
                    source_name: "Source".into(),
                    title: format!("Release {r}"),
                    quality: "WEBDL-1080p".into(),
                    method: t::GrabMethod::Manual,
                    info_url: Some("https://example.test/info".into()),
                    state,
                    progress: 0.25,
                    size_bytes: Some(1000),
                    bytes_per_second: Some(10.0),
                    eta_seconds: Some(60.0),
                    error: None,
                })
                .collect();
            host_result(host::queue_set(&list))
        }
        "inflight" => {
            let n = |k: &str| req.query(k).and_then(|v| v.parse::<u32>().ok());
            let unit = n("group").map(|group| t::UnitRef {
                group: Some(group),
                number: n("number").map(f64::from),
                end_number: None,
                label: None,
                absolute: None,
            });
            host_result(host::acquisition_in_flight(
                n("media").unwrap_or(1),
                unit.as_ref(),
            ))
        }
        "request" => {
            let n = |k: &str| req.query(k).and_then(|v| v.parse::<u32>().ok());
            let unit = n("group").map(|group| t::UnitRef {
                group: Some(group),
                number: req.query("number").and_then(|v| v.parse().ok()),
                end_number: None,
                label: req.query("label").map(str::to_owned),
                absolute: None,
            });
            let ask = t::AcquisitionAsk {
                media_id: n("media").unwrap_or(1),
                family: match req.query("family") {
                    Some("video") => Some(t::Family::Video),
                    Some("image") => Some(t::Family::Image),
                    _ => None,
                },
                unit,
            };
            let asks = vec![ask; n("repeat").unwrap_or(1) as usize];
            host_result(host::acquisition_request(&asks))
        }
        "failed" => host_result(host::events_publish(&[t::AcquisitionEvent::Failed(
            t::Failed {
                media_id: req.query("media").and_then(|v| v.parse().ok()).unwrap_or(1),
                title: "t".into(),
                reason: req.query("reason").unwrap_or("no-release").to_owned(),
            },
        )])),
        "notify" => {
            let id = req.query("id").and_then(|v| v.parse().ok()).unwrap_or(1);
            let audience = match req.query("audience") {
                Some("recipients") => fliks_plugin_sdk::notify::NotifyAudience::Recipients(id),
                Some("viewers") => fliks_plugin_sdk::notify::NotifyAudience::Viewers(id),
                _ => fliks_plugin_sdk::notify::NotifyAudience::Users(vec![id]),
            };
            let mut n = fliks_plugin_sdk::notify::Notification::new(
                req.query("title").unwrap_or("fixture.nav.queue"),
                "fixture.nav.settings",
            );
            n.url = req.query("url").map(str::to_owned);
            n.image = req.query("image").map(str::to_owned);
            host_result(fliks_plugin_sdk::notify::users(audience, &n))
        }
        "issues" => {
            let issues: Vec<_> = req
                .query("keys")
                .unwrap_or_default()
                .split(',')
                .filter(|k| !k.is_empty())
                .map(|k| fliks_plugin_sdk::health::Issue::new(k, "fixture.nav.queue"))
                .collect();
            host_result(fliks_plugin_sdk::health::issues_set(&issues))
        }
        "watched/linked-users" => host_result(fliks_plugin_sdk::watched::linked_users()),
        "watched/list" => {
            let n = |k: &str| {
                req.query(k)
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0)
            };
            let page =
                fliks_plugin_sdk::watched::list(n("user") as u32, n("after"), n("limit") as u32);
            host_result(page.map(|p| {
                let ids = |l: &[t::ExternalId]| -> Vec<Json> {
                    l.iter().map(|i| json!([i.provider, i.value])).collect()
                };
                let plays: Vec<Json> = p
                    .plays
                    .iter()
                    .map(|w| {
                        json!({ "ids": ids(&w.ids), "episodeIds": ids(&w.episode_ids), "season": w.season,
                                "episode": w.episode, "playedAtMs": w.played_at_ms })
                    })
                    .collect();
                json!({ "plays": plays, "next": p.next_after_id })
            }))
        }
        "watched/set" => {
            let ids = |prefix: &str| -> Vec<t::ExternalId> {
                ["tmdb", "tvdb", "imdb"]
                    .iter()
                    .filter_map(|p| {
                        req.query(&format!("{prefix}{p}")).map(|v| t::ExternalId {
                            provider: (*p).into(),
                            value: v.into(),
                        })
                    })
                    .collect()
            };
            let num = |k: &str| req.query(k).and_then(|v| v.parse::<u32>().ok());
            let play = fliks_plugin_sdk::watched::WatchPlay {
                ids: ids(""),
                episode_ids: ids("e"),
                season: num("season"),
                episode: num("episode"),
                played_at_ms: req.query("at").and_then(|v| v.parse().ok()).unwrap_or(0),
            };
            host_result(fliks_plugin_sdk::watched::set(
                num("user").unwrap_or(0),
                &play,
            ))
        }
        "ratings/list" => {
            let n = |k: &str| {
                req.query(k)
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0)
            };
            let page =
                fliks_plugin_sdk::ratings::list(n("user") as u32, n("after"), n("limit") as u32);
            host_result(page.map(|p| {
                let ids = |l: &[t::ExternalId]| -> Vec<Json> {
                    l.iter().map(|i| json!([i.provider, i.value])).collect()
                };
                let ratings: Vec<Json> = p
                    .ratings
                    .iter()
                    .map(|r| {
                        let unit = r.unit.as_ref();
                        json!({ "kind": r.kind, "ids": ids(&r.ids), "itemIds": ids(&r.item_ids),
                                "group": unit.and_then(|u| u.group), "number": unit.and_then(|u| u.number),
                                "label": unit.and_then(|u| u.label.clone()), "value": r.value,
                                "ratedAtMs": r.rated_at_ms })
                    })
                    .collect();
                json!({ "ratings": ratings, "next": p.next_after })
            }))
        }
        "ratings/set" => {
            // `id` and `itemId` are `provider:value`.
            let ids = |k: &str| -> Vec<t::ExternalId> {
                req.query(k)
                    .and_then(|v| v.split_once(':'))
                    .map(|(p, v)| t::ExternalId {
                        provider: p.into(),
                        value: v.into(),
                    })
                    .into_iter()
                    .collect()
            };
            let num = |k: &str| req.query(k).and_then(|v| v.parse::<u32>().ok());
            let (group, number) = (num("group"), num("number").map(f64::from));
            let label = req.query("label").map(str::to_owned);
            let rating = fliks_plugin_sdk::ratings::Rating {
                kind: req.query("kind").unwrap_or("movie").into(),
                ids: ids("id"),
                unit: (group.is_some() || number.is_some()).then_some(t::UnitRef {
                    group,
                    number,
                    end_number: None,
                    label,
                    absolute: None,
                }),
                item_ids: ids("itemId"),
                value: num("value"),
                rated_at_ms: req.query("at").and_then(|v| v.parse().ok()).unwrap_or(0),
            };
            host_result(fliks_plugin_sdk::ratings::set(
                num("user").unwrap_or(0),
                &rating,
            ))
        }
        "watchlist/set" => {
            // `titles` is a comma list of `kind:provider:value`.
            let titles: Vec<_> = req
                .query("titles")
                .into_iter()
                .flat_map(|t| t.split(','))
                .filter_map(watch_title)
                .collect();
            let user = req.query("user").and_then(|v| v.parse().ok()).unwrap_or(0);
            host_result(fliks_plugin_sdk::watchlist::set(user, "My list", &titles))
        }
        "watchlist/request" => {
            let user = req.query("user").and_then(|v| v.parse().ok()).unwrap_or(0);
            match req.query("title").and_then(watch_title) {
                Some(t) => host_result(
                    fliks_plugin_sdk::watchlist::request(user, &t).map(|o| format!("{o:?}")),
                ),
                None => Err("title is kind:provider:value".into()),
            }
        }
        "emit" => host_result(host::events_emit_own(
            "ping",
            r#"{"n":1}"#,
            t::Audience::Everyone,
        )),
        "resolve" => host_result(
            host::media_resolve(&t::ResolveQuery {
                media_ids: vec![1, 2],
                group_ids: vec![],
                item_ids: vec![],
            })
            .map(|v| v.into_iter().map(|(k, m)| (k, m.title)).collect::<Vec<_>>()),
        ),
        "exists" => host_result(host::media_exists(&[1, 2, 999_999])),
        "create" => {
            let ids: Vec<t::ExternalId> = req
                .query("tmdb")
                .map(|v| t::ExternalId {
                    provider: "tmdb".into(),
                    value: v.into(),
                })
                .into_iter()
                .collect();
            let library = req.query("library").and_then(|v| v.parse().ok());
            let folder = req.query("folder").and_then(|v| v.parse().ok());
            let kind = req.query("kind").unwrap_or("movie");
            host_result(host::media_resolve_or_create(kind, &ids, library, folder))
        }
        "context" => {
            let media = req.query("media").and_then(|v| v.parse().ok()).unwrap_or(1);
            host_result(
                host::media_acquisition_context(
                    media,
                    family_of(req),
                    language_of(req),
                    None,
                    None,
                )
                .map(|c| c.map(|c| (c.kind, c.language, c.want.map(|w| w.allowed_quality_ids)))),
            )
        }
        "score" => {
            let media = req.query("media").and_then(|v| v.parse().ok()).unwrap_or(1);
            let title = req.query("title").unwrap_or("x").to_owned();
            let release = t::CandidateRelease {
                id: "r".into(),
                title,
                size: 2_000_000,
                seeders: 5,
                leechers: 0,
                publish_date: "2026-01-01T00:00:00Z".into(),
                flags: None,
                freeleech: None,
                download_volume_factor: None,
                source_ref: "fixture".into(),
                min_seeders: None,
                unknown_language_iso_code: None,
                blocked: false,
            };
            host_result(
                host::releases_score(media, family_of(req), language_of(req), None, &[release])
                    .map(|v| {
                        v.into_iter()
                            .map(|s| (s.quality_id, s.allowed, s.language_allowed))
                            .collect::<Vec<_>>()
                    }),
            )
        }
        "candidates" => host_result(
            host::acquisition_candidates(&t::CandidatesQuery {
                kind: Some("book".into()),
                family: family_of(req),
                media_ids: None,
                available_on: "2030-01-01".into(),
                limit: 50,
                cursor: None,
            })
            .map(|p| {
                p.items
                    .into_iter()
                    .map(|c| (c.media_id, c.language))
                    .collect::<Vec<_>>()
            }),
        ),
        "grabbed" => {
            let media = req.query("media").and_then(|v| v.parse().ok()).unwrap_or(1);
            let family = family_of(req).unwrap_or(t::Family::Video);
            host_result(host::events_publish(&[t::AcquisitionEvent::Grabbed(
                t::Grabbed {
                    media_id: media,
                    family,
                    unit: None,
                },
            )]))
        }
        "ingest" => {
            let paths: Vec<String> = req.query("path").map(str::to_owned).into_iter().collect();
            let transfer = match req.query("transfer") {
                Some("link") => t::TransferMode::Link,
                Some("move") => t::TransferMode::Move,
                _ => t::TransferMode::Copy,
            };
            let request = t::IngestRequest {
                media_id: req
                    .query("media")
                    .map(str::to_owned)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1),
                family: family_of(req).unwrap_or(t::Family::Video),
                language: language_of(req).map(str::to_owned),
                paths,
                transfer,
                fallback_quality: None,
                source_label: "fixture".into(),
            };
            let r = match req.query("item").and_then(|v| v.parse().ok()) {
                Some(item) => host::library_ingest_episode(&request, item),
                None => host::library_ingest(&request),
            };
            match r {
                Ok(r) => ok(json!({
                    "ok": r.imported.len(),
                    "refused": r.refused.iter().map(|f| json!([f.file, format!("{:?}", f.class).to_lowercase(), f.reason])).collect::<Vec<_>>(),
                })),
                Err(e) => ok(json!({ "error": e.code, "message": e.message })),
            }
        }
        _ => Ok(not_found()),
    }
}

impl Plugin for Fixture {
    fn health() -> HealthReport {
        match mode("health").as_str() {
            "false" => HealthReport {
                ok: false,
                detail: Some("asked to fail".into()),
            },
            "slow" => {
                spin(10.0);
                HealthReport {
                    ok: true,
                    detail: None,
                }
            }
            "trap" => panic!("asked to trap in health"),
            "db" => match db::query("SELECT 1 AS one", &[]) {
                Ok(_) => HealthReport {
                    ok: true,
                    detail: None,
                },
                Err(e) => HealthReport {
                    ok: false,
                    detail: Some(e.message),
                },
            },
            _ => HealthReport {
                ok: true,
                detail: None,
            },
        }
    }

    fn start() -> Result<(), String> {
        info!("start");
        match mode("start").as_str() {
            "fail" => Err("asked to fail".into()),
            "trap" => panic!("asked to trap in start"),
            "slow" => {
                spin(5.0);
                Ok(())
            }
            "db" => db::query("SELECT 1 AS one", &[])
                .map(drop)
                .map_err(|e| format!("{}: {}", e.code, e.message)),
            "migrate" => db::migrate(&MIGRATIONS)
                .map(drop)
                .map_err(|e| format!("{}: {}", e.code, e.message)),
            _ => Ok(()),
        }
    }

    fn job(name: String, _id: String, args: Option<String>) -> Result<(), String> {
        let secs: f64 = args.as_deref().and_then(|a| a.parse().ok()).unwrap_or(0.0);
        info!("job {name}");
        match name.as_str() {
            "FixtureJob" => spin(mode("job_secs").parse().unwrap_or(secs)),
            "pgsleep" => pg_sleep(secs.max(1.0))?,
            _ => return Err(format!("unknown job {name}")),
        }
        Ok(())
    }

    fn scheduled(key: String, payload: String, attempt: u32) -> Result<(), String> {
        info!("scheduled {key} attempt {attempt} payload {payload}");
        if key.starts_with("spin:") {
            spin(payload.parse().unwrap_or(1.0));
        } else if key.starts_with("pgsleep:") {
            pg_sleep(payload.parse().unwrap_or(1.0))?;
        } else if key.starts_with("trap:") && attempt == 1 {
            panic!("asked to trap in scheduled");
        } else if key.starts_with("fail:") {
            return Err("asked to fail".into());
        } else if key.starts_with("again:") && payload == "\"first\"" {
            fliks_plugin_sdk::scheduled::schedule(&key, 0, &json!("second"))
                .map_err(|e| e.message)?;
        }
        Ok(())
    }

    fn event(name: String, payload: String) {
        info!("event {name} {payload}");
    }

    fn config_changed(keys: Vec<String>) {
        info!("config changed: {}", keys.join(","));
    }

    fn http(req: HttpRequest) -> Result<HttpResponse, String> {
        ROUTES.handle(req)
    }
}

fliks_plugin_sdk::export!(Fixture);
