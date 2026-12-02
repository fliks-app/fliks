//! `GET /api/system/metrics`: Prometheus text exposition (`docs/spec/system.md` rules 49-51).
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Caller},
    },
    state::AppState,
};
use axum::{
    extract::{Request, State},
    http::{HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use fliks_domain::acl::{Action, Subject};
use std::{
    collections::BTreeMap,
    fmt::Write,
    sync::atomic::{
        AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
    time::Instant,
};

const BUCKETS: [f64; 10] = [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0];
const CLASSES: [&str; 5] = ["1xx", "2xx", "3xx", "4xx", "5xx"];

struct Http {
    by_class: [AtomicU64; 5],
    buckets: [AtomicU64; BUCKETS.len()],
    count: AtomicU64,
    sum_micros: AtomicU64,
}

static HTTP: Http = Http {
    by_class: [const { AtomicU64::new(0) }; 5],
    buckets: [const { AtomicU64::new(0) }; BUCKETS.len()],
    count: AtomicU64::new(0),
    sum_micros: AtomicU64::new(0),
};

/// Counts every response and files its latency in the first bucket that holds it.
pub async fn track(req: Request, next: Next) -> Response {
    let started = Instant::now();
    let res = next.run(req).await;
    let secs = started.elapsed().as_secs_f64();
    let class = usize::from(res.status().as_u16() / 100).clamp(1, 5) - 1;
    HTTP.by_class[class].fetch_add(1, Relaxed);
    HTTP.sum_micros.fetch_add((secs * 1e6) as u64, Relaxed);
    HTTP.count.fetch_add(1, Relaxed);
    if let Some(i) = BUCKETS.iter().position(|b| secs <= *b) {
        HTTP.buckets[i].fetch_add(1, Release);
    }
    res
}

fn head(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
}

fn escape(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn http(out: &mut String) {
    head(
        out,
        "fliks_http_requests_total",
        "counter",
        "HTTP responses by status class.",
    );
    for (c, n) in CLASSES.iter().zip(&HTTP.by_class) {
        let _ = writeln!(
            out,
            "fliks_http_requests_total{{class=\"{c}\"}} {}",
            n.load(Relaxed)
        );
    }
    head(
        out,
        "fliks_http_request_duration_seconds",
        "histogram",
        "Time to produce the response head.",
    );
    let mut cum = 0;
    for (le, n) in BUCKETS.iter().zip(&HTTP.buckets) {
        cum += n.load(Acquire);
        let _ = writeln!(
            out,
            "fliks_http_request_duration_seconds_bucket{{le=\"{le}\"}} {cum}"
        );
    }
    let count = HTTP.count.load(Relaxed);
    let _ = writeln!(
        out,
        "fliks_http_request_duration_seconds_bucket{{le=\"+Inf\"}} {count}\nfliks_http_request_duration_seconds_sum {}\nfliks_http_request_duration_seconds_count {count}",
        HTTP.sum_micros.load(Relaxed) as f64 / 1e6
    );
}

/// Media bytes the front engine has sent since it started; no series without an engine answer or counter.
async fn egress(st: &AppState, out: &mut String) {
    let Some(bytes) = st.engine.load().await.and_then(|n| n.egress_bytes) else {
        return;
    };
    head(
        out,
        "fliks_media_egress_bytes_total",
        "counter",
        "Media bytes the engine has sent, from the engine's own counter.",
    );
    let _ = writeln!(out, "fliks_media_egress_bytes_total {bytes}");
}

/// The front's playback nodes, read from `GET /v1/nodes` at each scrape: no rows without an engine or a node.
async fn nodes(st: &AppState, out: &mut String) {
    let list = st.engine.nodes().await.unwrap_or_default();
    let mut gauge = |name: &str, help: &str, rows: Vec<(String, u64)>| {
        head(out, name, "gauge", help);
        for (labels, v) in rows {
            let _ = writeln!(out, "{name}{{{labels}}} {v}");
        }
    };
    let node = |n: &fliks_engine_core::api::NodeStatus| format!("node=\"{}\"", escape(&n.id));
    let device = |n: &fliks_engine_core::api::NodeStatus, d: &str| {
        format!("{},device=\"{}\"", node(n), escape(d))
    };
    gauge(
        "fliks_playback_node_up",
        "1 while the node is up, 0 in any other state.",
        list.iter()
            .map(|n| {
                (
                    node(n),
                    u64::from(n.state == fliks_engine_core::api::NodeState::Up),
                )
            })
            .collect(),
    );
    gauge(
        "fliks_playback_node_sessions",
        "Playback sessions the front placed on the node.",
        list.iter().map(|n| (node(n), n.sessions.into())).collect(),
    );
    gauge(
        "fliks_playback_node_transcodes",
        "Transcoding sessions the front placed on the node.",
        list.iter()
            .map(|n| (node(n), n.transcodes.into()))
            .collect(),
    );
    gauge(
        "fliks_playback_node_reads",
        "Playback reads per node device.",
        list.iter()
            .flat_map(|n| {
                n.devices
                    .iter()
                    .map(|d| (device(n, &d.id), d.playback_reads.into()))
            })
            .collect(),
    );
    gauge(
        "fliks_playback_node_saturated",
        "1 when a node device cannot take more playback.",
        list.iter()
            .flat_map(|n| {
                n.devices
                    .iter()
                    .map(|d| (device(n, &d.id), u64::from(d.saturated)))
            })
            .collect(),
    );
}

async fn gauges(st: &AppState, out: &mut String) -> Result<(), AppError> {
    head(
        out,
        "fliks_playback_sessions",
        "gauge",
        "Live playback sessions.",
    );
    let _ = writeln!(out, "fliks_playback_sessions {}", st.presence.size());

    head(
        out,
        "fliks_db_pool_connections",
        "gauge",
        "Database pool connections by state.",
    );
    let idle = st.db.num_idle();
    let _ = writeln!(
        out,
        "fliks_db_pool_connections{{state=\"idle\"}} {idle}\nfliks_db_pool_connections{{state=\"busy\"}} {}",
        (st.db.size() as usize).saturating_sub(idle)
    );

    head(out, "fliks_media_items", "gauge", "Media by kind.");
    for (kind, n) in crate::media::aggregates::kind_counts(&st.db, None).await? {
        let _ = writeln!(out, "fliks_media_items{{kind=\"{}\"}} {n}", escape(&kind));
    }

    head(
        out,
        "fliks_acquisition_queue",
        "gauge",
        "Open acquisition queue rows by state.",
    );
    let rows: Vec<(String, i64)> = sqlx::query_as(
        r#"SELECT "state", count(*) FROM acquisition_queue WHERE "finishedAt" IS NULL GROUP BY "state" ORDER BY "state""#,
    )
    .fetch_all(&st.db)
    .await?;
    for (state, n) in rows {
        let _ = writeln!(out, "fliks_acquisition_queue{{state=\"{state}\"}} {n}");
    }

    head(
        out,
        "fliks_engine_jobs",
        "gauge",
        "Engine background jobs by kind and state.",
    );
    let mut jobs: BTreeMap<(String, String), u64> = BTreeMap::new();
    if let Ok(list) = st.engine.list_jobs().await {
        for j in list {
            let state = serde_json::to_value(j.state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            *jobs.entry((j.kind, state)).or_default() += 1;
        }
    }
    for ((kind, state), n) in jobs {
        let _ = writeln!(
            out,
            "fliks_engine_jobs{{kind=\"{}\",state=\"{state}\"}} {n}",
            escape(&kind)
        );
    }

    nodes(st, out).await;
    egress(st, out).await;

    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT "pluginId" FROM plugin_packages WHERE enabled ORDER BY "pluginId""#,
    )
    .fetch_all(&st.db)
    .await?;
    head(
        out,
        "fliks_plugin_host_calls_total",
        "counter",
        "Plugin host calls.",
    );
    let mut fails = String::new();
    head(
        &mut fails,
        "fliks_plugin_host_call_failures_total",
        "counter",
        "Failed plugin host calls.",
    );
    for id in ids {
        if let Some(rt) = st.plugins.rt(&id) {
            let id = escape(&id);
            let _ = writeln!(
                out,
                "fliks_plugin_host_calls_total{{plugin=\"{id}\"}} {}",
                rt.sh.stats.count.load(Relaxed)
            );
            let _ = writeln!(
                fails,
                "fliks_plugin_host_call_failures_total{{plugin=\"{id}\"}} {}",
                rt.sh.stats.failures.load(Relaxed)
            );
        }
    }
    out.push_str(&fails);
    Ok(())
}

#[utoipa::path(get, path = "/api/system/metrics", responses((status = 200, content_type = "text/plain")), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn metrics(State(st): State<AppState>, a: ApiAuthed) -> Result<Response, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    if !a.unlimited() {
        return Err(AppError::forbidden("Forbidden resource"));
    }
    let mut out = String::new();
    gauges(&st, &mut out).await?;
    http(&mut out);
    let mut res = out.into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
    );
    Ok(res)
}
