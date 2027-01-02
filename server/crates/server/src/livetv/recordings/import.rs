//! A finished recording's parts become library files (`livetv-recordings.md`, rules D13 to D16).
//! Every step is safe to repeat.
use super::{
    Recording, changed, is_restricted, library_for, no_library_reason, notify, owner,
    restricted_groups, retention,
};
use crate::{
    atomic_file::write_atomic,
    engine::EngineError,
    ingest::disk::recorded::{self, Episode},
    state::AppState,
    tasks::{self, Ended, NewTask, TaskCtx, TaskError, TaskState},
};
use chrono::{Local, NaiveDate};
use fliks_domain::media::kind::MediaKind;
use fliks_engine_core::api::{
    JobKind, JobPriority, JobRequest, MediaInfo, MediaRef, RecordingSnapshot, RecordingState,
    RemuxPart,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The parts grouped by matching streams, written once so a retry names the same outputs.
const GROUPS: &str = "groups.json";
/// The task's `retry_delays`: the attempt after the last of them gives up.
pub const RETRIES: &[u64] = &[60, 300, 3600, 21_600, 86_400];

#[derive(Default, Serialize, Deserialize)]
struct Groups {
    groups: Vec<Vec<Part>>,
    /// Parts probed to hold neither picture nor sound.
    empty: Vec<String>,
    /// A part was left out for good: the row ends in error and keeps it.
    #[serde(skip)]
    unread: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Part {
    name: String,
    seconds: f64,
}

/// A file to link, and what goes once it is.
struct Ready {
    path: PathBuf,
    seconds: f64,
    then_remove: Vec<PathBuf>,
}

/// A row turns `importing` before the engine has closed its last part.
fn writing(listed: &[RecordingSnapshot], id: i32) -> bool {
    let id = id.to_string();
    listed
        .iter()
        .any(|r| r.recording_id == id && r.state != RecordingState::Ended)
}

/// One task for each row waiting to be imported; an active one is left as it is.
pub(super) async fn queue(st: &AppState, listed: &[RecordingSnapshot]) -> sqlx::Result<()> {
    let waiting: Vec<i32> = sqlx::query_scalar(
        "SELECT id FROM livetv_recordings WHERE state = 'importing' ORDER BY id",
    )
    .fetch_all(&st.db)
    .await?;
    for id in waiting.into_iter().filter(|id| !writing(listed, *id)) {
        let task = NewTask::new("LiveTvRecordingImport").payload(json!({"recordingId": id}));
        if let Err(e) = tasks::enqueue(st, task).await {
            tracing::warn!("recording #{id} not queued for import: {e}");
        }
    }
    Ok(())
}

/// Retries spent: the row fails and keeps its files.
pub async fn ended(st: &AppState, ended: Ended) {
    let id = ended.row.payload["recordingId"]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok());
    if let Some(id) = id.filter(|_| ended.state == TaskState::Failed)
        && let Err(e) = fail(st, id, None).await
    {
        tracing::warn!("recording #{id} not marked failed: {e}");
    }
}

async fn fail(st: &AppState, id: i32, reason: Option<&str>) -> sqlx::Result<()> {
    let done = sqlx::query(
        r#"UPDATE livetv_recordings SET state = 'failed', reason = COALESCE($2, reason)
           WHERE id = $1 AND state = 'importing'"#,
    )
    .bind(id)
    .bind(reason)
    .execute(&st.db)
    .await?;
    if done.rows_affected() > 0 {
        changed(st);
        notify(st, id, false).await?;
    }
    Ok(())
}

pub async fn run(ctx: &TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = ctx.int("recordingId")?;
    let last = usize::try_from(ctx.row.attempt).is_ok_and(|n| n >= RETRIES.len());
    let linked = import_row(&ctx.st, id, last).await?;
    Ok(Some(json!({"linked": linked})))
}

/// The files linked; none when the row waits for nothing or has just failed.
pub(super) async fn import_row(st: &AppState, id: i32, last: bool) -> Result<usize, TaskError> {
    let Some(row) = super::find(&st.db, id)
        .await?
        .filter(|r| r.state == "importing")
    else {
        return Ok(0);
    };
    let listed = st.engine.list_live_recordings().await;
    if writing(&listed.map_err(|e| TaskError::Failed(e.to_string()))?, id) {
        return Ok(0);
    }
    let dir = row.staging_dir.clone().map(PathBuf::from);
    let found = match &dir {
        Some(d) => groups(st, d, last).await?,
        None => Groups::default(),
    };
    let Some(dir) = dir.filter(|_| !found.groups.is_empty() || found.unread) else {
        fail(st, id, Some("no_signal")).await?;
        return Ok(0);
    };
    let Some((library, restricted)) = target(st, &row).await? else {
        return Ok(0);
    };
    let mut ready = vec![];
    for (n, group) in found.groups.iter().enumerate() {
        ready.extend(publish(st, &dir, n, group, last).await?);
    }
    // The longest file first: it is the one the row names.
    ready.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    let linked = ready.len();
    for file in ready {
        // Trying again changes nothing until the title has a folder: fail now, parts kept.
        if !link(st, id, &dir, library, restricted, &file.path, last).await? {
            fail(st, id, Some("no_folder")).await?;
            return Ok(0);
        }
        for gone in file.then_remove {
            remove_if_there(&gone).await?;
        }
    }
    // The directory goes with `done`: nothing unaccounted for may be in it.
    if let Some((_, name)) = part_names(&dir)
        .await?
        .into_iter()
        .find(|(_, name)| !found.empty.contains(name))
    {
        // A Retry probes what is left again; every output of the old groups is gone by now.
        remove_if_there(&dir.join(GROUPS)).await?;
        return Err(TaskError::Failed(format!("{name}: not imported")));
    }
    if linked == 0
        && super::find(&st.db, id)
            .await?
            .is_some_and(|r| r.media_file_id.is_none())
    {
        return Err(TaskError::Failed("no file to import".into()));
    }
    let done = sqlx::query(
        "UPDATE livetv_recordings SET state = 'done' WHERE id = $1 AND state = 'importing'",
    )
    .bind(id)
    .execute(&st.db)
    .await?;
    if done.rows_affected() > 0 {
        // From here `left` means a cleared line, which retention still counts.
        sqlx::query(
            r#"DELETE FROM livetv_recording_requests WHERE "recordingId" = $1 AND "left" AND kind <> 'keep'"#,
        )
        .bind(id)
        .execute(&st.db)
        .await?;
        changed(st);
        notify(st, id, true).await?;
        retention::run(st).await;
    }
    Ok(linked)
}

/// The library the row lands in now, and whether its channel is restricted; `None` once failed.
async fn target(st: &AppState, row: &Recording) -> Result<Option<(i32, bool)>, TaskError> {
    let group: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "groupName" FROM livetv_channels WHERE id = $1"#)
            .bind(row.channel_id)
            .fetch_optional(&st.db)
            .await?;
    let group = group.unwrap_or_else(|| row.group_name.clone());
    let restricted =
        row.restricted || is_restricted(&restricted_groups(&st.db).await?, group.as_deref());
    // The one stored when it was asked, unless the channel turned restricted since.
    let library = match row.library_id.filter(|_| restricted == row.restricted) {
        Some(l) => Some(l),
        None => library_for(&st.db, restricted, &row.media_type).await?,
    };
    if restricted && !row.restricted {
        sqlx::query(
            r#"UPDATE livetv_recordings SET restricted = true, "libraryId" = $2 WHERE id = $1"#,
        )
        .bind(row.id)
        .bind(library)
        .execute(&st.db)
        .await?;
    }
    if library.is_none() {
        fail(st, row.id, Some(no_library_reason(restricted))).await?;
    }
    Ok(library.map(|l| (l, restricted)))
}

fn io(path: &Path, e: std::io::Error) -> TaskError {
    TaskError::Failed(format!("{}: {e}", path.display()))
}

/// `false` only when the file is missing: an unreadable one is tried again.
fn there(path: &Path) -> Result<bool, TaskError> {
    path.try_exists().map_err(|e| io(path, e))
}

async fn remove_if_there(path: &Path) -> Result<(), TaskError> {
    match tokio::fs::remove_file(path).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(path, e)),
        _ => Ok(()),
    }
}

