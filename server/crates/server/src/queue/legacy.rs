//! The `jobs` wire (D15): `/api/optimize/jobs*` and `/api/optimize/encodes*` computed from the active worker tasks
//! (`tasks` + `worker_jobs`) and the finished facts (`optimize_encodes`, `karaoke_steps`).
use crate::{
    http::{AppError, json::iso_ms},
    libraries::Visibility,
    state::AppState,
    tasks::exec::worker::{FROM, LEGACY_STATE},
    tasks::view,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row, postgres::PgRow};
use std::collections::BTreeMap;

/// Active and cancelled jobs, with the wire state; every branch of the projection has the columns of [`COLS`].
fn active() -> String {
    format!(
        r#"SELECT w."jobId" AS id, NULL::bigint AS encode_id, t.kind, t."mediaFileId", {LEGACY_STATE} AS state,
             t.priority, t.position, t.attempt, w.failures, w.progress, w."pauseReason", w."workerId", w."deviceId",
             CASE WHEN t.state = 'running' AND t.phase = 'leased' THEN w."runsOn" END AS runs_on, t.error,
             w."inPath", w."inSize", w."outSize", t.payload, t.result, w.diff, false AS restorable,
             t."createdAt", t."updatedAt", t."startedAt", w."encodedAt", t."endedAt" AS "finishedAt"
           FROM {FROM} WHERE t.kind <> 'analysis' AND t.state IN ('queued', 'running', 'cancelled')"#
    )
}

/// A finished encode keeps no worker, progress or pause: those are the lease's.
const ENCODES: &str = r#"SELECT e."jobId", e.id, e.kind, e."mediaFileId",
    CASE WHEN e.error ->> 'class' = 'cancelled' THEN 'cancelled' ELSE e.outcome END, e.priority, 0::bigint, e.attempt,
    e.failures, (CASE WHEN e.outcome = 'done' THEN 1 ELSE 0 END)::real, NULL::text, e."workerId", e."deviceId", NULL::text,
    e.error, e."inPath", e."inSize", e."outSize", e.payload, e.result, e.diff,
    (e.kind = 'optimize' AND e.outcome = 'done' AND e.result #>> '{journal,backup}' IS NOT NULL
     AND e."trashPurgedAt" IS NULL AND e."restoreJournal" IS NULL),
    e."createdAt", e."updatedAt", e."startedAt", e."encodedAt", e."finishedAt"
  FROM optimize_encodes e"#;

const KARAOKE: &str = r#"SELECT k."jobId", NULL::bigint, k.kind, k."mediaFileId",
    CASE WHEN k.error ->> 'class' = 'cancelled' THEN 'cancelled' ELSE k.outcome END, k.priority, 0::bigint, k.attempt, k.failures,
    (CASE WHEN k.outcome = 'done' THEN 1 ELSE 0 END)::real, NULL::text, NULL::text, NULL::text, NULL::text, k.error,
    NULL::text, NULL::bigint, NULL::bigint, k.payload, k.result, NULL::jsonb, false,
    k."createdAt", k."updatedAt", NULL::timestamptz, NULL::timestamptz, k."finishedAt"
  FROM karaoke_steps k"#;

const COLS: &str = r#"id, encode_id, kind, "mediaFileId", state, priority, position, attempt, failures, progress, "pauseReason",
  "workerId", "deviceId", runs_on, error, "inPath", "inSize", "outSize", payload, result, diff, restorable,
  "createdAt", "updatedAt", "startedAt", "encodedAt", "finishedAt""#;

fn jobs_cte() -> String {
    format!(
        "WITH j({COLS}) AS ({} UNION ALL {ENCODES} UNION ALL {KARAOKE})",
        active()
    )
}

/// The finished encodes only; `id` stays the wire job id, `encode_id` is the encodes route id.
fn encodes_cte() -> String {
    format!("WITH j({COLS}) AS ({ENCODES})")
}

