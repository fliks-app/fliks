//! Subtitle sync: the `SubtitleSync` task body and its engine job (`subtitles.md` rules 45-49, `subtitle-files.md` rules 22-23).
use super::{
    events,
    files::{self, Dirs, FileRow, MediaCtx},
    model::{self, Row},
};
use crate::{
    events::{SseEvent, Subject},
    http::AppError,
    state::AppState,
    tasks::{self, Entry, NewTask, Origin, TaskCtx, TaskError, TaskRow, TaskState, control},
};
use fliks_domain::srt::decode_text;
use fliks_engine_core::api::{
    JobKind, JobPriority, JobRequest, JobResult, MediaInfo, MediaRef, SubtitleFormat, SubtitleText,
    SyncReference,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Items `queue` lists: the live ones and the latest finished.
const KEEP: i64 = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub reference: Option<String>,
    pub max_offset_seconds: Option<f64>,
    pub no_fix_framerate: Option<bool>,
    pub golden_section_search: Option<bool>,
    pub automatic: bool,
}

/// A queue item as `/api/media/sync-queue` shows it; cancelled and skipped tasks are not items.
fn item(t: &TaskRow) -> Option<Value> {
    let status = match t.state {
        TaskState::Queued | TaskState::Paused => "queued",
        TaskState::Running => "running",
        TaskState::Done => "completed",
        TaskState::Failed => "failed",
        TaskState::Cancelled | TaskState::Skipped => return None,
    };
    let mut v = json!({
        "subtitleId": t.payload["subtitleId"],
        "status": status,
        "queuedAt": t.created_at.timestamp_millis(),
        "subject": t.subject.clone().unwrap_or_else(|| json!({"title": ""})),
    });
    let ended = (!t.state.is_active()).then_some(t.ended_at).flatten();
    for (k, x) in [
        (
            "error",
            t.error
                .as_ref()
                .filter(|_| t.state == TaskState::Failed)
                .and_then(|e| e["key"].as_str())
                .map(|e| json!(e)),
        ),
        (
            "startedAt",
            t.started_at.map(|a| json!(a.timestamp_millis())),
        ),
        ("completedAt", ended.map(|a| json!(a.timestamp_millis()))),
    ] {
        if let Some(x) = x {
            v[k] = x;
        }
    }
    Some(v)
}

/// The sync items, oldest first.
pub async fn queue(st: &AppState) -> sqlx::Result<Vec<Value>> {
    let mut rows: Vec<TaskRow> = sqlx::query_as(
        r#"SELECT * FROM tasks WHERE kind = 'SubtitleSync'
           AND state IN ('queued', 'running', 'paused', 'done', 'failed')
           ORDER BY id DESC LIMIT $1"#,
    )
    .bind(KEEP)
    .fetch_all(&st.db)
    .await?;
    rows.reverse();
    Ok(rows.iter().filter_map(item).collect())
}

/// Stops the live task of a subtitle: a queued one is dropped, a running one loses its engine job
/// and settles without touching the subtitle; `locked` stays as `enqueue` left it, like a failure.
pub async fn cancel(st: &AppState, id: i32, user: Option<i32>) {
    let live: Option<TaskRow> = sqlx::query_as(
        r#"SELECT * FROM tasks WHERE "dedupeKey" = $1 AND state IN ('queued', 'running', 'paused')"#,
    )
    .bind(dedupe_key(id))
    .fetch_optional(&st.db)
    .await
    .unwrap_or_else(|e| {
        tracing::warn!("Sync task of subtitle #{id} not read: {e}");
        None
    });
    let Some(task) = live else { return };
    if let Err(e) = control::stop(st, task.id, user).await {
        tracing::warn!("Stopping the sync task of subtitle #{id} failed: {e:?}");
        return;
    }
    if let Some(media_id) = task.media_id {
        events::emit(
            st,
            media_id,
            SseEvent::SubtitleSyncCancelled {
                subtitle_id: id.into(),
                media_id: Some(media_id.into()),
            },
        )
        .await;
    }
}