/// The parts on disk, in order.
async fn part_names(dir: &Path) -> Result<Vec<(u32, String)>, TaskError> {
    let mut names = vec![];
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(names),
        Err(e) => return Err(io(dir, e)),
    };
    while let Some(entry) = entries.next_entry().await.map_err(|e| io(dir, e))? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let number = name
            .strip_prefix("part-")
            .and_then(|n| n.strip_suffix(".ts"))
            .and_then(|n| n.parse::<u32>().ok());
        if let Some(n) = number {
            names.push((n, name));
        }
    }
    names.sort();
    Ok(names)
}

/// The groups still to import, from `groups.json` or from a probe of every part.
async fn groups(st: &AppState, dir: &Path, give_up: bool) -> Result<Groups, TaskError> {
    let file = dir.join(GROUPS);
    match tokio::fs::read(&file).await {
        Ok(text) => {
            return serde_json::from_slice(&text)
                .map_err(|e| TaskError::Failed(format!("{}: {e}", file.display())));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(&file, e)),
    }
    let mut out = Groups::default();
    let mut last = None;
    for (_, name) in part_names(dir).await? {
        let path = dir.join(&name);
        if tokio::fs::metadata(&path)
            .await
            .map_err(|e| io(&path, e))?
            .len()
            == 0
        {
            out.empty.push(name);
            continue;
        }
        let path = path.to_string_lossy().into_owned();
        let probe = match st.engine.probe(&path, false, false, false).await {
            Ok(p) => Some(p).filter(|p| p.ok),
            Err(EngineError::Unread(_)) => None,
            Err(e) => return Err(TaskError::Failed(e.to_string())),
        };
        // The probe could not tell: the part is kept for another try.
        let Some(probe) = probe else {
            if !give_up {
                return Err(TaskError::Failed(format!("{name}: not probed")));
            }
            out.unread = true;
            continue;
        };
        // A stub cut short by a restart names a picture without a size, which no mkv takes.
        let Some(info) = probe.info.filter(|i| {
            let sized = |n: Option<u32>| n.is_some_and(|n| n > 0);
            match i.video.is_empty() {
                true => !i.audio.is_empty(),
                false => i.video.iter().any(|v| sized(v.width) && sized(v.height)),
            }
        }) else {
            out.empty.push(name);
            continue;
        };
        let streams = signature(&info);
        let part = Part {
            name,
            seconds: info.duration_seconds.filter(|d| *d > 0.0).unwrap_or(1.0),
        };
        match out
            .groups
            .last_mut()
            .filter(|_| last.as_ref() == Some(&streams))
        {
            Some(g) => g.push(part),
            None => out.groups.push(vec![part]),
        }
        last = Some(streams);
    }
    if !out.groups.is_empty() {
        let text = serde_json::to_vec(&out).map_err(|e| TaskError::Failed(e.to_string()))?;
        write_atomic(&file, &text).await.map_err(|e| io(&file, e))?;
    }
    Ok(out)
}

