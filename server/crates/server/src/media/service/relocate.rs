//! Moves a media's files between library folders (`media-write.md` rules 101-107).
use super::already_running;
use crate::{
    events::{SseEvent, Subject},
    http::{AppError, auth::Authed},
    ingest::{
        fsx, is_video, load_media,
        transfer::{companion_exts, companion_names, split_ext},
    },
    libraries::accessible_library_ids,
    state::AppState,
    tasks::{self, NewTask, Origin, Outcome, TaskCtx, TaskError, store::Entry},
};
use fliks_domain::subtitle_path::{relative_path_under_root, resolve_subtitle_absolute_path};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

struct Dest {
    id: i32,
    library_id: i32,
    path: String,
}

enum Row {
    File(i32),
    Sub {
        id: i32,
        stored: String,
        rel: String,
    },
    /// A same-stem sidecar without a row (`.idx`, `.edl`, `.nfo`, artwork).
    Extra,
}

struct Item {
    row: Row,
    /// The stored location, unlinked at the end; `real` is what is read (links resolved).
    rel: String,
    src: PathBuf,
    real: PathBuf,
    src_folder: String,
    dest: PathBuf,
    size: u64,
    present: bool,
    /// Where its copy waits for its name.
    staged: PathBuf,
    /// Another media's row lists the same file: the source stays.
    keep: bool,
}

/// One planned source and destination; the journal outlives a crash (rule 105).
#[derive(Clone, Serialize, Deserialize)]
struct Move {
    folder: String,
    rel: String,
    from: PathBuf,
    to: PathBuf,
    keep: bool,
    /// The destination folder and whether this run creates `to`, for the boot sweep to undo it.
    #[serde(default)]
    dest_folder: String,
    #[serde(default)]
    created: bool,
    #[serde(default)]
    staged: Option<PathBuf>,
}

struct Journal {
    committed: bool,
    moves: Vec<Move>,
}

async fn save_journal(db: impl sqlx::PgExecutor<'_>, id: i32, j: &Journal) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO media_moves ("mediaId", plan, committed) VALUES ($1, $2, $3)
           ON CONFLICT ("mediaId") DO UPDATE SET plan = EXCLUDED.plan, committed = EXCLUDED.committed"#,
    )
    .bind(id)
    .bind(sqlx::types::Json(&j.moves))
    .bind(j.committed)
    .execute(db)
    .await
    .map(drop)
}

async fn folder_of(db: &sqlx::PgPool, id: i32) -> sqlx::Result<Option<Dest>> {
    Ok(sqlx::query_as::<_, (i32, String)>(
        r#"SELECT "libraryId", path FROM library_folders WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .map(|(library_id, path)| Dest {
        id,
        library_id,
        path,
    }))
}

/// Claims the move and detaches it (rule 101); the folder must be in a library the caller reaches.
pub async fn start(st: &AppState, a: &Authed, id: i32, folder: i32) -> Result<(), AppError> {
    let libs = accessible_library_ids(&st.db, a).await?;
    folder_of(&st.db, folder)
        .await?
        .filter(|d| libs.contains(&d.library_id))
        .ok_or_else(|| AppError::not_found(format!("Folder #{folder} not found")))?;
    let media = load_media(&st.db, id)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    let subj = Subject::media(id, &media.title, Some(media.media_type));
    let new = NewTask::new("MediaMove")
        .media(id, None)
        .subject(serde_json::json!(subj))
        .payload(serde_json::json!({"mediaId": id, "folderId": folder}))
        .origin(Origin::manual(Some(a.user.id)));
    let out = tasks::enqueue_as(st, new, Entry::Route)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if out.outcome == Outcome::Refused {
        return Err(already_running());
    }
    tracing::info!(
        "Move requested for media #{id} \"{}\" to folder #{folder}",
        media.title
    );
    Ok(())
}

