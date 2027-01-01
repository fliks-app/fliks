//! `POST /api/stream/:id/playback-info` (spec rules 1-24): gathers what the engine needs, opens the
//! session and adds the app-side extras to the engine's decision. The host decides nothing itself.
use super::{
    burn_in, db, edl,
    file::{ResolvedFile, resolve_for},
    item, limits, preroll, scan,
};
use crate::{
    access::{
        downloads,
        share::{ChecksFile, OrShare, Viewer},
    },
    account_session::ReplaceGuard,
    engine::{EngineError, enc},
    http::{
        AppError,
        auth::{FileBoundAuthed, StreamAuthed},
        origin::is_remote,
        validate::{PathParams, ValidJson, from_value},
    },
    presence::{Facts, LiveSession, Tags, kind_of, now_ms, parse_source_fps, to_tags},
    qoe::SessionRef,
    shares::play,
    state::AppState,
    tasks::{Origin, OriginKind, band},
};
use axum::{
    Json,
    extract::{ConnectInfo, Extension, Query, State},
    http::{HeaderMap, StatusCode},
};
use fliks_domain::js::parse_int;
use fliks_domain::{
    edl::{shift_ranges, shift_span},
    track_markers,
};
use fliks_engine_core::{
    api::{
        Chapter, ClientInfo, DecideMedia, DecideRequest, DecideSelection, DeviceProfile, ItemPart,
        OpenSessionRequest, OpenSessionResponse,
    },
    jsnum,
};
use serde_json::{Value, json};
use std::net::SocketAddr;

/// The query of the request, as the controller parsed it (rule 1-3).
#[derive(Debug, Default, PartialEq)]
pub struct Params {
    pub token_param: String,
    pub burn_in_subtitle_id: Option<i64>,
    pub audio_stream_index: Option<String>,
    pub start_quality: Option<String>,
    pub start_at: Option<f64>,
    pub download: bool,
    pub replaces: Option<String>,
    pub pre_roll_first: bool,
    pub version: Option<i32>,
    pub pitch_semitones: Option<i32>,
}

/// A `startAt` that is not a finite number is a 400, not `NaN` on the wire.
pub(super) fn parse_query(pairs: &[(String, String)]) -> Result<Params, AppError> {
    let first = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let token_param: Vec<String> = ["token", "sid"]
        .into_iter()
        .filter_map(|k| {
            first(k)
                .filter(|v| !v.is_empty())
                .map(|v| format!("{k}={}", enc(v)))
        })
        .collect();
    let start_at = match first("startAt") {
        None => None,
        Some(raw) => Some(
            jsnum::parse_float(raw)
                .filter(|n| n.is_finite())
                .ok_or_else(|| {
                    AppError::bad_request(vec![
                        "startAt must be a number conforming to the specified constraints",
                    ])
                })?,
        ),
    };
    Ok(Params {
        token_param: if token_param.is_empty() {
            String::new()
        } else {
            format!("?{}", token_param.join("&"))
        },
        burn_in_subtitle_id: first("burnInSubtitleId")
            .filter(|v| !v.is_empty())
            .and_then(parse_int),
        audio_stream_index: first("audioStreamIndex").map(str::to_owned),
        start_quality: first("startQuality").map(str::to_owned),
        start_at,
        download: first("download") == Some("1"),
        replaces: first("replaces")
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        pre_roll_first: first("preRollFirst") == Some("1"),
        version: first("version")
            .and_then(parse_int)
            .and_then(|v| i32::try_from(v).ok()),
        pitch_semitones: first("pitchSemitones")
            .and_then(parse_int)
            .map(|n| n.clamp(-12, 12) as i32)
            .filter(|n| *n != 0),
    })
}

/// The requested audio track if the file has it, else `None` (first track).
fn audio_index(raw: Option<&str>, count: usize) -> Option<i32> {
    let n = jsnum::number(raw?)?;
    (n.fract() == 0.0 && n >= 0.0 && n < count as f64).then_some(n as i32)
}

