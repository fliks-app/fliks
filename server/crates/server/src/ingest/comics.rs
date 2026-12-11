//! Comic ingest (`docs/spec/comics.md`, ingest rules): files, the `image` edition, issues and parts of
//! a comic volume. One archive or PDF is one issue; a variant of a number is another version of it.
use super::{
    Turned,
    books::{Placed, Registered, Registration},
    library::file_name,
};
use crate::{
    comics::archive::{self, Error as ArchiveError},
    images::paths::Target,
    media::items::{edition_of, lock_versions},
    state::AppState,
    tasks::{self, NewTask, Origin, TaskCtx, TaskError},
};
use fliks_domain::{
    comics::{
        info::{self, ComicInfo},
        name,
    },
    media::family::Family,
};
use serde_json::Value;
use sqlx::PgPool;
use std::path::Path;
use tokio_util::sync::CancellationToken;

const FORMATS: [&str; 6] = ["cbz", "cb7", "cbr", "cbt", "epub", "pdf"];
/// The format of a comic file name: its extension when it is one of `FORMATS`.
pub fn format_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    FORMATS.into_iter().find(|f| *f == ext)
}

pub fn is_comic_file(name: &str) -> bool {
    format_of(name).is_some()
}

/// Pages of an archive; `None` for a PDF (not paged by the server) or an archive that cannot be read.
async fn count_pages(abs: &Path, format: &str) -> Option<i32> {
    if format == "pdf" {
        return None;
    }
    let p = abs.to_path_buf();
    crate::comics::blocking_ingest(move || archive::page_count(&p))
        .await?
        .ok()
        .and_then(|n| i32::try_from(n).ok())
}

/// A `ComicInfo.xml` read: ignored with a log when unusable.
fn parse_info(abs: &Path, xml: &[u8]) -> Option<ComicInfo> {
    info::parse(xml)
        .inspect_err(|e| tracing::warn!(file = %abs.display(), "ComicInfo.xml ignored: {e}"))
        .ok()
}

/// The `ComicInfo.xml` of an archive, else what an EPUB's package amounts to (`comics.md` rule 49).
fn info_of(abs: &Path, xml: Option<&[u8]>, opf: Option<&[u8]>) -> Option<ComicInfo> {
    xml.and_then(|x| parse_info(abs, x))
        .or_else(|| opf.map(|o| info::from_opf(&fliks_domain::books::opf::parse(o))))
}

/// Whether `abs` is an EPUB that carries text, which is no comic (`comics.md` rule 48).
pub(crate) async fn is_text_epub(abs: &Path) -> bool {
    let p = abs.to_path_buf();
    matches!(
        crate::comics::blocking_ingest(move || archive::page_count(&p)).await,
        Some(Err(ArchiveError::Unsupported("text epub")))
    )
}

/// The `ComicInfo.xml` of an archive: one bounded read, ignored with a log when absent or unusable.
pub(crate) async fn read_info(abs: &Path, format: &str) -> Option<ComicInfo> {
    if format == "pdf" {
        return None;
    }
    let p = abs.to_path_buf();
    let read = crate::comics::blocking_ingest(move || {
        Ok::<_, ArchiveError>((archive::info(&p)?, archive::opf(&p)?))
    })
    .await?;
    match read {
        Ok((xml, opf)) => info_of(abs, xml.as_deref(), opf.as_deref()),
        Err(e) => {
            tracing::warn!(file = %abs.display(), "ComicInfo.xml ignored: {e:?}");
            None
        }
    }
}

type Probed = (Option<i32>, Option<ComicInfo>, Option<Vec<u8>>);

/// An archive's page count and `ComicInfo.xml`, and its first page when `first` asks, from one read;
/// nothing for a PDF or an archive that cannot be read. `Err` is a text EPUB, which is no comic.
async fn probe(abs: &Path, format: &str, first: bool) -> Result<Probed, ()> {
    if format == "pdf" {
        return Ok((None, None, None));
    }
    let p = abs.to_path_buf();
    let read = match crate::comics::blocking_ingest(move || archive::probe(&p, first)).await {
        Some(Ok(read)) => read,
        Some(Err(ArchiveError::Unsupported("text epub"))) => return Err(()),
        Some(Err(e)) => {
            tracing::warn!(file = %abs.display(), "archive unreadable: {e:?}");
            return Ok((None, None, None));
        }
        None => return Ok((None, None, None)),
    };
    Ok((
        i32::try_from(read.pages).ok(),
        info_of(abs, read.info.as_deref(), read.opf.as_deref()),
        read.first,
    ))
}

