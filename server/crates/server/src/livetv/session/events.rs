//! The engine side of the live sessions: events, the resync after a restart, holds and viewers.
use super::*;

pub(super) fn sync_transcodes(st: &AppState) {
    let n = Live::transcodes(&st.livetv.live.lock());
    st.qoe.set_live_transcodes(n);
}

/// The viewer as a QoE session (kind `live`, the channel as its title).
pub(super) fn qoe_ref(st: &AppState, sid: &str) -> Option<SessionRef> {
    let g = st.livetv.live.lock();
    let v = g.viewers.get(sid)?;
    Some(SessionRef {
        session_id: sid.to_owned(),
        user_id: v.user_id,
        media_file_id: None,
        media_title: Some(v.channel_name.clone()),
        started_at: v.started_at,
        last_beat: now_ms(),
        device_label: v.device.clone(),
        system_name: None,
        app_version: None,
        kind: Kind::Live,
        quality: None,
        transcode_reasons: json!([]),
        state: crate::events::event::PlayState::Playing,
        attributed_user_id: None,
    })
}

/// Drops the viewer; `settle` waits for the QoE tracker to be finalised (the leave route).
pub(super) async fn drop_viewer(st: &AppState, sid: &str, settle: bool) {
    let gone = st.livetv.live.lock().viewers.remove(sid);
    if gone.is_none() {
        return;
    }
    if settle {
        st.qoe.end_session(sid).await;
    } else {
        st.qoe.session_ended(sid);
    }
}

/// `LiveReleased` and the internal release: the hold is gone, its provider connection lingers for the grace.
pub(in crate::livetv) async fn release(st: &AppState, token: &str, reason: &str) {
    let hold = {
        let mut g = st.livetv.live.lock();
        let Some(h) = g.holds.remove(token) else {
            return;
        };
        g.closed(h.source_id, h.connection.clone(), h.recording);
        h
    };
    sync_transcodes(st);
    if reason != "failed" {
        return;
    }
    let done = sqlx::query(
        r#"UPDATE livetv_channels SET "lastErrorAt" = now(), "consecutiveFailures" = "consecutiveFailures" + 1 WHERE id = $1"#,
    )
    .bind(hold.channel_id)
    .execute(&st.db)
    .await;
    if let Err(e) = done {
        tracing::warn!(
            "Live TV channel #{} failure not counted: {e}",
            hold.channel_id
        );
    }
    tracing::warn!(
        "Live TV channel #{} ended: every stream failed",
        hold.channel_id
    );
}

/// One upstream attempt of a session: its health, its probe, and where the hold sits (rule 23).
pub(super) async fn attempt(st: &AppState, ev: &EngineEvent) {
    let EngineEvent::LiveAttempt {
        capacity_token,
        upstream,
        upstream_url,
        upstream_priority,
        error,
        probe,
        connection,
        ..
    } = ev
    else {
        return;
    };
    let mut refresh = false;
    let (stream_id, expired) = {
        let mut g = st.livetv.live.lock();
        let Some(hold) = g.holds.get_mut(capacity_token) else {
            return;
        };
        let Some(stream) = stream_at(hold, upstream_url, *upstream_priority).cloned() else {
            return;
        };
        let expired = account_state(
            stream.source.expires_at,
            stream.source.account_status.as_deref(),
            Utc::now(),
        ) == AccountState::Expired;
        if error.is_none() {
            hold.source_id = stream.source.id;
            hold.fed = Some(*upstream);
            hold.stream = Some(stream.id);
            hold.connection = connection.clone();
            refresh = !hold.pending;
        }
        let fed_failed = error.is_some() && hold.fed == Some(*upstream);
        if fed_failed {
            hold.fed = None;
            let was = hold.connection.take();
            let recording = hold.recording;
            g.closed(stream.source.id, was, recording);
        }
        (stream.id, expired)
    };
    if refresh {
        let st = st.clone();
        tokio::spawn(async move { refresh_modes(&st).await });
    }
    let probe = probe.clone().unwrap_or_default();
    let non_empty = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    let last_error = error.as_ref().map(|e| {
        if expired {
            "account expired".to_owned()
        } else {
            e.clone()
        }
    });
    let done = sqlx::query(
        r#"UPDATE livetv_channel_streams SET
             "probedVideoCodec" = COALESCE($2, "probedVideoCodec"), "probedAudioCodec" = COALESCE($3, "probedAudioCodec"),
             "probedContainer" = COALESCE($4, "probedContainer"), "probedFieldOrder" = COALESCE($6, "probedFieldOrder"),
             "probedBitDepth" = CASE WHEN $2 IS NULL THEN "probedBitDepth" ELSE $7 END,
             "lastOkAt" = CASE WHEN $5::text IS NULL THEN now() ELSE "lastOkAt" END, "lastError" = $5
           WHERE id = $1"#,
    )
    .bind(stream_id)
    .bind(non_empty(&probe.video_codec))
    .bind(non_empty(&probe.audio_codec))
    .bind(non_empty(&probe.container))
    .bind(last_error)
    .bind(non_empty(&probe.field_order))
    .bind(probe.bit_depth.and_then(|d| i32::try_from(d).ok()))
    .execute(&st.db)
    .await;
    if let Err(e) = done {
        tracing::warn!("live attempt: {e}");
    }
    sync_transcodes(st);
}