/// `DeviceProfileDto`'s string bounds; the rest is the type.
fn device_profile(body: Value) -> Result<DeviceProfile, AppError> {
    let d: DeviceProfile = from_value(body)?;
    let too_long = |v: &Option<String>, max: usize, name: &str| {
        v.as_ref()
            .is_some_and(|s| s.chars().count() > max)
            .then(|| format!("{name} must be shorter than or equal to {max} characters"))
    };
    let errors: Vec<String> = [
        too_long(&d.system_name, 60, "systemName"),
        too_long(&d.app_version, 40, "appVersion"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if errors.is_empty() {
        Ok(d)
    } else {
        Err(AppError::bad_request(errors))
    }
}

fn unavailable(msg: &str) -> AppError {
    AppError::with_message(StatusCode::SERVICE_UNAVAILABLE, msg.to_owned())
}

/// Step 14: `EngineError` 400 is the client's, a 503 `no_playback_node` has its own code, a 410 is a reservation
/// revoked while it opened (final, never retried); everything else is the engine being unavailable.
fn open_error(e: EngineError) -> AppError {
    match e {
        EngineError::Http { status: 400, .. } => AppError::bad_request(e.to_string()),
        EngineError::NotRunning => unavailable(&e.to_string()),
        EngineError::Http { status: 410, .. } => AppError::with_message(
            StatusCode::GONE,
            "The playback session was revoked before it opened".to_owned(),
        ),
        EngineError::Http {
            status: 503,
            code: Some(code),
            ..
        } if code == "no_playback_node" => AppError::coded(
            StatusCode::SERVICE_UNAVAILABLE,
            "playback_node_unavailable",
            json!({}),
        ),
        e => {
            tracing::warn!("engine session not opened: {e}");
            unavailable("The streaming engine is unavailable")
        }
    }
}

#[utoipa::path(post, path = "/api/stream/{mediaFileId}/playback-info", responses((status = 201)))]
pub async fn playback_info(
    State(st): State<AppState>,
    a: OrShare<FileBoundAuthed>,
    PathParams(id): PathParams<i64>,
    Query(pairs): Query<Vec<(String, String)>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(body): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.covers(id)?;
    let device = device_profile(body)?;
    let q = Params {
        pitch_semitones: None,
        ..parse_query(&pairs)?
    };
    let header = |n: &str| {
        headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let remote = is_remote(
        &st,
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(a))| a),
    )
    .await;
    let out = run(
        &st,
        &a.viewer,
        Target::File(id),
        device,
        q,
        header("x-fliks-sse-connection"),
        header("user-agent"),
        remote,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// An audio item has no subtitles, pre-roll, EDL or scan: `item-delivery.md` rule 8.
#[utoipa::path(post, path = "/api/items/{itemId}/playback-info", responses((status = 201)))]
pub async fn item_playback_info(
    State(st): State<AppState>,
    a: OrShare<ChecksFile<StreamAuthed>>,
    PathParams(id): PathParams<i64>,
    Query(pairs): Query<Vec<(String, String)>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(body): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let device = device_profile(body)?;
    let q = parse_query(&pairs)?;
    let header = |n: &str| {
        headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let target = Target::Item(id, q.version, a.bound_file);
    let q = Params {
        burn_in_subtitle_id: None,
        pre_roll_first: false,
        ..q
    };
    if q.pitch_semitones.is_some()
        && !st
            .engine
            .engine_features()
            .iter()
            .any(|f| f == "pitch-shift")
    {
        return Err(unavailable(
            "Pitch shift needs an engine built with rubberband",
        ));
    }
    let remote = is_remote(
        &st,
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(a))| a),
    )
    .await;
    let out = run(
        &st,
        &a.viewer,
        target,
        device,
        q,
        header("x-fliks-sse-connection"),
        header("user-agent"),
        remote,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(out)))
}

enum Target {
    File(i64),
    /// Item, version, and the one file a bound share token opens.
    Item(i64, Option<i32>, Option<u32>),
}

/// What an item adds to the open request of its first part.
struct ItemOpen {
    item: i32,
    version: i32,
    parts: Vec<ItemPart>,
    source_version: String,
    duration: f64,
    /// `(file, offset)` of each part.
    spans: Vec<(i32, f64)>,
}

async fn open_item(
    st: &AppState,
    viewer: &Viewer,
    id: i64,
    version: Option<i32>,
) -> Result<(ResolvedFile, ItemOpen), AppError> {
    let it = item::resolve(st, viewer, id, version).await?;
    let mut stamps = Vec::new();
    for p in &it.parts {
        stamps.push(scan::version_of(&p.absolute).await.unwrap_or_default());
    }
    let open = ItemOpen {
        item: it.item,
        version: it.version,
        parts: it
            .parts
            .iter()
            .map(|p| ItemPart {
                path: p.absolute.to_string_lossy().into_owned(),
                info: p.info.clone().unwrap_or_default(),
                start_s: None,
                end_s: None,
            })
            .collect(),
        source_version: stamps.join("|"),
        duration: it.duration(),
        spans: it
            .parts
            .iter()
            .map(|p| p.id)
            .zip(it.offsets.iter().copied())
            .collect(),
    };
    let mut first = it
        .parts
        .into_iter()
        .next()
        .ok_or_else(|| AppError::not_found(format!("Item #{id} has no file")))?;
    first.item_id = Some(it.item);
    Ok((first, open))
}

#[allow(clippy::too_many_arguments)]
async fn run(
    st: &AppState,
    viewer: &Viewer,
    target: Target,
    device: DeviceProfile,
    q: Params,
    sse_connection: Option<String>,
    user_agent: Option<String>,
    remote: bool,
) -> Result<Value, AppError> {
    // What only an account has: a share reads and writes none of it (`shares.md` rule 32).
    let user = viewer.user();
    let guest = viewer.share();
    if q.download && guest.is_some() {
        return Err(AppError::forbidden("No download from a share"));
    }
    check_engine(st)?;
    if user.is_some() {
        let (st_codecs, profile) = (st.clone(), device.clone());
        tokio::spawn(async move {
            if let Err(e) =
                db::record_client_codecs_if_due(&st_codecs.db, &st_codecs.stream.codecs, &profile)
                    .await
            {
                tracing::warn!("client codecs not recorded: {e}");
            }
        });
    }
    let (mut file, item) = match target {
        Target::File(id) => {
            let file = resolve_for(st, viewer, id).await?;
            if file
                .info
                .as_ref()
                .is_some_and(|i| i.video.is_empty() && !i.audio.is_empty())
            {
                return Err(AppError::with_message(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "errors.no_video_stream",
                ));
            }
            (file, None)
        }
        Target::Item(id, version, bound) => {
            let (file, item) = open_item(st, viewer, id, version).await?;
            if bound.is_some_and(|b| !item.spans.iter().any(|(f, _)| *f as u32 == b)) {
                return Err(AppError::bare(StatusCode::UNAUTHORIZED));
            }
            (file, Some(item))
        }
    };
    let policy = viewer.policy();
    if let Some(a) = user
        && q.download
        && let Err(refused) = downloads::check(&st.db, a.user.id, file.id, &policy).await?
    {
        return Err(refused.into_error());
    }
    let (position, early_pre_roll) =
        tokio::join!(start_position(st, user, &q, &file, item.is_some()), async {
            match user.filter(|_| q.pre_roll_first) {
                Some(a) => Some(ask_pre_roll(st, a, &file).await),
                None => None,
            }
        });
    let position = position?;
    if let Some(items) = defers_open(early_pre_roll.as_ref(), position) {
        return Ok(json!({"deferred": true, "preRoll": items}));
    }
    let mut burn_in_dropped = None;
    let burn_in = match q.burn_in_subtitle_id.filter(|n| *n != 0) {
        None => None,
        Some(sub) => {
            let resolved = match i32::try_from(sub) {
                Ok(id) => burn_in::resolve(st, id, &file).await,
                Err(_) => Err(AppError::not_found(format!("Subtitle #{sub} not found"))),
            };
            match resolved {
                Ok(r) => Some(r),
                // Clients that predate `burnInDropped` must still start the title.
                Err(e) if e.status() == StatusCode::NOT_FOUND => {
                    tracing::warn!("Burn-in dropped for subtitle #{sub}: {e:?}");
                    burn_in_dropped = Some(sub);
                    None
                }
                Err(e) => return Err(e),
            }
        }
    };
    let mut info = file.info.take();
    let held = match &item {
        Some(it) => scan::Held {
            scan: None,
            version: Some(it.source_version.clone()),
        },
        None => scan::lookup(st, file.id, &file.absolute, info.as_mut()).await,
    };
    file.info = info;
    let renditions = if item.is_none() && device.supports_hls_subtitles == Some(true) {
        Some(burn_in::renditions(st, &file).await)
    } else {
        None
    };
    // A guest has no event stream: the header would name someone else's.
    let sse_connection = sse_connection.filter(|_| user.is_some());
    let identity = user.and_then(|a| st.hub.identity_for(a.user.id, sse_connection.as_deref()));
    let target = identity.as_ref().and_then(|i| i.target_id.clone());
    let taken = user.and_then(|_| {
        st.hub
            .take_attribution(target.as_deref(), i64::from(file.id))
    });
    let owner_key = viewer.owner_key();
    // A guest replaces its own session only.
    let replaces = q.replaces.filter(|old| {
        guest.is_none()
            || st
                .presence
                .peek(old)
                .is_some_and(|l| l.owner_key == owner_key)
    });
    // A reload keeps crediting whoever the replaced session was credited to.
    let attributed = taken.or_else(|| {
        let old = st.presence.peek(replaces.as_deref()?)?;
        old.attributed_user_id
            .filter(|_| old.owner_key == owner_key)
    });
    let account = user.map(|a| attributed.unwrap_or(a.user.id));
    let tags = to_tags(&Tags {
        username: Some(match viewer {
            Viewer::User(a) => a.user.username.clone(),
            Viewer::Share(s) => s.share.name.clone(),
        }),
        media_title: file.media_title.clone(),
        media_type: file.media_type.map(|k| k.to_string()),
        poster_url: file.poster_url.clone(),
        fanart_url: file.fanart_url.clone(),
        sse_connection_id: sse_connection.clone(),
        attributed_user_id: attributed,
        remote,
    });
    let client = ClientInfo {
        device_name: device.device_name.clone(),
        system_name: device.system_name.clone(),
        app_version: device.app_version.clone(),
        user_agent,
    };
    let audio_count = file.info.as_ref().map_or(0, |i| i.audio.len());
    // Marked before the open: the engine ends the replaced session inside it (`session.md` rule 14).
    let mut replacing = match (account, replaces.as_deref()) {
        (Some(account), Some(old)) if st.account_sessions.replacing(account, old).await => {
            Some(ReplaceGuard::new(st, old))
        }
        _ => None,
    };
    let mut request = OpenSessionRequest {
        decide: DecideRequest {
            media: DecideMedia {
                media_file_id: file.id as u32,
                path: file.absolute.to_string_lossy().into_owned(),
                ext: file.ext.clone(),
                content_type: file.content_type.to_owned(),
                parts: item.as_ref().map_or_else(Vec::new, |it| it.parts.clone()),
            },
            info: file.info.clone().unwrap_or_default(),
            scan: held.scan,
            device,
            selection: DecideSelection {
                token_param: Some(q.token_param),
                burn_in_subtitle_id: burn_in
                    .as_ref()
                    .and(q.burn_in_subtitle_id)
                    .and_then(|n| u32::try_from(n).ok()),
                burn_in_is_text: Some(burn_in.as_ref().is_some_and(|b| b.is_text)),
                requested_quality: q.start_quality.clone(),
                audio_stream_index: audio_index(q.audio_stream_index.as_deref(), audio_count),
                pitch_semitones: q.pitch_semitones.map(f64::from),
            },
            caps: Default::default(),
        },
        owner_id: Some(owner_key.clone()),
        client: client.clone(),
        tags: tags.clone(),
        start_at_s: Some(position),
        pinned: q.download,
        burn_in: burn_in.map(|b| b.spec),
        source_version: held.version.clone(),
        subtitle_renditions: renditions,
        replaces: replaces.clone(),
        owner_limit: None,
        device_key: None,
        transcode_limit: None,
        max_height: None,
        max_bitrate_bps: None,
        rate_bps: None,
        max_concurrent: None,
        sid: None,
        fork_job: None,
        input_url: None,
        input_token: None,
    };
    limits::apply(&mut request, &policy, identity.as_ref(), q.download);
    if let Some(v) = guest {
        // A guest never takes the owner's streams, and plays on one device.
        request.owner_limit = None;
        request.device_key = Some(v.guest.clone());
    }
    let fps = file
        .info
        .as_ref()
        .and_then(|i| i.video.first())
        .and_then(|v| v.frame_rate.as_deref())
        .and_then(parse_source_fps);
    let room = match guest {
        Some(v) => Some(play::admit(st, v, file.id).await?),
        None => None,
    };
    let (open, (markers, chapters, pre_roll, edl)) = tokio::join!(
        async {
            let mut open = st.engine.open_session(&request).await;
            // Conversion off: the film plays without the burn-in; refused again, the refusal stands.
            if request.burn_in.is_some() && open.as_ref().is_err_and(limits::conversion_off) {
                request.burn_in = None;
                request.decide.selection.burn_in_subtitle_id = None;
                request.decide.selection.burn_in_is_text = Some(false);
                burn_in_dropped = q.burn_in_subtitle_id;
                open = st.engine.open_session(&request).await;
            }
            let open = open?;
            let started = item
                .as_ref()
                .and_then(|it| it.spans.iter().rev().find(|(_, off)| *off <= position))
                .map_or(file.id, |(id, _)| *id);
            if let (false, Some(a), Some(item)) = (q.download, user, file.item_id)
                && let Err(e) = db::mark_started(&st.db, a.user.id, item, started).await
            {
                tracing::warn!("Failed to mark session started: {e}");
            }
            Ok::<_, EngineError>(open)
        },
        side_reads(st, user, &file, fps, early_pre_roll, item.as_ref())
    );
    let open = match open {
        Ok(o) => {
            if let Some(a) = user
                && q.download
                && let Err(refused) = downloads::grant(&st.db, a.user.id, file.id, &policy).await?
            {
                st.engine.delete_session(&o.session_id, None).await.ok();
                if let Some(g) = replacing.take() {
                    st.account_sessions.replace_failed(g.old()).await;
                    g.disarm();
                }
                return Err(refused.into_error());
            }
            if let (Some(account), Some(g)) = (account, replacing.take()) {
                st.account_sessions
                    .replaced(st, account, g.old(), &o.session_id)
                    .await;
                g.disarm();
            }
            o
        }
        Err(e) => {
            if let Some(g) = replacing.take() {
                st.account_sessions.replace_failed(g.old()).await;
                g.disarm();
            }
            if let (Some(t), Some(u)) = (&target, taken) {
                st.hub.claim_attribution(t, u, i64::from(file.id));
            }
            let refused = limits::refusal(st, user.map(|a| a.user.id), &e);
            return Err(refused.unwrap_or_else(|| match (guest, &e) {
                // The engine's message may name a path.
                (Some(_), EngineError::Http { status: 400, .. }) => {
                    AppError::bad_request("Playback refused")
                }
                _ => open_error(e),
            }));
        }
    };
    register_live(
        st,
        viewer,
        &open,
        &file,
        q.start_quality.as_deref(),
        (&client, &tags),
        position,
    );
    if room.is_some() {
        play::trim(st, &owner_key, replaces.as_deref()).await;
    }
    drop(room);
    if item.is_none() {
        rescan_hint(st, &open, &file, held.version);
    }
    let mut out = assemble(&open, &file, position, markers, chapters, pre_roll, edl);
    if let (Some(it), Some(o)) = (&item, out.as_object_mut()) {
        o.insert("itemId".into(), it.item.into());
        o.insert("mediaFileId".into(), file.id.into());
        o.insert("version".into(), it.version.into());
        o.insert("durationSeconds".into(), it.duration.into());
    }
    if let (Some(sub), Some(o)) = (burn_in_dropped, out.as_object_mut()) {
        o.insert("burnInDropped".into(), sub.into());
    }
    Ok(out)
}

fn check_engine(st: &AppState) -> Result<(), AppError> {
    if st.engine.gateway_mismatch() {
        return Err(unavailable(
            "The saved engine URL is not the one this process forwards video to",
        ));
    }
    if !st.engine.runtime() {
        return Err(unavailable(
            if st.engine.status() == crate::engine::Status::Down {
                "The streaming engine is unreachable"
            } else {
                "Playback needs the streaming engine, which is not running"
            },
        ));
    }
    Ok(())
}

async fn start_position(
    st: &AppState,
    user: Option<&crate::http::auth::Authed>,
    q: &Params,
    file: &ResolvedFile,
    item_route: bool,
) -> Result<f64, AppError> {
    Ok(match q.start_at {
        Some(p) => p,
        // A file route's position is the file's own: an audio item's row spans its parts.
        None => match user.zip(file.item_id) {
            Some((a, item)) if item_route || db::is_video(&st.db, item).await? => {
                db::resume_position(&st.db, a.user.id, item)
                    .await?
                    .unwrap_or(0.0)
            }
            _ => 0.0,
        },
    })
}

fn register_live(
    st: &AppState,
    viewer: &Viewer,
    open: &OpenSessionResponse,
    file: &ResolvedFile,
    quality: Option<&str>,
    (client, tags): (&ClientInfo, &std::collections::BTreeMap<String, String>),
    position: f64,
) {
    let response = &open.decision.response;
    let live = st.presence.create(LiveSession::from_facts(
        &Facts {
            session_id: &open.session_id,
            owner_key: &viewer.owner_key(),
            media_file_id: file.id as u32,
            profile_hash: open.profile_hash.as_deref(),
            quality,
            kind: kind_of(response.play_method),
            decision: &open.decision,
            client,
            tags,
            position_s: position,
            media_id: Some(file.media_id),
            episode_id: file.episode_id,
        },
        now_ms(),
    ));
    let live_ref = SessionRef::from(&live);
    st.qoe.register(&live_ref);
    // The engine's report and the domain's are one JSON shape.
    if let Some(p) = open
        .qoe_pipeline
        .as_ref()
        .and_then(|p| serde_json::from_value(serde_json::to_value(p).ok()?).ok())
    {
        st.qoe.set_pipeline(&live_ref, p);
    }
}

async fn ask_pre_roll(
    st: &AppState,
    a: &crate::http::auth::Authed,
    file: &ResolvedFile,
) -> Option<Vec<preroll::Item>> {
    preroll::pre_roll(
        st,
        a,
        file.id,
        Some(file.media_id),
        file.episode_id.filter(|e| *e != 0),
    )
    .await
}

/// The pre-roll items when the client asked for them first and the launch starts at 0: the main session stays closed.
pub(super) fn defers_open(
    asked: Option<&Option<Vec<preroll::Item>>>,
    position: f64,
) -> Option<&Vec<preroll::Item>> {
    asked?.as_ref().filter(|_| position == 0.0)
}

/// The markers, chapters, pre-roll (`asked` when already read) and EDL of a file.
async fn side_reads(
    st: &AppState,
    user: Option<&crate::http::auth::Authed>,
    file: &ResolvedFile,
    fps: Option<f64>,
    asked: Option<Option<Vec<preroll::Item>>>,
    parts: Option<&ItemOpen>,
) -> (
    Option<db::Markers>,
    Vec<Chapter>,
    Option<Vec<preroll::Item>>,
    Option<Vec<fliks_domain::edl::EdlRange>>,
) {
    let (markers, chapters, pre_roll, edl) = tokio::join!(
        async {
            let item = file.item_id?;
            db::markers(&st.db, item)
                .await
                .map_err(|e| tracing::warn!("markers not read for item #{item}: {e}"))
                .ok()
                .flatten()
        },
        async {
            let Some(item) = file.item_id else {
                return Vec::new();
            };
            if let Some(it) = parts {
                return db::item_chapters(&st.db, item, &it.spans)
                    .await
                    .map_err(|e| tracing::warn!("chapters not read for item #{item}: {e}"))
                    .unwrap_or_default();
            }
            db::chapters(&st.db, item, file.id)
                .await
                .map_err(|e| tracing::warn!("chapters not read for item #{item}: {e}"))
                .unwrap_or_default()
        },
        async {
            match (user, asked, parts) {
                (None, ..) | (_, _, Some(_)) => None,
                (_, Some(known), None) => known,
                (Some(a), None, None) => ask_pre_roll(st, a, file).await,
            }
        },
        async {
            if user.is_some_and(|a| a.user.edl_enabled) && parts.is_none() {
                edl::read(st, &file.absolute, fps).await
            } else {
                None
            }
        },
    );
    (markers, chapters, pre_roll, edl)
}

/// The engine's hints: the scan a remux open ran is kept; a stale probe is re-probed (which chains
/// the scan), else a missing scan is made.
fn rescan_hint(
    st: &AppState,
    open: &OpenSessionResponse,
    file: &ResolvedFile,
    version: Option<String>,
) {
    if let (Some(scan), Some(version)) = (&open.scan, version) {
        let prior = file
            .info
            .as_ref()
            .and_then(|i| i.timestamp_break_seconds.flatten());
        scan::keep(
            st,
            file.id,
            file.absolute.clone(),
            version,
            scan.clone(),
            prior,
        );
    }
    if open.hints.probe_stale {
        scan::spawn_stale_reprobe(st.clone(), file.id, file.absolute.clone());
    } else if open.hints.scan_missing && open.scan.is_none() {
        let (st, path, info, id) = (
            st.clone(),
            file.absolute.clone(),
            file.info.clone(),
            file.id,
        );
        tokio::spawn(async move {
            let origin = Origin::new(OriginKind::Playback);
            scan::schedule(&st, id, &path, info, band::URGENT, origin).await;
        });
    }
}

/// Markers and chapters moved by the session's `shift`; what ends before the picture is dropped.
fn on_session_clock(
    markers: Option<db::Markers>,
    mut chapters: Vec<Chapter>,
    shift: f64,
) -> (Option<db::Markers>, Vec<Chapter>) {
    if shift == 0.0 {
        return (markers, chapters);
    }
    let range = |r: db::Range| {
        shift_span(r.start_seconds, r.end_seconds, shift).map(|(start_seconds, end_seconds)| {
            db::Range {
                start_seconds,
                end_seconds,
            }
        })
    };
    let markers = markers
        .map(|m| db::Markers {
            intro: m.intro.and_then(range),
            outro: m.outro.and_then(range),
        })
        .filter(|m| m.intro.is_some() || m.outro.is_some());
    chapters.retain_mut(|c| {
        shift_span(c.start_seconds, c.end_seconds, shift)
            .map(|(start, end)| (c.start_seconds, c.end_seconds) = (start, end))
            .is_some()
    });
    (markers, chapters)
}

/// Step 15: the decision plus the app-side keys; absent ones are omitted, `tonemapAlgo` and `profileHash` never.
fn assemble(
    open: &OpenSessionResponse,
    file: &ResolvedFile,
    position: f64,
    markers: Option<db::Markers>,
    chapters: Vec<Chapter>,
    pre_roll: Option<Vec<preroll::Item>>,
    edl: Option<Vec<fliks_domain::edl::EdlRange>>,
) -> Value {
    let Value::Object(mut out) = serde_json::to_value(&open.decision.response).expect("decision")
    else {
        unreachable!("PlaybackInfo is an object")
    };
    let audio = file.info.as_ref().map_or(&[][..], |i| &i.audio[..]);
    for t in out
        .get_mut("audioTracks")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let source = t["index"].as_u64().and_then(|i| audio.get(i as usize));
        let stream = source.map_or(Value::Null, |s| json!(s));
        if let Some(o) = t.as_object_mut() {
            if let Some(title) = source.and_then(|s| s.title.clone()) {
                o.insert("title".into(), title.into());
            }
            o.insert(
                "trackMarkers".into(),
                json!(track_markers::audio_markers(&stream)),
            );
        }
    }
    let mut put = |k: &str, v: Value| {
        out.insert(k.to_owned(), v);
    };
    put("playUrl", open.play_path.clone().into());
    // Stored times are on the source's clock; the session's starts at the picture.
    let shift = open.playback_clock_offset_s.unwrap_or(0.0);
    if let Some(e) = edl.filter(|e| !e.is_empty()) {
        put("edl", json!(shift_ranges(&e, shift)));
    }
    put("tonemapAlgo", json!(open.tonemap_algo));
    if let Some(c) = open.tonemap_curve {
        put("tonemapCurve", json!(c));
    }
    put(
        "durationSeconds",
        json!(
            file.info
                .as_ref()
                .and_then(|i| i.duration_seconds)
                .unwrap_or(0.0)
        ),
    );
    let (markers, chapters) = on_session_clock(markers, chapters, shift);
    if let Some(m) = markers {
        put("markers", json!(m));
    }
    if !chapters.is_empty() {
        put("chapters", json!(chapters));
    }
    if let Some(p) = pre_roll {
        put("preRoll", json!(p));
    }
    put("startAtSeconds", position.into());
    put("sessionId", open.session_id.clone().into());
    put("profileHash", json!(open.profile_hash));
    Value::Object(out)
}