/// What one stream copy can join: the same streams in the same order, as the engine requires.
fn signature(info: &MediaInfo) -> String {
    let video: Vec<_> = info
        .video
        .iter()
        .map(|v| (v.stream_index, &v.codec, v.width, v.height, &v.pixel_format))
        .collect();
    let audio: Vec<_> = info
        .audio
        .iter()
        .map(|a| {
            (
                a.stream_index,
                &a.codec,
                a.channels,
                a.sample_rate,
                &a.language,
            )
        })
        .collect();
    let subtitles: Vec<_> = info
        .subtitles
        .iter()
        .map(|s| (s.stream_index, &s.codec, &s.language))
        .collect();
    format!("{video:?}{audio:?}{subtitles:?}")
}

/// The group's `.mkv`, or its parts as they are when there is no room for one or the last try is refused.
async fn publish(
    st: &AppState,
    dir: &Path,
    number: usize,
    group: &[Part],
    last: bool,
) -> Result<Vec<Ready>, TaskError> {
    let mut left = vec![];
    for p in group {
        let path = dir.join(&p.name);
        if there(&path)? {
            left.push((p, path));
        }
    }
    let output = dir.join(format!("group-{number}.mkv"));
    if left.is_empty() {
        // Already linked: a regrouped Retry would take a leftover for a later part's output.
        remove_if_there(&output).await?;
        return Ok(vec![]);
    }
    let seconds = group.iter().map(|p| p.seconds).sum();
    let mut then_remove: Vec<PathBuf> = left.iter().map(|(_, path)| path.clone()).collect();
    then_remove.push(output.clone());
    let whole = Ready {
        path: output.clone(),
        seconds,
        then_remove,
    };
    if there(&output)? {
        return Ok(vec![whole]);
    }
    let parts: Vec<RemuxPart> = left
        .iter()
        .map(|(p, path)| RemuxPart {
            path: path.to_string_lossy().into_owned(),
            duration_seconds: p.seconds,
        })
        .collect();
    let job = JobRequest {
        media: MediaRef {
            media_file_id: 0,
            path: parts[0].path.clone(),
        },
        kind: JobKind::RecordingRemux {
            parts,
            output: output.to_string_lossy().into_owned(),
        },
        priority: Some(JobPriority::Low),
        force: false,
    };
    match st.engine.run_job(&job, None).await {
        Ok(_) => Ok(vec![whole]),
        // No room for a second copy, and the parts need none. Another refusal is tried again first.
        Err(EngineError::Job { state, what })
            if state == "failed" && (last || what.contains("nospace")) =>
        {
            tracing::warn!(
                "{} not written, its parts are imported: {what}",
                output.display()
            );
            Ok(left
                .into_iter()
                .map(|(p, path)| Ready {
                    then_remove: vec![path.clone()],
                    seconds: p.seconds,
                    path,
                })
                .collect())
        }
        Err(e) => Err(TaskError::Failed(e.to_string())),
    }
}

