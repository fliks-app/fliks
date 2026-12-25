//! Uploaded JPEGs (user avatars, party covers) stored as `<dataDir>/<dir>/<id>.jpg` and served by `GET /api/images/*`.
use super::store;
use crate::{http::AppError, paths::data_dir};
use axum::extract::{DefaultBodyLimit, Multipart, multipart::MultipartRejection};
use image::{ImageFormat, ImageReader};
use std::{fmt::Display, io::Cursor, path::PathBuf};

const MAX: usize = 5 * 1024 * 1024;

/// The route layer that admits a `MAX` file plus its multipart framing.
pub fn body_limit() -> DefaultBodyLimit {
    DefaultBodyLimit::max(MAX + 64 * 1024)
}

/// `None` for a name that is not one plain file stem (ids, tokens and `<id>-<hash>` stems pass).
fn path(dir: &str, name: impl Display, suffix: &str) -> Option<PathBuf> {
    let name = name.to_string();
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    plain.then(|| data_dir().join(dir).join(format!("{name}{suffix}")))
}

fn dest(dir: &str, name: impl Display, suffix: &str) -> Result<PathBuf, AppError> {
    path(dir, name, suffix).ok_or_else(|| AppError::bad_request("Invalid image name"))
}

fn upload_error(e: impl std::fmt::Display) -> AppError {
    tracing::warn!(error = %e, "image upload failed");
    AppError::bad_request("No image uploaded")
}

/// The `file` field of a multipart body: its part content type and its bytes, non-empty and at most `MAX`.
async fn read_file(
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(Option<String>, Vec<u8>), AppError> {
    let mut multipart = multipart.map_err(upload_error)?;
    let mut file: Option<(Option<String>, Vec<u8>)> = None;
    while let Some(mut field) = multipart.next_field().await.map_err(upload_error)? {
        if field.file_name().is_none() {
            continue;
        }
        let name = field.name().unwrap_or_default().to_owned();
        if name != "file" {
            return Err(AppError::bad_request(format!("Unexpected field - {name}")));
        }
        let mime = field.content_type().map(str::to_owned);
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(upload_error)? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX {
                return Err(AppError::payload_too_large("File too large"));
            }
        }
        file.get_or_insert((mime, bytes));
    }
    file.filter(|(_, b)| !b.is_empty())
        .ok_or_else(|| AppError::bad_request("No image uploaded"))
}

/// A file declared `image/jpeg`, kept as sent.
pub async fn read_jpeg(
    multipart: Result<Multipart, MultipartRejection>,
    what: &str,
) -> Result<Vec<u8>, AppError> {
    let (mime, bytes) = read_file(multipart).await?;
    if mime.as_deref() != Some("image/jpeg") {
        return Err(AppError::bad_request(format!(
            "{what} must be a JPEG image"
        )));
    }
    Ok(bytes)
}

/// A JPEG, PNG or WebP file told apart by its bytes, always re-encoded as an upright JPEG (metadata
/// dropped); anything else (SVG included) is refused.
pub async fn read_image(
    multipart: Result<Multipart, MultipartRejection>,
    what: &str,
) -> Result<Vec<u8>, AppError> {
    read_as(multipart, what, None).await
}

/// `read_image` re-encoded as a PNG, for a logo, scaled down to `max_side` when given.
pub async fn read_logo(
    multipart: Result<Multipart, MultipartRejection>,
    what: &str,
    max_side: Option<u32>,
) -> Result<Vec<u8>, AppError> {
    read_as(multipart, what, Some(max_side)).await
}

async fn read_as(
    multipart: Result<Multipart, MultipartRejection>,
    what: &str,
    png: Option<Option<u32>>,
) -> Result<Vec<u8>, AppError> {
    let (_, bytes) = read_file(multipart).await?;
    let out = tokio::task::spawn_blocking(move || {
        let format = ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.format());
        matches!(
            format,
            Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
        )
        .then(|| match png {
            Some(max_side) => store::to_png(&bytes, max_side),
            None => store::to_jpeg(&bytes),
        })
        .flatten()
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    out.ok_or_else(|| AppError::bad_request(format!("{what} must be a JPEG, PNG or WebP image")))
}

pub async fn write(dir: &str, name: impl Display, bytes: &[u8]) -> Result<(), AppError> {
    let dest = dest(dir, name, ".jpg")?;
    let io = |e: std::io::Error| AppError::internal(e.to_string());
    tokio::fs::create_dir_all(dest.parent().expect("image dir"))
        .await
        .map_err(io)?;
    tokio::fs::write(&dest, bytes).await.map_err(io)
}

pub async fn write_png(dir: &str, name: impl Display, bytes: &[u8]) -> Result<(), AppError> {
    let dest = dest(dir, name, ".png")?;
    let io = |e: std::io::Error| AppError::internal(e.to_string());
    tokio::fs::create_dir_all(dest.parent().expect("image dir"))
        .await
        .map_err(io)?;
    tokio::fs::write(&dest, bytes).await.map_err(io)
}

/// Every file of the image, whichever variants exist.
pub async fn remove(dir: &str, name: impl Display) {
    for suffix in [
        ".jpg",
        ".png",
        "-thumb.jpg",
        "-medium.jpg",
        "-large.jpg",
        ".src.json",
    ] {
        let Some(file) = path(dir, &name, suffix) else {
            return;
        };
        if let Err(e) = tokio::fs::remove_file(file).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(dir, %name, error = %e, "image file removal failed");
        }
    }
}