struct Row {
    file: i32,
    rel: String,
    format: &'static str,
    pages: Option<i32>,
    info: Option<ComicInfo>,
}

/// Inserts or updates the rows of `files`, then makes an issue of each (rules 17-20).
pub async fn register(st: &AppState, media: i32, files: &[Placed]) -> Result<Registration, String> {
    let mut rows = vec![];
    let mut conflicts = vec![];
    let mut poster: Option<(f64, Vec<u8>)> = None;
    let wants_poster = !super::books::has_poster(&st.db, media).await;
    for f in files {
        let n = file_name(&f.abs);
        let Some(format) = format_of(&n) else {
            continue;
        };
        let meta = match tokio::fs::metadata(&f.abs).await {
            Ok(m) => m,
            Err(e) => {
                conflicts.push(Turned::new(&n, e));
                continue;
            }
        };
        let key = name::parse_path(&n)
            .sort
            .and_then(|s| s.parse().ok())
            .unwrap_or(f64::MAX);
        // Only a file that can beat the poster so far is read for its first page.
        let wants = wants_poster && poster.as_ref().is_none_or(|p| key < p.0);
        let Ok((pages, info, first)) = probe(&f.abs, format, wants).await else {
            conflicts.push(Turned::new(&n, "text EPUB, not a comic"));
            continue;
        };
        let Some(file) = sqlx::query_scalar!(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "mtimeMs")
               VALUES ($1, $2, $3, $4, $5, $6)
               ON CONFLICT ("folderId", "relativePath") DO UPDATE
               SET size = EXCLUDED.size, quality = EXCLUDED.quality, "mtimeMs" = EXCLUDED."mtimeMs"
               WHERE media_files."mediaId" = EXCLUDED."mediaId"
               RETURNING id"#,
            media,
            f.folder_id,
            f.rel,
            meta.len() as i64,
            format,
            super::rescan::mtime_ms(&meta)
        )
        .fetch_optional(&st.db)
        .await
        .map_err(|e| e.to_string())?
        else {
            conflicts.push(Turned::new(&n, "file already linked to another media"));
            continue;
        };
        if let Some(first) = first
            && let Some(jpeg) =
                crate::comics::blocking_ingest(move || crate::comics::poster_of(&first))
                    .await
                    .flatten()
        {
            poster = Some((key, jpeg));
        }
        rows.push(Row {
            file,
            rel: f.rel.replace('\\', "/"),
            format,
            pages,
            info,
        });
    }
    if !rows.is_empty() {
        lay_out(&st.db, media, &rows)
            .await
            .map_err(|e| e.to_string())?;
        if let Some((_, jpeg)) = poster {
            super::books::store_cover(st, media, &jpeg).await;
        }
        wake_covers(st, Origin::system());
    }
    Ok(Registration {
        files: rows
            .into_iter()
            .map(|r| Registered {
                file_id: r.file,
                rel: r.rel,
                family: Family::Image,
                format: r.format.to_owned(),
            })
            .collect(),
        conflicts,
    })
}

