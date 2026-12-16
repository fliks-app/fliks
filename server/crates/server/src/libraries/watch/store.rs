//! What the watcher reads from the database: the library's watch settings, its actor and the linked files.
use crate::{
    http::auth::Authed,
    libraries::{Folder, accessible_library_ids, order::Stored},
    state::AppState,
};
use fliks_domain::{
    acl::{Action, Subject},
    media::kind::MediaKind,
};

pub struct Lib {
    pub id: i32,
    pub types: Vec<MediaKind>,
    pub order: crate::libraries::order::ProviderOrder,
    pub mode: String,
    pub poll_seconds: i32,
    pub settle_seconds: i32,
    pub user_id: Option<i32>,
    pub folders: Vec<Folder>,
}

pub async fn library(st: &AppState, id: i32) -> sqlx::Result<Option<Lib>> {
    let Some(r) = sqlx::query!(
        r#"SELECT "mediaTypes" AS types, "providerOrder" AS "order: Stored", "watchMode" AS mode,
                  "watchPollSeconds" AS poll, "watchSettleSeconds" AS settle, "watchUserId" AS user_id
           FROM libraries WHERE id = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await?
    else {
        return Ok(None);
    };
    let folders = sqlx::query!(
        r#"SELECT id, path FROM library_folders WHERE "libraryId" = $1 ORDER BY position, id"#,
        id
    )
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .map(|f| Folder {
        id: f.id,
        path: f.path,
    })
    .collect();
    Ok(Some(Lib {
        id,
        types: serde_json::from_value::<Vec<String>>(r.types)
            .unwrap_or_default()
            .iter()
            .filter_map(|t| MediaKind::parse(t))
            .collect(),
        order: r.order.0,
        mode: r.mode,
        poll_seconds: r.poll,
        settle_seconds: r.settle,
        user_id: r.user_id,
        folders,
    }))
}

pub const ACTOR_GONE: &str = "tasks.error.watch_actor_gone";
pub const ACTOR_RIGHTS: &str = "tasks.error.watch_actor_rights";

/// The user the library's watch imports run as, or why none can (the watch then waits in `attention`).
pub async fn actor(st: &AppState, lib: &Lib) -> sqlx::Result<Result<Authed, &'static str>> {
    let Some(user) = lib.user_id else {
        return Ok(Err(ACTOR_GONE));
    };
    let Some(a) = Authed::load(&st.db, user).await? else {
        return Ok(Err(ACTOR_GONE));
    };
    let allowed = a.perms.can(Action::Manage, &Subject::Settings)
        && accessible_library_ids(&st.db, &a).await?.contains(&lib.id);
    Ok(if allowed { Ok(a) } else { Err(ACTOR_RIGHTS) })
}

pub async fn title(st: &AppState, media: i32) -> sqlx::Result<Option<(String, MediaKind)>> {
    let r: Option<(String, String)> =
        sqlx::query_as(r#"SELECT title, type FROM media WHERE id = $1"#)
            .bind(media)
            .fetch_optional(&st.db)
            .await?;
    Ok(r.and_then(|(t, k)| Some((t, MediaKind::parse(&k)?))))
}

/// The files linked in a library folder that a walk of the library's kinds reaches, keyed by NFC path, as the
/// tracker compares them.
pub async fn linked(
    st: &AppState,
    folder: i32,
    types: &[MediaKind],
) -> sqlx::Result<super::track::Linked> {
    let rows: Vec<(i32, i32, String, i64, Option<i64>)> = sqlx::query_as(
        r#"SELECT id, "mediaId", "relativePath", size, "mtimeMs" FROM media_files WHERE "folderId" = $1"#,
    )
    .bind(folder)
    .fetch_all(&st.db)
    .await?;
    let files = rows
        .into_iter()
        .map(|(file_id, media_id, rel, size, mtime_ms)| {
            let rel = rel.replace('\\', "/");
            (rel, file_id, media_id, size, mtime_ms)
        })
        .filter(|r| crate::ingest::disk::is_listed(&r.0, types))
        .map(|(rel, file_id, media_id, size, mtime_ms)| {
            (
                super::snapshot::nfc(&rel),
                super::track::LinkedFile {
                    file_id,
                    media_id,
                    rel,
                    size,
                    mtime_ms,
                },
            )
        })
        .collect();
    Ok(super::track::Linked { files })
}

/// `(rel, size, mtimeMs)` of the files a failed or incomplete watch import named, for the boot comparison.
pub async fn failed_history(st: &AppState, folder: i32) -> sqlx::Result<Vec<(String, u64, i64)>> {
    let rows: Vec<serde_json::Value> = sqlx::query_scalar(
        r#"SELECT payload -> 'watch' -> 'files' FROM tasks
           WHERE kind = 'LibraryTitle' AND "originKind" = 'watch'
             AND (state = 'failed' OR (state = 'skipped' AND error ->> 'key' = 'tasks.skipped.incomplete'))
             AND "endedAt" > now() - interval '1 day'
             AND (payload -> 'watch' ->> 'folderId')::int = $1"#,
    )
    .bind(folder)
    .fetch_all(&st.db)
    .await?;
    Ok(rows
        .iter()
        .flat_map(|v| v.as_array().into_iter().flatten())
        .filter_map(|f| {
            Some((
                f["rel"].as_str()?.to_owned(),
                f["size"].as_u64()?,
                f["mtimeMs"].as_i64()?,
            ))
        })
        .collect())
}

/// `(media id, title)` of media, for the held removals the status route lists.
pub async fn titles(st: &AppState, ids: &[i32]) -> sqlx::Result<Vec<(i32, String)>> {
    sqlx::query_as("SELECT id, title FROM media WHERE id = ANY($1) ORDER BY title, id")
        .bind(ids)
        .fetch_all(&st.db)
        .await
}

/// The media whose own folder is gone from `root`: a media folder name that is not on disk.
pub async fn folder_names(st: &AppState, ids: &[i32]) -> sqlx::Result<Vec<(i32, String)>> {
    sqlx::query_as(r#"SELECT id, COALESCE("folderName", '') FROM media WHERE id = ANY($1)"#)
        .bind(ids)
        .fetch_all(&st.db)
        .await
}

/// Whether a file of another media already sits directly in `dir` of the folder.
pub async fn dir_taken(st: &AppState, media: i32, folder: i32, dir: &str) -> sqlx::Result<bool> {
    // The root holds the paths with no `/`; a directory the paths `dir/name`.
    let (like, skip) = match dir {
        "" => ("%".to_owned(), 1),
        d => (
            format!("{}/%", crate::db::like_escape(d)),
            d.chars().count() as i32 + 2,
        ),
    };
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_files f WHERE f."folderId" = $2 AND f."mediaId" <> $1
             AND f."relativePath" LIKE $3 AND position('/' IN substr(f."relativePath", $4)) = 0)"#,
    )
    .bind(media)
    .bind(folder)
    .bind(like)
    .bind(skip)
    .fetch_one(&st.db)
    .await
}

/// Whether another media of the same library already has `folder` as its folder name.
pub async fn folder_taken(st: &AppState, media: i32, folder: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media m WHERE m."folderName" = $2 AND m.id <> $1
             AND m."libraryId" IS NOT DISTINCT FROM (SELECT "libraryId" FROM media WHERE id = $1))"#,
    )
    .bind(media)
    .bind(folder)
    .fetch_one(&st.db)
    .await
}
