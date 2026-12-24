//! Makes the engine's recordings match the active rows (`livetv-recordings.md`, rule D5). One pass at a
//! time; a `poke` during a pass runs another.
use super::{Recording, changed, import, library_for, notify};
use crate::{
    engine::EngineError,
    events::SseEvent,
    livetv::session::{self, HStream},
    settings,
    state::AppState,
    sync::MutexExt,
};
use chrono::{DateTime, Utc};
use fliks_domain::livetv::recording_plan::{Airing, Slot, Status, plan};
use fliks_engine_core::api::{
    RecordingSnapshot, RecordingState, StartRecordingRequest, UpdateRecordingRequest,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// The longest sleep between passes, so a wall clock change is noticed.
const MAX_WAIT: Duration = Duration::from_secs(60);
const DIR: &str = ".fliks-recordings";

#[derive(Default)]
pub struct State {
    pass: tokio::sync::Mutex<()>,
    poke: tokio::sync::Notify,
    /// The end each running recording was last told.
    ends: Mutex<HashMap<i32, DateTime<Utc>>>,
    /// Recordings the engine left without a connection, beside a feed they could have joined.
    shut: Mutex<HashSet<i32>>,
    /// Recordings taking a connection from viewers right now.
    taking: Mutex<HashSet<i32>>,
    /// How many takes ended: a listing made before one of them is out of date.
    takes: AtomicU64,
    /// Set once the holds follow the engine: before, a free tuner cannot be told from a taken one.
    synced: AtomicBool,
}

pub fn synced(st: &AppState) {
    st.livetv
        .recordings
        .drive
        .synced
        .store(true, Ordering::Release);
    poke(st);
}

pub fn poke(st: &AppState) {
    st.livetv.recordings.drive.poke.notify_one();
}

pub fn spawn(st: &AppState) {
    let st = st.clone();
    tokio::spawn(async move {
        loop {
            let wait = pass(&st).await.unwrap_or(MAX_WAIT).min(MAX_WAIT);
            tokio::select! {
                _ = st.livetv.recordings.drive.poke.notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
        }
    });
}

async fn grace(st: &AppState) -> sqlx::Result<f64> {
    Ok(session::grace_of(
        settings::text(&st.db, "livetv_slot_release_seconds").await?,
    ))
}

/// The planner's answer for the active `rows`.
pub async fn planned(st: &AppState, rows: &[Recording]) -> sqlx::Result<HashMap<i32, Slot>> {
    let ids: Vec<i32> = rows.iter().filter_map(|r| r.channel_id).collect();
    let found: Vec<(i32, i32)> = sqlx::query_as(
        r#"SELECT s."channelId", s."sourceId" FROM livetv_channel_streams s
           JOIN livetv_sources src ON src.id = s."sourceId" JOIN livetv_channels c ON c.id = s."channelId"
           WHERE s."channelId" = ANY($1) AND src.enabled AND c.enabled
           GROUP BY s."channelId", s."sourceId" ORDER BY s."channelId", min(s.priority), s."sourceId""#,
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let mut sources: HashMap<i32, Vec<i32>> = HashMap::new();
    for (channel, source) in found {
        sources.entry(channel).or_default().push(source);
    }
    let limits: Vec<(i32, i32)> = sqlx::query_as(r#"SELECT id, "maxStreams" FROM livetv_sources"#)
        .fetch_all(&st.db)
        .await?;
    let airings: Vec<Airing> = rows
        .iter()
        .map(|r| {
            let channel = r.channel_id.unwrap_or_default();
            let running = r.state == "recording";
            let mut on = sources.get(&channel).cloned().unwrap_or_default();
            // A running one stays on the source it reads.
            if let Some(held) = running
                .then(|| st.livetv.live.source_of(r.id))
                .flatten()
                .filter(|h| on.contains(h))
            {
                on = vec![held];
            }
            let minutes = |m: i32| chrono::Duration::minutes(i64::from(m));
            Airing {
                id: r.id,
                channel,
                sources: on,
                starts: r.starts_at,
                ends: r.ends_at,
                pad_before: minutes(r.pad_before),
                pad_after: minutes(r.pad_after),
                running,
                created: r.created_at,
            }
        })
        .collect();
    let grace = chrono::Duration::milliseconds((grace(st).await?.max(0.0) * 1000.0) as i64);
    Ok(plan(
        &airings,
        &limits.into_iter().collect(),
        grace,
        Utc::now(),
    ))
}

/// The time until the next start or end; `None` when nothing could be done.
pub async fn pass(st: &AppState) -> Option<Duration> {
    let _one = st.livetv.recordings.drive.pass.lock().await;
    if crate::jobs::cron_disabled() {
        return None;
    }
    // The engine first, the rows after: no answer, no action.
    let takes = st.livetv.recordings.drive.takes.load(Ordering::Acquire);
    let listed = match st.engine.list_live_recordings().await {
        Ok(l) => l,
        Err(e) => {
            tracing::debug!("recordings not listed: {e}");
            return None;
        }
    };
    match run(st, &listed, takes).await {
        Ok(wait) => wait,
        Err(e) => {
            tracing::warn!("recordings pass failed: {e}");
            None
        }
    }
}

/// Makes the recordings' holds those the engine listed: an answer or an event may have been lost.
async fn align(st: &AppState, rows: &[Recording], listed: &[RecordingSnapshot], takes: u64) {
    let drive = &st.livetv.recordings.drive;
    let mut alive: HashSet<i32> = listed
        .iter()
        .filter(|s| s.state != RecordingState::Ended)
        .filter_map(|s| s.recording_id.parse().ok())
        .collect();
    // A take opens beside the pass: the set first, then the counter, so none slips between them.
    alive.extend(drive.taking.lock_clean().iter().copied());
    if drive.takes.load(Ordering::Acquire) == takes {
        st.livetv.live.keep_recordings(&alive);
    }
    let running: Vec<RecordingSnapshot> = listed
        .iter()
        .filter(|s| {
            s.state != RecordingState::Ended
                && rows.iter().any(|r| r.id.to_string() == s.recording_id)
        })
        .cloned()
        .collect();
    for s in &running {
        if let Ok(id) = s.recording_id.parse() {
            st.livetv.live.settle(id, &s.capacity_token);
        }
    }
    session::events::restore_recordings(st, &running).await;
}

async fn run(
    st: &AppState,
    listed: &[RecordingSnapshot],
    takes: u64,
) -> sqlx::Result<Option<Duration>> {
    let rows = super::active(&st.db).await?;
    if st.livetv.recordings.drive.synced.load(Ordering::Acquire) {
        align(st, &rows, listed, takes).await;
    }
    let slots = planned(st, &rows).await?;
    let engine: HashMap<i32, &RecordingSnapshot> = listed
        .iter()
        .filter_map(|s| Some((s.recording_id.parse().ok()?, s)))
        .collect();
    for row in &rows {
        let Some(slot) = slots.get(&row.id) else {
            continue;
        };
        if let Err(e) = act(st, row, slot, engine.get(&row.id).copied(), takes).await {
            tracing::warn!("recording #{}: {e}", row.id);
        }
    }
    import::queue(st, listed).await?;
    let kept = stop_unwanted(st, listed).await?;
    remove_dirs(st, &kept).await?;
    let now = Utc::now();
    Ok(slots
        .values()
        .flat_map(|s| [s.starts, s.ends])
        .filter(|t| *t > now)
        .min()
        .and_then(|t| (t - now).to_std().ok()))
}

/// Stops what the engine records for no active row; the ids it could not stop.
async fn stop_unwanted(st: &AppState, listed: &[RecordingSnapshot]) -> sqlx::Result<Vec<i32>> {
    let ids: Vec<i32> = listed
        .iter()
        .filter_map(|s| s.recording_id.parse().ok())
        .collect();
    let states: HashMap<i32, String> =
        sqlx::query_as("SELECT id, state FROM livetv_recordings WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .collect();
    let mut kept = vec![];
    for s in listed {
        let id: Option<i32> = s.recording_id.parse().ok();
        match id.and_then(|i| states.get(&i)).map(String::as_str) {
            Some("scheduled" | "recording") => continue,
            Some(_) => {}
            None => tracing::warn!(
                "stopping recording {} that no row knows; its files are kept",
                s.recording_id
            ),
        }
        if let Err(e) = st.engine.delete_live_recording(&s.recording_id).await {
            tracing::warn!("recording {} not stopped: {e}", s.recording_id);
            kept.extend(id);
        }
    }
    Ok(kept)
}

/// The parts of a cancelled or imported recording, once nothing writes them.
async fn remove_dirs(st: &AppState, writing: &[i32]) -> sqlx::Result<()> {
    let gone: Vec<(i32, String)> = sqlx::query_as(
        r#"SELECT id, "stagingDir" FROM livetv_recordings
           WHERE state IN ('cancelled', 'done') AND "stagingDir" IS NOT NULL AND id <> ALL($1)"#,
    )
    .bind(writing)
    .fetch_all(&st.db)
    .await?;
    for (id, dir) in gone {
        if remove_dir(&dir).await {
            sqlx::query(
                r#"UPDATE livetv_recordings SET "stagingDir" = NULL, bytes = 0 WHERE id = $1"#,
            )
            .bind(id)
            .execute(&st.db)
            .await?;
        }
    }
    Ok(())
}

/// Removes a recording's directory; `false` when it is still there.
pub async fn remove_dir(dir: &str) -> bool {
    // Never anything but a directory this module made.
    if Path::new(dir).parent().and_then(Path::file_name) != Some(DIR.as_ref()) {
        tracing::warn!("not a recording directory, left alone: {dir}");
        return false;
    }
    match tokio::fs::remove_dir_all(dir).await {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            tracing::warn!("{dir} not removed: {e}");
            false
        }
    }
}

pub fn has_parts(dir: Option<&str>) -> bool {
    let Some(Ok(entries)) = dir.map(std::fs::read_dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let name = e.file_name();
        let name = name.to_string_lossy();
        name.starts_with("part-")
            && name.ends_with(".ts")
            && e.metadata().is_ok_and(|m| m.len() > 0)
    })
}

/// An active row is over: to the import when it has parts, else failed.
pub async fn finish(st: &AppState, row: &Recording, reason: Option<&str>) -> sqlx::Result<bool> {
    let (state, reason) = if has_parts(row.staging_dir.as_deref()) {
        ("importing", reason)
    } else {
        ("failed", reason.or(Some("no_signal")))
    };
    let done = sqlx::query(
        r#"UPDATE livetv_recordings SET state = $2, reason = $3
           WHERE id = $1 AND state IN ('scheduled', 'recording')"#,
    )
    .bind(row.id)
    .bind(state)
    .bind(reason)
    .execute(&st.db)
    .await?;
    st.livetv.recordings.drive.ends.lock_clean().remove(&row.id);
    if done.rows_affected() > 0 {
        changed(st);
        if state == "failed" {
            notify(st, row.id, false).await?;
        }
    }
    Ok(done.rows_affected() > 0)
}

async fn act(
    st: &AppState,
    row: &Recording,
    slot: &Slot,
    engine: Option<&RecordingSnapshot>,
    takes: u64,
) -> sqlx::Result<()> {
    let now = Utc::now();
    let drive = &st.livetv.recordings.drive;
    let taking = drive.taking.lock_clean().contains(&row.id);
    let synced = drive.synced.load(Ordering::Acquire);
    let Some(channel) = row.channel_id else {
        return Ok(());
    };
    let enabled: bool = sqlx::query_scalar("SELECT enabled FROM livetv_channels WHERE id = $1")
        .bind(channel)
        .fetch_one(&st.db)
        .await?;
    let streams = session::load_streams(&st.db, channel, true).await?;
    let playable = enabled && !streams.is_empty();
    let due = slot.status != Status::Conflict && slot.starts <= now && now < slot.ends;
    if row.state == "scheduled" {
        match engine {
            // The engine took it and the row was not written yet.
            Some(_) => mark_recording(st, row.id).await.map(drop)?,
            None if row.ends_at <= now => {
                finish(st, row, Some("missed")).await?;
            }
            None if due && playable && !taking => {
                open(st, row, streams, slot, takes, false).await?
            }
            None => {}
        }
        return Ok(());
    }
    // A source switched off under a running one ends it like a disabled channel.
    let fed_off = st
        .livetv
        .live
        .source_of(row.id)
        .is_some_and(|h| !streams.iter().any(|s| s.source.id == h));
    if !playable || fed_off {
        finish(st, row, Some("channel_unavailable")).await?;
        return Ok(());
    }
    let Some(snap) = engine else {
        if now >= slot.ends {
            finish(st, row, None).await?;
        } else if !taking {
            open(st, row, streams, slot, takes, false).await?;
        }
        return Ok(());
    };
    if snap.state == RecordingState::Ended {
        match snap.reason.as_deref() {
            Some("disk_full") => {
                finish(st, row, Some("disk_full")).await?;
            }
            // Over before its time: the engine restarted, or an extension reached it too late.
            Some("shutdown" | "completed") if now < slot.ends => reopen(st, row, snap).await,
            _ => {
                finish(st, row, None).await?;
            }
        }
        return Ok(());
    }
    sqlx::query("UPDATE livetv_recordings SET bytes = $2 WHERE id = $1 AND bytes <> $2")
        .bind(row.id)
        .bind(snap.bytes as i64)
        .execute(&st.db)
        .await?;
    let told = drive.ends.lock_clean().get(&row.id).copied();
    let mut update = UpdateRecordingRequest::default();
    if told != Some(slot.ends) {
        update.ends_at_ms = Some(slot.ends.timestamp_millis() as f64);
    }
    let mut sent = None;
    if snap.state != RecordingState::Retrying || snap.connection.is_some() {
        drive.shut.lock_clean().remove(&row.id);
    }
    if snap.state == RecordingState::Retrying && synced {
        let mut streams = streams;
        session::in_order(&mut streams);
        let live = &st.livetv.live;
        let vetoes = live.verdicts(row.id, &streams, grace(st).await?);
        // The engine found no free connection: stop it there and open again, taking one from viewers.
        // A shared feed may only hiccup: two passes in a row before its viewer is cut.
        let shut_out = snap.connection.is_none()
            && live.held_full(row.id, &streams)
            && (!live.joinable(&streams) || !drive.shut.lock_clean().insert(row.id));
        if shut_out && !taking && live.has_victim(row.id, &streams) {
            drive.shut.lock_clean().remove(&row.id);
            match st.engine.delete_live_recording(&snap.recording_id).await {
                Ok(()) => return open(st, row, streams, slot, takes, true).await,
                Err(e) => tracing::warn!("recording #{} not stopped: {e}", row.id),
            }
        }
        update.upstreams = Some(upstreams(&streams, &vetoes));
        sent = Some(streams);
    }
    if update != UpdateRecordingRequest::default() {
        match st
            .engine
            .update_live_recording(&snap.recording_id, &update)
            .await
        {
            Ok(()) => {
                drive.ends.lock_clean().insert(row.id, slot.ends);
                if let Some(streams) = &sent {
                    st.livetv.live.restream(row.id, streams);
                }
            }
            Err(EngineError::Http { code, .. })
                if code.as_deref() == Some("recording_ended") && now < slot.ends =>
            {
                reopen(st, row, snap).await;
            }
            Err(e) => tracing::warn!("recording #{} not updated: {e}", row.id),
        }
    }
    Ok(())
}

fn upstreams(streams: &[HStream], vetoes: &[bool]) -> Vec<fliks_engine_core::api::LiveUpstream> {
    streams
        .iter()
        .zip(vetoes)
        .map(|(s, v)| session::upstream(s, *v))
        .collect()
}

async fn mark_recording(st: &AppState, id: i32) -> sqlx::Result<bool> {
    let done = sqlx::query(
        r#"UPDATE livetv_recordings SET state = 'recording', reason = NULL
           WHERE id = $1 AND state IN ('scheduled', 'recording')"#,
    )
    .bind(id)
    .execute(&st.db)
    .await?;
    changed(st);
    Ok(done.rows_affected() > 0)
}

/// The directory of the parts, in the library folder the title lands in.
async fn staging(st: &AppState, row: &Recording) -> sqlx::Result<Option<String>> {
    if let Some(dir) = &row.staging_dir {
        return Ok(Some(dir.clone()));
    }
    // A sweep that restricted the row may have found no restricted library set yet.
    let mut library = row.library_id;
    if library.is_none() {
        library = library_for(&st.db, row.restricted, &row.media_type).await?;
        sqlx::query(r#"UPDATE livetv_recordings SET "libraryId" = $2 WHERE id = $1"#)
            .bind(row.id)
            .bind(library)
            .execute(&st.db)
            .await?;
    }
    let folder: Option<String> =
        sqlx::query_scalar(r#"SELECT path FROM library_default_folders WHERE "libraryId" = $1"#)
            .bind(library)
            .fetch_optional(&st.db)
            .await?;
    Ok(folder.map(|f| format!("{}/{DIR}/{}", f.trim_end_matches('/'), row.id)))
}

/// Forgets an ended run on the engine, so the next pass opens the next part.
async fn reopen(st: &AppState, row: &Recording, snap: &RecordingSnapshot) {
    if let Err(e) = st.engine.delete_live_recording(&snap.recording_id).await {
        tracing::warn!("recording #{} not forgotten: {e}", row.id);
    }
    poke(st);
}

/// One open of a recording on the engine.
struct Open {
    row: Recording,
    streams: Vec<HStream>,
    dir: String,
    token: String,
}

async fn open(
    st: &AppState,
    seen: &Recording,
    mut streams: Vec<HStream>,
    slot: &Slot,
    takes: u64,
    // The engine already failed to get a connection, whatever feed it might have joined.
    shut_out: bool,
) -> sqlx::Result<()> {
    let drive = &st.livetv.recordings.drive;
    if !drive.synced.load(Ordering::Acquire) {
        return Ok(());
    }
    // The row and the takes again: both may have moved since the engine was listed.
    let row = super::find(&st.db, seen.id)
        .await?
        .filter(|r| r.active() && r.starts_at == seen.starts_at && r.ends_at == seen.ends_at);
    let Some(row) = row.filter(|r| {
        !drive.taking.lock_clean().contains(&r.id) && drive.takes.load(Ordering::Acquire) == takes
    }) else {
        poke(st);
        return Ok(());
    };
    let Some(dir) = staging(st, &row).await? else {
        let reason = if row.restricted {
            "restricted"
        } else {
            "no_library"
        };
        finish(st, &row, Some(reason)).await?;
        return Ok(());
    };
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        tracing::warn!("recording #{}: {dir} not created: {e}", row.id);
        return Ok(());
    }
    // Stored before the engine writes, so a cancel finds it.
    let kept = sqlx::query(
        r#"UPDATE livetv_recordings SET "stagingDir" = $2 WHERE id = $1 AND state IN ('scheduled', 'recording')"#,
    )
    .bind(row.id)
    .bind(&dir)
    .execute(&st.db)
    .await?;
    if kept.rows_affected() == 0 {
        return Ok(());
    }
    session::in_order(&mut streams);
    // The planned source first, so the recording sits where the planner counted it.
    streams.sort_by_key(|s| Some(s.source.id) != slot.source);
    let token = crate::events::uuid_v4();
    let grace = grace(st).await?;
    let channel = row.channel_id.unwrap_or_default();
    let live = &st.livetv.live;
    let vetoes = live.reserve(&token, row.id, channel, &streams, grace);
    let full = vetoes.iter().all(|v| *v) && (shut_out || !live.joinable(&streams));
    let open = Open {
        row,
        streams,
        dir,
        token,
    };
    if full && let Some(pipes) = live.take_victim(open.row.id, &open.streams) {
        spawn_take(st, open, pipes, grace);
        return Ok(());
    }
    start(st, &open, vetoes).await
}

fn spawn_take(st: &AppState, open: Open, pipes: Vec<String>, grace: f64) {
    st.livetv
        .recordings
        .drive
        .taking
        .lock_clean()
        .insert(open.row.id);
    let st = st.clone();
    tokio::spawn(async move { take(st, open, pipes, grace).await });
}

/// Ends the viewers of one connection and opens once the provider released it (rule D11).
async fn take(st: AppState, mut open: Open, pipes: Vec<String>, grace: f64) {
    let id = open.row.id;
    let mut reading = false;
    for pipe in &pipes {
        // Read first: the engine ends the sessions while it answers.
        let watching = st.livetv.live.watching(pipe);
        match st.engine.delete_live_pipe(pipe, "recording").await {
            Ok(()) => {
                for (session_id, user) in watching {
                    let reason = "recording".to_owned();
                    st.hub
                        .emit_to_user(user, SseEvent::LivetvSessionEnded { session_id, reason });
                }
                session::events::release(&st, pipe, "recording").await;
            }
            Err(e) => {
                tracing::warn!("recording #{id}: viewers not ended: {e}");
                reading = true;
            }
        }
    }
    let done = if reading {
        // Their connection is still read: the next pass tries again.
        st.livetv.live.forget(&open.token);
        Ok(())
    } else {
        tokio::time::sleep(Duration::from_secs_f64(grace.max(0.0))).await;
        match super::find(&st.db, id).await {
            Ok(Some(row)) if row.active() => {
                open.row = row;
                let vetoes = st.livetv.live.verdicts(id, &open.streams, grace);
                start(&st, &open, vetoes).await
            }
            other => {
                st.livetv.live.forget(&open.token);
                other.map(drop)
            }
        }
    };
    if let Err(e) = done {
        tracing::warn!("recording #{id}: {e}");
    }
    st.livetv.live.took(&pipes);
    let drive = &st.livetv.recordings.drive;
    drive.takes.fetch_add(1, Ordering::AcqRel);
    drive.taking.lock_clean().remove(&id);
    poke(&st);
    // A take ending beside this one may still be in its grace: look again once it is over.
    tokio::time::sleep(Duration::from_secs_f64(grace.max(0.0))).await;
    poke(&st);
}

async fn start(st: &AppState, open: &Open, vetoes: Vec<bool>) -> sqlx::Result<()> {
    let Open {
        row,
        streams,
        dir,
        token,
    } = open;
    let slot_end = planned(st, &super::active(&st.db).await?)
        .await?
        .get(&row.id)
        .map_or_else(|| row.padded_end(), |s| s.ends);
    let feeding = st.livetv.live.picked(streams, &vetoes);
    let request = StartRecordingRequest {
        recording_id: row.id.to_string(),
        channel_id: row.channel_id.unwrap_or_default().to_string(),
        upstreams: upstreams(streams, &vetoes),
        capacity_token: token.clone(),
        output_dir: dir.clone(),
        ends_at_ms: slot_end.timestamp_millis() as f64,
        tags: BTreeMap::from([
            ("channelName".to_owned(), row.channel_name.clone()),
            (
                "sourceId".to_owned(),
                feeding
                    .or_else(|| streams.first().map(|s| s.source.id))
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
            ),
        ]),
    };
    if let Err(e) = st.engine.start_live_recording(&request).await {
        tracing::warn!("recording #{} not started: {e}", row.id);
        // The engine may have taken it: the next pass then puts the hold back.
        st.livetv.live.forget(token);
        return Ok(());
    }
    st.livetv.live.commit(token);
    st.livetv
        .recordings
        .drive
        .ends
        .lock_clean()
        .insert(row.id, slot_end);
    // Cancelled while the engine was asked: the next pass stops it.
    if !mark_recording(st, row.id).await? {
        poke(st);
    }
    Ok(())
}