/// A remux of a non-H.264 upstream becomes a transcode: the engine's snapshot has the verdict.
pub(super) async fn refresh_modes(st: &AppState) {
    let snaps = match st.engine.list_live(None).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("live session modes not refreshed: {e}");
            return;
        }
    };
    {
        let mut g = st.livetv.live.lock();
        for s in snaps {
            if let Some(h) = g.holds.get_mut(&s.capacity_token) {
                h.mode = Some(s.mode);
            }
        }
    }
    sync_transcodes(st);
}

/// A viewer rebuilt from the engine's snapshot (a restart, or a request racing the boot resync).
pub(super) fn viewer_of(s: &LiveSnapshot) -> Viewer {
    Viewer {
        channel_id: s.channel_id.parse().unwrap_or(0),
        channel_name: s.tags.get("channelName").cloned().unwrap_or_default(),
        user_id: s.owner_id.as_deref().and_then(|o| o.parse().ok()),
        device: s.tags.get("device").cloned().filter(|d| !d.is_empty()),
        started_at: s.opened_at_ms,
        capacity_token: s.capacity_token.clone(),
    }
}

/// After every events (re)connect and at boot: viewers and holds follow what the engine still runs (rule 28).
pub async fn resync(st: &AppState) -> Result<(), EngineError> {
    let listed_at = now_ms();
    let snaps = st.engine.list_live(None).await?;
    let mut pipes = st.engine.list_live_pipes().await?;
    let recordings = st.engine.list_live_recordings().await?;
    // An ended recording holds no connection.
    let recordings: Vec<_> = recordings
        .into_iter()
        .filter(|r| r.state != RecordingState::Ended)
        .collect();
    pipes.extend(recordings.iter().map(pipe_of));
    let tokens: HashSet<&str> = pipes.iter().map(|p| p.capacity_token.as_str()).collect();
    restore_holds(st, &pipes, &snaps, &recordings).await;
    let stale: Vec<String> = {
        let mut g = st.livetv.live.lock();
        let known: HashSet<&str> = snaps.iter().map(|s| s.session_id.as_str()).collect();
        for s in &snaps {
            if !g.viewers.contains_key(&s.session_id) {
                g.viewers.insert(s.session_id.clone(), viewer_of(s));
            }
        }
        g.viewers
            .iter()
            .filter(|(sid, v)| !known.contains(sid.as_str()) && v.started_at < listed_at)
            .map(|(sid, _)| sid.clone())
            .collect()
    };
    for sid in stale {
        drop_viewer(st, &sid, false).await;
    }
    let gone: Vec<String> = st
        .livetv
        .live
        .lock()
        .holds
        .iter()
        .filter(|(t, h)| !tokens.contains(t.as_str()) && !h.pending && h.opened_at < listed_at)
        .map(|(t, _)| t.clone())
        .collect();
    for token in gone {
        release(st, &token, "shutdown").await;
    }
    sync_transcodes(st);
    crate::livetv::recordings::synced(st);
    Ok(())
}

/// The connection a recording reads, as a session's pipe states it.
fn pipe_of(r: &RecordingSnapshot) -> LivePipe {
    LivePipe {
        channel_id: r.channel_id.clone(),
        capacity_token: r.capacity_token.clone(),
        connection: r.connection.clone(),
        mode: LiveMode::Remux,
        upstream: r.upstream,
        upstream_url: r.upstream_url.clone(),
        upstream_priority: r.upstream_priority,
        viewers: 0,
    }
}