/// A job as the client lists it, without its state.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Core {
    id: i64,
    kind: String,
    media_file_id: Option<i32>,
    priority: i32,
    attempt: i32,
    failures: i32,
    progress: f32,
    /// Why a leased job does not progress, when it does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pause_reason: Option<String>,
    /// `pauseReason` is set; kept for clients that read the flag.
    paused: bool,
    worker_id: Option<String>,
    device_id: Option<String>,
    /// While leased: the device the job runs on when it is not `deviceId`.
    runs_on: Option<String>,
    error: Option<Value>,
    in_path: Option<String>,
    in_size: Option<i64>,
    out_size: Option<i64>,
    title: Option<String>,
    season_number: Option<i32>,
    episode_number: Option<i32>,
    media_id: Option<i32>,
    media_type: Option<String>,
    library_id: Option<i32>,
    level: Option<String>,
    codec: Option<String>,
    duration_seconds: Option<f64>,
    /// The original can be brought back: kept, not purged, not restored yet.
    restorable: bool,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRow {
    #[serde(flatten)]
    core: Core,
    state: String,
    /// Why a queued job waits, as the Activity page words it.
    #[serde(skip_serializing_if = "Option::is_none")]
    wait_reason: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_at: Option<String>,
}

/// A finished optimize or verify job: `outcome` replaces `state`, `id` is the encode's.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeRow {
    #[serde(flatten)]
    core: Core,
    outcome: String,
    /// The wire job id, the one the retry route takes.
    job_id: i64,
    #[serde(with = "iso_ms")]
    finished_at: DateTime<Utc>,
}

/// What a job does to its file: the diff decided at queueing, the probes before and after, and
/// what the encode really did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDetail {
    /// `changes` and `warnings`; absent on a job queued before the diff was kept.
    diff: Option<Value>,
    source: Option<Value>,
    output: Option<Value>,
    /// A planned re-encode whose video was copied reports `remux`.
    done_level: Option<String>,
    copy_reason: Option<String>,
    cpu_fallback: bool,
    /// The failure that sent the encode to the CPU.
    cpu_fallback_reason: Option<String>,
    /// Video savings the engine's samples predicted and the encode reached, in percent.
    sampled_savings_pct: Option<f64>,
    savings_pct: Option<f64>,
    /// Lowest mean SSIM of the output's check windows.
    ssim: Option<f64>,
    #[serde(with = "iso_ms::opt")]
    started_at: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    encoded_at: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    finished_at: Option<DateTime<Utc>>,
}

