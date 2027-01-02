//! OCR of an embedded image track through the engine (`subtitle-files.md` rules 24, 26-27).
use super::{
    events,
    files::{self, FileRow, MediaCtx},
    model::{self, New, Row},
    service::clean_options,
    sync::{engine_progress, subject_of},
};
use crate::{
    events::SseEvent,
    http::AppError,
    state::AppState,
    tasks::{self, NewTask, Origin, TaskCtx, TaskError, band},
};
use fliks_domain::{
    language::normalize_language_code,
    subtitle_clean::clean_subtitle,
    subtitle_flags::{IMAGE_BASED_CODECS, is_ocr_supported_codec},
    subtitle_path::sidecar_lang_suffix,
};
use fliks_engine_core::api::{JobKind, JobPriority, JobRequest, JobResult, MediaInfo, MediaRef};
use serde_json::{Value, json};

/// Starts an automatic OCR run (see `start_for`).
pub async fn start(
    st: &AppState,
    subtitle_id: i32,
    language: Option<&str>,
    automatic: bool,
) -> Result<Value, AppError> {
    start_for(st, subtitle_id, language, automatic, None).await
}

/// Starts an OCR run: the PROCESSING placeholder is returned (and listed), the `SubtitleOcr` task does the work.
pub async fn start_for(
    st: &AppState,
    subtitle_id: i32,
    language: Option<&str>,
    automatic: bool,
    user: Option<i32>,
) -> Result<Value, AppError> {
    let source = model::by_id(&st.db, subtitle_id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Subtitle #{subtitle_id} not found")))?;
    let codec = source.codec.as_deref();
    if !codec.is_some_and(|c| IMAGE_BASED_CODECS.contains(&c)) {
        return Err(AppError::bad_request("Subtitle is not image-based"));
    }
    if !is_ocr_supported_codec(codec) {
        return Err(AppError::bad_request(format!(
            "OCR is not available for \"{}\" subtitles",
            codec.unwrap_or_default()
        )));
    }
    let Some(stream) = source.stream_index else {
        return Err(AppError::bad_request(
            "OCR is only supported for embedded image subtitles",
        ));
    };
    let media_id = source.media_id;
    let Some(file_id) = source.media_file_id else {
        return Err(AppError::not_found(format!(
            "Subtitle #{subtitle_id} not found"
        )));
    };
    let language = match language.filter(|l| !l.trim().is_empty()) {
        Some(l) => normalize_language_code(Some(l)),
        None => source.language.clone(),
    };
    let new = New {
        media_id,
        media_file_id: file_id,
        episode_id: source.episode_id,
        language: language.clone(),
        forced: source.forced,
        hearing_impaired: source.hearing_impaired,
        provider_type: "ocr".into(),
        status: "processing".into(),
        codec: Some("subrip".into()),
        score: 100,
        source_stream_index: Some(stream),
        ..New::default()
    };
    let key = json!({"fileId": file_id, "stream": stream});
    if tasks::is_active(st, "SubtitleOcr", &key)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
    {
        return Err(AppError::conflict("errors.already_running"));
    }
    let inserted = insert_placeholder(st, "ocr", &new, stream).await?;
    events::list_changed(st, media_id).await;
    let payload = json!({
        "placeholder": inserted.id,
        "subtitleId": subtitle_id,
        "fileId": file_id,
        "stream": stream,
        "language": language,
        "automatic": automatic,
    });
    let subject = subject_of(st, media_id, Some(file_id), source.episode_id).await;
    let (priority, origin) = if automatic {
        (band::PROGRAMME, Origin::scheduled())
    } else {
        (band::USER, Origin::manual(user))
    };
    let task = NewTask::new("SubtitleOcr")
        .payload(payload)
        .media(media_id, Some(file_id))
        .subject(subject)
        .priority(priority)
        .origin(origin);
    if let Err(e) = tasks::enqueue(st, task).await {
        settle_failed(st, inserted.id, media_id, &e.to_string()).await;
        return Err(AppError::internal(e.to_string()));
    }
    Ok(new.saved_json(&inserted))
}

/// Inserts a generator's PROCESSING row; one run per source track, decided under an advisory lock
/// so two requests cannot both pass.
pub(super) async fn insert_placeholder(
    st: &AppState,
    provider: &str,
    new: &New,
    stream: i32,
) -> Result<model::Inserted, AppError> {
    let file_id = new.media_file_id;
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("{provider}:{file_id}:{stream}"))
        .execute(&mut *tx)
        .await?;
    let busy: Option<i32> = sqlx::query_scalar(
        r#"SELECT id FROM subtitle_files WHERE "mediaFileId" = $1 AND "providerType"::text = $3
           AND status = 'processing' AND "sourceStreamIndex" = $2 LIMIT 1"#,
    )
    .bind(file_id)
    .bind(stream)
    .bind(provider)
    .fetch_optional(&mut *tx)
    .await?;
    if busy.is_some() {
        return Err(AppError::conflict("errors.already_running"));
    }
    let inserted = model::insert(&mut *tx, new).await?;
    tx.commit().await?;
    Ok(inserted)
}

