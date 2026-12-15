//! The `WatchSync` body: moves, then imports, then rescans, for one burst of a watched folder.
use super::store;
use crate::{
    events::Subject,
    ingest::{disk, fsx, rename},
    tasks::{NewTask, TaskCtx, TaskError, band},
};
use fliks_domain::media::path::resolve;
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
    /// Files still settling or waiting for a retry, as the burst saw them: a title with one waits whole.
    pub waiting: Vec<String>,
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

/// Whether `rel` sits under `dir`; the root holds only the files directly in it.
fn under(dir: &str, rel: &str) -> bool {
    if dir.is_empty() {
        !rel.contains('/')
    } else {
        rel.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
    }
}

/// How the moves of one media apply.
#[derive(Debug, PartialEq)]
enum Plan {
    /// Every row of the title moved under one new folder, its directories kept: its name follows.
    Folder(String),
    /// Moves that stay inside the media's folder.
    Inside(Vec<Move>),
    /// Every row of a loose title moved into one other directory.
    Dir(String),
}

fn own_dir(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |d| d.0)
}

/// `dir` with `rest` below it as one path, the root's empty names left out.
fn join(dir: &str, rest: &str) -> String {
    [dir, rest]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("/")
}

/// The folder every move of a title went to, when all its rows moved there keeping the directories
/// below the folder; the file names may change.
fn renamed_folder(rows: &Rows, moves: &[Move]) -> Option<String> {
    let dir = rows.folder_name.as_str();
    let below = |rel: &str| {
        rel.strip_prefix(dir)
            .and_then(|r| r.strip_prefix('/'))
            .map(|r| own_dir(r).to_owned())
    };
    let first = moves.first()?;
    let kept = below(&first.from)?;
    let to_dir = own_dir(&first.to);
    let to = match kept.as_str() {
        "" => to_dir,
        k => to_dir.strip_suffix(k)?.strip_suffix('/')?,
    };
    let all = rows.files.iter().all(|(id, _)| {
        moves.iter().any(|m| {
            m.file_id == *id && below(&m.from).is_some_and(|k| own_dir(&m.to) == join(to, &k))
        })
    });
    (all && !to.is_empty() && to != dir).then(|| to.to_owned())
}

/// The directory every row of a loose title moved to, when they all went to the same one.
fn moved_dir(rows: &Rows, moves: &[Move]) -> Option<String> {
    let to = own_dir(&moves.first()?.to);
    rows.files
        .iter()
        .all(|(id, _)| {
            moves
                .iter()
                .any(|m| m.file_id == *id && own_dir(&m.to) == to)
        })
        .then(|| to.to_owned())
}