/// `j` joined to its file and media, the columns of [`Core`] plus `state` and `finishedAt`.
const ROW: &str = r#"SELECT j.id, j.encode_id, j.kind, j."mediaFileId", j.state, j.priority, j.attempt, j.failures,
     j.progress, j."pauseReason", j."workerId", j."deviceId", j.runs_on, j.error, j."inPath", j."inSize", j."outSize",
     j."createdAt", j."updatedAt", j."finishedAt",
     CASE WHEN j.kind IN ('separate', 'align', 'melody') THEN COALESCE((SELECT i.title FROM item_parts ip
       JOIN items i ON i.id = ip."itemId" WHERE ip."mediaFileId" = j."mediaFileId"
       ORDER BY ip.version, i.id LIMIT 1), m.title) ELSE m.title END AS title,
     g."number" AS season_number, e."number" AS episode_number,
     m.id AS media_id, m.type::text AS media_type, m."libraryId" AS library_id,
     j.payload #>> '{plan,level}' AS level, j.payload #>> '{plan,codec}' AS codec,
     (j.payload #>> '{info,durationSeconds}')::float8 AS duration, j.restorable
   FROM j LEFT JOIN media_files f ON f.id = j."mediaFileId" LEFT JOIN media m ON m.id = f."mediaId"
     LEFT JOIN media_file_items fi ON fi."mediaFileId" = j."mediaFileId"
     LEFT JOIN items e ON e.id = fi."episodeId" LEFT JOIN item_groups g ON g.id = e."groupId""#;

/// The media filter on `$1..$3` (libs, max age, unrated), as `crate::libraries::parts` gives them.
const VISIBLE: &str =
    r#"($1::int[] IS NULL OR media_visible(m."libraryId", m.type, m."ageRating", $1, $2, $3))"#;

fn core(r: &PgRow, id: i64) -> Core {
    Core {
        id,
        kind: r.get("kind"),
        media_file_id: r.get("mediaFileId"),
        priority: r.get("priority"),
        attempt: r.get("attempt"),
        failures: r.get("failures"),
        progress: r.get("progress"),
        paused: r.get::<Option<String>, _>("pauseReason").is_some(),
        pause_reason: r.get("pauseReason"),
        worker_id: r.get("workerId"),
        device_id: r.get("deviceId"),
        runs_on: r.get("runs_on"),
        error: r.get("error"),
        in_path: r.get("inPath"),
        in_size: r.get("inSize"),
        out_size: r.get("outSize"),
        title: r.get("title"),
        season_number: r.get("season_number"),
        episode_number: r.get("episode_number"),
        media_id: r.get("media_id"),
        media_type: r.get("media_type"),
        library_id: r.get("library_id"),
        level: r.get("level"),
        codec: r.get("codec"),
        duration_seconds: r.get("duration"),
        restorable: r.get("restorable"),
        created_at: r.get("createdAt"),
        updated_at: r.get("updatedAt"),
    }
}

/// `GET /api/optimize/jobs`: queued ones in dispatch order, the rest newest first.
pub async fn list(
    st: &AppState,
    vis: Option<&Visibility>,
    state: Option<String>,
    library: Option<i32>,
    limit: i64,
) -> sqlx::Result<Vec<JobRow>> {
    let (libs, max_age, unrated) = crate::libraries::parts(vis);
    let sql = format!(
        r#"{} {ROW}
           WHERE NOT (j.state = 'skipped' AND j.error->>'class' IN ('shared', 'ocr_pending'))
             AND ($4::text IS NULL OR j.state = $4) AND ($5::int IS NULL OR m."libraryId" = $5) AND {VISIBLE}
           ORDER BY CASE WHEN $4 = 'queued' THEN j.priority END DESC, CASE WHEN $4 = 'queued' THEN j.position END,
                    CASE WHEN $4 = 'queued' THEN j.id END, j.id DESC LIMIT $6"#,
        jobs_cte()
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(libs)
        .bind(max_age)
        .bind(unrated)
        .bind(state)
        .bind(library)
        .bind(limit)
        .fetch_all(&st.db)
        .await?;
    let queued: Vec<i64> = rows
        .iter()
        .filter(|r| r.get::<String, _>("state") == "queued")
        .map(|r| r.get("id"))
        .collect();
    let mut waits = if queued.is_empty() {
        Default::default()
    } else {
        view::worker_waits(st, &queued).await?
    };
    Ok(rows
        .iter()
        .map(|r| {
            let id = r.get("id");
            let (wait_reason, retry_at) = waits
                .remove(&id)
                .map_or((None, None), |(w, at)| (Some(w), at));
            JobRow {
                core: core(r, id),
                state: r.get("state"),
                wait_reason,
                retry_at,
            }
        })
        .collect())
}

/// `GET /api/optimize/encodes`: the finished encodes, newest first, and how many there are.
pub async fn encodes(
    db: &PgPool,
    vis: Option<&Visibility>,
    offset: i64,
    limit: i64,
) -> sqlx::Result<(Vec<EncodeRow>, i64)> {
    let (libs, max_age, unrated) = crate::libraries::parts(vis);
    let from_where = format!(
        r#"{ROW} WHERE NOT (j.state = 'skipped' AND j.error->>'class' IN ('shared', 'ocr_pending')) AND {VISIBLE}"#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} {from_where} ORDER BY j.\"finishedAt\" DESC, j.encode_id DESC LIMIT $4 OFFSET $5",
        encodes_cte()
    )))
    .bind(libs)
    .bind(max_age)
    .bind(unrated)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "{} SELECT count(*) FROM ({from_where}) r",
        encodes_cte()
    )))
    .bind(libs)
    .bind(max_age)
    .bind(unrated)
    .fetch_one(db)
    .await?;
    let data = rows
        .iter()
        .map(|r| EncodeRow {
            core: core(r, r.get("encode_id")),
            outcome: r.get("state"),
            job_id: r.get("id"),
            finished_at: r.get("finishedAt"),
        })
        .collect();
    Ok((data, total))
}