/// `buildMediaProgressSubject`.
pub fn progress_subject(media: &MediaCtx, ep: Option<(i32, i32, i32, Option<String>)>) -> Subject {
    let s = Subject::media(media.id, &media.title, Some(media.kind));
    match ep {
        Some((id, season, number, title)) => {
            s.with_episode(Some(id), Some(season), Some(number), title)
        }
        None => s,
    }
}

/// The episode of a subtitle row: `(id, seasonNumber, episodeNumber, title)`.
pub async fn episode_of(st: &AppState, id: i32) -> Option<(i32, i32, i32, Option<String>)> {
    sqlx::query_as(
        r#"SELECT e.id, s."number", e."number", e.title FROM items e JOIN item_groups s ON s.id = e."groupId" WHERE e.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()
}

/// The activity subject snapshot of a task on one media file.
pub async fn subject_of(
    st: &AppState,
    media_id: i32,
    file_id: Option<i32>,
    episode_id: Option<i32>,
) -> Value {
    let media = files::load_media_of(&st.db, media_id, file_id)
        .await
        .ok()
        .flatten();
    let ep = match episode_id {
        Some(e) => episode_of(st, e).await,
        None => None,
    };
    let subject = match &media {
        Some(m) => progress_subject(m, ep),
        None => Subject::default(),
    };
    serde_json::to_value(subject).unwrap_or_default()
}

/// An engine job's percent as the task's progress counter.
pub(super) fn engine_progress(ctx: &TaskCtx) -> crate::engine::Progress {
    crate::tasks::progress::engine_progress(&ctx.st, ctx.row.id)
}

pub fn dedupe_key(id: i32) -> String {
    format!("sync:{id}")
}

/// `enqueueSyncSubtitle`: locks the row and queues the task (or answers the live one).
pub async fn enqueue(
    st: &AppState,
    id: i32,
    options: Options,
    user: Option<i32>,
) -> Result<Value, AppError> {
    let row = model::by_id(&st.db, id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("SubtitleFile #{id} not found")))?;
    if row.is_embedded() {
        return Err(AppError::bad_request("Cannot sync an embedded subtitle"));
    }
    sqlx::query("UPDATE subtitle_files SET locked = true WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await?;
    let subject = subject_of(st, row.media_id, row.media_file_id, row.episode_id).await;
    let new = NewTask::new("SubtitleSync")
        .payload(json!({"subtitleId": id, "options": options}))
        .media(row.media_id, row.media_file_id)
        .subject(subject)
        .origin(Origin::manual(user));
    let queued = tasks::enqueue_as(st, new, Entry::Route)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    // A free lane starts the task at once: the answer says running, a full lane says queued.
    let cap = i64::from(crate::tasks::kinds::lookup("SubtitleSync").map_or(1, |k| k.limit.cap()));
    let task = tasks::store::get(&st.db, queued.id)
        .await?
        .ok_or_else(|| AppError::internal("sync task not found"))?;
    let ahead: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tasks WHERE lane = $1 AND id < $2 AND state IN ('queued', 'running')",
    )
    .bind(&task.lane)
    .bind(task.id)
    .fetch_one(&st.db)
    .await?;
    let lane_full = ahead >= cap;
    let mut v = item(&task).ok_or_else(|| AppError::internal("sync task not found"))?;
    let started = matches!(
        task.state,
        TaskState::Queued | TaskState::Done | TaskState::Failed
    );
    if let (true, Some(o)) = (started && !lane_full, v.as_object_mut()) {
        o.insert("status".into(), json!("running"));
        o.remove("error");
        o.remove("completedAt");
    }
    Ok(v)
}

/// The `SubtitleSync` body: one engine job, its progress and its cancellation owned by the task.
pub async fn body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = ctx.int("subtitleId")?;
    let options: Options = serde_json::from_value(ctx.row.payload["options"].clone())
        .map_err(|e| TaskError::Final(e.to_string()))?;
    run(&ctx, id, &options).await.map(|()| None)
}

