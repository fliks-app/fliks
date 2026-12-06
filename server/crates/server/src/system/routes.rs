use super::{backup, logs, restore, update::UpdateStatus};
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller},
        validate::{ValidJson, int_query},
    },
    libraries,
    state::AppState,
    tasks::{self, NewTask, Origin, TaskState},
};
use axum::{
    Json,
    body::Body,
    extract::{FromRequest, Path, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use fliks_domain::acl::{Action, Subject};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tower::ServiceExt;
use tower_http::services::ServeFile;

/// A dump holds every secret, so the backup routes need `manage:all`.
fn manage_all(a: &impl Caller) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::All)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Database {
    ok: bool,
    latency_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    version: &'static str,
    uptime_seconds: u64,
    database: Database,
    logs: logs::LastDay,
    installed_plugins: i64,
    running_plugins: i64,
    restart_supervisor: Option<&'static str>,
    conf_persistent: bool,
    data_persistent: bool,
    db_superuser: bool,
    db_limited: bool,
    db_gaps: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lan_addresses: Vec<String>,
}

#[utoipa::path(get, path = "/api/system/health", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn health(State(st): State<AppState>, a: ApiAuthed) -> Result<Json<Health>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let timed = Instant::now();
    let probe = sqlx::query("SELECT 1").execute(&st.db).await;
    let latency_ms = (timed.elapsed().as_secs_f64() * 10_000.0).round() / 10.0;
    let ok = probe.is_ok();
    let db = &st.db;
    let count = |sql: &'static str| async move {
        if ok {
            sqlx::query_scalar(sql).fetch_one(db).await.unwrap_or(0)
        } else {
            0
        }
    };
    // A failed read is unknown, not "not a superuser": no gap is reported on a guess.
    let role = if ok {
        crate::db::role::status(db)
            .await
            .map_err(|e| tracing::warn!("database role check failed: {e}"))
            .ok()
    } else {
        None
    };
    let (db_superuser, db_limited, db_gaps) = role_fields(role.as_ref());
    Ok(Json(Health {
        version: super::VERSION,
        uptime_seconds: st.system.started.elapsed().as_secs(),
        database: Database {
            ok,
            latency_ms,
            message: probe.err().map(|e| e.to_string()),
        },
        logs: logs::last_day(chrono::Utc::now(), st.system.started.elapsed()),
        installed_plugins: count("SELECT count(*) FROM plugin_packages").await,
        running_plugins: count("SELECT count(*) FROM plugin_packages WHERE enabled = true").await,
        restart_supervisor: st.system.supervisor(),
        conf_persistent: crate::jwt_secret::conf_persistent(),
        data_persistent: crate::paths::data_persistent(),
        db_superuser,
        db_limited,
        db_gaps,
        lan_addresses: lan_addresses(st.cfg.public_port.unwrap_or(st.cfg.port)),
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineLoad {
    state: crate::engine::Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ffmpeg_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    load: Option<Load>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nodes: Option<NodeCounts>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Load {
    playback_runs: u32,
    slots_used: u32,
    ffmpeg_slots: u32,
    saturated: bool,
    devices: Vec<DeviceLoad>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceLoad {
    name: String,
    playback_reads: u32,
    optimize_runs: u32,
}

#[derive(Serialize)]
struct NodeCounts {
    up: usize,
    total: usize,
}

/// The front engine's version, slot and GPU load (`GET /v1/node`) and its playback nodes' counts.
#[utoipa::path(get, path = "/api/system/engine", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn engine(
    State(st): State<AppState>,
    a: ApiAuthed,
) -> Result<Json<EngineLoad>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let (node, nodes) = tokio::join!(st.engine.load(), st.engine.nodes_cached());
    let nodes = nodes.filter(|n| !n.is_empty()).map(|n| NodeCounts {
        up: n
            .iter()
            .filter(|n| n.state == fliks_engine_core::api::NodeState::Up)
            .count(),
        total: n.len(),
    });
    Ok(Json(EngineLoad {
        state: st.engine.status(),
        version: node.as_ref().map(|n| n.engine_version.clone()),
        ffmpeg_version: node.as_ref().and_then(|n| n.ffmpeg_version.clone()),
        load: node.map(|n| Load {
            playback_runs: n.cpu.playback_runs,
            slots_used: n.cpu.slots_used,
            ffmpeg_slots: n.cpu.ffmpeg_slots,
            saturated: n.cpu.saturated,
            devices: n
                .devices
                .into_iter()
                .map(|d| DeviceLoad {
                    name: d.name.unwrap_or(d.id),
                    playback_reads: d.playback_reads,
                    optimize_runs: d.optimize_runs,
                })
                .collect(),
        }),
        nodes,
    }))
}

/// Native installs serve the LAN themselves; a container's own address reaches nobody.
fn lan_addresses(port: u16) -> Vec<String> {
    if !cfg!(any(target_os = "macos", windows)) {
        return vec![];
    }
    let ips = if_addrs::get_if_addrs().unwrap_or_default();
    let up = ips.iter().filter(|i| i.is_oper_up() && !i.is_p2p());
    private_addresses(up.map(|i| i.ip()), default_route_ip(), port)
}

/// A UDP connect sends nothing; it only picks the local address of the default route.
fn default_route_ip() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

/// Private IPv4 only, the default route's first: virtual and VPN adapters are private too.
fn private_addresses(
    ips: impl Iterator<Item = std::net::IpAddr>,
    primary: Option<std::net::IpAddr>,
    port: u16,
) -> Vec<String> {
    let mut v4: Vec<_> = ips
        .filter_map(|ip| match ip {
            std::net::IpAddr::V4(v4) if v4.is_private() => Some(v4),
            _ => None,
        })
        .collect();
    v4.sort_by_key(|ip| (Some(std::net::IpAddr::V4(*ip)) != primary, *ip));
    v4.dedup();
    v4.into_iter().map(|ip| format!("{ip}:{port}")).collect()
}

#[cfg(test)]
mod lan_addresses_tests {
    #[test]
    fn keeps_private_ipv4_with_the_default_route_first() {
        let ips = [
            "127.0.0.1",
            "169.254.1.2",
            "192.168.1.20",
            "::1",
            "8.8.8.8",
            "172.20.0.1",
            "10.0.0.5",
            "192.168.1.20",
        ];
        assert_eq!(
            super::private_addresses(
                ips.iter().map(|s| s.parse().unwrap()),
                Some("192.168.1.20".parse().unwrap()),
                3000
            ),
            ["192.168.1.20:3000", "10.0.0.5:3000", "172.20.0.1:3000"]
        );
    }
}

fn role_fields(role: Option<&crate::db::role::Status>) -> (bool, bool, Vec<&'static str>) {
    role.map_or((false, false, vec![]), |r| {
        (r.superuser, r.limited(), r.gaps())
    })
}

#[cfg(test)]
mod role_fields_tests {
    #[test]
    fn an_unreadable_role_reports_no_gap() {
        assert_eq!(super::role_fields(None), (false, false, vec![]));
    }
}

/// Rule 8: respond, then shut down through the normal path and exit non-zero so the supervisor restarts us.
#[utoipa::path(post, path = "/api/system/restart", responses((status = 201)))]
pub async fn restart(State(st): State<AppState>, a: Authed) -> Result<Response, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let Some(sup) = st.system.supervisor() else {
        return Err(AppError::bad_request("No process supervisor detected"));
    };
    tracing::warn!("Restart requested (supervisor: {sup})");
    schedule_restart(st);
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "supervisor": sup})),
    )
        .into_response())
}

