//! `StreamingService.resolveFile` (spec rules 38-39): a media file row, the library ACL and the path rules.
use crate::access::share::Viewer;
use crate::{
    engine::resolve::lexical_resolve,
    http::{AppError, auth::Authed},
    ingest::fsx::locate,
    state::AppState,
};
pub use fliks_domain::burn_in::extname;
use fliks_domain::media::kind::MediaKind;
use fliks_engine_core::api::MediaInfo;
use std::path::{Path, PathBuf};

pub struct ResolvedFile {
    pub id: i32,
    pub relative_path: String,
    pub absolute: PathBuf,
    pub size: u64,
    /// Lower-cased with the dot (`.mkv`).
    pub ext: String,
    pub content_type: &'static str,
    pub info: Option<MediaInfo>,
    pub media_id: i32,
    pub episode_id: Option<i32>,
    /// The first item the file plays; `None` for a file no item plays.
    pub item_id: Option<i32>,
    pub media_title: Option<String>,
    pub media_type: Option<MediaKind>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    /// The folder root the file lives under, the base of its sidecars.
    pub root: PathBuf,
}

/// MIME type of an audio or text file by extension (with the dot); video carries none.
pub fn book_format(ext: &str) -> Option<&'static str> {
    if let Some(audio) = fliks_engine_core::item::audio_mime(ext.trim_start_matches('.')) {
        return Some(audio);
    }
    Some(match ext {
        ".epub" => "application/epub+zip",
        ".pdf" => "application/pdf",
        ".azw3" => "application/vnd.amazon.ebook",
        ".mobi" => "application/x-mobipocket-ebook",
        ".fb2" => "application/x-fictionbook+xml",
        ".cbz" => "application/vnd.comicbook+zip",
        ".cb7" => "application/x-cb7",
        ".cbr" => "application/vnd.comicbook-rar",
        ".cbt" => "application/x-cbt",
        _ => return None,
    })
}

fn content_type(ext: &str) -> &'static str {
    match ext {
        ".mp4" | ".m4v" => "video/mp4",
        ".webm" => "video/webm",
        ".mkv" => "video/x-matroska",
        ".avi" => "video/x-msvideo",
        ".mov" => "video/quicktime",
        ".ts" | ".m2ts" | ".mts" => "video/mp2t",
        ".mpg" | ".mpeg" => "video/mpeg",
        ".ogm" => "video/ogg",
        _ => book_format(ext).unwrap_or("application/octet-stream"),
    }
}

/// [`resolve_file`] for whoever plays; a share is told nothing but "not found".
/// A share's bound file is the caller's to check: an item bound to its first part opens the others.
pub async fn resolve_for(
    st: &AppState,
    viewer: &Viewer,
    id: i64,
) -> Result<ResolvedFile, AppError> {
    let Viewer::Share(s) = viewer else {
        return resolve_file(st, viewer.user(), id).await;
    };
    let missing = || AppError::not_found(format!("MediaFile #{id} not found"));
    let file = i32::try_from(id).map_err(|_| missing())?;
    if !s.share.covers_file(&st.db, file).await? {
        return Err(missing());
    }
    resolve_file(st, None, id).await.map_err(|e| {
        if e.status().is_client_error() {
            missing()
        } else {
            e
        }
    })
}

/// The ACL is skipped for internal callers (`user` absent); a denial reads like a missing file.
pub async fn resolve_file(
    st: &AppState,
    user: Option<&Authed>,
    id: i64,
) -> Result<ResolvedFile, AppError> {
    let missing = || AppError::not_found(format!("MediaFile #{id} not found"));
    let row = match i32::try_from(id) {
        Ok(id) => sqlx::query!(
            r#"SELECT mf.id AS "id!", mf."relativePath" AS "relative_path!", mf."streamInfo" AS stream_info,
                      mf."mediaId" AS media_id,
                      (SELECT fi."episodeId" FROM media_file_items fi WHERE fi."mediaFileId" = mf.id) AS episode_id,
                      (SELECT fi."itemId" FROM media_file_items fi WHERE fi."mediaFileId" = mf.id) AS item_id,
                      m.title AS "title?", m."type" AS "media_type?",
                      m."posterUrl" AS poster_url, m."fanartUrl" AS fanart_url,
                      lf.path AS folder_path
               FROM media_files mf
               LEFT JOIN media m ON m.id = mf."mediaId"
               JOIN library_folders lf ON lf.id = mf."folderId"
               WHERE mf.id = $1"#,
            id
        )
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(missing)?,
        Err(_) => return Err(missing()),
    };
    if let Some(a) = user {
        let vis = crate::libraries::visibility(&st.db, a).await?;
        crate::libraries::assert_file_accessible(&st.db, row.id, &vis).await?;
    }
    let invalid = || AppError::not_found("Invalid file path");
    let absolute = locate(&row.folder_path, &row.relative_path).ok_or_else(invalid)?;
    let meta = tokio::fs::metadata(&absolute).await.map_err(|_| {
        AppError::not_found(format!("File not found on disk: {}", absolute.display()))
    })?;
    let real = crate::ingest::fsx::contained(&row.folder_path, absolute.clone())
        .await
        .ok_or_else(invalid)?;
    let root = lexical_resolve(Path::new(&row.folder_path), "");
    let ext = extname(&row.relative_path);
    let info = row.stream_info.and_then(|v| {
        serde_json::from_value::<MediaInfo>(v)
            .map_err(|e| tracing::warn!("file #{id}: stream info unreadable: {e}"))
            .ok()
    });
    Ok(ResolvedFile {
        id: id as i32,
        relative_path: row.relative_path.clone(),
        absolute: real,
        size: meta.len(),
        content_type: content_type(&ext),
        ext,
        info,
        media_id: row.media_id,
        episode_id: row.episode_id,
        item_id: row.item_id,
        media_title: row.title,
        media_type: row.media_type.as_deref().map(crate::db::kind).transpose()?,
        poster_url: row.poster_url,
        fanart_url: row.fanart_url,
        root,
    })
}