/// Body of `MediaMove`: the move under the media's lock, its outcome sent to the requesting user.
pub async fn move_body(ctx: TaskCtx) -> Result<Option<serde_json::Value>, TaskError> {
    let id = ctx.int("mediaId")?;
    let folder = ctx.int("folderId")?;
    let st = &ctx.st;
    let title = load_media(&st.db, id)
        .await?
        .map(|m| m.title)
        .unwrap_or_default();
    let guard = st.ingest.media.lock(id).await;
    let r = run(&ctx, id, folder).await;
    drop(guard);
    let media_id = i64::from(id);
    let to_user = |e: SseEvent| {
        if let Some(user) = ctx.row.origin_user_id {
            st.hub.emit_to_user(user, e);
        }
    };
    match r {
        Ok((files, leftover)) => {
            tracing::info!("Media #{id} moved to folder #{folder} ({files} file(s))");
            to_user(SseEvent::MediaMoveCompleted {
                media_id,
                title,
                files,
                leftover,
            });
            Ok(Some(
                serde_json::json!({"files": files, "leftover": leftover}),
            ))
        }
        Err(error) => {
            tracing::error!("Move of media #{id} to folder #{folder} failed: {error}");
            to_user(SseEvent::MediaMoveFailed {
                media_id,
                title,
                error: error.clone(),
            });
            Err(TaskError::Failed(error))
        }
    }
}

async fn blocking<T: Send + 'static>(
    at: &Path,
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{}: {e}", at.display()))
}

/// Class of the per-media Postgres advisory lock that keeps two processes off one move.
const MOVE_LOCK: i32 = 0x4d4f_5645;

/// The connection holding the move lock of `id`, or `None` when another process holds it;
/// closing it, even on a panic, releases the session lock.
async fn lock_move(
    st: &AppState,
    id: i32,
) -> sqlx::Result<Option<sqlx::pool::PoolConnection<sqlx::Postgres>>> {
    let mut conn = st.db.acquire().await?;
    let got = sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_lock($1, $2)")
        .bind(MOVE_LOCK)
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    if got {
        conn.close_on_drop();
    }
    Ok(got.then_some(conn))
}

/// The caller holds the media's lock; returns the files moved and the sources left behind.
async fn run(ctx: &TaskCtx, id: i32, folder: i32) -> Result<(i64, i64), String> {
    let st = &ctx.st;
    let _moves = st.folder_moves.read().await;
    let _beside = st.ingest.beside.lock(id).await;
    let db = |e: sqlx::Error| e.to_string();
    let _lock = lock_move(st, id)
        .await
        .map_err(db)?
        .ok_or_else(|| format!("Media #{id} is being moved by another process"))?;
    let dest = folder_of(&st.db, folder)
        .await
        .map_err(db)?
        .ok_or_else(|| format!("Folder #{folder} no longer exists"))?;
    let dest = &dest;
    let carried = finish_pending(st, id).await;
    discard_uncommitted(st, id).await;
    let droot =
        fsx::Root::open(&dest.path).map_err(|e| format!("Folder \"{}\": {e}", dest.path))?;
    let items = plan(st, id, dest, &droot).await?;
    let moves: Vec<Move> = items
        .iter()
        .map(|i| Move {
            folder: i.src_folder.clone(),
            rel: i.rel.clone(),
            from: i.src.clone(),
            to: i.dest.clone(),
            keep: i.keep,
            dest_folder: dest.path.clone(),
            created: !i.present,
            staged: Some(i.staged.clone()),
        })
        .collect();
    let listing: Vec<String> = moves
        .iter()
        .map(|m| format!("{} -> {}", m.from.display(), m.to.display()))
        .collect();
    tracing::info!("Move of media #{id} planned: {}", listing.join("; "));
    let mut journal = Journal {
        committed: false,
        moves: carried.iter().cloned().chain(moves).collect(),
    };
    save_journal(&st.db, id, &journal).await.map_err(db)?;
    let total = items.len();
    let mut done = items.iter().filter(|i| i.present).count();
    let mut created: Vec<&Item> = Vec::new();
    let placed = place(ctx, dest, &items, &mut created, &mut done).await;
    if let Err(e) = placed {
        abort(st, id, &droot, &dest.path, &items, &created, &carried).await;
        return Err(e);
    }
    let dests: Vec<PathBuf> = items.iter().map(|i| i.dest.clone()).collect();
    let root = PathBuf::from(&dest.path);
    if let Err(e) = blocking(&root.clone(), move || sync_dirs(&root, &dests)).await {
        abort(st, id, &droot, &dest.path, &items, &created, &carried).await;
        return Err(e);
    }
    journal.committed = true;
    if let Err(e) = commit(st, id, dest, &items, &journal).await {
        // The commit may have reached Postgres: the rows then point at the copies.
        let committed = sqlx::query_scalar::<_, bool>(
            r#"SELECT committed FROM media_moves WHERE "mediaId" = $1 FOR SHARE"#,
        )
        .bind(id)
        .fetch_optional(&st.db)
        .await;
        match committed {
            Ok(Some(true)) => {}
            Ok(_) => {
                abort(st, id, &droot, &dest.path, &items, &created, &carried).await;
                return Err(db(e));
            }
            Err(_) => return Err(db(e)),
        }
    }
    let sources = journal.moves.into_iter().filter(|m| !m.keep).collect();
    let left = unlink_sources(st, id, sources).await;
    let leftover = left.len() as i64;
    settle_journal(st, id, left).await;
    Ok((total as i64, leftover))
}