/// Shuts down through the normal path 300 ms later and exits non-zero, so the supervisor starts us again.
fn schedule_restart(st: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        st.system
            .restarting
            .store(true, std::sync::atomic::Ordering::SeqCst);
        interrupt();
    });
}

#[cfg(unix)]
fn interrupt() {
    // SAFETY: raising SIGTERM on ourselves runs the handlers `shutdown_signal` installed.
    unsafe { libc::raise(libc::SIGTERM) };
}

#[cfg(not(unix))]
fn interrupt() {
    std::process::exit(1);
}

#[utoipa::path(get, path = "/api/system/version", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn version(_: ApiAuthed) -> Json<Value> {
    // Clients open every feature gate on a `-dev` server: the dev stack runs a debug build.
    let v = super::VERSION;
    let version = if cfg!(debug_assertions) {
        format!("{v}-dev")
    } else {
        v.to_owned()
    };
    Json(json!({"version": version}))
}

#[utoipa::path(get, path = "/api/system/update", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn update(
    State(st): State<AppState>,
    a: ApiAuthed,
) -> Result<Json<UpdateStatus>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    Ok(Json(st.system.update.check().await))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpace {
    path: String,
    label: String,
    free_space: i64,
    total_space: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filesystem {
    fs: String,
    label: String,
    free_space: i64,
    total_space: i64,
    added_bytes30d: i64,
}

/// Bytes added per folder over the last 30 days.
async fn added_30d(st: &AppState, folders: &[i32]) -> Result<HashMap<i32, i64>, AppError> {
    Ok(sqlx::query_as::<_, (i32, i64)>(
        r#"SELECT "folderId", COALESCE(SUM(size), 0)::bigint FROM media_files
           WHERE "createdAt" > now() - interval '30 days' AND "folderId" = ANY($1) GROUP BY "folderId""#,
    )
    .bind(folders)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect())
}

#[utoipa::path(get, path = "/api/system/stats", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn stats(State(st): State<AppState>, a: ApiAuthed) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let scope = libraries::key_scope(&st.db, &a).await?;
    let mut counts = crate::media::aggregates::kind_counts(&st.db, scope.as_ref()).await?;
    let only = libraries::parts(scope.as_ref()).0;
    let pending = sqlx::query_scalar::<_, i32>(
        r#"SELECT count(*)::int FROM requests WHERE status = 'pending' AND "parentId" IS NULL
             AND ($1::int[] IS NULL OR "libraryId" IS NULL OR "libraryId" = ANY($1))"#,
    )
    .bind(only)
    .fetch_one(&st.db)
    .await?;
    let libs: Vec<(i32, String, String)> = sqlx::query_as(
        r#"SELECT lf.id, l.name, lf.path FROM libraries l
           JOIN library_folders lf ON lf."libraryId" = l.id WHERE $1::int[] IS NULL OR l.id = ANY($1)
           ORDER BY l.name ASC, l.id ASC, lf.position, lf.id"#,
    )
    .bind(only)
    .fetch_all(&st.db)
    .await?;
    let added = added_30d(&st, &libs.iter().map(|f| f.0).collect::<Vec<_>>()).await?;
    let mut disk_space = vec![];
    let mut filesystems: Vec<Filesystem> = vec![];
    let mut index: HashMap<u64, usize> = HashMap::new();
    let mut previous: Option<String> = None;
    for (id, name, path) in libs {
        let d = libraries::disk(&path).await;
        let fs = libraries::path::probe(&path)
            .await
            .ok()
            .flatten()
            .and_then(|p| p.fs);
        let bytes = added.get(&id).copied().unwrap_or(0);
        if let Some(&i) = fs.and_then(|f| index.get(&f)) {
            let e = &mut filesystems[i];
            e.added_bytes30d += bytes;
            if !e.label.split(", ").any(|l| l == name) {
                e.label = format!("{}, {name}", e.label);
            }
        } else {
            if let Some(f) = fs {
                index.insert(f, filesystems.len());
            }
            filesystems.push(Filesystem {
                fs: fs.map_or_else(|| format!("folder:{id}"), |f| f.to_string()),
                label: name.clone(),
                free_space: d.free_space,
                total_space: d.total_space,
                added_bytes30d: bytes,
            });
        }
        let label = if previous.as_deref() == Some(name.as_str()) {
            format!("{name} ({})", libraries::folders::name_of(&path))
        } else {
            name.clone()
        };
        previous = Some(name);
        disk_space.push(DiskSpace {
            label,
            path,
            free_space: d.free_space,
            total_space: d.total_space,
        });
    }
    counts.insert("pendingRequests".into(), pending.into());
    counts.insert("diskSpace".into(), json!(disk_space));
    counts.insert("filesystems".into(), json!(filesystems));
    Ok(Json(Value::Object(counts)))
}