/// One issue per `(kind, sort)`: a file of a number the volume has joins that issue as a version.
async fn lay_out(db: &PgPool, media: i32, rows: &[Row]) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    lock_versions(&mut tx, media).await?;
    sqlx::query(
        r#"INSERT INTO comic_details ("mediaId") VALUES ($1) ON CONFLICT ("mediaId") DO NOTHING"#,
    )
    .bind(media)
    .execute(&mut *tx)
    .await?;
    let edition = edition_of(&mut tx, media, Family::Image).await?;
    for r in rows {
        let placed: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM item_parts WHERE "mediaFileId" = $1)"#,
        )
        .bind(r.file)
        .fetch_one(&mut *tx)
        .await?;
        if placed {
            continue;
        }
        let n = name::parse_path(r.rel.rsplit('/').next().unwrap_or(&r.rel));
        let n = info::resolve(&n, r.info.as_ref());
        let item: Option<i32> = sqlx::query_scalar(
            r#"SELECT "itemId" FROM comic_issues WHERE "mediaId" = $1 AND kind = $2
               AND CASE WHEN kind = 'special' OR $3::text IS NULL THEN label = $4
                        ELSE "sortNumber" = $3::text::numeric END
               ORDER BY "itemId" LIMIT 1"#,
        )
        .bind(media)
        .bind(n.kind)
        .bind(&n.sort)
        .bind(&n.label)
        .fetch_optional(&mut *tx)
        .await?;
        let item = match item {
            Some(i) => {
                sqlx::query(r#"UPDATE comic_issues SET "pageCount" = $2 WHERE "itemId" = $1"#)
                    .bind(i)
                    .bind(r.pages)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    r#"UPDATE items i SET
                         title = CASE WHEN 'title' = ANY(i."lockedFields") THEN i.title ELSE COALESCE(i.title, $2) END,
                         overview = CASE WHEN 'overview' = ANY(i."lockedFields") THEN i.overview ELSE COALESCE(i.overview, $3) END,
                         "airDate" = CASE WHEN 'airDate' = ANY(i."lockedFields") THEN i."airDate"
                           ELSE COALESCE(i."airDate", $4::text::date) END
                       WHERE i.id = $1"#,
                )
                .bind(i)
                .bind(&n.title)
                .bind(&n.summary)
                .bind(&n.release_date)
                .execute(&mut *tx)
                .await?;
                i
            }
            None => {
                let i: i32 = sqlx::query_scalar(
                    r#"INSERT INTO items ("mediaId", "editionId", monitored, title, overview, "airDate")
                       VALUES ($1, $2, true, $3, $4, $5::text::date) RETURNING id"#,
                )
                .bind(media)
                .bind(edition)
                .bind(&n.title)
                .bind(&n.summary)
                .bind(&n.release_date)
                .fetch_one(&mut *tx)
                .await?;
                sqlx::query(
                    r#"INSERT INTO comic_issues ("itemId", "mediaId", kind, "sortNumber", label, "pageCount")
                       VALUES ($1, $2, $3, COALESCE($4::text::numeric,
                         (SELECT GREATEST(COALESCE(max("sortNumber"), 0), 99999) + 1 FROM comic_issues
                          WHERE "mediaId" = $2 AND kind = $3)), $5, $6)"#,
                )
                .bind(i)
                .bind(media)
                .bind(n.kind)
                .bind(&n.sort)
                .bind(&n.label)
                .bind(r.pages)
                .execute(&mut *tx)
                .await?;
                i
            }
        };
        sqlx::query(
            r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position)
               VALUES ($1, $2, $3, (SELECT COALESCE(max(version) + 1, 0) FROM item_parts WHERE "itemId" = $1), 0)"#,
        )
        .bind(item)
        .bind(r.file)
        .bind(media)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        r#"UPDATE editions SET format = (SELECT CASE WHEN count(DISTINCT f.quality) = 1 THEN min(f.quality) END
             FROM item_parts p JOIN media_files f ON f.id = p."mediaFileId"
             JOIN items i ON i.id = p."itemId" WHERE i."editionId" = $1) WHERE id = $1"#,
    )
    .bind(edition)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Reads the page count again of the files whose size or mtime changed; the number updated.
pub async fn refresh(
    st: &AppState,
    base: &Path,
    rows: &[&super::books::KnownFile],
) -> Result<i64, String> {
    let mut updated = 0;
    for r in rows {
        let abs = base.join(r.rel.replace('\\', "/"));
        let Ok(meta) = tokio::fs::metadata(&abs).await else {
            continue;
        };
        let mtime = super::rescan::mtime_ms(&meta);
        if r.size == meta.len() as i64 && mtime.is_some() && r.mtime_ms == mtime {
            continue;
        }
        sqlx::query!(
            r#"UPDATE media_files SET size = $2, "mtimeMs" = $3 WHERE id = $1"#,
            r.id,
            meta.len() as i64,
            mtime
        )
        .execute(&st.db)
        .await
        .map_err(|e| e.to_string())?;
        if let Some(format) = format_of(&file_name(&abs)) {
            let pages = count_pages(&abs, format).await;
            sqlx::query(
                r#"UPDATE comic_issues SET "pageCount" = $2, "coverFileId" = NULL
                   WHERE "itemId" IN (SELECT p."itemId" FROM item_parts p WHERE p."mediaFileId" = $1
                     AND p.version = (SELECT max(version) FROM item_parts WHERE "itemId" = p."itemId"))"#,
            )
            .bind(r.id)
            .bind(pages)
            .execute(&st.db)
            .await
            .map_err(|e| e.to_string())?;
        }
        updated += 1;
    }
    if updated > 0 {
        wake_covers(st, Origin::system());
    }
    Ok(updated)
}

