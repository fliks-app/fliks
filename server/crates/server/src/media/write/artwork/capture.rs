//! Pictures read from a library file through the engine: its embedded one and a captured frame.
use crate::{ingest::post_import::file_path, state::AppState};
use fliks_engine_core::api::{JobPriority, MediaInfo, MediaRef};

async fn file(st: &AppState, id: i32) -> Result<(MediaRef, MediaInfo), String> {
    let (path, info) = file_path(st, id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("The file is not readable")?;
    let info = info.ok_or("The file is not probed")?;
    let media = MediaRef {
        media_file_id: id as u32,
        path: path.to_string_lossy().into_owned(),
    };
    Ok((media, info))
}

/// The picture embedded in file `id`; `None` when the engine cannot read one.
pub(crate) async fn embedded(
    st: &AppState,
    id: i32,
    priority: JobPriority,
) -> Result<Option<Vec<u8>>, String> {
    let (media, info) = file(st, id).await?;
    let Some(family) = info.family() else {
        return Ok(None);
    };
    if !st.engine.job_applies("Cover", family).await {
        return Ok(None);
    }
    st.engine
        .embedded_cover(media, info, priority)
        .await
        .map_err(|e| e.to_string())
}

/// Whether the engine can capture frames.
pub(crate) fn can_frame(st: &AppState) -> bool {
    st.engine.engine_features().iter().any(|f| f == "still")
}

/// A tenth of the duration, 10 s when it is unknown.
fn default_at(info: &MediaInfo) -> f64 {
    info.duration_seconds
        .filter(|d| *d > 0.0)
        .map_or(10.0, |d| d * 0.1)
}

/// A frame of file `id` at `at` seconds, else at the default position.
pub(crate) async fn frame(
    st: &AppState,
    id: i32,
    at: Option<f64>,
    priority: JobPriority,
) -> Result<Vec<u8>, String> {
    if !can_frame(st) {
        return Err("The engine cannot capture frames".to_owned());
    }
    let (media, info) = file(st, id).await?;
    let at = at.unwrap_or_else(|| default_at(&info));
    st.engine
        .still(media, info, at, priority)
        .await
        .map_err(|e| e.to_string())
}
