//! Podcast ingest (`docs/spec/podcasts.md`): the audio files of a show, each paired to the episode it
//! is, by title, or kept as an episode of its own.
use super::{
    Turned,
    books::{KnownFile, Placed, Registered, Registration},
    library::file_name,
    music::{
        format_of, separators_of,
        tags::strip_lyrics,
        tags::{Separators, TrackTags},
    },
    probe,
    rescan::{PROBE_VERSION, mtime_ms},
};
use crate::{
    media::items::{edition_of, lock_versions},
    state::AppState,
};
use fliks_domain::media::family::Family;
use sqlx::PgConnection;
use std::path::{Path, PathBuf};

fn stem(rel: &str) -> &str {
    let name = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// Lowercase letters and digits only: what two spellings of a title share.
pub(crate) fn flat(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Inserts or updates the rows of `files`, then pairs each new one to an episode without a file; `item` is
/// the episode the first of them is.
pub async fn register(
    st: &AppState,
    media: i32,
    files: &[Placed],
    item: Option<i32>,
) -> Result<Registration, String> {
    let mut out = vec![];
    let mut conflicts = vec![];
    let mut fresh = vec![];
    for f in files {
        let name = file_name(&f.abs);
        let Some(format) = format_of(&name) else {
            continue;
        };
        let meta = match tokio::fs::metadata(&f.abs).await {
            Ok(m) => m,
            Err(e) => {
                conflicts.push(Turned::new(&name, e));
                continue;
            }
        };
        let p = match probe(st, &f.abs, false).await {
            Ok(p) => p,
            Err(e) => {
                conflicts.push(Turned::new(&name, e));
                continue;
            }
        };
        let id: Option<i32> = sqlx::query_scalar(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "streamInfo",
                 "mtimeMs", "probeVersion")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
               ON CONFLICT ("folderId", "relativePath") DO UPDATE
               SET size = EXCLUDED.size, quality = EXCLUDED.quality, "streamInfo" = EXCLUDED."streamInfo",
                   "mtimeMs" = EXCLUDED."mtimeMs", "probeVersion" = EXCLUDED."probeVersion"
               WHERE media_files."mediaId" = EXCLUDED."mediaId"
               RETURNING id"#,
        )
        .bind(media)
        .bind(f.folder_id)
        .bind(&f.rel)
        .bind(meta.len() as i64)
        .bind(&format)
        .bind(strip_lyrics(&p.info))
        .bind(mtime_ms(&meta))
        .bind(PROBE_VERSION)
        .fetch_optional(&st.db)
        .await
        .map_err(|e| e.to_string())?;
        let Some(id) = id else {
            conflicts.push(Turned::new(&name, "file already linked to another media"));
            continue;
        };
        fresh.push(id);
        out.push(Registered {
            file_id: id,
            rel: f.rel.clone(),
            family: Family::Audio,
            format,
        });
    }
    if out.is_empty() {
        return Ok(Registration {
            files: out,
            conflicts,
        });
    }
    lay_out(st, media, &fresh, item).await?;
    for r in &out {
        st.ingest.queue.enqueue(st, r.file_id).await;
    }
    st.ingest.settle.schedule(st, media).await;
    Ok(Registration {
        files: out,
        conflicts,
    })
}

struct Free {
    item: i32,
    flat: String,
    /// The flattened name of the enclosure file.
    enclosure: String,
}

/// The episodes of the show without a file, by their flattened title.
async fn free_episodes(c: &mut PgConnection, media: i32) -> sqlx::Result<Vec<Free>> {
    let rows: Vec<(i32, Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT i.id, i.title, e."enclosureUrl" FROM items i
           LEFT JOIN podcast_episodes e ON e."itemId" = i.id
           WHERE i."mediaId" = $1 AND NOT EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id)
           ORDER BY i."airDate" DESC NULLS LAST, i.id DESC"#,
    )
    .bind(media)
    .fetch_all(c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(item, t, url)| Free {
            item,
            flat: flat(&t.unwrap_or_default()),
            enclosure: flat(stem(
                url.as_deref()
                    .and_then(|u| u.split(['?', '#']).next())
                    .unwrap_or(""),
            )),
        })
        .collect())
}