/// The `SubtitleOcr` body: adopts the placeholder (a requeued run finds it failed or still processing).
pub async fn body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let (placeholder, source_id) = (ctx.int("placeholder")?, ctx.int("subtitleId")?);
    let language = ctx.row.payload["language"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let automatic = ctx.row.payload["automatic"].as_bool().unwrap_or(false);
    let (media_id, file_id) = (ctx.row.media_id.unwrap_or_default(), ctx.row.media_file_id);
    let guard = Placeholder::new(st, placeholder, media_id);
    adopt(st, placeholder).await?;
    let media = files::load_media_of(&st.db, media_id, file_id)
        .await
        .ok()
        .flatten();
    let result = match model::by_id(&st.db, source_id).await? {
        Some(mut source) => {
            source.language.clone_from(&language);
            try_run(&ctx, placeholder, &source, media.as_ref(), automatic).await
        }
        None => Err(TaskError::Final("the source subtitle is gone".into())),
    };
    // Still `processing` for its readers: the next attempt goes on with the same placeholder.
    if let Err(e) = &result
        && ctx.will_retry(e)
    {
        tracing::warn!("ocr of sub #{placeholder} failed, retrying: {e}");
        guard.settled();
        return result.map(|()| None);
    }
    let title = media.map(|m| m.title).unwrap_or_default();
    finish(
        st,
        &Finish {
            placeholder,
            media_id,
            language: &language,
            provider: "ocr",
            automatic,
            title,
        },
        result.as_ref().copied().map_err(ToString::to_string),
    )
    .await;
    guard.settled();
    result.map(|()| None)
}

/// A run stopped while it waited has no body to settle its placeholder; the file's optimize job waits for the end.
pub async fn ended(st: AppState, ended: tasks::Ended) {
    let row = &ended.row;
    if ended.state != tasks::TaskState::Done
        && let Some(id) = row.payload["placeholder"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
    {
        let media = row.media_id.unwrap_or_default();
        settle_failed(&st, id, media, "activity.subtitle_error_interrupted").await;
    }
    if let Some(file) = row.media_file_id {
        st.queue.note_ocr_ended(file);
    }
}

/// Revives the placeholder of a requeued run; the row is gone when the user deleted it.
pub(super) async fn adopt(st: &AppState, placeholder: i32) -> Result<(), TaskError> {
    sqlx::query(
        r#"UPDATE subtitle_files SET status = 'processing', "errorMessage" = NULL
           WHERE id = $1 AND status = 'failed'"#,
    )
    .bind(placeholder)
    .execute(&st.db)
    .await?;
    let alive = sqlx::query_scalar::<_, i32>("SELECT id FROM subtitle_files WHERE id = $1")
        .bind(placeholder)
        .fetch_optional(&st.db)
        .await?;
    alive
        .map(|_| ())
        .ok_or_else(|| TaskError::Final("the subtitle was removed".into()))
}

/// Fails the placeholder when its run ends without `finish` (stop, panic): a body must not leave a PROCESSING row.
pub(super) struct Placeholder {
    st: AppState,
    id: i32,
    media_id: i32,
    armed: bool,
}

impl Placeholder {
    pub(super) fn new(st: &AppState, id: i32, media_id: i32) -> Self {
        Self {
            st: st.clone(),
            id,
            media_id,
            armed: true,
        }
    }

    pub(super) fn settled(mut self) {
        self.armed = false;
    }
}

impl Drop for Placeholder {
    fn drop(&mut self) {
        if self.armed {
            let (st, id, media_id) = (self.st.clone(), self.id, self.media_id);
            tokio::spawn(async move {
                settle_failed(&st, id, media_id, "activity.subtitle_error_interrupted").await;
            });
        }
    }
}

/// Marks a still-processing placeholder failed.
pub(super) async fn settle_failed(st: &AppState, id: i32, media_id: i32, message: &str) {
    let marked = sqlx::query(
        r#"UPDATE subtitle_files SET status = 'failed', "errorMessage" = $2
           WHERE id = $1 AND status = 'processing'"#,
    )
    .bind(id)
    .bind(message)
    .execute(&st.db)
    .await;
    match marked {
        Ok(_) => events::list_changed(st, media_id).await,
        Err(e) => tracing::warn!("Failure of subtitle #{id} not stored: {e}"),
    }
}

pub(super) struct Finish<'a> {
    pub placeholder: i32,
    pub media_id: i32,
    pub language: &'a str,
    pub provider: &'a str,
    pub automatic: bool,
    pub title: String,
}