/// The moves a media's rows can follow; the others are a removal plus an import. A media's folder is its
/// `folderName`, or for a loose one the directory of its file.
fn plan(rows: &Rows, moves: &[Move]) -> (Plan, Vec<Move>) {
    if !rows.elsewhere
        && !rows.folder_name.is_empty()
        && let Some(to) = renamed_folder(rows, moves)
    {
        return (Plan::Folder(to), vec![]);
    }
    let (inside, other): (Vec<Move>, Vec<Move>) = moves.iter().cloned().partition(|m| {
        if rows.folder_name.is_empty() {
            under(own_dir(&m.from), &m.to)
        } else {
            under(&rows.folder_name, &m.from) && under(&rows.folder_name, &m.to)
        }
    });
    if other.is_empty() {
        return (Plan::Inside(inside), other);
    }
    if !rows.elsewhere
        && rows.folder_name.is_empty()
        && let Some(to) = moved_dir(rows, moves)
    {
        return (Plan::Dir(to), vec![]);
    }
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
        let taken = match &plan {
            Plan::Folder(to) => store::folder_taken(st, media, to).await?,
            Plan::Dir(to) => store::dir_taken(st, media, p.folder_id, to).await?,
            Plan::Inside(_) => false,
        };
        if taken {
            // Another title already owns that folder or directory: a removal plus an import.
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
            Plan::Dir(_) => moves.iter().collect(),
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
        .map(|f| resolve(&f.path, "/"))
        .ok_or_else(|| TaskError::Failed("tasks.error.watch_folder_gone".into()))?;
    let actor = store::actor(st, &lib)
        .await?
        .map_err(|why| TaskError::Failed(why.to_owned()))?;
    let (mut rescans, leftover) = apply_moves(&ctx, &p).await?;
    let mut files: Vec<String> = p.files.clone();
    files.extend(leftover.iter().map(|m| m.to.clone()));
    let mut total = 0u64;
    let mut held = vec![];
    ctx.report(0, None);
    if !files.is_empty() {
        let linked = disk::linked_owners(st, p.library_id).await?;
        let on_disk = |rels: &[String]| rels.iter().map(|r| Path::new(&root).join(r)).collect();
        let only = disk::Only {
            ready: on_disk(&files),
            waiting: on_disk(&p.waiting),
        };
        let provider = lib.provider.as_deref().unwrap_or("tmdb");
        let scanned = disk::scan_burst(
            &ctx,
            &root,
            p.folder_id,
            p.library_id,
            &lib.types,
            provider,
            &linked,
            &only,
        )
        .await
        .ok_or_else(|| TaskError::Failed("tasks.error.watch_stat_timeout".into()))?;
        held = scanned.held_files();
        for item in scanned.items(p.library_id) {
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
    let held: Vec<String> = held
        .iter()
        .filter_map(|f| Some(Path::new(f).strip_prefix(&root).ok()?.to_str()?.to_owned()))
        .collect();
    let seen = held
        .iter()
        .filter_map(|r| {
            let (s, m) = p.seen.get(r)?;
            Some((r.clone(), *s, *m))
        })
        .collect();
    super::service::held(st, p.folder_id, seen, p.waiting.clone());
    ctx.set_phase("children").await?;
    Ok(Some(json!({"counts": {"total": total}, "held": held})))
}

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
    fn a_multi_component_album_folder_rename_follows_its_media() {
        let r = rows(
            "Ana/Alpha",
            &[(1, "Ana/Alpha/01.flac"), (2, "Ana/Alpha/CD2/01.flac")],
            false,
        );
        let m = [
            mv(1, "Ana/Alpha/01.flac", "Ana/Alpha 2/01.flac"),
            mv(2, "Ana/Alpha/CD2/01.flac", "Ana/Alpha 2/CD2/01.flac"),
        ];
        assert_eq!(plan(&r, &m), (Plan::Folder("Ana/Alpha 2".into()), vec![]));
        let split = [
            mv(1, "Ana/Alpha/01.flac", "Ana/Alpha 2/01.flac"),
            mv(2, "Ana/Alpha/CD2/01.flac", "Ana/Other/CD2/01.flac"),
        ];
        let (p, other) = plan(&r, &split);
        assert_eq!(p, Plan::Inside(vec![]));
        assert_eq!(other, split);
    }

    #[test]
    fn a_loose_book_follows_a_move_inside_its_directory_and_a_whole_move_to_another_one() {
        let r = rows("", &[(1, "Una/Alpha/a.epub")], false);
        let inside = [mv(1, "Una/Alpha/a.epub", "Una/Alpha/Old/a.epub")];
        assert_eq!(plan(&r, &inside), (Plan::Inside(inside.to_vec()), vec![]));
        let away = [mv(1, "Una/Alpha/a.epub", "Una/Beta/a.epub")];
        assert_eq!(plan(&r, &away), (Plan::Dir("Una/Beta".into()), vec![]));
    }

    #[test]
    fn a_loose_title_whose_rows_split_across_directories_is_a_removal_and_an_import() {
        let r = rows("", &[(1, "A/a.mp3"), (2, "A/b.mp3")], false);
        let m = [mv(1, "A/a.mp3", "B/a.mp3"), mv(2, "A/b.mp3", "C/b.mp3")];
        let (p, other) = plan(&r, &m);
        assert_eq!(p, Plan::Inside(vec![]));
        assert_eq!(other, m);
    }

    #[test]
    fn a_folder_renamed_with_its_files_follows_its_media() {
        let r = rows(
            "Ana/Alpha",
            &[(1, "Ana/Alpha/01.flac"), (2, "Ana/Alpha/CD2/01.flac")],
            false,
        );
        let m = [
            mv(1, "Ana/Alpha/01.flac", "Ana/Beta/01 Intro.flac"),
            mv(2, "Ana/Alpha/CD2/01.flac", "Ana/Beta/CD2/01 Two.flac"),
        ];
        assert_eq!(plan(&r, &m), (Plan::Folder("Ana/Beta".into()), vec![]));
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
