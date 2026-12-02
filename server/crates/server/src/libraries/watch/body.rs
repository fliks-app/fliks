//! The `WatchSync` body: moves, then imports, then rescans, for one burst of a watched folder.
use super::store;
use crate::{
    events::Subject,
    ingest::{disk, fsx, rename},
    tasks::{NewTask, TaskCtx, TaskError, band},
};
use fliks_domain::media::kind::MediaKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub file_id: i32,
    pub from: String,
    pub to: String,
}

/// What a flush hands the body (rel paths are relative to the library folder).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Payload {
    pub library_id: i32,
    pub folder_id: i32,
    pub path: String,
    pub files: Vec<String>,
    pub moves: Vec<Move>,
    pub missing: Vec<i32>,
    /// The row paths the removals carry, so a failed root can offer them again.
    pub removed: Vec<String>,
    pub gone_folders: Vec<i32>,
    pub changed: Vec<i32>,
    /// Size and mtime of each listed file when it was seen, for the import's back-off.
    pub seen: BTreeMap<String, (u64, i64)>,
    pub boot: bool,
}

fn union<T: Ord + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    a.iter()
        .chain(b)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

impl Payload {
    /// A burst that joins an unstarted one adds to it; the later move of a file wins.
    pub fn merged(self, b: Payload) -> Payload {
        let mut moves: BTreeMap<i32, Move> =
            self.moves.into_iter().map(|m| (m.file_id, m)).collect();
        moves.extend(b.moves.into_iter().map(|m| (m.file_id, m)));
        let mut seen = self.seen;
        seen.extend(b.seen);
        Payload {
            files: union(&self.files, &b.files),
            moves: moves.into_values().collect(),
            missing: union(&self.missing, &b.missing),
            removed: union(&self.removed, &b.removed),
            gone_folders: union(&self.gone_folders, &b.gone_folders),
            changed: union(&self.changed, &b.changed),
            seen,
            boot: self.boot || b.boot,
            ..b
        }
    }
}

/// A burst that joins a queued root adds to it: a payload that does not parse is kept as it was.
pub fn merge(old: &Value, new: &Value) -> Value {
    match (
        serde_json::from_value::<Payload>(old.clone()),
        serde_json::from_value::<Payload>(new.clone()),
    ) {
        (Ok(a), Ok(b)) => serde_json::to_value(a.merged(b)).unwrap_or_else(|_| old.clone()),
        _ => old.clone(),
    }
}

/// A media's rows in the folder, to tell a renamed title folder from files moved around.
struct Rows {
    folder_name: String,
    files: Vec<(i32, String)>,
    elsewhere: bool,
}

async fn rows_of(ctx: &TaskCtx, media: i32, folder: i32) -> Result<Option<Rows>, sqlx::Error> {
    let Some(folder_name) = sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT COALESCE("folderName", '') FROM media WHERE id = $1"#,
    )
    .bind(media)
    .fetch_optional(&ctx.st.db)
    .await?
    .flatten() else {
        return Ok(None);
    };
    let all: Vec<(i32, i32, String)> = sqlx::query_as(
        r#"SELECT id, "folderId", "relativePath" FROM media_files WHERE "mediaId" = $1"#,
    )
    .bind(media)
    .fetch_all(&ctx.st.db)
    .await?;
    Ok(Some(Rows {
        folder_name,
        elsewhere: all.iter().any(|r| r.1 != folder),
        files: all
            .into_iter()
            .filter(|r| r.1 == folder)
            .map(|r| (r.0, r.2))
            .collect(),
    }))
}

fn first_segment(rel: &str) -> &str {
    rel.split_once('/').map_or("", |(d, _)| d)
}

/// How the moves of one media apply.
#[derive(Debug, PartialEq)]
enum Plan {
    /// Every row of the title moved into one new folder: its name follows.
    Folder(String),
    /// Moves that stay inside the media's folder.
    Inside(Vec<Move>),
}

