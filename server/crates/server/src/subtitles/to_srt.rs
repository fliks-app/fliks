//! An embedded text track written beside the video as SRT (`subtitle-files.md` rule 27c).
use super::{
    events, files,
    model::{self, New},
    ocr::{self, Attach, Finish, Placeholder},
    sync::subject_of,
    translate::load_source_srt,
};
use crate::{
    http::AppError,
    state::AppState,
    tasks::{self, NewTask, Origin, TaskCtx, TaskError, band},
};
use fliks_domain::subtitle_flags::IMAGE_BASED_CODECS;
use serde_json::{Value, json};

pub const KIND: &str = "SubtitleToSrt";

/// Starts the extraction: the PROCESSING placeholder is returned (and listed), the task does the work.
pub async fn start(st: &AppState, subtitle_id: i32, user: Option<i32>) -> Result<Value, AppError> {
    let source = model::by_id(&st.db, subtitle_id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Subtitle #{subtitle_id} not found")))?;
    if source
        .codec
        .as_deref()
        .is_some_and(|c| IMAGE_BASED_CODECS.contains(&c))
    {
        return Err(AppError::bad_request("errors.subtitle_needs_ocr"));
    }
    let (Some(stream), "embedded") = (source.stream_index, source.provider_type.as_str()) else {
        return Err(AppError::bad_request(
            "Only embedded subtitles can be extracted",
        ));
    };
    let Some(file_id) = source.media_file_id else {
        return Err(AppError::not_found(format!(
            "Subtitle #{subtitle_id} not found"
        )));
    };
    let converted: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM subtitle_files WHERE "mediaFileId" = $1
           AND "providerType"::text = 'disk' AND "sourceStreamIndex" = $2 AND status::text NOT IN ('processing', 'failed'))"#,
    )
    .bind(file_id)
    .bind(stream)
    .fetch_one(&st.db)
    .await?;
    // A second run would replace the earlier SRT and lose the user's corrections.
    if converted {
        return Err(AppError::conflict("errors.subtitle_already_converted"));
    }
    let media_id = source.media_id;
    let new = New {
        media_id,
        media_file_id: file_id,
        episode_id: source.episode_id,
        language: source.language.clone(),
        forced: source.forced,
        hearing_impaired: source.hearing_impaired,
        provider_type: "disk".into(),
        status: "processing".into(),
        codec: Some("subrip".into()),
        score: 100,
        synced: true,
        source_stream_index: Some(stream),
        ..New::default()
    };
    let key = json!({"fileId": file_id, "stream": stream});
    if tasks::is_active(st, KIND, &key)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
    {
        return Err(AppError::conflict("errors.already_running"));
    }
    let inserted = ocr::insert_placeholder(st, "disk", &new, stream).await?;
    events::list_changed(st, media_id).await;
    let payload = json!({
        "placeholder": inserted.id,
        "subtitleId": subtitle_id,
        "fileId": file_id,
        "stream": stream,
    });
    let subject = subject_of(st, media_id, Some(file_id), source.episode_id).await;
    let task = NewTask::new(KIND)
        .payload(payload)
        .media(media_id, Some(file_id))
        .subject(subject)
        .priority(band::USER)
        .origin(Origin::manual(user));
    if let Err(e) = tasks::enqueue(st, task).await {
        ocr::settle_failed(st, inserted.id, media_id, &e.to_string()).await;
        return Err(AppError::internal(e.to_string()));
    }
    Ok(new.saved_json(&inserted))
}

/// The `SubtitleToSrt` body: adopts the placeholder (a requeued run finds it failed or still processing).
pub async fn body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let id_of = |k: &str| {
        ctx.row.payload[k]
            .as_i64()
            .and_then(|i| i32::try_from(i).ok())
            .ok_or_else(|| TaskError::Failed(format!("payload has no {k}")))
    };
    let (placeholder, source_id) = (id_of("placeholder")?, id_of("subtitleId")?);
    let (media_id, file_id) = (ctx.row.media_id.unwrap_or_default(), ctx.row.media_file_id);
    let guard = Placeholder::new(st, placeholder, media_id);
    ocr::adopt(st, placeholder).await?;
    let media = files::load_media_of(&st.db, media_id, file_id)
        .await
        .ok()
        .flatten();
    let source = model::by_id(&st.db, source_id).await?;
    let result = match (&source, &media) {
        (None, _) => Err("the source subtitle is gone".to_owned()),
        (_, None) => Err("media root folder not set".to_owned()),
        (Some(source), Some(media)) => try_run(st, placeholder, source, media).await,
    };
    let finish = Finish {
        placeholder,
        media_id,
        language: source.as_ref().map_or("", |s| s.language.as_str()),
        provider: "disk",
        automatic: false,
        title: media.map(|m| m.title).unwrap_or_default(),
    };
    ocr::finish(st, &finish, result.clone()).await;
    guard.settled();
    result.map(|()| None).map_err(TaskError::Failed)
}

async fn try_run(
    st: &AppState,
    placeholder: i32,
    source: &model::Row,
    media: &files::MediaCtx,
) -> Result<(), String> {
    let dirs = media
        .dirs("no root")
        .map_err(|_| "media root folder not set".to_owned())?;
    let file = files::file_by_id(&st.db, source.media_file_id.unwrap_or(0))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("media file is gone")?;
    let video = dirs.l.join(
        crate::ingest::fsx::safe_rel(&file.relative_path).ok_or("media file path is invalid")?,
    );
    let srt = load_source_srt(st, &dirs, source, &file, &video).await?;
    ocr::attach(
        st,
        &Attach {
            placeholder,
            file: file.id,
            provider: "disk",
            stream: source.stream_index.unwrap_or(0),
            language: &source.language,
            forced: source.forced,
            hearing_impaired: source.hearing_impaired,
        },
        &srt,
    )
    .await
}