/// Gives every missing item its bytes, then its name: the copies wait under temporary names, so for
/// the hours they take nobody finds a file without a row.
async fn place<'a>(
    ctx: &TaskCtx,
    dest: &Dest,
    items: &'a [Item],
    created: &mut Vec<&'a Item>,
    done: &mut usize,
) -> Result<(), String> {
    let total = items.len() as u64;
    let missing: Vec<&Item> = items.iter().filter(|i| !i.present).collect();
    let mut copies: Vec<&Item> = Vec::new();
    for &it in &missing {
        let (real, to) = (it.real.clone(), it.dest.clone());
        if !blocking(&it.dest, move || fsx::can_link(&real, &to)).await? {
            copies.push(it);
        }
    }
    let need: u64 = copies.iter().map(|i| i.size).sum();
    if need > 0 {
        let d = crate::libraries::disk(&dest.path).await;
        if d.accessible && u64::try_from(d.free_space).is_ok_and(|f| f < need) {
            return Err(format!(
                "Not enough free space in \"{}\": {need} bytes needed",
                dest.path
            ));
        }
    }
    *done += missing.len() - copies.len();
    for it in &copies {
        ctx.report(*done as u64, Some(total));
        let (real, tmp) = (it.real.clone(), it.staged.clone());
        blocking(&it.dest, move || fsx::copy_into(&real, &tmp)).await?;
        *done += 1;
    }
    for it in missing {
        let (real, tmp, to) = (it.real.clone(), it.staged.clone(), it.dest.clone());
        let named = blocking(&it.dest, move || match tmp.exists() {
            true => fsx::place_copy(&real, &tmp, &to),
            false => Ok(fsx::link_new(&real, &to)?.unwrap_or(false)),
        });
        if !named.await? {
            return Err(format!("{} appeared during the move", it.dest.display()));
        }
        created.push(it);
    }
    Ok(())
}

/// Makes the new directory entries durable: every directory from each destination up to `root`.
/// Unix only; a filesystem that cannot sync a directory is taken as already durable.
#[cfg_attr(not(unix), allow(unused_variables))]
fn sync_dirs(root: &Path, dests: &[PathBuf]) -> io::Result<()> {
    #[cfg(unix)]
    {
        let mut dirs = std::collections::BTreeSet::new();
        for d in dests {
            let mut p = d.parent();
            while let Some(x) = p.filter(|x| x.starts_with(root)) {
                dirs.insert(x.to_path_buf());
                p = x.parent();
            }
        }
        for d in dirs {
            match fs::File::open(&d).and_then(|f| f.sync_all()) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
                    ) => {}
                r => r?,
            }
        }
    }
    Ok(())
}

/// Whether a file row sits at `folder`/`rel`.
async fn held(st: &AppState, folder: &str, rel: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_files f JOIN library_folders lf ON lf.id = f."folderId"
           WHERE lf.path = $1 AND f."relativePath" = $2)"#,
    )
    .bind(folder)
    .bind(rel)
    .fetch_one(&st.db)
    .await
}