#[utoipa::path(post, path = "/api/system/backup", responses((status = 201)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn backup_create(State(st): State<AppState>, a: ApiAuthed) -> Result<Response, AppError> {
    manage_all(&a)?;
    let new = NewTask::new("Backup")
        .payload(json!({"prune": false}))
        .origin(Origin::manual(a.user_id()).unlisted());
    let ended = detached(async move {
        tasks::run_now_and_wait(&st, new)
            .await
            .map_err(|e| AppError::internal(e.to_string()))
    })
    .await?;
    match (
        ended.state,
        ended.result.as_ref().and_then(|r| r.get("backup")),
    ) {
        (TaskState::Done, Some(made)) => {
            Ok((StatusCode::CREATED, Json(made.clone())).into_response())
        }
        (TaskState::Cancelled, _) => Err(AppError::conflict("The backup was stopped")),
        _ => Err(AppError::internal(
            ended
                .error
                .as_ref()
                .and_then(|e| e["key"].as_str())
                .unwrap_or("The backup failed")
                .to_owned(),
        )),
    }
}

#[utoipa::path(get, path = "/api/system/backups", responses((status = 200)))]
pub async fn backup_list(a: Authed) -> Result<Json<Vec<backup::Entry>>, AppError> {
    manage_all(&a)?;
    Ok(Json(backup::list(&backup::dir()).await))
}

