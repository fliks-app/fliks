//! Speech to subtitles through the engine (`subtitle-files.md` rules 27a-27b).
use super::{
    events,
    files::{self, FileRow, MediaCtx},
    model::New,
    ocr::{self, Attach, Finish},
};
use crate::{engine::Feed, http::AppError, state::AppState};
use fliks_domain::language::normalize_language_code;
use fliks_engine_core::api::{
    EngineEvent, JobKind, JobPriority, JobRequest, JobResult, MediaInfo, MediaRef, ModelEngine,
    ModelState,
};
use std::time::{Duration, Instant};
use tokio::sync::broadcast::error::RecvError;

const MODEL_WAIT: Duration = Duration::from_secs(3600);
const MODEL_POLL: Duration = Duration::from_secs(30);
const ROW_CHECK: Duration = Duration::from_secs(5);

/// Starts a transcription of one audio stream: the PROCESSING placeholder is returned (and
/// listed), the run goes on detached.
pub async fn start(
    st: &AppState,
    file_id: i32,
    audio_index: i32,
    language: Option<&str>,
) -> Result<serde_json::Value, AppError> {
    let file = files::file_by_id(&st.db, file_id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("File #{file_id} not found")))?;
    let info: MediaInfo = file
        .stream_info
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| {
            AppError::bad_request("No probe data for this file; rescan the media first")
        })?;
    if info.video.is_empty() {
        return Err(AppError::bad_request(
            "Audio-only files cannot be transcribed",
        ));
    }
    let track = info
        .audio
        .iter()
        .find(|a| i64::from(a.stream_index) == i64::from(audio_index))
        .ok_or_else(|| AppError::bad_request("Unknown audio stream"))?;
    let named = match language.map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) => {
            let code = normalize_language_code(Some(l));
            if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_lowercase()) {
                return Err(AppError::bad_request("Unknown language"));
            }
            Some(code)
        }
        None => None,
    };
    let requested = named.is_some();
    let language = named.unwrap_or_else(|| normalize_language_code(Some(&track.language)));
    let new = New {
        media_id: file.media_id,
        media_file_id: file_id,
        episode_id: file.episode_id,
        language: language.clone(),
        provider_type: "whisper".into(),
        status: "processing".into(),
        codec: Some("subrip".into()),
        score: 100,
        source_stream_index: Some(audio_index),
        ..New::default()
    };
    let inserted = ocr::insert_placeholder(st, "whisper", &new, audio_index).await?;
    events::list_changed(st, file.media_id).await;
    let run = Run {
        placeholder: inserted.id,
        media_id: file.media_id,
        file_id,
        audio_index,
        language,
        requested,
    };
    let st2 = st.clone();
    tokio::spawn(async move { run_job(&st2, &run).await });
    Ok(new.saved_json(&inserted))
}

struct Run {
    placeholder: i32,
    media_id: i32,
    file_id: i32,
    audio_index: i32,
    language: String,
    /// The caller named the language; else the engine detects it and the row follows.
    requested: bool,
}

async fn run_job(st: &AppState, r: &Run) {
    let media = files::load_media_of(&st.db, r.media_id, Some(r.file_id))
        .await
        .ok()
        .flatten();
    let result = try_run(st, r, media.as_ref()).await;
    let language = match &result {
        Ok(l) => l.clone(),
        Err(_) => r.language.clone(),
    };
    ocr::finish(
        st,
        &Finish {
            placeholder: r.placeholder,
            media_id: r.media_id,
            language: &language,
            provider: "whisper",
            automatic: false,
            title: media.map(|m| m.title).unwrap_or_default(),
        },
        result.map(|_| ()),
    )
    .await;
}