/// Emits the outcome of a generated-subtitle run and marks the placeholder failed on an error.
pub(super) async fn finish(st: &AppState, f: &Finish<'_>, result: Result<(), String>) {
    let auto = f.automatic.then_some(true);
    let (placeholder, media_id) = (f.placeholder, f.media_id);
    match result {
        Ok(()) => {
            events::emit(
                st,
                media_id,
                SseEvent::SubtitleDownloaded {
                    media_id: media_id.into(),
                    title: f.title.clone(),
                    language: f.language.to_owned(),
                    provider: f.provider.into(),
                    subtitle_id: None,
                    reason: None,
                    automatic: auto,
                },
            )
            .await;
        }
        Err(err) => {
            tracing::warn!("{} end (failed) - sub #{placeholder}: {err}", f.provider);
            // `String(err)` carries the `Error: ` prefix.
            let text = format!("Error: {err}");
            events::emit(
                st,
                media_id,
                SseEvent::SubtitleFailed {
                    media_id: media_id.into(),
                    title: f.title.clone(),
                    language: f.language.to_owned(),
                    error: text.clone(),
                    reason: None,
                    scope: None,
                    automatic: auto,
                },
            )
            .await;
            let msg: String = text.chars().take(2000).collect();
            if let Err(e) = sqlx::query(
                r#"UPDATE subtitle_files SET status = 'failed', "errorMessage" = $2 WHERE id = $1"#,
            )
            .bind(placeholder)
            .bind(msg)
            .execute(&st.db)
            .await
            {
                tracing::warn!("Failure of subtitle #{placeholder} not stored: {e}");
            }
        }
    }
}

async fn try_run(
    ctx: &TaskCtx,
    placeholder: i32,
    source: &Row,
    media: Option<&MediaCtx>,
    automatic: bool,
) -> Result<(), TaskError> {
    let st = &ctx.st;
    let refused = |why: &str| TaskError::Final(why.to_owned());
    let media = media.ok_or_else(|| refused("media root folder not set"))?;
    let dirs = media
        .dirs("no root")
        .map_err(|_| refused("media root folder not set"))?;
    let file: FileRow = files::file_by_id(&st.db, source.media_file_id.unwrap_or(0))
        .await?
        .ok_or_else(|| refused("media file is gone"))?;
    let video = dirs.l.join(
        crate::ingest::fsx::safe_rel(&file.relative_path)
            .ok_or_else(|| refused("media file path is invalid"))?,
    );
    let info: MediaInfo = file
        .stream_info
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| refused("No probe data for this file; rescan the media first"))?;
    // No feature at all is an engine that is away: the submit below says so and is retried.
    let features = st.engine.engine_features();
    if !features.is_empty() && !features.iter().any(|f| f == "subtitle-ocr") {
        return Err(refused("The engine has no subtitle-ocr feature"));
    }
    let lang = (source.language.len() == 2
        && source.language.bytes().all(|b| b.is_ascii_alphabetic()))
    .then(|| source.language.to_lowercase());
    let req = JobRequest {
        kind: JobKind::SubtitleOcr {
            info,
            stream_index: u32::try_from(source.stream_index.unwrap_or(0)).unwrap_or(0),
            language: lang,
        },
        media: MediaRef {
            media_file_id: u32::try_from(file.id).unwrap_or(0),
            path: video.to_string_lossy().into_owned(),
        },
        priority: Some(if automatic {
            JobPriority::Low
        } else {
            JobPriority::High
        }),
        force: false,
    };
    let srt = match st.engine.run_job(&req, Some(engine_progress(ctx))).await? {
        JobResult::SubtitleOcr { srt } => srt,
        _ => return Err(refused("engine job answered another kind")),
    };
    attach(
        st,
        &Attach {
            placeholder,
            file: file.id,
            provider: "ocr",
            stream: source.stream_index.unwrap_or(0),
            language: &source.language,
            forced: source.forced,
            hearing_impaired: source.hearing_impaired,
        },
        &srt,
    )
    .await
    .map_err(TaskError::Final)
}

