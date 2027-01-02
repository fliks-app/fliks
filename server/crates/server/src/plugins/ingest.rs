//! `library.ingest` (`plugins.md` rule 32): every path under a granted root, then the S5 ingest.
use super::imports::host_err;
use super::runtime::{HostError, fliks::plugin::types as t};
use super::units;
use crate::ingest::{books, comics, library, transfer::Method};
use crate::state::AppState;
use fliks_domain::language::parse_language_code;
use fliks_domain::media::{family::Family, kind::MediaKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// `realpath` of `raw`, which must sit under the `realpath` of one of `roots`.
pub fn contained(raw: &str, roots: &[String]) -> Result<PathBuf, HostError> {
    let real = dunce::canonicalize(raw).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            host_err(
                "ERR_NOT_FOUND",
                format!("library.ingest: \"{raw}\" does not exist"),
            )
        } else {
            host_err("ERR", format!("library.ingest: \"{raw}\": {e}"))
        }
    })?;
    let inside = roots
        .iter()
        .filter_map(|r| dunce::canonicalize(r).ok())
        .any(|root| real.starts_with(&root));
    if inside {
        Ok(real)
    } else {
        Err(host_err(
            "ERR_DENIED",
            format!("library.ingest: \"{raw}\" is outside every configured ingest root"),
        ))
    }
}

/// A file the guest named `/data/<rel>`: opened beneath the plugin's data dir (a path or symlink
/// leading out is refused whatever the guest does meanwhile), checked on the open handle and copied
/// to `dest`, which the guest cannot reach. Returns the copy and `<rel>`.
fn stage_from_data(raw: &str, data: &Path, dest: &Path) -> Result<(PathBuf, String), HostError> {
    use cap_std::{ambient_authority, fs::Dir};
    let rel = raw.strip_prefix("/data/").unwrap_or_default();
    let denied = || {
        host_err(
            "ERR_DENIED",
            format!("library.ingest: \"{raw}\" is outside the plugin data dir"),
        )
    };
    if rel
        .split('/')
        .any(|s| s.is_empty() || s == "." || s == ".." || s.contains('\\'))
    {
        return Err(denied());
    }
    let io = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => host_err(
            "ERR_NOT_FOUND",
            format!("library.ingest: \"{raw}\" does not exist"),
        ),
        std::io::ErrorKind::PermissionDenied => denied(),
        _ => host_err("ERR", format!("library.ingest: \"{raw}\": {e}")),
    };
    let dir = Dir::open_ambient_dir(data, ambient_authority()).map_err(io)?;
    if dir.symlink_metadata(rel).map_err(io)?.is_symlink() {
        return Err(denied());
    }
    let mut src = dir.open(rel).map_err(io)?.into_std();
    if !src.metadata().map_err(io)?.is_file() {
        return Err(host_err(
            "ERR_VALIDATION",
            format!("library.ingest: \"{raw}\" is not a regular file"),
        ));
    }
    if crate::ingest::fsx::is_sparse(&src) {
        return Err(host_err(
            "ERR_VALIDATION",
            format!("library.ingest: \"{raw}\" is a sparse file"),
        ));
    }
    std::fs::create_dir_all(dest).map_err(io)?;
    let out = dest.join(rel.rsplit('/').next().unwrap_or(rel));
    let mut copy = std::fs::File::create_new(&out).map_err(io)?;
    std::io::copy(&mut src, &mut copy).map_err(io)?;
    Ok((out, rel.to_owned()))
}

/// The scratch copies of one call, removed whatever the outcome.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The key of a call without a reference: stable across restarts, since a replayed call must find its row.
pub(crate) fn paths_hash(paths: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for p in paths {
        h.update(p.as_bytes());
        h.update([0]);
    }
    crate::hex(&h.finalize()[..8])
}

/// A plugin's import call as an `Import` task, answered from its stored result at the end of its body (D17);
/// a retried call joins the active one, and a call joining late reads the same result.
pub async fn call(
    st: &AppState,
    plugin: &str,
    runtime_dir: &Path,
    r: t::IngestRequest,
    item_id: Option<u32>,
    origin: t::IngestOrigin,
) -> Result<t::IngestResult, HostError> {
    use crate::tasks::{self, NewTask, Origin, OriginKind};
    use serde_json::json;
    let family = Family::from(r.family);
    let key = match &origin.ref_ {
        Some(rf) => format!("import:{plugin}:{rf}:{family}"),
        None => {
            let lang = r.language.as_deref().unwrap_or_default();
            let hash = paths_hash(&r.paths);
            format!("import:{plugin}:{}:{family}:{lang}:{hash}", r.media_id)
        }
    };
    let payload = json!({
        "source": "plugin", "pluginId": plugin, "key": key,
        "lane": format!("import:media:{}", r.media_id),
        "runtimeDir": runtime_dir, "itemId": item_id,
        "request": {
            "mediaId": r.media_id, "family": family.to_string(), "language": r.language,
            "paths": r.paths, "fallbackQuality": r.fallback_quality, "sourceLabel": r.source_label,
            "transfer": match r.transfer {
                t::TransferMode::Copy => "copy",
                t::TransferMode::Move => "move",
                t::TransferMode::Link => "link",
            },
        },
    });
    let reference = json!({
        "pluginId": plugin, "ref": origin.ref_, "client": origin.client,
        "clientItemId": origin.client_item_id,
    });
    let new = NewTask::new("Import")
        .media(r.media_id as i32, None)
        .subject(json!({"title": r.source_label, "mediaId": r.media_id}))
        .origin(Origin::new(OriginKind::Download).with_ref(reference))
        .payload(payload);
    let queued = tasks::enqueue(st, new)
        .await
        .map_err(|e| host_err("ERR", e.to_string()))?;
    if !queued.joined {
        link_replayed(st, &key, queued.id)
            .await
            .map_err(|e| host_err("ERR", e.to_string()))?;
    }
    let row = body_over(st, queued.id).await?;
    outcome_of(row.result.as_ref())
}

/// D13: an import a restart failed, now replayed by the plugin under the same key, points at its replay.
pub(crate) async fn link_replayed(st: &AppState, key: &str, replay: i64) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE tasks SET "retriedBy" = $2
           WHERE "dedupeKey" = $1 AND kind = 'Import' AND state = 'failed' AND "retriedBy" IS NULL
             AND error->>'key' = 'system.command_interrupted'"#,
    )
    .bind(key)
    .bind(replay)
    .execute(&st.db)
    .await
    .map(|_| ())
}