/// Whether the destination is a file of the source's size.
async fn landed(m: &Move) -> bool {
    let (from, to) = (
        tokio::fs::metadata(&m.from).await,
        tokio::fs::metadata(&m.to).await,
    );
    match (from, to) {
        (Ok(a), Ok(b)) => b.is_file() && a.len() == b.len(),
        // A source already gone has nothing to lose.
        (Err(e), _) => e.kind() == io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Unlinks the moved sources no row points at again, pruning the directories they empty; returns
/// those that could not be unlinked.
async fn unlink_sources(st: &AppState, id: i32, moves: Vec<Move>) -> Vec<Move> {
    let mut left = Vec::new();
    for m in moves {
        match held(st, &m.folder, &m.rel).await {
            Ok(true) => continue,
            Ok(false) if !landed(&m).await => {
                tracing::warn!(
                    "Move of media #{id}: source kept, no copy at {}",
                    m.to.display()
                );
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!("Moved media #{id}, source kept: {}: {e}", m.from.display());
                left.push(m);
                continue;
            }
        }
        let (folder, from) = (m.folder.clone(), m.from.clone());
        let gone = blocking(&m.from, move || {
            fsx::unlink_contained(&fsx::Root::open(&folder)?, &from)?;
            if let Some(dir) = from.parent() {
                fsx::prune_empty(Path::new(&folder), dir);
            }
            Ok(())
        });
        if let Err(e) = gone.await {
            tracing::warn!("Moved media #{id}, source kept: {e}");
            left.push(m);
        }
    }
    left
}

/// A committed move whose sources could not all be unlinked (a crash, a busy file) finishes here
/// on the media's next move, which carries the ones still stuck into its own journal; a source a row points at again is left alone.
async fn finish_pending(st: &AppState, id: i32) -> Vec<Move> {
    let Some((moves, true)) = sqlx::query_as::<_, (sqlx::types::Json<Vec<Move>>, bool)>(
        r#"SELECT plan, committed FROM media_moves WHERE "mediaId" = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()
    .map(|(m, c)| (m.0, c)) else {
        return vec![];
    };
    let mut todo = Vec::new();
    for m in moves.into_iter().filter(|m| !m.keep) {
        // Before the comparison, which reads both files in full.
        if held(st, &m.folder, &m.rel).await.unwrap_or(false) {
            continue;
        }
        if same_copy(m.from.clone(), m.to.clone()).await {
            todo.push(m);
        } else {
            tracing::warn!(
                "Move of media #{id}: source kept, no identical copy at {}",
                m.to.display()
            );
        }
    }
    let left = unlink_sources(st, id, todo).await;
    settle_journal(st, id, left.clone()).await;
    left
}

/// Boot sweep of `media_moves`: a committed move unlinks its leftover sources, an uncommitted one
/// removes the copies it made (its rows still point at the sources).
pub async fn recover(st: &AppState) {
    let ids = sqlx::query_scalar::<_, i32>(r#"SELECT "mediaId" FROM media_moves"#)
        .fetch_all(&st.db)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("Move journals not listed: {e}");
            vec![]
        });
    for id in ids {
        let _guard = st.ingest.media.lock(id).await;
        let _moves = st.folder_moves.read().await;
        let _beside = st.ingest.beside.lock(id).await;
        match lock_move(st, id).await {
            Ok(Some(_lock)) => {
                finish_pending(st, id).await;
                discard_uncommitted(st, id).await;
            }
            Ok(None) => tracing::info!("Move journal of media #{id} skipped: a move is running"),
            Err(e) => tracing::warn!("Move journal of media #{id} not swept: {e}"),
        }
    }
}

async fn discard_uncommitted(st: &AppState, id: i32) {
    let Ok(Some(moves)) = sqlx::query_scalar::<_, sqlx::types::Json<Vec<Move>>>(
        r#"SELECT plan FROM media_moves WHERE "mediaId" = $1 AND NOT committed"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    else {
        return;
    };
    for m in moves.0.iter().filter(|m| m.created) {
        if let (Some(tmp), Ok(root)) = (&m.staged, fsx::Root::open(&m.dest_folder)) {
            let _ = fsx::unlink_contained(&root, tmp);
        }
        if held(st, &m.dest_folder, &m.rel).await.unwrap_or(true)
            || !same_copy(m.from.clone(), m.to.clone()).await
        {
            continue;
        }
        let gone =
            fsx::Root::open(&m.dest_folder).and_then(|root| fsx::unlink_contained(&root, &m.to));
        match gone {
            Ok(_) => {
                if let Some(dir) = m.to.parent() {
                    fsx::prune_empty(Path::new(&m.dest_folder), dir);
                }
            }
            Err(e) => tracing::warn!(
                "Move of media #{id} interrupted, copy kept: {}: {e}",
                m.to.display()
            ),
        }
    }
    settle_journal(st, id, vec![]).await;
}

/// Drops the journal once every source is gone, else keeps the sources still to unlink.
async fn settle_journal(st: &AppState, id: i32, left: Vec<Move>) {
    let r = if left.is_empty() {
        sqlx::query(r#"DELETE FROM media_moves WHERE "mediaId" = $1"#)
            .bind(id)
            .execute(&st.db)
            .await
            .map(drop)
    } else {
        let j = Journal {
            committed: true,
            moves: left,
        };
        save_journal(&st.db, id, &j).await
    };
    if let Err(e) = r {
        tracing::warn!("Move journal of media #{id} not settled: {e}");
    }
}

/// Removes what this run made, then drops the journal (but the sources still owed) when nothing was
/// left, so a boot sweep only sees crashes.
async fn abort(
    st: &AppState,
    id: i32,
    droot: &fsx::Root,
    folder: &str,
    items: &[Item],
    created: &[&Item],
    carried: &[Move],
) {
    let mut made: Vec<&Path> = items.iter().map(|i| i.staged.as_path()).collect();
    let mut clean = true;
    for i in created {
        match held(st, folder, &i.rel).await {
            Ok(false) => made.push(&i.dest),
            Ok(true) => {}
            Err(_) => clean = false,
        }
    }
    for p in made {
        if let Err(e) = fsx::unlink_contained(droot, p) {
            tracing::warn!("Move rolled back, copy kept: {}: {e}", p.display());
            clean = false;
        } else if let Some(dir) = p.parent() {
            fsx::prune_empty(Path::new(folder), dir);
        }
    }
    if clean {
        settle_journal(st, id, carried.to_vec()).await;
    }
}

/// One source checked against its destination (rule 103).
async fn item(
    row: Row,
    folder: String,
    rel: String,
    dest: &Dest,
    droot: &fsx::Root,
) -> Result<Item, String> {
    let outside = || format!("\"{rel}\" would leave its folder");
    let src = fsx::locate(&folder, &rel).ok_or_else(outside)?;
    let to = fsx::locate(&dest.path, &rel).ok_or_else(outside)?;
    let (real, meta) = fsx::regular_source(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    if !to.parent().is_some_and(|p| droot.contains(p, true)) {
        return Err(outside());
    }
    let present = match fs::symlink_metadata(&to) {
        Ok(_) if same_copy(real.clone(), to.clone()).await => true,
        Ok(_) => return Err(format!("{} already exists", to.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("{}: {e}", to.display())),
    };
    let staged = fsx::tmp_beside(&to).ok_or_else(outside)?;
    Ok(Item {
        staged,
        row,
        rel,
        src,
        real,
        src_folder: folder,
        dest: to,
        size: meta.len(),
        present,
        keep: false,
    })
}

/// Everything outside the destination folder that must follow the media, checked before any copy (rule 103).
async fn plan(st: &AppState, id: i32, dest: &Dest, droot: &fsx::Root) -> Result<Vec<Item>, String> {
    let db = |e: sqlx::Error| e.to_string();
    let files = sqlx::query_as::<_, (i32, String, String)>(
        r#"SELECT f.id, lf.path, f."relativePath" FROM media_files f
           JOIN library_folders lf ON lf.id = f."folderId"
           WHERE f."mediaId" = $1 AND f."folderId" <> $2 ORDER BY f.id"#,
    )
    .bind(id)
    .bind(dest.id)
    .fetch_all(&st.db)
    .await
    .map_err(db)?;
    let subs = sqlx::query_as::<_, (i32, String, String)>(
        r#"SELECT s.id, s."filePath", lf.path FROM subtitle_files s
           LEFT JOIN media_files f ON f.id = s."mediaFileId"
           LEFT JOIN media_target_folders t ON t."mediaId" = COALESCE(s."mediaId", f."mediaId")
           JOIN library_folders lf ON lf.id = COALESCE(f."folderId", t."folderId")
           WHERE COALESCE(s."mediaId", f."mediaId") = $1 AND btrim(COALESCE(s."filePath", '')) <> ''
             AND lf.id <> $2 ORDER BY s.id"#,
    )
    .bind(id)
    .bind(dest.id)
    .fetch_all(&st.db)
    .await
    .map_err(db)?;
    let mut items = Vec::with_capacity(files.len() + subs.len());
    for (fid, folder, rel) in files {
        items.push(item(Row::File(fid), folder, rel, dest, droot).await?);
    }
    for (sid, stored, folder) in subs {
        let rel = relative_of(&folder, &stored)
            .ok_or_else(|| format!("Subtitle #{sid} is outside its folder"))?;
        let row = Row::Sub {
            id: sid,
            stored,
            rel: rel.clone(),
        };
        let mut it = item(row, folder, rel, dest, droot).await?;
        it.keep = shared_with_others(st, id, &it).await.map_err(db)?;
        items.push(it);
    }
    let exts = companion_exts(&st.db).await.map_err(db)?;
    let videos: Vec<(String, String)> = items
        .iter()
        .filter(|i| matches!(i.row, Row::File(_)))
        .map(|i| (i.src_folder.clone(), i.rel.clone()))
        .collect();
    for (folder, rel) in videos {
        let (dir, name) = rel.rsplit_once('/').unwrap_or(("", &rel));
        if !is_video(name) {
            continue;
        }
        let Some(src_dir) =
            fsx::locate(&folder, &rel).and_then(|p| p.parent().map(Path::to_path_buf))
        else {
            continue;
        };
        for extra in companion_names(&src_dir, split_ext(name).0, &exts) {
            let crel = if dir.is_empty() {
                extra
            } else {
                format!("{dir}/{extra}")
            };
            if items
                .iter()
                .any(|i| i.src_folder == folder && i.rel == crel)
            {
                continue;
            }
            match item(Row::Extra, folder.clone(), crel.clone(), dest, droot).await {
                Ok(it) => items.push(it),
                Err(e) => tracing::warn!("Sidecar \"{crel}\" stays behind: {e}"),
            }
        }
    }
    let rels: Vec<&str> = items
        .iter()
        .filter_map(|i| match &i.row {
            Row::File(_) => Some(i.rel.as_str()),
            _ => None,
        })
        .collect();
    let held = sqlx::query_scalar::<_, String>(
        r#"SELECT "relativePath" FROM media_files WHERE "folderId" = $1 AND "relativePath" = ANY($2)"#,
    )
    .bind(dest.id)
    .bind(&rels)
    .fetch_optional(&st.db)
    .await
    .map_err(db)?;
    match held {
        Some(rel) => Err(format!("The destination folder already holds \"{rel}\"")),
        None => Ok(items),
    }
}

/// The path of a stored subtitle relative to its folder root.
fn relative_of(folder: &str, stored: &str) -> Option<String> {
    resolve_subtitle_absolute_path(folder, stored)
        .and_then(|abs| relative_path_under_root(folder, &abs))
}

/// Whether a subtitle row of another media resolves to this item's source file.
async fn shared_with_others(st: &AppState, id: i32, it: &Item) -> sqlx::Result<bool> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT s."filePath", lf.path FROM subtitle_files s
           LEFT JOIN media_files f ON f.id = s."mediaFileId"
           LEFT JOIN media_target_folders t ON t."mediaId" = COALESCE(s."mediaId", f."mediaId")
           JOIN library_folders lf ON lf.id = COALESCE(f."folderId", t."folderId")
           WHERE COALESCE(s."mediaId", f."mediaId") <> $1
             AND right(btrim(s."filePath"), length($2)) = $2"#,
    )
    .bind(id)
    .bind(&it.rel)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.iter().any(|(stored, folder)| {
        relative_of(folder, stored)
            .and_then(|r| fsx::locate(folder, &r))
            .as_deref()
            == Some(&*it.src)
    }))
}

/// A destination already holding the source's bytes (rule 103): the same inode on one device, else the
/// same size and content hash.
async fn same_copy(a: PathBuf, b: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || {
        let (Ok(x), Ok(y)) = (fs::metadata(&a), fs::metadata(&b)) else {
            return false;
        };
        if !x.is_file() || !y.is_file() {
            return false;
        }
        match same_inode(&x, &y) {
            Some(same) => same,
            None => {
                x.len() == y.len() && matches!((digest(&a), digest(&b)), (Ok(p), Ok(q)) if p == q)
            }
        }
    })
    .await
    .unwrap_or(false)
}

/// `Some(same inode)` when both files are on one device, `None` when they are not.
fn same_inode(x: &fs::Metadata, y: &fs::Metadata) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (x.dev() == y.dev()).then(|| x.ino() == y.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = (x, y);
        None
    }
}