fn format_of(stored: &str) -> Result<SubtitleFormat, String> {
    let ext = stored
        .rfind('.')
        .map_or(String::new(), |i| stored[i + 1..].to_lowercase());
    Ok(match ext.as_str() {
        "srt" => SubtitleFormat::Srt,
        "sub" => SubtitleFormat::Sub,
        "ass" => SubtitleFormat::Ass,
        "ssa" => SubtitleFormat::Ssa,
        "vtt" => SubtitleFormat::Vtt,
        _ => {
            return Err(format!(
                "Cannot sync a .{} subtitle",
                if ext.is_empty() { "unknown" } else { &ext }
            ));
        }
    })
}

/// `syncReference`, with the reference confined to the media directory.
fn reference(raw: Option<&str>, dirs: &Dirs) -> Result<SyncReference, String> {
    let Some(raw) = raw.filter(|r| !r.is_empty() && *r != "auto") else {
        return Ok(SyncReference::Auto);
    };
    if let Some((kind, n)) = raw.split_once(':').filter(|(k, n)| {
        matches!(*k, "audio" | "subtitle") && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
    }) {
        let index: u32 = n
            .parse()
            .map_err(|_| format!("Invalid reference subtitle path: {raw}"))?;
        if index > 999 {
            return Err(format!("Invalid reference subtitle path: {raw}"));
        }
        return Ok(if kind == "audio" {
            SyncReference::AudioStream { index }
        } else {
            SyncReference::SubtitleStream { index }
        });
    }
    let bad = || format!("Invalid reference subtitle path: {raw}");
    let path = raw
        .strip_prefix("file:")
        .filter(|p| !p.is_empty())
        .unwrap_or(raw);
    let abs = if path.starts_with('/') {
        std::path::PathBuf::from(path)
    } else {
        std::path::PathBuf::from(
            fliks_domain::subtitle_path::resolve_subtitle_absolute_path(
                &dirs.l.to_string_lossy(),
                path,
            )
            .ok_or_else(bad)?,
        )
    };
    let real = dunce::canonicalize(&abs).map_err(|_| bad())?;
    let ext = real
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    let ok = real.starts_with(dirs.mc.path())
        && real.is_file()
        && ["srt", "sub", "ass", "ssa", "vtt", "idx"].contains(&ext.as_str());
    if !ok {
        return Err(bad());
    }
    Ok(SyncReference::File {
        path: real.to_string_lossy().into_owned(),
    })
}

async fn load(st: &AppState, id: i32) -> Result<(Row, FileRow, MediaCtx), String> {
    let sql = |e: sqlx::Error| e.to_string();
    let row = model::by_id(&st.db, id)
        .await
        .map_err(sql)?
        .ok_or(format!("SubtitleFile #{id} not found"))?;
    if row.is_embedded() {
        return Err("Cannot sync an embedded subtitle".into());
    }
    let fid = row.media_file_id.unwrap_or(0);
    let file = files::file_by_id(&st.db, fid)
        .await
        .map_err(sql)?
        .ok_or(format!("MediaFile #{fid} not found"))?;
    let mid = row.media_id;
    let media = files::load_media_of(&st.db, mid, Some(fid))
        .await
        .map_err(sql)?
        .ok_or(format!("Media #{mid} not found or has no root path"))?;
    Ok((row, file, media))
}

/// What one sync works on: the subtitle, its media and the engine job.
struct Prepared {
    row: Row,
    media: MediaCtx,
    dirs: Dirs,
    stored: String,
    req: JobRequest,
}