/// The import row once its own body is over (its follow-ups may still run) or it ended.
pub(crate) async fn body_over(st: &AppState, id: i64) -> Result<crate::tasks::TaskRow, HostError> {
    let mut ended = st.tasks.subscribe();
    loop {
        let row = crate::tasks::store::get(&st.db, id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| host_err("ERR", "library.ingest: the import is gone"))?;
        if !row.state.is_active() || row.phase.as_deref() == Some("children") {
            return Ok(row);
        }
        tokio::select! {
            _ = ended.recv() => {}
            () = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
        }
    }
}

pub(crate) fn outcome_of(result: Option<&serde_json::Value>) -> Result<t::IngestResult, HostError> {
    let Some(r) = result else {
        return Err(host_err(
            "ERR",
            "library.ingest: the import was interrupted by a restart",
        ));
    };
    if let Some(e) = r.get("error") {
        return Err(host_err(
            e["code"].as_str().unwrap_or("ERR"),
            e["message"].as_str().unwrap_or_default(),
        ));
    }
    result_from_json(&r["ingest"])
        .ok_or_else(|| host_err("ERR", "library.ingest: unreadable result"))
}

pub(crate) fn result_to_json(r: &t::IngestResult) -> serde_json::Value {
    use serde_json::json;
    json!({
        "imported": r.imported.iter().map(|i| json!({
            "mediaFileId": i.media_file_id, "relativePath": i.relative_path, "quality": i.quality,
            "editionId": i.edition_id, "itemIds": i.item_ids,
        })).collect::<Vec<_>>(),
        "alreadyPresent": r.already_present,
        "refused": r.refused.iter().map(|f| json!({
            "file": f.file, "reason": f.reason,
            "class": match f.class {
                t::RefusalClass::Release => "release",
                t::RefusalClass::Library => "library",
                t::RefusalClass::Retry => "retry",
            },
        })).collect::<Vec<_>>(),
        "unit": r.unit.as_ref().map(|u| json!({
            "group": u.group, "number": u.number, "endNumber": u.end_number,
            "label": u.label, "absolute": u.absolute,
        })),
    })
}

fn result_from_json(v: &serde_json::Value) -> Option<t::IngestResult> {
    let strings = |k: &str| -> Option<Vec<String>> {
        v[k].as_array()?
            .iter()
            .map(|s| s.as_str().map(str::to_owned))
            .collect()
    };
    let imported = v["imported"]
        .as_array()?
        .iter()
        .map(|i| {
            Some(t::ImportedFile {
                media_file_id: u32::try_from(i["mediaFileId"].as_u64()?).ok()?,
                relative_path: i["relativePath"].as_str()?.to_owned(),
                quality: i["quality"].as_str()?.to_owned(),
                edition_id: u32::try_from(i["editionId"].as_u64()?).ok()?,
                item_ids: i["itemIds"]
                    .as_array()?
                    .iter()
                    .map(|n| u32::try_from(n.as_u64()?).ok())
                    .collect::<Option<_>>()?,
            })
        })
        .collect::<Option<_>>()?;
    let refused = v["refused"]
        .as_array()?
        .iter()
        .map(|f| {
            Some(t::Refusal {
                file: f["file"].as_str()?.to_owned(),
                reason: f["reason"].as_str()?.to_owned(),
                class: match f["class"].as_str()? {
                    "release" => t::RefusalClass::Release,
                    "library" => t::RefusalClass::Library,
                    _ => t::RefusalClass::Retry,
                },
            })
        })
        .collect::<Option<_>>()?;
    let unit = v["unit"].as_object().map(|u| t::UnitRef {
        group: u
            .get("group")
            .and_then(|g| g.as_u64())
            .and_then(|g| u32::try_from(g).ok()),
        number: u.get("number").and_then(|n| n.as_f64()),
        end_number: u.get("endNumber").and_then(|n| n.as_f64()),
        label: u.get("label").and_then(|l| l.as_str()).map(str::to_owned),
        absolute: u.get("absolute").and_then(|n| n.as_f64()),
    });
    Some(t::IngestResult {
        imported,
        already_present: strings("alreadyPresent")?,
        refused,
        unit,
    })
}

/// The `Import` body of a plugin call: `run` on the request the call stored; the outcome is the row's result.
pub async fn task(
    ctx: crate::tasks::TaskCtx,
) -> Result<Option<serde_json::Value>, crate::tasks::TaskError> {
    use crate::tasks::TaskError;
    use serde_json::json;
    let p = &ctx.row.payload;
    let q = &p["request"];
    let bad = || TaskError::Failed("import task without its request".into());
    let request = t::IngestRequest {
        media_id: q["mediaId"].as_u64().ok_or_else(bad)? as u32,
        family: Family::parse(q["family"].as_str().ok_or_else(bad)?)
            .ok_or_else(bad)?
            .into(),
        language: q["language"].as_str().map(str::to_owned),
        paths: q["paths"]
            .as_array()
            .ok_or_else(bad)?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        transfer: match q["transfer"].as_str() {
            Some("move") => t::TransferMode::Move,
            Some("link") => t::TransferMode::Link,
            _ => t::TransferMode::Copy,
        },
        fallback_quality: q["fallbackQuality"].as_str().map(str::to_owned),
        source_label: q["sourceLabel"].as_str().unwrap_or_default().to_owned(),
    };
    let plugin = p["pluginId"].as_str().ok_or_else(bad)?;
    let runtime = Path::new(p["runtimeDir"].as_str().ok_or_else(bad)?);
    let item = p["itemId"].as_u64().map(|n| n as u32);
    match run(&ctx.st, plugin, runtime, request, item).await {
        Ok(r) => Ok(Some(json!({
            "imported": r.imported.len(),
            "alreadyPresent": r.already_present.len(),
            "refused": r.refused.len(),
            "ingest": result_to_json(&r),
        }))),
        Err(e) => {
            // A failed row keeps its result: a call joining after the failure answers the same error.
            let stored = json!({"error": {"code": e.code, "message": e.message}});
            sqlx::query("UPDATE tasks SET result = $2 WHERE id = $1")
                .bind(ctx.row.id)
                .bind(stored)
                .execute(&ctx.st.db)
                .await?;
            Err(TaskError::Failed(e.message))
        }
    }
}