const DETAIL: &str = r#"SELECT j.diff, j.payload -> 'info' AS source,
     CASE WHEN j.result ? 'video' THEN jsonb_build_object('video', j.result -> 'video',
       'audio', j.result -> 'audio', 'subtitles', j.result -> 'subtitles',
       'formatName', j.result -> 'formatName', 'formatBitRate', j.result -> 'formatBitRate') END AS output,
     j.result ->> 'level' AS done_level, j.result ->> 'copyReason' AS copy_reason,
     COALESCE((j.result ->> 'cpuFallback')::boolean, false) AS cpu_fallback,
     j.result ->> 'cpuFallbackReason' AS cpu_fallback_reason,
     (j.result ->> 'sampledSavingsPct')::float8 AS sampled_savings_pct,
     (j.result ->> 'savingsPct')::float8 AS savings_pct, (j.result ->> 'ssim')::float8 AS ssim,
     j."startedAt", j."encodedAt", j."finishedAt"
   FROM j LEFT JOIN media_files f ON f.id = j."mediaFileId" LEFT JOIN media m ON m.id = f."mediaId""#;

async fn detail_of(
    db: &PgPool,
    cte: String,
    key: &str,
    id: i64,
    vis: Option<&Visibility>,
) -> sqlx::Result<Option<JobDetail>> {
    let (libs, max_age, unrated) = crate::libraries::parts(vis);
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{cte} {DETAIL} WHERE j.{key} = $4 AND {VISIBLE}"
    )))
    .bind(libs)
    .bind(max_age)
    .bind(unrated)
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(r.map(|r| JobDetail {
        diff: r.get("diff"),
        source: r.get("source"),
        output: r.get("output"),
        done_level: r.get("done_level"),
        copy_reason: r.get("copy_reason"),
        cpu_fallback: r.get("cpu_fallback"),
        cpu_fallback_reason: r.get("cpu_fallback_reason"),
        sampled_savings_pct: r.get("sampled_savings_pct"),
        savings_pct: r.get("savings_pct"),
        ssim: r.get("ssim"),
        started_at: r.get("startedAt"),
        encoded_at: r.get("encodedAt"),
        finished_at: r.get("finishedAt"),
    }))
}

/// `GET /api/optimize/jobs/{id}`, `id` the wire job id.
pub async fn job_detail(
    db: &PgPool,
    id: i64,
    vis: Option<&Visibility>,
) -> sqlx::Result<Option<JobDetail>> {
    detail_of(db, jobs_cte(), "id", id, vis).await
}

/// `GET /api/optimize/encodes/{id}`.
pub async fn encode_detail(
    db: &PgPool,
    id: i64,
    vis: Option<&Visibility>,
) -> sqlx::Result<Option<JobDetail>> {
    detail_of(db, encodes_cte(), "encode_id", id, vis).await
}

/// The wire job id of a finished encode the caller reads.
pub async fn encode_job_id(
    db: &PgPool,
    id: i64,
    vis: Option<&Visibility>,
) -> sqlx::Result<Option<i64>> {
    let (libs, max_age, unrated) = crate::libraries::parts(vis);
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT e."jobId" FROM optimize_encodes e LEFT JOIN media_files f ON f.id = e."mediaFileId"
           LEFT JOIN media m ON m.id = f."mediaId" WHERE e.id = $4 AND {VISIBLE}"#
    )))
    .bind(libs)
    .bind(max_age)
    .bind(unrated)
    .bind(id)
    .fetch_optional(db)
    .await
}

/// Jobs per wire state: the active ones, the cancelled tasks still kept and the finished facts.
pub async fn counts(db: &PgPool) -> Result<BTreeMap<String, i64>, AppError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT state, count(*) AS n FROM (
             SELECT {LEGACY_STATE} AS state FROM {FROM} WHERE t.kind <> 'analysis' AND t.state IN ('queued', 'running', 'cancelled')
             UNION ALL SELECT outcome FROM optimize_encodes UNION ALL SELECT outcome FROM karaoke_steps) s
           GROUP BY state"#
    )))
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("state"), r.get("n"))).collect())
}
