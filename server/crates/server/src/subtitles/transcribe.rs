//! Speech to subtitles through the engine (`subtitle-files.md` rules 27a-27b).
use super::{
    events,
    files::{self, FileRow, MediaCtx},
    model::{self, New},
    ocr::{self, Attach, Finish},
};
use crate::{http::AppError, state::AppState};
use fliks_domain::language::normalize_language_code;
use fliks_engine_core::api::{
    JobKind, JobPriority, JobRequest, JobResult, MediaInfo, MediaRef, ModelState,
};
use std::time::{Duration, Instant};

/// The recogniser the engine picks when a job names none.
const DEFAULT_MODEL: &str = "whisper-small-q5_1";
const MODEL_WAIT: Duration = Duration::from_secs(3600);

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
    let requested = language.is_some_and(|l| !l.trim().is_empty());
    let language = normalize_language_code(match language.filter(|l| !l.trim().is_empty()) {
        Some(l) => Some(l),
        None => Some(&track.language),
    });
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
    // One run per audio track, decided under an advisory lock so two requests cannot both pass.
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("whisper:{file_id}:{audio_index}"))
        .execute(&mut *tx)
        .await?;
    let busy: Option<i32> = sqlx::query_scalar(
        r#"SELECT id FROM subtitle_files WHERE "mediaFileId" = $1 AND "providerType" = 'whisper'
           AND status = 'processing' AND "sourceStreamIndex" = $2 LIMIT 1"#,
    )
    .bind(file_id)
    .bind(audio_index)
    .fetch_optional(&mut *tx)
    .await?;
    if busy.is_some() {
        return Err(AppError::conflict("errors.already_running"));
    }
    let inserted = model::insert(&mut *tx, &new).await?;
    tx.commit().await?;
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
            language: (r.requested && r.language.len() == 2).then(|| r.language.clone()),
            model: None,
        },
        media: MediaRef {
            media_file_id: u32::try_from(file.id).unwrap_or(0),
            path: video.to_string_lossy().into_owned(),
        },
        priority: Some(JobPriority::High),
        force: false,
    };
    let (srt, spoken) = match st
        .engine
        .run_job(&req, None)
        .await
        .map_err(|e| e.to_string())?
    {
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

/// Downloads the default recogniser through the engine when it is missing, and waits for it.
async fn ensure_model(st: &AppState) -> Result<(), String> {
    let deadline = Instant::now() + MODEL_WAIT;
    let mut asked = false;
    loop {
        let models = st.engine.models().await.map_err(|e| e.to_string())?;
        if !models.runtime.whisper {
            return Err("The engine has no speech recogniser".into());
        }
        let m = models
            .models
            .iter()
            .find(|m| m.id == DEFAULT_MODEL)
            .ok_or("The engine does not list the speech recogniser model")?;
        match m.state {
            ModelState::Installed => {
                crate::karaoke::forget_models(st);
                return Ok(());
            }
            ModelState::Failed if asked => {
                return Err(format!(
                    "The speech recogniser download failed: {}",
                    m.error.clone().unwrap_or_default()
                ));
            }
            ModelState::Absent | ModelState::Failed => {
                if !m.licence.clear {
                    return Err(
                        "The speech recogniser licence needs an administrator's approval".into(),
                    );
                }
                st.engine
                    .download_model(DEFAULT_MODEL)
                    .await
                    .map_err(|e| e.to_string())?;
                asked = true;
            }
            ModelState::Downloading => {}
        }
        if Instant::now() > deadline {
            return Err("The speech recogniser download took too long".into());
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}