pub async fn run(
    st: &AppState,
    id: &str,
    runtime_dir: &Path,
    r: t::IngestRequest,
    item_id: Option<u32>,
) -> Result<t::IngestResult, HostError> {
    let family = Family::from(r.family);
    if matches!(family, Family::Video | Family::Image) && r.language.is_some() {
        return Err(host_err(
            "ERR_VALIDATION",
            format!("library.ingest: a {family} ingest has no language"),
        ));
    }
    let language = r.language.as_deref().and_then(parse_language_code);
    if r.language.is_some() && language.is_none() {
        return Err(host_err(
            "ERR_VALIDATION",
            "library.ingest: language is not a language code",
        ));
    }
    let roots: Vec<String> = sqlx::query_scalar(
        r#"SELECT "ingestRoots" FROM plugin_registrations WHERE "pluginId" = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .map_err(|e| host_err("ERR", e.to_string()))?
    .unwrap_or_default();
    if roots.is_empty() && (r.paths.is_empty() || r.paths.iter().any(|p| !p.starts_with("/data/")))
    {
        return Err(host_err(
            "ERR_DENIED",
            format!("library.ingest: no ingestRoots configured for plugin \"{id}\""),
        ));
    }
    let data = super::runtime::data_dir(runtime_dir, id);
    let scratch = Scratch(
        runtime_dir
            .join("ingest-staging")
            .join(crate::config::random_hex(8)),
    );
    let mut files = vec![];
    let mut sources: Vec<(PathBuf, String)> = vec![];
    for (i, p) in r.paths.iter().enumerate() {
        let (raw, within) = (p.clone(), roots.clone());
        let found = tokio::task::spawn_blocking(move || contained(&raw, &within))
            .await
            .map_err(|e| host_err("ERR", e.to_string()))?;
        let path = match found {
            Ok(path) => path,
            Err(_) if p.starts_with("/data/") => {
                let (raw, data, dest) = (p.clone(), data.clone(), scratch.0.join(i.to_string()));
                let (copy, rel) =
                    tokio::task::spawn_blocking(move || stage_from_data(&raw, &data, &dest))
                        .await
                        .map_err(|e| host_err("ERR", e.to_string()))??;
                sources.push((copy.clone(), rel));
                copy
            }
            Err(e) => return Err(e),
        };
        files.push(library::File {
            path,
            episode_id: item_id.map(|i| i as i32),
        });
    }
    let transfer = match r.transfer {
        _ if !files.is_empty() && sources.len() == files.len() => Method::Move,
        t::TransferMode::Copy => Method::Copy,
        t::TransferMode::Move => Method::Move,
        t::TransferMode::Link => Method::Link,
    };
    let media_id = r.media_id as i32;
    let not_found = || host_err("ERR_NOT_FOUND", format!("Media #{media_id} not found"));
    let kind: Option<String> = sqlx::query_scalar("SELECT type FROM media WHERE id = $1")
        .bind(media_id)
        .fetch_optional(&st.db)
        .await
        .map_err(db_err)?;
    let kind = kind
        .as_deref()
        .and_then(MediaKind::parse)
        .ok_or_else(not_found)?;
    if item_id.is_some() && kind != MediaKind::Podcast {
        return Err(host_err(
            "ERR_VALIDATION",
            "library.ingest: an item-id names a podcast episode",
        ));
    }
    if !kind.families().contains(&family) {
        return Err(host_err(
            "ERR_VALIDATION",
            format!("library.ingest: a {kind} is not wished in family \"{family}\""),
        ));
    }
    let video_edition = if family == Family::Video {
        match crate::media::items::video_edition(&st.db, media_id).await {
            Ok(edition) => Some(edition),
            Err(sqlx::Error::RowNotFound) => return Err(not_found()),
            Err(e) => return Err(db_err(e)),
        }
    } else {
        let wrong = |f: &library::File| {
            let name = library::file_name(&f.path);
            if matches!(kind, MediaKind::Album | MediaKind::Podcast) {
                !crate::ingest::music::is_music_file(&name)
            } else if family == Family::Image {
                !comics::is_comic_file(&name)
            } else {
                books::classify(&name).is_none_or(|(of, _)| of != family)
            }
        };
        if let Some(f) = files.iter().find(|f| wrong(f)) {
            let what = if kind == MediaKind::Album {
                "music".to_owned()
            } else if kind == MediaKind::Podcast {
                "audio".to_owned()
            } else if family == Family::Image {
                "comic".to_owned()
            } else {
                format!("{family} book")
            };
            return Err(host_err(
                "ERR_VALIDATION",
                format!(
                    "library.ingest: \"{}\" is not a {what} file",
                    library::file_name(&f.path)
                ),
            ));
        }
        None
    };
    // Resolved before the media's lock, so a fetch from TheXEM never runs under it.
    if kind.has_seasons() {
        crate::scene::for_media(st, media_id)
            .await
            .map_err(db_err)?;
    }
    let guard = st.ingest.media.lock(media_id).await;
    let out = library::ingest(
        st,
        &guard,
        library::Request {
            media_id,
            files,
            transfer,
            fallback_quality: r.fallback_quality.clone(),
            release_name: Some(r.source_label.clone()),
            captured: false,
            force: false,
            uniquify_on_collision: false,
            folder_id: None,
            replace_existing: true,
            language: language.clone(),
        },
    )
    .await
    .map_err(|e| host_err("ERR", e))?;
    drop(guard);
    if r.transfer == t::TransferMode::Move {
        remove_sources(&data, &ingested(&sources, &out));
    }
    let mut items = placed(st, &out.imported).await?;
    if let Some(first) = out.imported.first() {
        let title: Option<String> = sqlx::query_scalar("SELECT title FROM media WHERE id = $1")
            .bind(media_id)
            .fetch_optional(&st.db)
            .await
            .ok()
            .flatten();
        if let Some(title) = title {
            let payload = crate::notifications::payload!({"title": title, "quality": first.quality, "sourceTitle": r.source_label});
            crate::notifications::dispatch(&st.db, "download.complete", payload);
            crate::media_servers::dispatch_detached(st, "download.complete");
        }
    }
    let single =
        (out.imported.len() == 1 && out.imported[0].episode_id.is_some()).then(|| &out.imported[0]);
    Ok(t::IngestResult {
        imported: out
            .imported
            .iter()
            .map(|i| {
                let (edition, item_ids) = match (items.remove(&i.file_id), video_edition) {
                    (Some(p), _) => p,
                    (None, Some(edition)) => (edition, vec![]),
                    (None, None) => {
                        return Err(host_err(
                            "ERR",
                            format!("library.ingest: \"{}\" has no item", i.relative_path),
                        ));
                    }
                };
                Ok(t::ImportedFile {
                    media_file_id: i.file_id as u32,
                    relative_path: i.relative_path.clone(),
                    quality: i.quality.clone(),
                    edition_id: video_edition.unwrap_or(edition) as u32,
                    item_ids,
                })
            })
            .collect::<Result<_, HostError>>()?,
        already_present: out.already_present.clone(),
        refused: refusals(&out),
        unit: single.and_then(|i| units::unit_ref(i.season_number, i.episode_number)),
    })
}

/// What the ingest turned away, per file and by class.
fn refusals(out: &library::Outcome) -> Vec<t::Refusal> {
    [
        (&out.refused, t::RefusalClass::Release),
        (&out.errors, t::RefusalClass::Library),
        (&out.retry, t::RefusalClass::Retry),
    ]
    .into_iter()
    .flat_map(|(turned, class)| {
        turned.iter().map(move |f| t::Refusal {
            file: f.file.clone(),
            class,
            reason: f.why.clone(),
        })
    })
    .collect()
}

/// The `/data` files whose staged copy the ingest took or already held; a rejected one stays.
fn ingested(sources: &[(PathBuf, String)], out: &library::Outcome) -> Vec<String> {
    sources
        .iter()
        .filter(|(staged, _)| {
            out.imported.iter().any(|i| i.source_path == *staged)
                || out.already_present.iter().any(|p| Path::new(p) == staged)
                || out.skipped.contains(staged)
        })
        .map(|(_, rel)| rel.clone())
        .collect()
}

/// A `move` empties the plugin's scratch of what was ingested (beneath the dir, never following out).
fn remove_sources(data: &Path, rels: &[String]) {
    use cap_std::{ambient_authority, fs::Dir};
    let Ok(dir) = Dir::open_ambient_dir(data, ambient_authority()) else {
        return;
    };
    for rel in rels {
        if let Err(e) = dir.remove_file(rel) {
            tracing::warn!("library.ingest: \"/data/{rel}\" not removed: {e}");
        }
    }
}

fn db_err(e: sqlx::Error) -> HostError {
    host_err("ERR", e.to_string())
}

/// Per imported file, the edition and the items its parts play.
async fn placed(
    st: &AppState,
    imported: &[library::Imported],
) -> Result<HashMap<i32, (i32, Vec<u32>)>, HostError> {
    let files: Vec<i32> = imported.iter().map(|i| i.file_id).collect();
    let rows: Vec<(i32, i32, i32)> = sqlx::query_as(
        r#"SELECT p."mediaFileId", i."editionId", i.id FROM item_parts p JOIN items i ON i.id = p."itemId"
            WHERE p."mediaFileId" = ANY($1) ORDER BY p."mediaFileId", i.id"#,
    )
    .bind(&files)
    .fetch_all(&st.db)
    .await
    .map_err(db_err)?;
    let mut items: HashMap<i32, (i32, Vec<u32>)> = HashMap::new();
    for (file, edition, item) in rows {
        items
            .entry(file)
            .or_insert((edition, vec![]))
            .1
            .push(item as u32);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::Turned;
    use fliks_domain::external_id::Namespace;
    use serde_json::json;
    use sqlx::PgPool;
    use std::path::Path;

    struct Shelf {
        st: AppState,
        dl: PathBuf,
        data: PathBuf,
        runtime: PathBuf,
    }

    /// A book (1) wished in text and audio, a plugin `p` allowed to ingest from `dl`.
    async fn shelf(db: PgPool) -> Shelf {
        crate::db::migrate(&db).await.unwrap();
        let dir = std::env::temp_dir().join(format!(
            "fliks-plugin-books-{}",
            crate::config::random_hex(6)
        ));
        let (books, dl, data) = (dir.join("books"), dir.join("dl"), dir.join("data/p"));
        for d in [&books, &dl, &data] {
            std::fs::create_dir_all(d).unwrap();
        }
        sqlx::query(
            r#"WITH l AS (INSERT INTO libraries (name, "mediaTypes") VALUES ('B', '["book"]') RETURNING id),
                    f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, $1 FROM l)
               INSERT INTO media (id, title, type, "libraryId", "folderName") SELECT 1, 'Mirelune', 'book', id, 'Mirelune' FROM l"#,
        )
        .bind(books.to_string_lossy().as_ref())
        .execute(&db)
        .await
        .unwrap();
        let mut c = db.acquire().await.unwrap();
        crate::media::items::create_shell(&mut c, 1, MediaKind::Book, Default::default())
            .await
            .unwrap();
        drop(c);
        sqlx::query(r#"INSERT INTO plugin_registrations ("pluginId", "ingestRoots", scopes, manifest) VALUES ('p', $1, '{}', '{}')"#)
            .bind(vec![dl.to_string_lossy().into_owned()])
            .execute(&db)
            .await
            .unwrap();
        let mut st = AppState::new(
            db,
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        st.images = std::sync::Arc::new(crate::images::ImageStore::with_root(dir.join("images")));
        Shelf {
            st,
            dl,
            data,
            runtime: dir,
        }
    }

    fn request(
        s: &Shelf,
        family: t::Family,
        language: Option<&str>,
        file: &str,
    ) -> t::IngestRequest {
        let path = s.dl.join(file);
        std::fs::write(&path, b"book").unwrap();
        t::IngestRequest {
            media_id: 1,
            family,
            language: language.map(str::to_owned),
            paths: vec![path.to_string_lossy().into_owned()],
            transfer: t::TransferMode::Copy,
            fallback_quality: None,
            source_label: "Mirelune.EPUB-GRP".into(),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn an_ebook_is_ingested_into_its_edition_and_satisfies_its_want(db: PgPool) {
        let s = shelf(db).await;
        let r = run(
            &s.st,
            "p",
            &s.runtime,
            request(&s, t::Family::Text, Some("fr"), "dl.epub"),
            None,
        )
        .await
        .unwrap();
        let [file] = &r.imported[..] else {
            panic!("one file: {r:?}")
        };
        assert_eq!(file.quality, "epub");
        assert_eq!(file.item_ids.len(), 1);
        assert!(r.unit.is_none() && r.already_present.is_empty());
        let (family, language): (String, Option<String>) =
            sqlx::query_as("SELECT family, language FROM editions WHERE id = $1")
                .bind(file.edition_id as i32)
                .fetch_one(&s.st.db)
                .await
                .unwrap();
        assert_eq!((family.as_str(), language.as_deref()), ("text", Some("fr")));
        let wants = crate::media::wants::list(&s.st.db, 1).await.unwrap();
        let state: Vec<_> = wants
            .iter()
            .map(|w| (w.family.as_str(), w.satisfied))
            .collect();
        assert_eq!(state, [("audio", false), ("text", true)]);
        let again = run(
            &s.st,
            "p",
            &s.runtime,
            request(&s, t::Family::Text, Some("fr"), "dl.epub"),
            None,
        )
        .await
        .unwrap();
        assert!(again.imported.is_empty());
        assert_eq!(
            again.already_present.len(),
            1,
            "a retry lands in alreadyPresent"
        );
    }

    fn cbz(path: &Path) {
        use std::io::Write;
        use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
        let mut png = vec![];
        image::RgbImage::new(8, 12)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut w = ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for n in ["p1.png", "p2.png"] {
            w.start_file(n, o).unwrap();
            w.write_all(&png).unwrap();
        }
        w.finish().unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn a_comic_download_joins_the_wanted_issue(db: PgPool) {
        let s = shelf(db).await;
        let comics = s.runtime.join("comics");
        std::fs::create_dir_all(&comics).unwrap();
        sqlx::query(
            r#"WITH l AS (INSERT INTO libraries (name, "mediaTypes") VALUES ('C', '["comic"]') RETURNING id),
                    f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, $1 FROM l)
               INSERT INTO media (id, title, type, "libraryId", "folderName", monitored)
                 SELECT 2, 'Star Gardens', 'comic', id, 'Star Gardens', true FROM l"#,
        )
        .bind(comics.to_string_lossy().as_ref())
        .execute(&s.st.db)
        .await
        .unwrap();
        let mut c = s.st.db.acquire().await.unwrap();
        crate::media::items::create_shell(&mut c, 2, MediaKind::Comic, Default::default())
            .await
            .unwrap();
        drop(c);
        sqlx::raw_sql(
            r#"WITH e AS (INSERT INTO editions ("mediaId", family) VALUES (2, 'image') RETURNING id),
                    i AS (INSERT INTO items ("mediaId", "editionId", monitored, "airDate")
                          SELECT 2, id, true, '2020-01-01' FROM e RETURNING id)
               INSERT INTO comic_issues ("itemId", "mediaId", kind, "sortNumber", label)
                 SELECT id, 2, 'issue', 3, '3' FROM i"#,
        )
        .execute(&s.st.db)
        .await
        .unwrap();
        let wanted =
            || async { crate::media::wants::list(&s.st.db, 2).await.unwrap()[0].satisfied };
        assert!(!wanted().await);
        let file = s.dl.join("Star Gardens 003 (2024) (Digital).cbz");
        cbz(&file);
        let mut req = request(&s, t::Family::Image, None, "unused.epub");
        req.media_id = 2;
        req.paths = vec![file.to_string_lossy().into_owned()];
        let r = run(&s.st, "p", &s.runtime, req, None).await.unwrap();
        let [imported] = &r.imported[..] else {
            panic!("one file: {r:?}")
        };
        assert_eq!(imported.quality, "cbz");
        let issues: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM comic_issues WHERE "mediaId" = 2 AND "itemId" = ANY($1)"#,
        )
        .bind(
            imported
                .item_ids
                .iter()
                .map(|i| *i as i32)
                .collect::<Vec<_>>(),
        )
        .fetch_one(&s.st.db)
        .await
        .unwrap();
        assert_eq!(issues, 1, "the archive is the wanted issue, not a new one");
        let all: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM comic_issues WHERE "mediaId" = 2"#)
                .fetch_one(&s.st.db)
                .await
                .unwrap();
        assert_eq!(all, 1);
        assert!(wanted().await);
        let mut book = request(&s, t::Family::Image, None, "dl.mobi");
        book.media_id = 2;
        let refused = run(&s.st, "p", &s.runtime, book, None).await;
        assert_eq!(refused.unwrap_err().code, "ERR_VALIDATION");
    }

    async fn editions(s: &Shelf, family: &str) -> Vec<(Option<String>, i64)> {
        sqlx::query_as(
            r#"SELECT e.language, count(p."mediaFileId") FROM editions e LEFT JOIN items i ON i."editionId" = e.id
               LEFT JOIN item_parts p ON p."itemId" = i.id WHERE e.family = $1 GROUP BY e.id ORDER BY e.id"#,
        )
        .bind(family)
        .fetch_all(&s.st.db)
        .await
        .unwrap()
    }

    async fn satisfied(s: &Shelf) -> Vec<(String, Option<String>, bool)> {
        let wants = crate::media::wants::list(&s.st.db, 1).await.unwrap();
        wants
            .into_iter()
            .map(|w| (w.family, w.language, w.satisfied))
            .collect()
    }

    #[sqlx::test(migrations = false)]
    async fn a_second_language_of_a_family_lands_in_its_own_edition(db: PgPool) {
        let s = shelf(db).await;
        run(
            &s.st,
            "p",
            &s.runtime,
            request(&s, t::Family::Text, None, "dl.epub"),
            None,
        )
        .await
        .unwrap();
        sqlx::query(r#"INSERT INTO wants ("mediaId", family, language) VALUES (1, 'text', 'fr')"#)
            .execute(&s.st.db)
            .await
            .unwrap();
        let text = |l: Option<&str>, sat| ("text".to_owned(), l.map(str::to_owned), sat);
        assert_eq!(
            satisfied(&s).await[1..],
            [text(None, true), text(Some("fr"), false)]
        );
        let fr = run(
            &s.st,
            "p",
            &s.runtime,
            request(&s, t::Family::Text, Some("fr"), "dl.epub"),
            None,
        )
        .await
        .unwrap();
        let [file] = &fr.imported[..] else {
            panic!("one file: {fr:?}")
        };
        assert_eq!(
            editions(&s, "text").await,
            [(None, 1), (Some("fr".into()), 1)],
            "the first edition is untouched"
        );
        let held: Option<String> =
            sqlx::query_scalar("SELECT language FROM editions WHERE id = $1")
                .bind(file.edition_id as i32)
                .fetch_one(&s.st.db)
                .await
                .unwrap();
        assert_eq!(held.as_deref(), Some("fr"));
        assert_eq!(
            satisfied(&s).await[1..],
            [text(None, true), text(Some("fr"), true)]
        );
        let again = run(
            &s.st,
            "p",
            &s.runtime,
            request(&s, t::Family::Text, Some("fr"), "dl.epub"),
            None,
        )
        .await
        .unwrap();
        assert!(again.imported.is_empty() && again.already_present.len() == 1);
        let files: i64 = sqlx::query_scalar("SELECT count(*) FROM media_files")
            .fetch_one(&s.st.db)
            .await
            .unwrap();
        assert_eq!(
            files, 2,
            "a retry imports nothing, the other language kept its file"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_book_ingest_refuses_what_is_not_its_family_or_media(db: PgPool) {
        let s = shelf(db).await;
        let code = |r: Result<t::IngestResult, HostError>| r.unwrap_err().code;
        let epub = request(&s, t::Family::Audio, None, "a.epub");
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, epub, None).await),
            "ERR_VALIDATION"
        );
        let epub = request(&s, t::Family::Video, None, "b.epub");
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, epub, None).await),
            "ERR_VALIDATION"
        );
        let language = request(&s, t::Family::Video, Some("fr"), "c.epub");
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, language, None).await),
            "ERR_VALIDATION"
        );
        let bad = request(&s, t::Family::Text, Some("zz zz"), "d.epub");
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, bad, None).await),
            "ERR_VALIDATION"
        );
        let image = request(&s, t::Family::Image, None, "e.mobi");
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, image, None).await),
            "ERR_VALIDATION"
        );
        let mut gone = request(&s, t::Family::Text, None, "f.epub");
        gone.media_id = 99;
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, gone, None).await),
            "ERR_NOT_FOUND"
        );
        let mut outside = request(&s, t::Family::Text, None, "g.epub");
        outside.paths = vec![std::env::temp_dir().to_string_lossy().into_owned()];
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, outside, None).await),
            "ERR_DENIED"
        );
        let none: i64 = sqlx::query_scalar("SELECT count(*) FROM media_files")
            .fetch_one(&s.st.db)
            .await
            .unwrap();
        assert_eq!(none, 0);
    }

    fn data_request(s: &Shelf, name: &str, transfer: t::TransferMode) -> t::IngestRequest {
        std::fs::write(s.data.join(name), name.as_bytes()).unwrap();
        let mut req = request(s, t::Family::Text, None, "unused.epub");
        req.paths = vec![format!("/data/{name}")];
        req.transfer = transfer;
        req
    }

    async fn library_file(s: &Shelf) -> PathBuf {
        let rel: String = sqlx::query_scalar(r#"SELECT "relativePath" FROM media_files"#)
            .fetch_one(&s.st.db)
            .await
            .unwrap();
        s.runtime.join("books").join(rel)
    }

    #[cfg(unix)]
    #[sqlx::test(migrations = false)]
    async fn a_link_ingest_shares_the_inode_and_keeps_the_source(db: PgPool) {
        use std::os::unix::fs::MetadataExt;
        let s = shelf(db).await;
        let mut req = request(&s, t::Family::Text, Some("fr"), "dl.epub");
        req.transfer = t::TransferMode::Link;
        let r = run(&s.st, "p", &s.runtime, req, None).await.unwrap();
        assert_eq!(r.imported.len(), 1, "{r:?}");
        let src = std::fs::metadata(s.dl.join("dl.epub")).unwrap();
        let held = std::fs::metadata(library_file(&s).await).unwrap();
        assert_eq!(src.ino(), held.ino());
    }

    #[sqlx::test(migrations = false)]
    async fn a_refused_file_comes_back_in_the_result_next_to_the_imported_one(db: PgPool) {
        let s = shelf(db).await;
        let mut req = request(&s, t::Family::Text, Some("fr"), "good.epub");
        let bad = s.dl.join("Bad.epub");
        std::fs::create_dir(&bad).unwrap();
        req.paths.push(bad.to_string_lossy().into_owned());
        let r = run(&s.st, "p", &s.runtime, req, None).await.unwrap();
        assert_eq!(r.imported.len(), 1, "{r:?}");
        let [f] = &r.refused[..] else {
            panic!("one refusal: {r:?}")
        };
        assert_eq!(
            (f.file.as_str(), f.class, f.reason.as_str()),
            (
                "Bad.epub",
                t::RefusalClass::Release,
                "source is not a regular file"
            )
        );
    }

    /// With declared roots (the host path of `dl` wins) and none, `/data/...` is the plugin's scratch.
    #[cfg(unix)]
    #[sqlx::test(migrations = false)]
    async fn a_data_dir_file_is_copied_in_and_a_move_empties_the_scratch(db: PgPool) {
        use std::os::unix::fs::MetadataExt;
        let s = shelf(db).await;
        let kept = data_request(&s, "keep.epub", t::TransferMode::Copy);
        run(&s.st, "p", &s.runtime, kept, None).await.unwrap();
        assert!(
            s.data.join("keep.epub").exists(),
            "a copy keeps the scratch file"
        );
        let held = std::fs::metadata(library_file(&s).await).unwrap().ino();
        assert_ne!(
            held,
            std::fs::metadata(s.data.join("keep.epub")).unwrap().ino()
        );
        sqlx::query(r#"UPDATE plugin_registrations SET "ingestRoots" = '{}'"#)
            .execute(&s.st.db)
            .await
            .unwrap();
        let mut moved = data_request(&s, "go.epub", t::TransferMode::Move);
        moved.language = Some("fr".into());
        let r = run(&s.st, "p", &s.runtime, moved, None).await.unwrap();
        assert_eq!(r.imported.len(), 1, "{r:?}");
        assert!(
            !s.data.join("go.epub").exists(),
            "a move unlinks the source"
        );
        assert!(
            !s.runtime
                .join("ingest-staging")
                .read_dir()
                .unwrap()
                .any(|e| e.is_ok()),
            "no staged copy is left"
        );
        let mut out = request(&s, t::Family::Text, None, "x.epub");
        out.paths = vec!["/data/../dl/x.epub".into()];
        let code = |r: Result<t::IngestResult, HostError>| r.unwrap_err().code;
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, out, None).await),
            "ERR_DENIED"
        );
        let mut host = request(&s, t::Family::Text, None, "y.epub");
        host.paths = vec![s.dl.join("y.epub").to_string_lossy().into_owned()];
        assert_eq!(
            code(run(&s.st, "p", &s.runtime, host, None).await),
            "ERR_DENIED"
        );
    }

    /// A relative symlink the guest could create is never followed out of its dir.
    #[cfg(unix)]
    #[sqlx::test(migrations = false)]
    async fn a_symlink_in_the_data_dir_pulls_nothing_in(db: PgPool) {
        let s = shelf(db).await;
        std::fs::create_dir_all(s.data.join("d")).unwrap();
        std::fs::write(s.dl.join("secret.epub"), b"secret").unwrap();
        std::os::unix::fs::symlink("../../dl", s.data.join("d/out")).unwrap();
        std::os::unix::fs::symlink("../../../dl/secret.epub", s.data.join("d/leaf.epub")).unwrap();
        for p in ["/data/d/out/secret.epub", "/data/d/leaf.epub"] {
            let mut req = request(&s, t::Family::Text, None, "unused.epub");
            req.paths = vec![p.into()];
            req.transfer = t::TransferMode::Move;
            assert_eq!(
                run(&s.st, "p", &s.runtime, req, None)
                    .await
                    .unwrap_err()
                    .code,
                "ERR_DENIED"
            );
        }
        assert!(
            s.dl.join("secret.epub").exists(),
            "a move never reaches outside"
        );
        let files: i64 = sqlx::query_scalar("SELECT count(*) FROM media_files")
            .fetch_one(&s.st.db)
            .await
            .unwrap();
        assert_eq!(files, 0);
    }

    /// The anchor is linked by identify once an edition exists, not by the ingest itself.
    #[sqlx::test(migrations = false)]
    async fn identify_links_the_anchor_after_an_ingest(db: PgPool) {
        let s = shelf(db).await;
        let mut ol = crate::metadata::books::tests::Fake::new(Namespace::OPENLIBRARY);
        ol.works.insert(
            "OL1W".into(),
            json!({"title": "Mirelune", "authors": [{"name": "Una Roe"}]}),
        );
        ol.found = vec![
            json!({"externalId": "OL1W", "title": "Mirelune", "authors": [{"name": "Una Roe"}]}),
        ];
        s.st.metadata.add_plugin(std::sync::Arc::new(ol));
        let req = data_request(&s, "m.epub", t::TransferMode::Move);
        {
            use std::io::Write;
            let opf = r#"<package><metadata xmlns:dc="x"><dc:title>Mirelune</dc:title>
                <dc:creator>Una Roe</dc:creator></metadata><manifest/></package>"#;
            let mut w = zip::ZipWriter::new(std::fs::File::create(s.data.join("m.epub")).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            for (n, b) in [
                (
                    "META-INF/container.xml",
                    r#"<container><rootfiles><rootfile full-path="o.opf"/></rootfiles></container>"#,
                ),
                ("o.opf", opf),
            ] {
                w.start_file(n, o).unwrap();
                w.write_all(b.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        run(&s.st, "p", &s.runtime, req, None).await.unwrap();
        let anchors = || async {
            sqlx::query_scalar::<_, String>(
                r#"SELECT value FROM media_external_ids WHERE provider = 'openlibrary'"#,
            )
            .fetch_all(&s.st.db)
            .await
            .unwrap()
        };
        assert!(anchors().await.is_empty(), "ingest alone links nothing");
        assert!(books::identify_media(&s.st, 1).await.is_ok());
        assert_eq!(anchors().await, ["OL1W"]);
    }

    #[sqlx::test(migrations = false)]
    async fn identify_folds_a_book_into_the_work_that_holds_the_id(db: PgPool) {
        let s = shelf(db).await;
        let mut ol = crate::metadata::books::tests::Fake::new(Namespace::OPENLIBRARY);
        ol.works.insert(
            "OL1W".into(),
            json!({"title": "Mirelune", "authors": [{"name": "Una Roe"}]}),
        );
        ol.found = vec![
            json!({"externalId": "OL1W", "title": "Mirelune", "authors": [{"name": "Una Roe"}]}),
        ];
        s.st.metadata.add_plugin(std::sync::Arc::new(ol));
        let req = data_request(&s, "m.epub", t::TransferMode::Move);
        {
            use std::io::Write;
            let opf = r#"<package><metadata xmlns:dc="x"><dc:title>Mirelune</dc:title>
                <dc:creator>Una Roe</dc:creator></metadata><manifest/></package>"#;
            let mut w = zip::ZipWriter::new(std::fs::File::create(s.data.join("m.epub")).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            for (n, b) in [
                (
                    "META-INF/container.xml",
                    r#"<container><rootfiles><rootfile full-path="o.opf"/></rootfiles></container>"#,
                ),
                ("o.opf", opf),
            ] {
                w.start_file(n, o).unwrap();
                w.write_all(b.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        run(&s.st, "p", &s.runtime, req, None).await.unwrap();
        let db = s.st.db.clone();
        let q = |sql: &'static str| {
            let db = db.clone();
            async move {
                sqlx::query(sql).execute(&db).await.unwrap();
            }
        };
        q(r#"INSERT INTO media (id, title, type, "libraryId")
             SELECT 50, 'Mirelune', 'book', "libraryId" FROM media WHERE id = 1"#)
        .await;
        q(
            r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value)
             VALUES (50, 'book', 'openlibrary', 'OL1W')"#,
        )
        .await;
        q(r#"INSERT INTO editions (id, "mediaId", family, format) VALUES (50, 50, 'audio', 'm4b')"#)
            .await;
        q(r#"INSERT INTO items (id, "mediaId", "editionId") VALUES (50, 50, 50)"#).await;
        q(
            r#"INSERT INTO media_files (id, "mediaId", "relativePath", size, quality, "folderId")
             SELECT 50, 50, 'held.m4b', 1, 'q', "folderId" FROM media_files LIMIT 1"#,
        )
        .await;
        q(
            r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version)
             VALUES (50, 50, 50, 0)"#,
        )
        .await;
        let kept = books::identify_media(&s.st, 1).await.ok().unwrap();
        assert_eq!(kept, 50);
        let medias: Vec<i32> = sqlx::query_scalar("SELECT id FROM media")
            .fetch_all(&s.st.db)
            .await
            .unwrap();
        assert_eq!(medias, [50]);
        let held: (i64, i64) = sqlx::query_as(
            r#"SELECT (SELECT count(*) FROM editions WHERE "mediaId" = 50),
                      (SELECT count(*) FROM item_parts WHERE "mediaId" = 50)"#,
        )
        .fetch_one(&s.st.db)
        .await
        .unwrap();
        assert_eq!(held, (2, 2));
    }

    #[cfg(unix)]
    #[test]
    fn the_data_dir_root_refuses_escapes_and_stages_a_copy() {
        let base = std::env::temp_dir().join(format!("fliks-ingest-data-{}", std::process::id()));
        let (data, outside, dest) = (base.join("data"), base.join("outside"), base.join("dest"));
        std::fs::create_dir_all(data.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(data.join("sub/a.epub"), b"x").unwrap();
        std::fs::write(outside.join("b.epub"), b"x").unwrap();
        let link = std::os::unix::fs::symlink;
        link("../outside/b.epub", data.join("file.epub")).unwrap();
        link("../outside", data.join("dir")).unwrap();
        link("sub/a.epub", data.join("inner.epub")).unwrap();
        let stage = |p: &str| stage_from_data(p, &data, &dest);
        let code = |p: &str| stage(p).unwrap_err().code;
        let (copy, rel) = stage("/data/sub/a.epub").unwrap();
        assert_eq!(rel, "sub/a.epub");
        assert_eq!(std::fs::read(&copy).unwrap(), b"x");
        assert_ne!(
            copy,
            data.join("sub/a.epub"),
            "a copy, not the guest's file"
        );
        assert_eq!(code("/data/file.epub"), "ERR_DENIED", "a leaf symlink");
        assert_eq!(
            code("/data/inner.epub"),
            "ERR_DENIED",
            "even one staying inside"
        );
        assert_eq!(
            code("/data/dir/b.epub"),
            "ERR_DENIED",
            "a symlinked parent leading out"
        );
        for p in [
            "/data/../outside/b.epub",
            "/data/sub/../../outside/b.epub",
            "/data//sub/a.epub",
            "/data/./sub/a.epub",
            "/data/sub/./a.epub",
            "/data/sub/",
            "/data/sub\\a.epub",
        ] {
            assert_eq!(code(p), "ERR_DENIED", "{p}");
        }
        assert_eq!(code("/data/nope.epub"), "ERR_NOT_FOUND");
        assert_eq!(code("/data/sub"), "ERR_VALIDATION", "a directory");
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn a_sparse_file_is_not_staged() {
        let base = std::env::temp_dir().join(format!("fliks-ingest-sparse-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::File::create(base.join("big.epub"))
            .unwrap()
            .set_len(1 << 30)
            .unwrap();
        let e = stage_from_data("/data/big.epub", &base, &base.join("dest")).unwrap_err();
        assert_eq!(e.code, "ERR_VALIDATION");
        assert!(!base.join("dest").exists(), "nothing was copied");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn only_the_sources_the_ingest_took_are_unlinked() {
        let p = |n: &str| PathBuf::from(format!("/stage/{n}"));
        let imported = |n: &str| library::Imported {
            file_id: 1,
            relative_path: n.into(),
            quality: "epub".into(),
            episode_id: None,
            season_number: None,
            episode_number: None,
            episode_end: None,
            source_path: p(n),
            proven: true,
        };
        let sources: Vec<_> = ["a", "b", "c"].map(|n| (p(n), format!("{n}.epub"))).into();
        let out = library::Outcome {
            imported: vec![imported("a")],
            already_present: vec![p("b").to_string_lossy().into_owned()],
            errors: vec![Turned::new("c.epub", "not a book file")],
            refused: vec![],
            retry: vec![],
            skipped: vec![],
        };
        assert_eq!(ingested(&sources, &out), ["a.epub", "b.epub"]);
    }

    #[test]
    fn a_refusal_is_listed_per_file_and_class() {
        let mut out = library::Outcome::default();
        assert!(refusals(&out).is_empty());
        out.errors.push(Turned::new("a.epub", "no free name"));
        out.refused.push(Turned::new("b.epub", "truncated file"));
        out.retry
            .push(Turned::new("c.epub", "scene mapping unknown"));
        let got: Vec<_> = refusals(&out)
            .into_iter()
            .map(|r| (r.file, r.class, r.reason))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "b.epub".into(),
                    t::RefusalClass::Release,
                    "truncated file".into()
                ),
                (
                    "a.epub".into(),
                    t::RefusalClass::Library,
                    "no free name".into()
                ),
                (
                    "c.epub".into(),
                    t::RefusalClass::Retry,
                    "scene mapping unknown".into()
                ),
            ]
        );
    }

    #[test]
    fn containment_follows_symlinks() {
        let base = std::env::temp_dir().join(format!("fliks-ingest-roots-{}", std::process::id()));
        let (root, outside) = (base.join("root"), base.join("outside"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("a.mkv"), b"x").unwrap();
        std::fs::write(outside.join("b.mkv"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("b.mkv"), root.join("link.mkv")).unwrap();
        let roots = vec![root.to_string_lossy().into_owned()];
        let p = |n: &Path| n.to_string_lossy().into_owned();
        assert!(contained(&p(&root.join("a.mkv")), &roots).is_ok());
        assert_eq!(
            contained(&p(&outside.join("b.mkv")), &roots)
                .unwrap_err()
                .code,
            "ERR_DENIED"
        );
        #[cfg(unix)]
        assert_eq!(
            contained(&p(&root.join("link.mkv")), &roots)
                .unwrap_err()
                .code,
            "ERR_DENIED"
        );
        assert_eq!(
            contained(&p(&root.join("nope.mkv")), &roots)
                .unwrap_err()
                .code,
            "ERR_NOT_FOUND"
        );
        let _ = std::fs::remove_dir_all(base);
    }
}