/// The moves a media's rows can follow; the others are a removal plus an import.
fn plan(rows: &Rows, moves: &[Move]) -> (Plan, Vec<Move>) {
    let renamed_folder = (!rows.folder_name.is_empty() && !rows.elsewhere)
        .then(|| {
            let to = first_segment(&moves.first()?.to);
            let all = rows.files.iter().all(|(id, _)| {
                moves
                    .iter()
                    .any(|m| m.file_id == *id && first_segment(&m.to) == to)
            });
            (all && !to.is_empty() && to != rows.folder_name).then(|| to.to_owned())
        })
        .flatten();
    if let Some(to) = renamed_folder {
        return (Plan::Folder(to), vec![]);
    }
    let (inside, other): (Vec<Move>, Vec<Move>) = moves.iter().cloned().partition(|m| {
        first_segment(&m.from) == rows.folder_name && first_segment(&m.to) == rows.folder_name
    });
    (Plan::Inside(inside), other)
}

/// Applies the moves, returning the media to rescan and the moves left to a removal plus an import.
async fn apply_moves(ctx: &TaskCtx, p: &Payload) -> Result<(BTreeSet<i32>, Vec<Move>), TaskError> {
    let st = &ctx.st;
    let mut by_media: BTreeMap<i32, Vec<Move>> = BTreeMap::new();
    for m in &p.moves {
        let media: Option<i32> =
            sqlx::query_scalar(r#"SELECT "mediaId" FROM media_files WHERE id = $1"#)
                .bind(m.file_id)
                .fetch_optional(&st.db)
                .await?;
        if let Some(media) = media {
            by_media.entry(media).or_default().push(m.clone());
        }
    }
    let (mut rescan, mut leftover) = (BTreeSet::new(), vec![]);
    for (media, moves) in by_media {
        let _guard = st.ingest.media.lock(media).await;
        let _moves = st.folder_moves.read().await;
        let Some(rows) = rows_of(ctx, media, p.folder_id).await? else {
            continue;
        };
        let (mut plan, mut other) = plan(&rows, &moves);
        if let Plan::Folder(to) = &plan
            && store::folder_taken(st, media, to).await?
        {
            // Another title of the library already owns that folder name: a removal plus an import.
            (plan, other) = (Plan::Inside(vec![]), moves.clone());
        }
        let mut tx = st.db.begin().await?;
        let applied: Vec<&Move> = match &plan {
            Plan::Folder(to) => {
                sqlx::query(r#"UPDATE media SET "folderName" = $2 WHERE id = $1"#)
                    .bind(media)
                    .bind(to)
                    .execute(&mut *tx)
                    .await?;
                moves.iter().collect()
            }
            Plan::Inside(inside) => inside.iter().collect(),
        };
        for m in applied {
            let moved = rename::rename_rows(&mut tx, m.file_id, Some(&m.from), &m.to, &[]).await?;
            if moved {
                rescan.insert(media);
            }
        }
        tx.commit().await?;
        if !other.is_empty() {
            rescan.insert(media);
            leftover.extend(other);
        }
    }
    Ok((rescan, leftover))
}

fn abs(root: &str, rel: &str) -> PathBuf {
    fsx::nfc_path(&Path::new(root).join(rel))
}

pub async fn run(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let p: Payload = serde_json::from_value(ctx.row.payload.clone())
        .map_err(|e| TaskError::Failed(e.to_string()))?;
    let lib = store::library(st, p.library_id)
        .await?
        .ok_or_else(|| TaskError::Failed("tasks.error.watch_library_gone".into()))?;
    let root = lib
        .folders
        .iter()
        .find(|f| f.id == p.folder_id)
        .map(|f| f.path.clone())
        .ok_or_else(|| TaskError::Failed("tasks.error.watch_folder_gone".into()))?;
    let actor = store::actor(st, &lib)
        .await?
        .map_err(|why| TaskError::Failed(why.to_owned()))?;
    let (mut rescans, leftover) = apply_moves(&ctx, &p).await?;
    let mut files: Vec<String> = p.files.clone();
    files.extend(leftover.iter().map(|m| m.to.clone()));
    let mut total = 0u64;
    ctx.report(0, None);
    if !files.is_empty() {
        let linked = disk::linked_owners(st, p.library_id).await?;
        let paths = existing(files.iter().map(|r| Path::new(&root).join(r)).collect()).await?;
        let types: Vec<MediaKind> = lib
            .types
            .iter()
            .copied()
            .filter(|k| matches!(k, MediaKind::Movie | MediaKind::Series))
            .collect();
        let provider = lib.provider.as_deref().unwrap_or("tmdb");
        let scanned =
            disk::scan_files(&ctx, &root, p.folder_id, &types, provider, &linked, &paths).await;
        for mut item in scanned.items(p.library_id) {
            name_owner(st, &mut item).await?;
            let child = disk::import_child(&item, actor.user.id, &p.seen_for(&item, &root));
            if ours(&ctx, ctx.enqueue_child(child).await?).await? {
                total += 1;
            }
        }
    }
    rescans.extend(p.missing.iter().chain(&p.changed).copied());
    let gone: HashSet<i32> = p.gone_folders.iter().copied().collect();
    rescans.extend(gone.iter().copied());
    for media in rescans {
        let Some((title, kind)) = store::title(st, media).await? else {
            continue;
        };
        let child = NewTask::new("Rescan")
            .media(media, None)
            .subject(json!(Subject::media(media, &title, Some(kind))))
            .payload(json!({
                "mediaId": media, "force": false, "bulk": true, "addNew": false,
                "folderGone": gone.contains(&media).then_some(p.folder_id),
            }))
            .priority(band::PROGRAMME);
        if ours(&ctx, ctx.enqueue_child(child).await?).await? {
            total += 1;
        }
    }
    ctx.report(0, Some(total));
    ctx.set_phase("children").await?;
    Ok(Some(json!({"counts": {"total": total}})))
}

/// The files of a burst that are still there; a stat that outlasts the limit fails the root (a hung mount).
async fn existing(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, TaskError> {
    let job = tokio::task::spawn_blocking(move || {
        paths
            .into_iter()
            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()))
            .collect::<Vec<_>>()
    });
    match tokio::time::timeout(STAT_LIMIT, job).await {
        Ok(Ok(found)) => Ok(found),
        _ => Err(TaskError::Failed("tasks.error.watch_stat_timeout".into())),
    }
}

const STAT_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// A child counts for this root when it is its own, also after a resume that found it queued already.
async fn ours(ctx: &TaskCtx, e: crate::tasks::Enqueued) -> Result<bool, TaskError> {
    if !e.joined {
        return Ok(true);
    }
    let parent = crate::tasks::store::get(&ctx.st.db, e.id)
        .await?
        .and_then(|t| t.parent_id);
    Ok(parent == Some(ctx.row.id))
}

/// New files in a folder whose title is already identified go to that title, not to a fresh search.
async fn name_owner(st: &crate::state::AppState, item: &mut Value) -> Result<(), TaskError> {
    let folder = item["folderName"].as_str().unwrap_or_default().to_owned();
    if folder.is_empty() {
        return Ok(());
    }
    let ids = store::owner_ids(
        st,
        item["libraryId"].as_i64().unwrap_or(0) as i32,
        &folder,
        item["type"].as_str().unwrap_or_default(),
    )
    .await?;
    if let (Some((provider, value)), Some(o)) = (ids, item.as_object_mut()) {
        o.remove("auto");
        o.remove("title");
        o.remove("year");
        o.insert("externalId".into(), json!(value));
        o.insert("provider".into(), json!(provider));
    }
    Ok(())
}

impl Payload {
    /// Size and mtime of the item's files as they were seen, keyed by their rel path.
    fn seen_for(&self, item: &Value, root: &str) -> Vec<Value> {
        let rels: HashMap<PathBuf, &String> = self.seen.keys().map(|r| (abs(root, r), r)).collect();
        item["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                let rel = rels.get(&fsx::nfc_path(Path::new(f["filePath"].as_str()?)))?;
                let (size, mtime) = self.seen[*rel];
                Some(json!({"rel": rel, "size": size, "mtimeMs": mtime}))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(id: i32, from: &str, to: &str) -> Move {
        Move {
            file_id: id,
            from: from.into(),
            to: to.into(),
        }
    }

    fn rows(folder: &str, files: &[(i32, &str)], elsewhere: bool) -> Rows {
        Rows {
            folder_name: folder.into(),
            files: files.iter().map(|(i, r)| (*i, (*r).to_owned())).collect(),
            elsewhere,
        }
    }

    #[test]
    fn a_whole_title_folder_rename_follows_its_media() {
        let r = rows("Show", &[(1, "Show/a.mkv"), (2, "Show/b.mkv")], false);
        let m = [
            mv(1, "Show/a.mkv", "Show 2/a.mkv"),
            mv(2, "Show/b.mkv", "Show 2/b.mkv"),
        ];
        assert_eq!(plan(&r, &m), (Plan::Folder("Show 2".into()), vec![]));
    }

    #[test]
    fn a_folder_rename_of_a_title_with_rows_in_another_folder_is_a_removal_and_an_import() {
        let r = rows("Show", &[(1, "Show/a.mkv")], true);
        let m = [mv(1, "Show/a.mkv", "Show 2/a.mkv")];
        let (p, other) = plan(&r, &m);
        assert_eq!(p, Plan::Inside(vec![]));
        assert_eq!(other, m);
    }

    #[test]
    fn a_move_inside_the_folder_renames_its_row_only() {
        let r = rows("Show", &[(1, "Show/a.mkv"), (2, "Show/b.mkv")], false);
        let m = [mv(1, "Show/a.mkv", "Show/Season 1/a.mkv")];
        assert_eq!(plan(&r, &m), (Plan::Inside(m.to_vec()), vec![]));
    }

    #[test]
    fn a_root_level_movie_renamed_stays_inside() {
        let r = rows("", &[(1, "a.mkv")], false);
        let m = [mv(1, "a.mkv", "b.mkv")];
        assert_eq!(plan(&r, &m), (Plan::Inside(m.to_vec()), vec![]));
    }

    #[test]
    fn a_file_moved_to_another_titles_folder_is_left_to_a_removal_and_an_import() {
        let r = rows("Show", &[(1, "Show/a.mkv"), (2, "Show/b.mkv")], false);
        let m = [mv(1, "Show/a.mkv", "Other/a.mkv")];
        let (p, other) = plan(&r, &m);
        assert_eq!(p, Plan::Inside(vec![]));
        assert_eq!(other, m);
    }

    #[test]
    fn a_burst_that_joins_a_queued_root_is_the_union() {
        let a = json!({"libraryId": 1, "folderId": 2, "path": "/x", "files": ["a", "b"],
            "moves": [{"fileId": 1, "from": "a", "to": "b"}], "missing": [5]});
        let b = json!({"libraryId": 1, "folderId": 2, "path": "/x", "files": ["b", "c"],
            "moves": [{"fileId": 1, "from": "a", "to": "c"}], "missing": [5, 6], "changed": [7]});
        let m: Payload = serde_json::from_value(merge(&a, &b)).unwrap();
        assert_eq!(m.files, ["a", "b", "c"]);
        assert_eq!(m.moves, [mv(1, "a", "c")]);
        assert_eq!(m.missing, [5, 6]);
        assert_eq!(m.changed, [7]);
    }
}