/// Asks for a cover pass; one already queued joins it and a request during a pass queues one more.
pub fn wake_covers(st: &AppState, origin: Origin) {
    let st = st.clone();
    tokio::spawn(async move {
        let new = NewTask::new("ComicCovers").origin(origin);
        if let Err(e) = tasks::enqueue(&st, new).await {
            tracing::warn!("ComicCovers: {e}");
        }
    });
}

/// The `ComicCovers` body (`comics.md` rule 46).
pub async fn covers_body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    covers_pass(&ctx.st, &ctx.cancel).await;
    Ok(None)
}

/// Page 0 of the issue's file as a JPEG; `None` for a PDF, a missing file or an unreadable archive.
async fn read_cover(st: &AppState, file: i32) -> Option<Vec<u8>> {
    let f = crate::stream::resolve_file(st, None, i64::from(file))
        .await
        .ok()?;
    if f.ext == ".pdf" {
        return None;
    }
    crate::comics::blocking_ingest(move || crate::comics::first_page_cover(&f.absolute))
        .await
        .flatten()
}

/// One pass over the issues whose current file was never read for a cover, a volume at a time.
pub async fn covers_pass(st: &AppState, cancel: &CancellationToken) {
    let rows: Vec<(i32, i32, i32, bool)> = sqlx::query_as(
        r#"SELECT ci."itemId", ci."mediaId", comic_part(ci."itemId", NULL),
                  'stillUrl' = ANY(i."lockedFields")
           FROM comic_issues ci JOIN items i ON i.id = ci."itemId"
           WHERE comic_part(ci."itemId", NULL) IS DISTINCT FROM ci."coverFileId"
             AND comic_part(ci."itemId", NULL) IS NOT NULL
           ORDER BY ci."mediaId", ci."itemId""#,
    )
    .fetch_all(&st.db)
    .await
    .unwrap_or_else(|e| {
        tracing::warn!("ComicCovers: {e}");
        vec![]
    });
    let mut volume = None;
    for (item, media, file, locked) in rows {
        if cancel.is_cancelled() {
            break;
        }
        if volume.is_some_and(|v| v != media) {
            announce(st, volume.take().unwrap_or_default()).await;
        }
        volume = Some(media);
        if !locked
            && let Some(jpeg) = read_cover(st, file).await
            && let Some(url) = st.images.store_bytes(jpeg, &Target::episode(item)).await
            && let Err(e) = sqlx::query(
                r#"UPDATE items SET "stillUrl" = $2 WHERE id = $1 AND NOT 'stillUrl' = ANY("lockedFields")"#,
            )
            .bind(item)
            .bind(url)
            .execute(&st.db)
            .await
        {
            tracing::warn!("ComicCovers[issue #{item}]: {e}");
            continue;
        }
        if let Err(e) =
            sqlx::query(r#"UPDATE comic_issues SET "coverFileId" = $2 WHERE "itemId" = $1"#)
                .bind(item)
                .bind(file)
                .execute(&st.db)
                .await
        {
            tracing::warn!("ComicCovers[issue #{item}]: {e}");
        }
    }
    if let Some(v) = volume {
        announce(st, v).await;
    }
}

/// The clients of a volume whose covers changed reload.
async fn announce(st: &AppState, media: i32) {
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM media WHERE id = $1")
        .bind(media)
        .fetch_optional(&st.db)
        .await
        .ok()
        .flatten();
    if let Some(title) = title {
        st.hub.emit_scoped(
            crate::events::Scope::Media(media),
            crate::events::SseEvent::MetadataRefreshed {
                media_id: i64::from(media),
                title,
                manual: false,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_formats() {
        assert_eq!(format_of("A 1.CBR"), Some("cbr"));
        assert_eq!(format_of("a.cb7"), Some("cb7"));
        assert_eq!(format_of("a.cbt"), Some("cbt"));
        assert_eq!(format_of("a.EPUB"), Some("epub"));
        assert_eq!(format_of("a.mobi"), None);
        assert_eq!(format_of("cbz"), None);
    }
}
