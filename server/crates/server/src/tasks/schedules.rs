//! Schedules and on-demand jobs (`docs/spec/tasks.md`, Routes): the switch, the listings and the run-now routes.
use super::{
    Entry, NewTask, Origin, Outcome, enqueue_as,
    kinds::{self, Exemption},
    store, view,
};
use crate::{
    acquisition::picker,
    http::{AppError, auth::Authed, validate::ValidJson},
    jobs::{cron, names},
    lyrics::providers,
    settings,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use fliks_domain::{
    acl::{Action, Subject},
    js::iso,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

fn key(name: &str) -> String {
    format!("scheduler.{name}.enabled")
}

/// Whether the schedule of `name` fires; unset is on (D14).
pub async fn enabled(st: &AppState, name: &str) -> bool {
    settings::flag(&st.db, &key(name), true).await
}

fn db(e: sqlx::Error) -> AppError {
    AppError::internal(e.to_string())
}

fn scheduled_names() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    names::CORE.iter().chain(names::LIVETV.iter())
}

type EndedRow = (
    String,
    String,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<Value>,
);

/// The latest finished root and the active root of each name.
async fn runs(
    st: &AppState,
    wanted: &[String],
) -> Result<(HashMap<String, Value>, HashMap<String, i64>), AppError> {
    let ended: Vec<EndedRow> = sqlx::query_as(
        r#"SELECT DISTINCT ON (kind) kind, state, "startedAt", "endedAt", error FROM tasks
           WHERE kind = ANY($1) AND "parentId" IS NULL AND state IN ('done', 'failed', 'cancelled')
           ORDER BY kind, "createdAt" DESC, id DESC"#,
    )
    .bind(wanted)
    .fetch_all(&st.db)
    .await
    .map_err(db)?;
    let last = ended
        .into_iter()
        .map(|(kind, state, started, ended, error)| {
            let mut run = json!({ "state": state });
            if let Some(at) = ended {
                run["endedAt"] = json!(iso(at));
                if let Some(s) = started {
                    run["durationMs"] = json!((at - s).num_milliseconds().max(0));
                }
            }
            if let Some(e) = error {
                run["error"] = e;
            }
            (kind, run)
        })
        .collect();
    let active: Vec<(String, i64)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (kind) kind, id FROM tasks
           WHERE kind = ANY($1) AND "parentId" IS NULL AND state IN ('queued', 'running', 'paused')
           ORDER BY kind, id DESC"#,
    )
    .bind(wanted)
    .fetch_all(&st.db)
    .await
    .map_err(db)?;
    Ok((last, active.into_iter().collect()))
}

/// The interval ticks report minutes; every other schedule a cron expression.
async fn cadence(st: &AppState, name: &str, cron_expr: &str) -> Value {
    let minutes = match name {
        "SubtitleSearch" => settings::number(&st.db, "subtitle_search_interval", 360.0).await,
        "SubtitleUpgrade" => settings::number(&st.db, "subtitle_upgrade_interval", 720.0).await,
        "LyricsSearch" => {
            settings::number(
                &st.db,
                providers::INTERVAL_KEY,
                providers::DEFAULT_INTERVAL_MINUTES,
            )
            .await
        }
        "AcquisitionSweep" => {
            settings::number(
                &st.db,
                picker::INTERVAL_KEY,
                picker::DEFAULT_INTERVAL_MINUTES as f64,
            )
            .await
        }
        _ => return json!({ "cron": cron_expr }),
    };
    json!({ "intervalMinutes": minutes })
}