fn digest(p: &Path) -> io::Result<Vec<u8>> {
    use io::Read;
    let mut f = fs::File::open(p)?;
    let (mut h, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(h.finalize().to_vec()),
            n => h.update(&buf[..n]),
        }
    }
}

/// Re-aims the rows at the destination in one transaction, journal included (rule 104).
async fn commit(
    st: &AppState,
    id: i32,
    dest: &Dest,
    items: &[Item],
    journal: &Journal,
) -> sqlx::Result<()> {
    let mut tx = st.db.begin().await?;
    let mut files = Vec::new();
    for it in items {
        match &it.row {
            Row::File(f) => files.push(*f),
            Row::Sub { id, stored, rel } if stored != rel => {
                sqlx::query(r#"UPDATE subtitle_files SET "filePath" = $2 WHERE id = $1"#)
                    .bind(id)
                    .bind(rel)
                    .execute(&mut *tx)
                    .await?;
            }
            Row::Sub { .. } | Row::Extra => {}
        }
    }
    sqlx::query(r#"UPDATE media_files SET "folderId" = $1 WHERE id = ANY($2)"#)
        .bind(dest.id)
        .bind(&files)
        .execute(&mut *tx)
        .await?;
    sqlx::query(r#"UPDATE wants SET "folderId" = $1 WHERE "mediaId" = $2"#)
        .bind(dest.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        r#"UPDATE media SET "libraryId" = $1 WHERE id = $2 AND "libraryId" IS DISTINCT FROM $1"#,
    )
    .bind(dest.library_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    save_journal(&mut *tx, id, journal).await?;
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_same_bytes_across_devices_are_ours() {
        use std::os::unix::fs::MetadataExt;
        let shm = PathBuf::from("/dev/shm");
        let here = std::env::temp_dir();
        let (Ok(x), Ok(y)) = (fs::metadata(&shm), fs::metadata(&here)) else {
            return;
        };
        if x.dev() == y.dev() {
            return;
        }
        let n = std::process::id();
        let (a, b, c) = (
            here.join(format!("fliks-copy-a-{n}")),
            shm.join(format!("fliks-copy-b-{n}")),
            shm.join(format!("fliks-copy-c-{n}")),
        );
        fs::write(&a, b"same bytes").unwrap();
        fs::write(&b, b"same bytes").unwrap();
        fs::write(&c, b"othr bytes").unwrap();
        let (ours, other) = (
            same_copy(a.clone(), b.clone()).await,
            same_copy(a.clone(), c.clone()).await,
        );
        for p in [&a, &b, &c] {
            fs::remove_file(p).unwrap();
        }
        assert!(ours && !other);
    }
}