async fn prepare(st: &AppState, id: i32, o: &Options) -> Result<Prepared, String> {
    let (row, file, media) = load(st, id).await?;
    let info: MediaInfo = file
        .stream_info
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or("No probe data for this file; rescan the media first")?;
    let dirs = media
        .dirs("no root")
        .map_err(|_| format!("Media #{} not found or has no root path", media.id))?;
    let stored = row.file_path.clone().unwrap_or_default();
    let abs = dirs.resolve_file(&stored).map_err(
        |_| "Subtitle has no resolvable file path (check media root folder and relative path)",
    )?;
    let format = format_of(&stored)?;
    let text = decode_text(&tokio::fs::read(&abs).await.map_err(|e| e.to_string())?);
    let reference = reference(o.reference.as_deref(), &dirs)?;
    let video = dirs.l.join(
        crate::ingest::fsx::safe_rel(&file.relative_path).ok_or("MediaFile path is invalid")?,
    );
    let req = JobRequest {
        kind: JobKind::SubtitleSync {
            info,
            subtitle: SubtitleText { format, text },
            reference,
            max_offset_seconds: o.max_offset_seconds,
            no_fix_framerate: o.no_fix_framerate,
            gss: o.golden_section_search,
        },
        media: MediaRef {
            media_file_id: u32::try_from(file.id).unwrap_or(0),
            path: video.to_string_lossy().into_owned(),
        },
        priority: Some(if o.automatic {
            JobPriority::Low
        } else {
            JobPriority::High
        }),
        force: false,
    };
    Ok(Prepared {
        row,
        media,
        dirs,
        stored,
        req,
    })
}

/// One engine job over the sidecar's text, written back in place on success; a stop drops the wait,
/// which cancels the job. Only the last failed attempt is stored and announced.
pub async fn run(ctx: &TaskCtx, id: i32, o: &Options) -> Result<(), TaskError> {
    let st = &ctx.st;
    let Prepared {
        row,
        media,
        dirs,
        stored,
        req,
    } = prepare(st, id, o).await.map_err(|e| {
        tracing::warn!("Sync failed for subtitle #{id}: {e}");
        TaskError::Final(e)
    })?;
    let outcome = match st.engine.run_job(&req, Some(engine_progress(ctx))).await {
        Ok(JobResult::SubtitleSync { subtitle }) => dirs
            .rewrite(&stored, subtitle.text.as_bytes())
            .map_err(|e| TaskError::Final(e.text())),
        Ok(_) => Err(TaskError::Final("engine job answered another kind".into())),
        Err(e) => Err(e.into()),
    };
    if let Err(failure) = outcome {
        let detail = failure.to_string();
        if ctx.will_retry(&failure) {
            tracing::warn!("Subtitle sync failed for #{id}, retrying: {detail}");
            return Err(failure);
        }
        tracing::error!("Subtitle sync failed for #{id}: {detail}");
        let msg: String = detail.chars().take(2000).collect();
        if let Err(e) = sqlx::query(
            r#"UPDATE subtitle_files SET "syncFailed" = true, "errorMessage" = $2 WHERE id = $1"#,
        )
        .bind(id)
        .bind(msg)
        .execute(&st.db)
        .await
        {
            tracing::warn!("sync failure of subtitle #{id} not stored: {e}");
        }
        events::emit(
            st,
            media.id,
            SseEvent::SubtitleSyncFailed {
                subtitle_id: id.into(),
                error: detail.chars().take(2000).collect(),
                media_id: Some(media.id.into()),
            },
        )
        .await;
        return Err(TaskError::Final(format!("Sync failed: {detail}")));
    }
    sqlx::query(r#"UPDATE subtitle_files SET synced = true, status = 'synced', "syncFailed" = false, "errorMessage" = NULL WHERE id = $1"#)
        .bind(id)
        .execute(&st.db)
        .await?;
    crate::notifications::dispatch(
        &st.db,
        "subtitle.synced",
        crate::notifications::payload!({"language": row.language, "subtitleId": id}),
    );
    events::emit(
        st,
        media.id,
        SseEvent::SubtitleSynced {
            subtitle_id: id.into(),
            language: row.language.clone(),
            media_id: Some(media.id.into()),
            automatic: o.automatic.then_some(true),
        },
    )
    .await;
    crate::media_servers::dispatch_detached(st, "subtitle.synced");
    Ok(())
}