#[utoipa::path(get, path = "/api/system/restore/preflight", responses((status = 200)))]
pub async fn restore_preflight(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Value>, AppError> {
    manage_all(&a)?;
    let running = restore::running_owned(&st.db).await?;
    let rows = tasks::view::rows(&st, &running, false).await?;
    Ok(Json(json!({ "running": rows })))
}

#[utoipa::path(post, path = "/api/system/restore", responses((status = 201)))]
pub async fn backup_restore(
    State(st): State<AppState>,
    a: Authed,
    req: Request,
) -> Result<Response, AppError> {
    manage_all(&a)?;
    let ValidJson(body) = ValidJson::<Value>::from_request(req, &()).await?;
    let name = backup::js_string(body.get("filename"));
    if !body.get("filename").is_some_and(Value::is_string) {
        return Err(AppError::bad_request(format!(
            "Invalid backup name \"{name}\""
        )));
    }
    let path = backup::locate(&backup::dir(), &name).await?;
    let confirm_stop = body.get("confirmStop").and_then(Value::as_bool) == Some(true);
    let supervised = st.system.supervisor().is_some();
    // The restart is decided in the task: a client that went away cannot leave plugins stopped.
    let outcome = detached(async move {
        let o =
            restore::restore(&st, &st.cfg, &st.db, &path, &name, supervised, confirm_stop).await?;
        st.queue.recover.notify_one();
        let reloaded = st.image_keys.reload().await;
        if o.restarting {
            tracing::warn!("Restart after the restore");
            schedule_restart(st);
        }
        reloaded?;
        Ok(o)
    })
    .await?;
    Ok((StatusCode::CREATED, Json(outcome)).into_response())
}

/// A client that goes away must not kill `pg_dump` / `psql` halfway (a dropped handler would).
async fn detached<T: Send + 'static>(
    work: impl Future<Output = Result<T, AppError>> + Send + 'static,
) -> Result<T, AppError> {
    tokio::spawn(work)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
}

/// A download: `send`'s Range, `Last-Modified` and length, plus a weak ETag and the attachment name.
#[utoipa::path(get, path = "/api/system/backups/{name}", responses((status = 200)))]
pub async fn backup_download(
    a: Authed,
    Path(name): Path<String>,
    req: Request,
) -> Result<Response, AppError> {
    manage_all(&a)?;
    let path = backup::locate(&backup::dir(), &name).await?;
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    let mime = if name.ends_with(".dump") {
        "application/octet-stream"
    } else {
        "application/sql"
    }
    .parse()
    .expect("mime");
    let mut res = ServeFile::new_with_mime(&path, &mime)
        .oneshot(req)
        .await
        .map_or_else(|e| match e {}, |r| r.map(Body::new));
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    let h = res.headers_mut();
    let put = |h: &mut axum::http::HeaderMap, k, v: String| {
        if let Ok(v) = HeaderValue::from_str(&v) {
            h.insert(k, v);
        }
    };
    put(
        h,
        header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"{name}\""),
    );
    put(h, header::ETAG, format!("W/\"{:x}-{mtime:x}\"", meta.len()));
    put(h, header::CACHE_CONTROL, "private, no-store".into());
    Ok(res)
}

#[utoipa::path(delete, path = "/api/system/backups/{name}", responses((status = 200)))]
pub async fn backup_delete(a: Authed, Path(name): Path<String>) -> Result<Json<Value>, AppError> {
    manage_all(&a)?;
    backup::delete(&backup::dir(), &name).await?;
    Ok(Json(json!({"ok": true})))
}

#[utoipa::path(get, path = "/api/system/logs", responses((status = 200)))]
pub async fn log_list(
    a: Authed,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Vec<logs::Entry>>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let limit = int_query(q.get("limit"))?;
    let get = |k: &str| q.get(k).map_or("", String::as_str);
    Ok(Json(logs::query(get("level"), get("q"), limit)))
}