/// Who asked: the first one, and every library any of them reads.
async fn requesters(st: &AppState, id: i32) -> sqlx::Result<(i32, Vec<i32>)> {
    let users: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "userId" FROM livetv_recording_requests
           WHERE "recordingId" = $1 AND "userId" IS NOT NULL AND NOT "left"
           ORDER BY "createdAt", "userId""#,
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let mut visible = vec![];
    for user in &users {
        visible.extend(
            owner(&st.db, *user)
                .await?
                .into_iter()
                .flat_map(|o| o.libraries),
        );
    }
    let first = match users.first() {
        Some(u) => *u,
        // Nobody asks for it any more: the title is still added by someone.
        None => {
            sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
                .fetch_one(&st.db)
                .await?
        }
    };
    Ok((first, visible))
}

/// Links one file and names it on the row.
async fn link(
    st: &AppState,
    id: i32,
    dir: &Path,
    library: i32,
    restricted: bool,
    path: &Path,
    last: bool,
) -> Result<bool, TaskError> {
    let Some(row) = super::find(&st.db, id).await? else {
        return Err(TaskError::Cancelled);
    };
    // A later file of the same recording joins the title, and the episode, of the first.
    let joined: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(row.media_id)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    let joined = joined.filter(|l| *l == library || !restricted);
    let aired: NaiveDate = row.starts_at.with_timezone(&Local).date_naive();
    let media_type = if row.media_type == "movie" {
        MediaKind::Movie
    } else {
        MediaKind::Series
    };
    let mut numbers = row.season_number.zip(row.episode_number);
    if joined.is_some() {
        numbers = sqlx::query_as(
            r#"SELECT g."number", i."number" FROM item_parts p JOIN items i ON i.id = p."itemId"
               JOIN item_groups g ON g.id = i."groupId" WHERE p."mediaFileId" = $1 LIMIT 1"#,
        )
        .bind(row.media_file_id)
        .fetch_optional(&st.db)
        .await?
        .or(numbers);
    }
    let episode = (media_type == MediaKind::Series).then(|| Episode {
        season: numbers.map(|n| n.0),
        number: numbers.map(|n| n.1),
        subtitle: row.subtitle.clone(),
        aired,
    });
    let (user, visible) = requesters(st, id).await?;
    let linked = recorded::import(
        st,
        recorded::Import {
            path: &path.to_string_lossy(),
            library_id: joined.unwrap_or(library),
            media_id: row.media_id.filter(|_| joined.is_some()),
            media_type,
            title: &row.title,
            year: row.year,
            user,
            scan_root: &dir.to_string_lossy(),
            restricted,
            visible: &visible,
            episode,
            last,
        },
    )
    .await
    .map_err(|e| TaskError::Failed(e.text().to_string()))?;
    let Some((media, file)) = linked else {
        return Ok(false);
    };
    sqlx::query(
        r#"UPDATE livetv_recordings SET
             "mediaFileId" = CASE WHEN "mediaId" IS DISTINCT FROM $2 THEN $3 ELSE COALESCE("mediaFileId", $3) END,
             "mediaFileIds" = array_remove("mediaFileIds", $3) || $3,
             "mediaId" = $2
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(media)
    .bind(file)
    .execute(&st.db)
    .await?;
    Ok(true)
}