pub(super) struct Attach<'a> {
    pub placeholder: i32,
    pub file: i32,
    pub provider: &'a str,
    pub stream: i32,
    pub language: &'a str,
    pub forced: bool,
    pub hearing_impaired: bool,
}

/// Writes the cleaned SRT beside the video and completes the placeholder (files rule 26).
pub(super) async fn attach(st: &AppState, a: &Attach<'_>, srt: &str) -> Result<(), String> {
    let sql = |e: sqlx::Error| e.to_string();
    let opts = clean_options(st, true).await.map_err(|e| e.text())?;
    let cleaned = clean_subtitle(srt, &opts);
    if cleaned.trim().is_empty() {
        return Err("the generated subtitle is empty".into());
    }
    let hi = a.hearing_impaired && !opts.remove_hi_tags;
    let suffix = sidecar_lang_suffix(a.language, a.forced, hi);
    let _moves = st.folder_moves.read().await;
    let (dirs, file) = files::fresh_dirs(&st.db, a.file, "no root")
        .await
        .map_err(|e| e.text())?;
    // An extracted track is an ordinary sidecar: no generator tag in its name.
    let rel = match a.provider {
        "disk" => dirs.write_sidecar(&file.relative_path, &suffix, ".srt", cleaned.as_bytes()),
        tag => dirs.write_sidecar_generated(&file.relative_path, &suffix, tag, cleaned.as_bytes()),
    }
    .map_err(|e| e.text())?;
    // One statement; no row back means the placeholder was deleted, so the file goes too.
    let attached: Option<i32> = sqlx::query_scalar(
        r#"UPDATE subtitle_files SET "filePath" = $2, "hearingImpaired" = $3, language = $4, status = 'downloaded'
           WHERE id = $1 RETURNING id"#,
    )
    .bind(a.placeholder)
    .bind(&rel)
    .bind(hi)
    .bind(a.language)
    .fetch_optional(&st.db)
    .await
    .map_err(sql)?;
    if attached.is_none() {
        let _ = dirs.unlink(&rel);
        return Err("the subtitle was removed during the run".into());
    }
    tracing::info!("{} end (ok) - sub #{} -> {rel}", a.provider, a.placeholder);
    drop_superseded(st, a).await;
    Ok(())
}

/// Deletes the earlier rows of the same generator and track once a run attached its file (files rule 26).
async fn drop_superseded(st: &AppState, a: &Attach<'_>) {
    let placeholder = a.placeholder;
    let older: Vec<i32> = match sqlx::query_scalar(
        r#"SELECT id FROM subtitle_files WHERE "mediaFileId" = $1 AND "providerType"::text = $4
           AND "sourceStreamIndex" = $2 AND id < $3"#,
    )
    .bind(a.file)
    .bind(a.stream)
    .bind(placeholder)
    .bind(a.provider)
    .fetch_all(&st.db)
    .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!("Earlier rows of subtitle #{placeholder} not listed: {e}");
            return;
        }
    };
    for id in older {
        if let Err(e) = super::sidecars::delete_subtitle(st, id).await {
            tracing::warn!("Superseded subtitle #{id} not deleted: {}", e.text());
        }
    }
}

/// Starts a run on every track that has an OCR row and still has its image track (subtitles rule 49).
pub async fn rerun_all(st: &AppState) -> Result<usize, AppError> {
    let tracks: Vec<(i32, String)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (o."mediaFileId", o."sourceStreamIndex") e.id, o.language
           FROM subtitle_files o
           JOIN subtitle_files e ON e."mediaFileId" = o."mediaFileId"
             AND e."providerType" = 'embedded' AND e."streamIndex" = o."sourceStreamIndex"
           WHERE o."providerType" = 'ocr'
           ORDER BY o."mediaFileId", o."sourceStreamIndex", o.id DESC"#,
    )
    .fetch_all(&st.db)
    .await?;
    let mut started = 0;
    for (source, language) in tracks {
        match start(st, source, Some(&language), true).await {
            Ok(_) => started += 1,
            Err(e) => tracing::info!("OCR rerun of subtitle #{source} not started: {}", e.text()),
        }
    }
    Ok(started)
}