/// Pairs each file without a part to its episode, else makes it an episode: the `item` named for the
/// first file, then the enclosure file name, the tag title and the title in the file name.
async fn lay_out(
    st: &AppState,
    media: i32,
    fresh: &[i32],
    mut item: Option<i32>,
) -> Result<(), String> {
    let seps: Separators = separators_of(st).await;
    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    lock_versions(&mut tx, media)
        .await
        .map_err(|e| e.to_string())?;
    let rows: Vec<(i32, String, Option<serde_json::Value>, Option<i64>)> = sqlx::query_as(
        r#"SELECT f.id, f."relativePath", f."streamInfo", f."mtimeMs" FROM media_files f
           WHERE f."mediaId" = $1 AND f.id = ANY($2)
             AND NOT EXISTS (SELECT 1 FROM item_parts p WHERE p."mediaFileId" = f.id) ORDER BY f.id"#,
    )
    .bind(media)
    .bind(fresh)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    let mut free = free_episodes(&mut tx, media)
        .await
        .map_err(|e| e.to_string())?;
    let mut edition = None;
    for (file, rel, info, mtime) in rows {
        let info = info
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_else(|| {
                serde_json::from_value(
                    serde_json::json!({"video": [], "audio": [], "subtitles": []}),
                )
                .expect("static")
            });
        let tags = TrackTags::read(&info, &seps, stem(&rel));
        let title = tags.title.clone().unwrap_or_else(|| stem(&rel).to_owned());
        let (by_tag, by_name) = (flat(&title), flat(stem(&rel)));
        let at = item
            .take()
            .and_then(|id| free.iter().position(|f| f.item == id))
            .or_else(|| {
                free.iter()
                    .position(|f| !f.enclosure.is_empty() && f.enclosure == by_name)
            })
            .or_else(|| {
                free.iter()
                    .position(|f| !f.flat.is_empty() && f.flat == by_tag)
            })
            .or_else(|| {
                free.iter()
                    .position(|f| f.flat.len() >= 4 && by_name.contains(&f.flat))
            });
        let seconds = tags.duration_ms.map(|ms| (ms / 1000).max(1));
        let item = match at {
            Some(i) => free.remove(i).item,
            None => {
                let ed = match edition {
                    Some(e) => e,
                    None => *edition.insert(
                        edition_of(&mut tx, media, Family::Audio)
                            .await
                            .map_err(|e| e.to_string())?,
                    ),
                };
                let item: i32 = sqlx::query_scalar(
                    r#"INSERT INTO items ("mediaId", "editionId", monitored, title, "airDate")
                       VALUES ($1, $2, false, $3, to_timestamp($4::float8 / 1000)::date) RETURNING id"#,
                )
                .bind(media)
                .bind(ed)
                .bind(&title)
                .bind(mtime.map(|m| m as f64))
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                sqlx::query(
                    r#"INSERT INTO podcast_episodes ("itemId", "mediaId", "publishedAt")
                       VALUES ($1, $2, to_timestamp($3::float8 / 1000))"#,
                )
                .bind(item)
                .bind(media)
                .bind(mtime.map(|m| m as f64))
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                item
            }
        };
        sqlx::query(
            r#"UPDATE podcast_episodes SET "durationSeconds" = COALESCE("durationSeconds", $2) WHERE "itemId" = $1"#,
        )
        .bind(item)
        .bind(seconds)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position)
               VALUES ($1, $2, $3, (SELECT COALESCE(max(version) + 1, 0) FROM item_parts WHERE "itemId" = $1), 0)"#,
        )
        .bind(item)
        .bind(file)
        .bind(media)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// A file changed on disk: its probe and its technical facts again.
pub async fn refresh(
    st: &AppState,
    media: i32,
    base: &Path,
    rows: &[&KnownFile],
) -> Result<i64, String> {
    let mut changed = 0;
    for r in rows {
        let abs: PathBuf = base.join(r.rel.replace('\\', "/"));
        let Ok(meta) = tokio::fs::metadata(&abs).await else {
            continue;
        };
        let mtime = mtime_ms(&meta);
        if r.size == meta.len() as i64
            && mtime.is_some()
            && r.mtime_ms == mtime
            && r.probe_version == Some(PROBE_VERSION)
        {
            continue;
        }
        let p = match probe(st, &abs, false).await {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("Rescan[podcast #{media}]: {} not probed: {e}", r.rel);
                continue;
            }
        };
        sqlx::query(
            r#"UPDATE media_files SET size = $2, "streamInfo" = $3, "mtimeMs" = $4, "probeVersion" = $5 WHERE id = $1"#,
        )
        .bind(r.id)
        .bind(meta.len() as i64)
        .bind(strip_lyrics(&p.info))
        .bind(mtime)
        .bind(PROBE_VERSION)
        .execute(&st.db)
        .await
        .map_err(|e| e.to_string())?;
        changed += 1;
    }
    Ok(changed)
}