/// Returns the language of the written subtitle.
async fn try_run(st: &AppState, r: &Run, media: Option<&MediaCtx>) -> Result<String, String> {
    let media = media.ok_or("media root folder not set")?;
    let dirs = media
        .dirs("no root")
        .map_err(|_| "media root folder not set".to_owned())?;
    let file: FileRow = files::file_by_id(&st.db, r.file_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("media file is gone")?;
    let video = dirs.l.join(
        crate::ingest::fsx::safe_rel(&file.relative_path).ok_or("media file path is invalid")?,
    );
    let info: MediaInfo = file
        .stream_info
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or("No probe data for this file; rescan the media first")?;
    ensure_model(st).await?;
    let req = JobRequest {
        kind: JobKind::Transcribe {
            info,
            audio_index: u32::try_from(r.audio_index).unwrap_or(0),
            language: r.requested.then(|| r.language.clone()),
            model: None,
        },
        media: MediaRef {
            media_file_id: u32::try_from(file.id).unwrap_or(0),
            path: video.to_string_lossy().into_owned(),
        },
        priority: Some(JobPriority::High),
        force: false,
    };
    let (srt, spoken) = match run_engine_job(st, r.placeholder, &req).await? {
        JobResult::Transcribe { srt, language, .. } => (srt, language),
        _ => return Err("engine job answered another kind".into()),
    };
    let language = if r.requested {
        r.language.clone()
    } else {
        normalize_language_code(Some(&spoken))
    };
    ocr::attach(
        st,
        &Attach {
            placeholder: r.placeholder,
            file: file.id,
            provider: "whisper",
            stream: r.audio_index,
            language: &language,
            forced: false,
            hearing_impaired: false,
        },
        &srt,
    )
    .await?;
    Ok(language)
}

/// Runs the job, cancelling it when the placeholder row is deleted meanwhile.
async fn run_engine_job(
    st: &AppState,
    placeholder: i32,
    req: &JobRequest,
) -> Result<JobResult, String> {
    let id = st.engine.submit_job(req).await.map_err(|e| e.to_string())?;
    let wait = st.engine.wait_job(id.clone(), req, None);
    tokio::pin!(wait);
    let mut tick = tokio::time::interval(ROW_CHECK);
    loop {
        tokio::select! {
            r = &mut wait => return r.map_err(|e| e.to_string()),
            _ = tick.tick() => {
                let alive = sqlx::query_scalar::<_, i32>("SELECT id FROM subtitle_files WHERE id = $1")
                    .bind(placeholder)
                    .fetch_optional(&st.db)
                    .await
                    .map(|r| r.is_some());
                if matches!(alive, Ok(false)) {
                    let _ = st.engine.cancel_job(&id).await;
                    return Err("the subtitle was removed during the run".into());
                }
            }
        }
    }
}

/// Downloads the engine's default recogniser when it is missing and waits for it, following the
/// engine's model events (a slow poll covers a missed one).
async fn ensure_model(st: &AppState) -> Result<(), String> {
    let mut feed = st.engine.subscribe();
    let deadline = Instant::now() + MODEL_WAIT;
    let mut asked = false;
    let mut read_failed = false;
    loop {
        match crate::karaoke::engine_models(st).await {
            Err(e) if read_failed => return Err(e.to_string()),
            Err(_) => read_failed = true,
            Ok(models) => {
                read_failed = false;
                if !models.runtime.whisper {
                    return Err("The engine has no speech recogniser".into());
                }
                let m = models
                    .models
                    .iter()
                    .find(|m| m.default && m.engine == Some(ModelEngine::Whisper))
                    .ok_or("The engine lists no default speech recogniser")?;
                match m.state {
                    ModelState::Installed => return Ok(()),
                    ModelState::Failed if asked => {
                        return Err(format!(
                            "The speech recogniser download failed: {}",
                            m.error.clone().unwrap_or_default()
                        ));
                    }
                    ModelState::Absent | ModelState::Failed => {
                        if !m.licence.clear {
                            return Err(
                                "The speech recogniser licence needs an administrator's approval"
                                    .into(),
                            );
                        }
                        st.engine
                            .download_model(&m.id)
                            .await
                            .map_err(|e| e.to_string())?;
                        asked = true;
                    }
                    ModelState::Downloading => {}
                }
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("The speech recogniser download took too long".into());
        }
        let _ = tokio::time::timeout(left.min(MODEL_POLL), model_event(&mut feed)).await;
        crate::karaoke::forget_models(st);
    }
}

/// Resolves on the next model event, or a gap in the feed.
async fn model_event(feed: &mut tokio::sync::broadcast::Receiver<Feed>) {
    loop {
        match feed.recv().await {
            Ok(Feed::Event(e)) if !matches!(&*e, EngineEvent::ModelChanged { .. }) => {}
            Err(RecvError::Closed) => return std::future::pending().await,
            _ => return,
        }
    }
}