pub(in crate::livetv) async fn restore_recordings(st: &AppState, recordings: &[RecordingSnapshot]) {
    let pipes: Vec<LivePipe> = recordings.iter().map(pipe_of).collect();
    restore_holds(st, &pipes, &[], recordings).await;
}

/// Every running session holds its connection, watched or not; `snaps` tell the source of a watched one.
pub(super) async fn restore_holds(
    st: &AppState,
    pipes: &[LivePipe],
    snaps: &[LiveSnapshot],
    recordings: &[RecordingSnapshot],
) {
    for s in pipes {
        let recording = recordings
            .iter()
            .find(|r| r.capacity_token == s.capacity_token);
        let known = {
            let mut g = st.livetv.live.lock();
            match g.holds.get_mut(&s.capacity_token) {
                Some(h) => {
                    h.mode = h.mode.or(Some(s.mode));
                    h.connection.clone_from(&s.connection);
                    true
                }
                None => false,
            }
        };
        if known {
            continue;
        }
        let channel_id: i32 = s.channel_id.parse().unwrap_or(0);
        let streams = match load_streams(&st.db, channel_id, false).await {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("live hold of channel #{channel_id} not restored: {e}");
                continue;
            }
        };
        // The URL names the feeding stream unless a sync rewrote it; the open's `sourceId` tag covers that.
        let by_url = streams
            .iter()
            .find(|x| x.url == s.upstream_url && x.priority == s.upstream_priority)
            .map(|x| x.source.id);
        let fed = streams
            .iter()
            .find(|x| x.url == s.upstream_url && x.priority == s.upstream_priority)
            .map(|x| x.id);
        let tagged = snaps
            .iter()
            .find(|v| v.capacity_token == s.capacity_token)
            .map(|v| &v.tags)
            .or_else(|| recording.map(|r| &r.tags))
            .and_then(|t| t.get("sourceId")?.parse().ok());
        let Some(source_id) = by_url.or(tagged) else {
            tracing::warn!(
                "live hold of channel #{channel_id} not restored: its source is unknown"
            );
            continue;
        };
        let mut g = st.livetv.live.lock();
        g.holds.entry(s.capacity_token.clone()).or_insert(Hold {
            source_id,
            channel_id,
            streams,
            fed: Some(s.upstream),
            stream: fed,
            connection: s.connection.clone(),
            pending: false,
            opened_at: now_ms(),
            mode: Some(s.mode),
            owner: None,
            recording: recording.and_then(|r| r.recording_id.parse().ok()),
        });
    }
}

/// Follows the engine's events for the life of the process; subscribed before the engine starts.
pub fn spawn(st: &AppState) {
    let mut rx = st.engine.subscribe();
    let st = st.clone();
    tokio::spawn(async move {
        use crate::engine::Feed;
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match rx.recv().await {
                Ok(Feed::Resync(..)) => {
                    if let Err(e) = resync(&st).await {
                        tracing::warn!("live TV resync failed: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        st.engine.resync_events();
                    }
                }
                Ok(Feed::Event(ev)) => on_event(&st, &ev).await,
                Err(RecvError::Lagged(n)) => {
                    tracing::warn!("live TV feed lagged by {n}, resyncing");
                    st.engine.resync_events();
                }
                Err(RecvError::Closed) => return,
            }
        }
    });
}

pub(in crate::livetv) async fn on_event(st: &AppState, ev: &EngineEvent) {
    match ev {
        EngineEvent::LiveAttempt { .. } => attempt(st, ev).await,
        EngineEvent::LiveReleased {
            capacity_token,
            reason,
        } => release(st, capacity_token, reason).await,
        EngineEvent::SessionEnded { session_id, .. } => drop_viewer(st, session_id, false).await,
        EngineEvent::RecordingChanged(_) => crate::livetv::recordings::poke(st),
        EngineEvent::SegmentServed {
            session_id,
            cmcd_raw,
            waited_ms,
            ..
        } => {
            if let Some(r) = qoe_ref(st, session_id) {
                let cmcd = cmcd_raw.as_deref().and_then(read_cmcd_raw);
                st.qoe.observe_served(
                    &r,
                    cmcd.as_ref(),
                    f64::from(st.engine.livetv_segment_seconds()),
                    Some(*waited_ms),
                );
            }
        }
        _ => {}
    }
}