#[utoipa::path(get, path = "/api/tasks/schedules", responses((status = 200)))]
pub async fn list_schedules(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let wanted: Vec<String> = scheduled_names().map(|(n, ..)| (*n).to_owned()).collect();
    let (last, active) = runs(&st, &wanted).await?;
    let (tz, now) = (cron::server_tz(), Utc::now());
    let mut out = vec![];
    for (name, expr, _) in scheduled_names() {
        let on = enabled(&st, name).await;
        let cadence = cadence(&st, name, expr).await;
        let mut entry = json!({
            "name": name,
            "label": { "key": format!("tasks.kind.{name}") },
            "category": kinds::lookup(name).map_or("other", |k| k.category),
            "cadence": cadence,
            "enabled": on,
            "runsUnderPause": kinds::lookup(name).is_some_and(|k| k.exemption == Exemption::Always),
        });
        let ticked = names::TICKED.contains(name);
        let next = (on && !ticked)
            .then(|| cron::parse(expr).ok())
            .flatten()
            .and_then(|c| cron::next_after(&c, tz, now));
        if let Some(at) = next {
            entry["nextRun"] = json!(iso(at));
        }
        if let Some(run) = last.get(*name) {
            entry["lastRun"] = run.clone();
        }
        if let Some(id) = active.get(*name) {
            entry["activeTaskId"] = json!(id);
        }
        out.push(entry);
    }
    Ok(Json(Value::Array(out)))
}

#[utoipa::path(get, path = "/api/tasks/on-demand", responses((status = 200)))]
pub async fn list_on_demand(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let wanted: Vec<String> = names::TRIGGER_ONLY
        .iter()
        .map(|n| (*n).to_owned())
        .collect();
    let (last, active) = runs(&st, &wanted).await?;
    let out: Vec<Value> = names::TRIGGER_ONLY
        .iter()
        .map(|name| {
            let mut entry =
                json!({ "name": name, "label": { "key": format!("tasks.kind.{name}") } });
            if let Some(run) = last.get(*name) {
                entry["lastRun"] = run.clone();
            }
            if let Some(id) = active.get(*name) {
                entry["activeTaskId"] = json!(id);
            }
            entry
        })
        .collect();
    Ok(Json(Value::Array(out)))
}

/// Enqueues the root of `name` for a run-now route; a second request while it is active is a 409.
async fn run(st: &AppState, a: &Authed, name: &str) -> Result<(StatusCode, Json<Value>), AppError> {
    let new = NewTask::new(name).origin(Origin::manual(Some(a.user.id)));
    let out = enqueue_as(st, new, Entry::Route)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if out.outcome == Outcome::Refused {
        return Err(AppError::conflict(format!(
            "Command \"{name}\" is already running"
        )));
    }
    let row = store::get(&st.db, out.id)
        .await
        .map_err(db)?
        .ok_or_else(|| AppError::internal(format!("Task #{} vanished", out.id)))?;
    let mut rows = view::rows(st, &[row], false).await.map_err(db)?;
    Ok((StatusCode::CREATED, Json(rows.remove(0))))
}

fn unknown(name: &str) -> AppError {
    AppError::not_found(format!("Unknown job: {name}"))
}

#[utoipa::path(post, path = "/api/tasks/schedules/{name}/run", responses((status = 201), (status = 404), (status = 409)))]
pub async fn run_schedule(
    State(st): State<AppState>,
    a: Authed,
    Path(name): Path<String>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    if !scheduled_names().any(|(n, ..)| *n == name) {
        return Err(unknown(&name));
    }
    run(&st, &a, &name).await
}

#[utoipa::path(post, path = "/api/tasks/on-demand/{name}/run", responses((status = 201), (status = 404), (status = 409)))]
pub async fn run_on_demand(
    State(st): State<AppState>,
    a: Authed,
    Path(name): Path<String>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    if !names::TRIGGER_ONLY.contains(&name.as_str()) {
        return Err(unknown(&name));
    }
    run(&st, &a, &name).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDto {
    enabled: Option<bool>,
}

#[utoipa::path(put, path = "/api/tasks/schedules/{name}", responses((status = 200), (status = 400), (status = 404)))]
pub async fn set_schedule(
    State(st): State<AppState>,
    a: Authed,
    Path(name): Path<String>,
    ValidJson(dto): ValidJson<SetDto>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    if !scheduled_names().any(|(n, ..)| *n == name) {
        return Err(unknown(&name));
    }
    let enabled = dto
        .enabled
        .ok_or_else(|| AppError::bad_request(vec!["enabled must be a boolean"]))?;
    settings::write(&st, &[(key(&name), Some(enabled.to_string()))], None)
        .await
        .map_err(db)?;
    Ok(Json(json!({ "name": name, "enabled": enabled })))
}
