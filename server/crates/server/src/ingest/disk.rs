//! Disk import routes (`ingest.md` rules 60-93): orphan scan, preview, relink and its batch.
use super::{
    MediaRow, books, comics, fsx,
    library::{self, caller_nums, file_name},
    load_media, music, naming_formats, record,
    rescan::{Slots, link_in_place, resolve_episodes},
    transfer::Method,
};
use crate::libraries::order::{ProviderOrder, Stored, for_kind, from_payload};
use crate::sync::MutexExt;
use crate::{
    events::{
        DomainEvent, Num, SseEvent, Subject as Subj,
        event::{EpisodeRef, ImportSource},
    },
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller, StreamAuthed},
        validate::{PathParams, ValidJson},
    },
    libraries::{accessible_library_ids, paths_visible},
    media::service::{self as mw, body::Body},
    state::AppState,
    tasks::{self, NewTask, Origin, TaskCtx, TaskError, TaskState},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, State},
    http::{
        StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
    routing::{get, post},
};
use fliks_domain::{
    acl::{Action, Subject},
    media::{bonus::is_bonus_dir, kind::MediaKind, path::resolve},
    metadata::{
        book_match::{MIN_CONFIDENCE, title_similarity},
        limiter::Priority,
    },
    naming::{
        self, EpisodeNumbers, episode_numbers_explicit, is_special_file, validate_folder_name,
        validate_folder_path,
    },
    release::parsing::quality::parse_release_quality,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/imports/library/{libraryId}/orphans/scan", post(scan))
        .route("/api/imports/orphans/preview", post(preview))
        .route("/api/imports/orphans/cover", get(cover))
        .route(
            "/api/imports/library/orphans/relink-batch",
            post(relink_batch).layer(DefaultBodyLimit::max(RELINK_BODY_LIMIT)),
        )
        .route(
            "/api/imports/library/orphans/relink",
            post(relink).layer(DefaultBodyLimit::max(RELINK_BODY_LIMIT)),
        )
}

/// A relink body lists every file of a scan: a series library goes far past the global JSON cap.
const RELINK_BODY_LIMIT: usize = 16 << 20;

pub fn reads_own_body(path: &str) -> bool {
    matches!(
        path,
        "/api/imports/library/orphans/relink" | "/api/imports/library/orphans/relink-batch"
    )
}

struct Lib {
    id: i32,
    name: String,
    path: String,
    folders: Vec<crate::libraries::Folder>,
    types: Vec<MediaKind>,
    order: ProviderOrder,
    dq: Option<i32>,
    dl: Option<i32>,
}

impl Lib {
    /// The path of library folder `id`, or the first folder's when it is absent or unknown.
    fn root_of(&self, id: Option<i32>) -> &str {
        self.folder_of(id).map_or(&self.path, |f| &f.path)
    }

    /// Library folder `id`, or the first one when it is absent or unknown.
    fn folder_of(&self, id: Option<i32>) -> Option<&crate::libraries::Folder> {
        id.and_then(|i| self.folders.iter().find(|f| f.id == i))
            .or_else(|| self.folders.first())
    }
}

/// `requirePathFor`: 404 unknown, 400 without a root path.
async fn require_path(st: &AppState, id: i32) -> Result<Lib, AppError> {
    let r = sqlx::query!(
        r#"SELECT l.id, l.name, df.path AS "path?", l."mediaTypes" AS types,
                  l."providerOrder" AS "order: Stored", l."defaultQualityProfileId" AS dq,
                  l."defaultLanguageProfileId" AS dl
           FROM libraries l LEFT JOIN library_default_folders df ON df."libraryId" = l.id WHERE l.id = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Library #{id} not found")))?;
    let Some(path) = r.path.filter(|p| !p.is_empty()) else {
        return Err(AppError::bad_request(format!(
            "Library #{id} has no root path configured"
        )));
    };
    let folders = sqlx::query!(
        r#"SELECT id, path FROM library_folders WHERE "libraryId" = $1 ORDER BY position, id"#,
        id
    )
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .map(|f| crate::libraries::Folder {
        id: f.id,
        path: f.path,
    })
    .collect();
    Ok(Lib {
        id: r.id,
        name: r.name,
        path,
        folders,
        types: serde_json::from_value::<Vec<String>>(r.types)
            .unwrap_or_default()
            .iter()
            .filter_map(|t| MediaKind::parse(t))
            .collect(),
        order: r.order.0,
        dq: r.dq,
        dl: r.dl,
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct FileEntry {
    file_path: String,
    filename: String,
    size: u64,
    quality_name: &'static str,
    quality_id: u32,
    season_number: Option<i64>,
    episode_number: Option<i64>,
    episode_end: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    #[serde(skip_serializing_if = "Option::is_none")]
    folder_id: Option<i32>,
    group_key: String,
    media_type: MediaKind,
    folder_name: String,
    guess_title: String,
    guess_year: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    guess_authors: Vec<String>,
    file_ids: Vec<record::FileId>,
    suggested_provider: String,
    /// The title the group adds to, when the library holds it already.
    #[serde(skip_serializing_if = "Option::is_none")]
    media_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    media_title: Option<String>,
    /// A multi-file title with a file still settling waits whole (`library-watch.md` rule 21).
    #[serde(skip)]
    held: bool,
    files: Vec<FileEntry>,
}

/// Whether a listing of the library folder reaches the file at `rel` (kind, depth, hidden names and bonus
/// folders as `collect` reads them): what the rows of a watched folder are compared against.
pub(crate) fn is_listed(rel: &str, types: &[MediaKind]) -> bool {
    let segs: Vec<&str> = rel.split('/').collect();
    let Some((name, dirs)) = segs.split_last() else {
        return false;
    };
    let Some(kind) = super::kind_of(types, name) else {
        return false;
    };
    segs.len() <= if kind.is_video() { 4 } else { BOOK_DEPTH + 1 }
        && !is_hidden(name, false)
        && !dirs.iter().any(|d| is_hidden(d, true))
        && !dirs.iter().skip(1).any(|d| is_bonus_dir(d))
}

/// What a listing could not settle: it stopped at an unreadable entry, or met a link to nothing.
#[derive(Debug, Default)]
pub struct Listing {
    pub complete: bool,
    /// Video links whose target cannot be read (a dropped branch or a debrid link): present, not removable.
    pub dangling: Vec<PathBuf>,
    /// Every directory the walk read: a watch listens to each of them.
    pub dirs: Vec<PathBuf>,
    /// The directories below the root that hold no entry at all: an unmounted share leaves one.
    pub empty_dirs: Vec<PathBuf>,
    /// Files of a format a comic-only library cannot read (`ingest.md` rule 108).
    pub skipped: Vec<PathBuf>,
}

/// Ebook and archive formats a comic library does not take, reported by the scan.
const UNSUPPORTED: [&str; 10] = [
    "mobi", "azw", "azw3", "kfx", "fb2", "djvu", "zip", "rar", "7z", "tar",
];

fn is_unsupported(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| UNSUPPORTED.contains(&e.to_ascii_lowercase().as_str()))
}

/// A file the scan left out and why (`ingest.md` rule 108).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Skipped {
    file_path: String,
    filename: String,
    reason: &'static str,
}

impl Skipped {
    fn new(p: &Path, reason: &'static str) -> Self {
        Self {
            file_path: p.to_string_lossy().into_owned(),
            filename: file_name(p),
            reason,
        }
    }
}

/// Rule 62: Fliks's own temporaries, AppleDouble files, rsync temporaries and system folders never count.
pub(crate) fn is_hidden(name: &str, dir: bool) -> bool {
    if dir {
        name.starts_with(".fliks-") || is_system_dir(name)
    } else {
        name.starts_with('.')
    }
}

fn is_system_dir(name: &str) -> bool {
    matches!(
        name,
        "@eaDir"
            | "#recycle"
            | "@Recycle"
            | "$RECYCLE.BIN"
            | ".AppleDouble"
            | ".Trashes"
            | ".Trash"
            | ".Spotlight-V100"
            | ".fseventsd"
            | ".TemporaryItems"
    )
}

/// Rule 62: depth 3, bonus folders below the scan root skipped, regular video files only. Book
/// files, when the library takes books, are read one level deeper and never through a link.
pub(crate) fn collect(dir: &Path, depth: usize, types: &[MediaKind], out: &mut Vec<PathBuf>) {
    collect_checked(dir, depth, types, out);
}

/// [`collect`] that also reports whether the listing was complete: an entry that fails to read ends it.
pub(crate) fn collect_checked(
    dir: &Path,
    depth: usize,
    types: &[MediaKind],
    out: &mut Vec<PathBuf>,
) -> Listing {
    let mut listing = Listing {
        complete: true,
        ..Listing::default()
    };
    walk_dir(dir, depth, types, out, &mut listing);
    listing
}

fn walk_dir(
    dir: &Path,
    depth: usize,
    types: &[MediaKind],
    out: &mut Vec<PathBuf>,
    listing: &mut Listing,
) {
    let book = types.contains(&MediaKind::Book);
    let comic = types.contains(&MediaKind::Comic);
    if depth
        > if types.iter().any(|k| !k.is_video()) {
            BOOK_DEPTH
        } else {
            3
        }
    {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        listing.complete = false;
        return;
    };
    listing.dirs.push(dir.to_path_buf());
    let mut entries = vec![];
    let mut any = false;
    for e in rd {
        any = true;
        match e {
            Ok(e) => entries.push(e),
            Err(_) => listing.complete = false,
        }
    }
    if !any && depth > 0 {
        listing.empty_dirs.push(dir.to_path_buf());
    }
    entries.sort_by_key(|e| e.file_name());
    let mut subdirs = vec![];
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let kind = e.file_type();
        let Ok(kind) = kind else {
            listing.complete = false;
            continue;
        };
        if is_hidden(&name, kind.is_dir()) {
            continue;
        }
        if kind.is_dir() {
            if !(depth > 0 && is_bonus_dir(&name)) {
                subdirs.push(e.path());
            }
        } else if let Some(k) = super::kind_of(types, &name) {
            if !k.is_video() {
                if kind.is_file() {
                    out.push(e.path());
                }
            } else if depth <= 3 {
                match fs::metadata(e.path()) {
                    Ok(m) if m.is_file() => out.push(e.path()),
                    Err(_) if kind.is_symlink() => listing.dangling.push(e.path()),
                    Err(_) => listing.complete = false,
                    Ok(_) => {}
                }
            }
        } else if comic && !book && kind.is_file() && is_unsupported(&name) {
            listing.skipped.push(e.path());
        }
    }
    for s in subdirs {
        walk_dir(&s, depth + 1, types, out, listing);
    }
}

/// `Author/Series/Title/CD1/part`: the root, four folders, then the file.
const BOOK_DEPTH: usize = 4;

/// The `OrphanScan` counter: files of every kind walked out of `total`, sent on each 25th.
struct Progress<'a> {
    ctx: &'a TaskCtx,
    root: &'a str,
    done: usize,
    total: usize,
}

impl Progress<'_> {
    fn emit(&self) {
        let (current, total) = (self.done, self.total);
        self.ctx.st.hub.emit_task(SseEvent::TaskProgress {
            command: "OrphanScan".into(),
            current: Num(current as f64),
            total: Num(total as f64),
            message: self.root.to_owned(),
            subject: None,
        });
        self.ctx.report(current as u64, Some(total as u64));
    }

    fn advance(&mut self, files: usize) {
        let before = self.done;
        self.done += files;
        if self.done / 25 != before / 25 {
            self.emit();
        }
    }
}

/// What one folder walk found.
pub struct Scanned {
    groups: Vec<Group>,
    skipped: Vec<Skipped>,
    /// Every entry was read: without it, files may be missing from the groups.
    complete: bool,
    scanned_files: usize,
    orphan_count: usize,
}

impl Scanned {
    /// The batch item of each group as the client's "import all" builds it (rule 73), every file explicit (rule 72b).
    pub(crate) fn items(&self, library_id: i32) -> Vec<Value> {
        self.groups
            .iter()
            .filter(|g| !g.held)
            .map(|g| {
                let mut item = json!({
                    "libraryId": library_id,
                    "type": g.media_type.as_str(),
                    "folderName": g.folder_name,
                    "folderId": g.folder_id,
                    "reorganize": false,
                    "files": g.files.iter().map(|f| json!({
                        "filePath": f.file_path,
                        "seasonNumber": f.season_number,
                        "episodeNumber": f.episode_number,
                        "episodeEnd": f.episode_end,
                    })).collect::<Vec<_>>(),
                });
                let named = g
                    .file_ids
                    .iter()
                    .find(|f| f.provider == g.suggested_provider);
                let more = match (g.media_id, named) {
                    (Some(id), _) => json!({"mediaId": id, "title": g.media_title}),
                    (None, Some(f)) => json!({"externalId": f.external_id, "provider": f.provider}),
                    (None, None) => json!({
                        "title": g.guess_title, "year": g.guess_year,
                        "provider": g.suggested_provider, "auto": true,
                    }),
                };
                item.as_object_mut()
                    .expect("an object")
                    .extend(more.as_object().cloned().unwrap_or_default());
                item
            })
            .collect()
    }

    /// The files of the groups that wait for a sibling still settling.
    pub(crate) fn held_files(&self) -> Vec<String> {
        self.groups
            .iter()
            .filter(|g| g.held)
            .flat_map(|g| g.files.iter().map(|f| f.file_path.clone()))
            .collect()
    }
}

/// A watched folder's burst: the files that settled and the ones still settling or unfinished, as the disk
/// names them. An unlinked file in neither does not exist for the scan.
#[derive(Default)]
pub(crate) struct Only {
    pub ready: Vec<PathBuf>,
    pub waiting: Vec<PathBuf>,
}

/// How long the stats of a burst, or of a previewed root, may take: a hung mount fails the root instead of blocking it.
const STAT_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The scan of a watched folder's burst (rule 72b), with no walk; `None` when the stats outlast the limit.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn scan_burst(
    ctx: &TaskCtx,
    root: &str,
    folder_id: i32,
    library: i32,
    types: &[MediaKind],
    order: &ProviderOrder,
    linked: &LinkedSet,
    only: &Only,
) -> Option<Scanned> {
    let target = Target {
        root,
        folder_id: Some(folder_id),
        library: Some(library),
    };
    scan_under(ctx, target, types, order, linked, Some(only)).await
}

/// What a scan reads: the folder, the library folder it tags its groups with and the library it belongs to.
struct Target<'a> {
    root: &'a str,
    folder_id: Option<i32>,
    library: Option<i32>,
}

/// The library's first provider that serves `kind`, else the admin's first, else the raw preference.
fn suggested(st: &AppState, order: &ProviderOrder, kind: MediaKind) -> String {
    let names = for_kind(order, kind);
    st.metadata
        .first_serving(names, kind)
        .or_else(|| st.metadata.resolve(None, kind))
        .map_or_else(
            || names.first().map_or("tmdb", String::as_str).to_owned(),
            |n| n.as_str().to_owned(),
        )
}

/// `scanOrphansUnder` (rules 62-66): reads only; `folder_id` tags the groups of a library folder. A burst
/// (`only`) reads the linked files under the root and the burst's own, with no walk; `None` is a stat past its limit.
async fn scan_under(
    ctx: &TaskCtx,
    target: Target<'_>,
    types: &[MediaKind],
    order: &ProviderOrder,
    linked: &LinkedSet,
    only: Option<&Only>,
) -> Option<Scanned> {
    let Target {
        root,
        folder_id,
        library,
    } = target;
    let st = &ctx.st;
    let r = PathBuf::from(root);
    let kinds = types.to_vec();
    let (all, unsupported, complete): (Vec<PathBuf>, _, bool) = match only {
        Some(o) => {
            let burst: Vec<PathBuf> = o.ready.iter().chain(&o.waiting).cloned().collect();
            let present = tokio::task::spawn_blocking(move || {
                burst
                    .into_iter()
                    .filter(|p| p.is_file())
                    .collect::<Vec<_>>()
            });
            let present = tokio::time::timeout(STAT_LIMIT, present)
                .await
                .ok()?
                .unwrap_or_default();
            let under = fsx::nfc_path(&r);
            // Compared normalised, kept as the disk names them: a file is listed once.
            let mut all: BTreeMap<PathBuf, PathBuf> = linked
                .keys()
                .filter(|p| p.starts_with(&under))
                .map(|p| (p.clone(), p.clone()))
                .collect();
            all.extend(present.into_iter().map(|p| (fsx::nfc_path(&p), p)));
            (all.into_values().collect(), vec![], true)
        }
        None => {
            let walk = tokio::task::spawn_blocking(move || {
                let mut out = vec![];
                let listing = collect_checked(&r, 0, &kinds, &mut out);
                let complete = listing.complete && listing.dangling.is_empty();
                (out, listing.skipped, complete)
            });
            walk.await.unwrap_or_default()
        }
    };
    let (mut book_files, mut comic_raw, mut music_files, mut podcast_files, mut video) =
        (vec![], vec![], vec![], vec![], vec![]);
    for p in &all {
        match super::kind_of(types, &file_name(p)) {
            Some(MediaKind::Book) => book_files.push(p),
            Some(MediaKind::Comic) => comic_raw.push(p),
            Some(MediaKind::Album) => music_files.push(p),
            Some(MediaKind::Podcast) => podcast_files.push(p),
            Some(MediaKind::Movie | MediaKind::Series) => video.push(p),
            None => {}
        }
    }
    let mut skipped: Vec<Skipped> = unsupported
        .iter()
        .map(|p| Skipped::new(p, "unsupported_format"))
        .collect();
    let mut comic_kept = vec![];
    for p in comic_raw {
        let text = file_name(p).to_ascii_lowercase().ends_with(".epub")
            && !is_linked(linked, p)
            && comics::is_text_epub(p).await;
        if text {
            skipped.push(Skipped::new(p, "text_epub"));
        } else {
            comic_kept.push(p);
        }
    }
    let comic_files = comic_kept;
    let unlinked: Vec<&PathBuf> = video
        .into_iter()
        .filter(|p| !is_linked(linked, *p))
        .collect();
    let total = unlinked.len()
        + book_files.len()
        + comic_files.len()
        + music_files.len()
        + podcast_files.len()
        + 1;
    let mut progress = Progress {
        ctx,
        root,
        done: 0,
        total,
    };
    progress.emit();
    let root_p = Path::new(root);
    let mut groups: Vec<Group> = vec![];
    let mut group_at: HashMap<String, usize> = HashMap::new();
    let mut orphan_count = 0;
    for abs in &unlinked {
        progress.advance(1);
        let name = file_name(abs);
        let abs_s = abs.to_string_lossy().into_owned();
        let (nums, rel, named, explicit) = episode_of(root_p, abs);
        let segs: Vec<&str> = rel.split('/').collect();
        let folder = if segs.len() > 1 {
            segs[0].to_owned()
        } else {
            String::new()
        };
        // Rule 63: the library's kinds decide first; a root file needs explicit numbering.
        let series = types.contains(&MediaKind::Series)
            && if folder.is_empty() && types.contains(&MediaKind::Movie) {
                explicit
            } else {
                named
            };
        let nums = nums.filter(|_| series);
        let media_type = if series {
            MediaKind::Series
        } else {
            MediaKind::Movie
        };
        if !types.contains(&media_type) {
            tracing::info!("OrphanScan: {abs_s} skipped, the library takes no {media_type:?}");
            continue;
        }
        if series && folder.is_empty() {
            tracing::info!("OrphanScan: {abs_s} skipped, an episode needs a series folder");
            continue;
        }
        let q = parse_release_quality(&name).quality;
        orphan_count += 1;
        let entry = FileEntry {
            file_path: abs_s.clone(),
            filename: name,
            size: tokio::fs::metadata(abs).await.map_or(0, |m| m.len()),
            quality_name: q.name,
            quality_id: q.id,
            season_number: nums.map(|n| n.season),
            episode_number: nums.map(|n| n.episode),
            episode_end: nums.and_then(|n| n.episode_end),
        };
        let key = if series {
            format!("series:{folder}")
        } else {
            format!("movie:{abs_s}")
        };
        match group_at.get(&key) {
            Some(&i) => groups[i].files.push(entry),
            None => {
                group_at.insert(key.clone(), groups.len());
                groups.push(Group {
                    folder_id,
                    group_key: key,
                    media_type,
                    folder_name: folder.clone(),
                    guess_title: folder,
                    guess_year: None,
                    guess_authors: vec![],
                    file_ids: vec![],
                    suggested_provider: suggested(st, order, media_type),
                    media_id: None,
                    media_title: None,
                    held: false,
                    files: vec![entry],
                });
            }
        }
    }
    for g in &mut groups {
        let sample = PathBuf::from(&g.files[0].file_path);
        let dir = root_p.join(&g.folder_name);
        let record = record::of_group(&record::Group {
            kind: g.media_type,
            root: root_p,
            dir: &dir,
            sample: &sample,
            at_root: g.folder_name.is_empty(),
        })
        .await;
        let (title, year) = record::title_year(record.as_ref());
        g.guess_title = title.unwrap_or_else(|| g.folder_name.clone());
        g.guess_year = year;
        g.file_ids = record.as_ref().map(record::file_ids).unwrap_or_default();
        (g.media_id, g.media_title) = named_media(st, library, g.media_type, &g.folder_name).await;
    }
    let works = book_groups(
        root_p,
        folder_id,
        &suggested(st, order, MediaKind::Book),
        &book_files,
        linked,
    )
    .await;
    orphan_count += works.iter().map(|g| g.files.len()).sum::<usize>();
    groups.extend(works);
    progress.advance(book_files.len());
    let volumes = comic_groups(
        root_p,
        folder_id,
        &suggested(st, order, MediaKind::Comic),
        &comic_files,
        linked,
    )
    .await;
    orphan_count += volumes.iter().map(|g| g.files.len()).sum::<usize>();
    groups.extend(volumes);
    progress.advance(comic_files.len());
    let albums = music_groups(
        st,
        &mut progress,
        root_p,
        folder_id,
        &suggested(st, order, MediaKind::Album),
        &music_files,
        linked,
    )
    .await;
    orphan_count += albums.iter().map(|g| g.files.len()).sum::<usize>();
    groups.extend(albums);
    let mut shows = podcast_groups(
        root_p,
        folder_id,
        &suggested(st, order, MediaKind::Podcast),
        &podcast_files,
        linked,
    )
    .await;
    for g in &mut shows {
        (g.media_id, g.media_title) = named_media(st, library, g.media_type, &g.folder_name).await;
    }
    orphan_count += shows.iter().map(|g| g.files.len()).sum::<usize>();
    groups.extend(shows);
    if let Some(o) = only {
        let waits: HashSet<PathBuf> = o.waiting.iter().map(|p| fsx::nfc_path(p)).collect();
        let waiting = |f: &FileEntry| waits.contains(&fsx::nfc_path(Path::new(&f.file_path)));
        for g in &mut groups {
            if matches!(g.media_type, MediaKind::Album | MediaKind::Book) {
                g.held = g.files.iter().any(waiting);
            } else {
                // A file still settling or in back-off is not imported: the next burst offers it again.
                g.files.retain(|f| !waiting(f));
            }
        }
        groups.retain(|g| !g.files.is_empty());
    }
    progress.done = total;
    progress.emit();
    Some(Scanned {
        groups,
        skipped,
        complete,
        scanned_files: all.len(),
        orphan_count,
    })
}

/// The title a video or podcast group adds to: the one media of its kind holding its folder name.
async fn named_media(
    st: &AppState,
    library: Option<i32>,
    kind: MediaKind,
    folder: &str,
) -> (Option<i32>, Option<String>) {
    let Some(library) = library.filter(|_| matches!(kind, MediaKind::Series | MediaKind::Podcast))
    else {
        return (None, None);
    };
    let row = link::media_in_folder(&st.db, library, kind, folder)
        .await
        .ok()
        .flatten();
    (row.as_ref().map(|r| r.0), row.map(|r| r.1))
}

/// The title of a media that links a file of `linked`.
fn title_of(linked: &LinkedSet, media: i32) -> Option<String> {
    linked
        .values()
        .find(|l| l.media == media)
        .map(|l| l.title.clone())
}

/// Rule 63: a file's numbers, its path under the scan root, whether its name reads as an episode
/// and whether explicit numbering says so.
fn episode_of(root: &Path, abs: &Path) -> (Option<EpisodeNumbers>, String, bool, bool) {
    let parsed = episode_numbers_explicit(&file_name(abs), Some(&abs.to_string_lossy()));
    let rel = fsx::rel_under(root, abs).unwrap_or_default();
    let named = parsed.is_some() || is_special_file(&rel);
    let explicit = parsed.is_some_and(|(_, e)| e);
    (parsed.map(|(n, _)| n), rel, named, explicit)
}

/// Rule 72a: the files the scan groups under `root/folder` as one series, walked again.
async fn series_files(root: PathBuf, folder: &str, linked: &LinkedSet) -> Vec<RelinkFile> {
    let dir = root.join(folder);
    let all = tokio::task::spawn_blocking(move || {
        let mut out = vec![];
        collect(&dir, 1, &[MediaKind::Series], &mut out);
        out
    })
    .await
    .unwrap_or_default();
    let n = |v: i64| i32::try_from(v).ok();
    all.into_iter()
        .filter(|p| !is_linked(linked, p))
        .filter_map(|abs| {
            let (nums, _, series, _) = episode_of(&root, &abs);
            series.then(|| RelinkFile {
                path: abs.to_string_lossy().into_owned(),
                season: nums.and_then(|x| n(x.season)),
                episode: nums.and_then(|x| n(x.episode)),
                end: nums.and_then(|x| x.episode_end).and_then(n),
            })
        })
        .collect()
}

/// The works the book files make, one orphan group each for the works that have a file still
/// unlinked (`ingest.md` rules 102-103). `files` is every book file of the root, linked or not.
async fn book_groups(
    root: &Path,
    folder_id: Option<i32>,
    provider: &str,
    files: &[&PathBuf],
    linked: &LinkedSet,
) -> Vec<Group> {
    let by_rel: HashMap<String, &PathBuf> = files
        .iter()
        .filter_map(|p| Some((fsx::rel_under(root, p)?, *p)))
        .collect();
    let rels: Vec<String> = by_rel.keys().cloned().collect();
    let mut out = vec![];
    let owner = |r: &str| {
        linked_owner(linked, by_rel[r]).map(|l| books::plan::Owner {
            media: l.media,
            folder: l.folder.clone(),
        })
    };
    for w in books::plan::plan(&rels, owner) {
        let mut entries = vec![];
        for rel in &w.files {
            let abs = by_rel[rel];
            entries.push(FileEntry {
                file_path: abs.to_string_lossy().into_owned(),
                filename: file_name(abs),
                size: tokio::fs::metadata(abs).await.map_or(0, |m| m.len()),
                quality_name: "",
                quality_id: 0,
                season_number: None,
                episode_number: None,
                episode_end: None,
            });
        }
        let sample = PathBuf::from(&entries[0].file_path);
        let record = record::of_group(&record::Group {
            kind: MediaKind::Book,
            root,
            dir: root,
            sample: &sample,
            at_root: false,
        })
        .await;
        let (title, year) = record::title_year(record.as_ref());
        out.push(Group {
            folder_id,
            group_key: format!("book:{}", w.name_path),
            media_type: MediaKind::Book,
            folder_name: w.anchor.unwrap_or_default(),
            guess_title: title.unwrap_or(w.title),
            guess_year: year.or(w.year.map(i64::from)),
            guess_authors: record
                .as_ref()
                .map(|r| {
                    crate::metadata::books::people(r, "authors")
                        .into_iter()
                        .map(|(n, _)| n)
                        .collect()
                })
                .unwrap_or_default(),
            file_ids: record.as_ref().map(record::file_ids).unwrap_or_default(),
            suggested_provider: provider.to_owned(),
            media_id: w.media,
            media_title: w.media.and_then(|m| title_of(linked, m)),
            held: false,
            files: entries,
        });
    }
    out
}

/// The volumes the comic files make: the folder holding a file, a file at the root its own volume.
/// Only volumes with a file still unlinked are listed.
async fn comic_groups(
    root: &Path,
    folder_id: Option<i32>,
    provider: &str,
    files: &[&PathBuf],
    linked: &LinkedSet,
) -> Vec<Group> {
    let mut by_volume: std::collections::BTreeMap<String, Vec<&PathBuf>> = Default::default();
    for p in files {
        let Some(rel) = fsx::rel_under(root, p) else {
            continue;
        };
        let dir = rel.rsplit_once('/').map_or(rel.as_str(), |d| d.0);
        by_volume.entry(dir.to_owned()).or_default().push(p);
    }
    let mut out = vec![];
    for (dir, paths) in by_volume {
        if paths.iter().all(|p| is_linked(linked, *p)) {
            continue;
        }
        let at_root = !paths
            .iter()
            .any(|p| fsx::rel_under(root, p).is_some_and(|r| r.contains('/')));
        let owners: std::collections::BTreeSet<i32> = paths
            .iter()
            .filter_map(|p| linked_owner(linked, p).map(|l| l.media))
            .collect();
        let media = (owners.len() == 1)
            .then(|| owners.into_iter().next())
            .flatten();
        let mut entries = vec![];
        for p in paths.iter().filter(|p| !is_linked(linked, **p)) {
            entries.push(FileEntry {
                file_path: p.to_string_lossy().into_owned(),
                filename: file_name(p),
                size: tokio::fs::metadata(p).await.map_or(0, |m| m.len()),
                quality_name: "",
                quality_id: 0,
                season_number: None,
                episode_number: None,
                episode_end: None,
            });
        }
        let first = PathBuf::from(&entries[0].file_path);
        let record = record::of_group(&record::Group {
            kind: MediaKind::Comic,
            root,
            dir: root,
            sample: &first,
            at_root,
        })
        .await;
        let (title, year) = record::title_year(record.as_ref());
        out.push(Group {
            folder_id,
            group_key: format!("comic:{dir}"),
            media_type: MediaKind::Comic,
            folder_name: if at_root { String::new() } else { dir },
            guess_title: title.unwrap_or_default(),
            guess_year: year,
            guess_authors: vec![],
            file_ids: vec![],
            suggested_provider: provider.to_owned(),
            media_id: media,
            media_title: media.and_then(|m| title_of(linked, m)),
            held: false,
            files: entries,
        });
    }
    out
}

/// A podcast library's shows: one orphan group per folder under the root holding an unlinked audio
/// file; an episode at the root names no show and is skipped.
async fn podcast_groups(
    root: &Path,
    folder_id: Option<i32>,
    provider: &str,
    files: &[&PathBuf],
    linked: &LinkedSet,
) -> Vec<Group> {
    let mut shows: BTreeMap<String, Vec<FileEntry>> = BTreeMap::new();
    for abs in files.iter().filter(|p| !is_linked(linked, **p)) {
        let rel = fsx::rel_under(root, abs).unwrap_or_default();
        let Some((show, _)) = rel.split_once('/') else {
            tracing::info!("OrphanScan: {rel} skipped, an episode needs a show folder");
            continue;
        };
        shows.entry(show.to_owned()).or_default().push(FileEntry {
            file_path: abs.to_string_lossy().into_owned(),
            filename: file_name(abs),
            size: tokio::fs::metadata(abs).await.map_or(0, |m| m.len()),
            quality_name: "",
            quality_id: 0,
            season_number: None,
            episode_number: None,
            episode_end: None,
        });
    }
    shows
        .into_iter()
        .map(|(show, files)| Group {
            folder_id,
            group_key: format!("podcast:{show}"),
            media_type: MediaKind::Podcast,
            folder_name: show.clone(),
            guess_title: show,
            guess_year: None,
            guess_authors: vec![],
            file_ids: vec![],
            suggested_provider: provider.to_owned(),
            media_id: None,
            media_title: None,
            held: false,
            files,
        })
        .collect()
}

/// The tag probes of a scan in flight at once.
const MUSIC_PROBES: usize = 4;

/// The albums the audio files make: a folder with its disc folders is one unless its tags name several,
/// the files at the root one per album their tags name. Only albums with a file still unlinked are listed.
async fn music_groups(
    st: &AppState,
    progress: &mut Progress<'_>,
    root: &Path,
    folder_id: Option<i32>,
    provider: &str,
    files: &[&PathBuf],
    linked: &LinkedSet,
) -> Vec<Group> {
    let by_rel: HashMap<String, &PathBuf> = files
        .iter()
        .filter_map(|p| Some((fsx::rel_under(root, p)?, *p)))
        .collect();
    // The engine probe is the cheapest tag read; a few at once keep a large library's scan short.
    let all: Vec<(&String, &&PathBuf)> = by_rel.iter().collect();
    let mut entries = vec![];
    for chunk in all.chunks(MUSIC_PROBES) {
        entries.extend(
            futures_util::future::join_all(chunk.iter().map(|(rel, abs)| async move {
                match is_linked(linked, abs) {
                    false => music::group_entry(st, abs, rel).await,
                    true => {
                        let l = linked_owner(linked, abs);
                        fliks_domain::music::group::Entry {
                            rel: (*rel).clone(),
                            owner: l.map(|l| l.media),
                            album: l.map(|l| l.title.clone()).filter(|t| !t.is_empty()),
                            ..Default::default()
                        }
                    }
                }
            }))
            .await,
        );
        progress.advance(chunk.len());
    }
    let mut out = vec![];
    for album in fliks_domain::music::group::group(&entries) {
        let unlinked: Vec<&String> = album
            .files
            .iter()
            .filter(|r| !is_linked(linked, by_rel[*r]))
            .collect();
        if unlinked.is_empty() {
            continue;
        }
        let mut file_entries = vec![];
        for rel in &unlinked {
            let abs = by_rel[*rel];
            file_entries.push(FileEntry {
                file_path: abs.to_string_lossy().into_owned(),
                filename: file_name(abs),
                size: tokio::fs::metadata(abs).await.map_or(0, |m| m.len()),
                quality_name: "",
                quality_id: 0,
                season_number: None,
                episode_number: None,
                episode_end: None,
            });
        }
        let first = Path::new(&file_entries[0].file_path);
        let sample = music::sample(
            st,
            first,
            fsx::rel_under(root, first).as_deref(),
            (album.anchored, Some(album.single)),
        )
        .await;
        let (title, year) = record::title_year(Some(&sample.record));
        let folder = album.dir.rsplit('/').next().unwrap_or_default().to_owned();
        out.push(Group {
            folder_id,
            group_key: format!(
                "album:{}:{}",
                album.dir,
                album.key.as_deref().unwrap_or_default()
            ),
            media_type: MediaKind::Album,
            folder_name: if album.anchored {
                album.dir.clone()
            } else {
                String::new()
            },
            guess_title: title.unwrap_or(folder),
            guess_year: year,
            guess_authors: Some(sample.artist.clone())
                .filter(|a| !a.is_empty())
                .into_iter()
                .collect(),
            file_ids: sample
                .release
                .clone()
                .or(sample.release_group.clone())
                .map(|id| record::FileId {
                    provider: "musicbrainz",
                    external_id: id,
                })
                .into_iter()
                .collect(),
            suggested_provider: provider.to_owned(),
            media_id: album.owner,
            media_title: album.owner.and_then(|m| title_of(linked, m)),
            held: false,
            files: file_entries,
        });
    }
    out
}

fn scanned_json(
    root: &str,
    folders: Option<&[crate::libraries::Folder]>,
    s: &[Arc<Scanned>],
) -> Value {
    let scanned_files: usize = s.iter().map(|f| f.scanned_files).sum();
    let orphan_count: usize = s.iter().map(|f| f.orphan_count).sum();
    let groups: Vec<&Group> = s.iter().flat_map(|f| &f.groups).collect();
    let mut v = json!({
        "libraryPath": root,
        "groups": groups,
        "scannedFiles": scanned_files,
        "orphanCount": orphan_count,
        "skipped": s.iter().flat_map(|f| &f.skipped).collect::<Vec<_>>(),
    });
    if s.iter().any(|f| !f.complete) {
        v["incomplete"] = json!(true);
    }
    if let (Some(f), Some(o)) = (folders, v.as_object_mut()) {
        o.insert(
            "folders".into(),
            f.iter()
                .map(|f| json!({"id": f.id, "path": f.path}))
                .collect(),
        );
    }
    v
}

/// W12: paths compare NFC-normalised, so a macOS or ZFS listing in NFD still meets its row.
fn is_linked(linked: &LinkedSet, p: impl AsRef<Path>) -> bool {
    linked.contains_key(&fsx::nfc_path(p.as_ref()))
}

fn linked_owner(linked: &LinkedSet, p: impl AsRef<Path>) -> Option<&LinkedFile> {
    linked.get(&fsx::nfc_path(p.as_ref()))
}

/// A file the library links: its media, the media's folder name and its title.
#[derive(Clone)]
pub(crate) struct LinkedFile {
    pub media: i32,
    pub folder: String,
    pub title: String,
}

/// The linked files of a library by NFC-normalised absolute path.
pub(crate) type LinkedSet = HashMap<PathBuf, LinkedFile>;

/// Every linked file of the library, by NFC-normalised absolute path.
pub(crate) async fn linked_owners(st: &AppState, library: i32) -> Result<LinkedSet, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT mf."relativePath" AS rel, lf.path AS folder, mf."mediaId" AS media,
                  COALESCE(m."folderName", '') AS "owner!", COALESCE(m.title, '') AS "title!"
           FROM media_files mf JOIN library_folders lf ON lf.id = mf."folderId"
           LEFT JOIN media m ON m.id = mf."mediaId" WHERE lf."libraryId" = $1"#,
        library
    )
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .map(|r| {
        (
            fsx::nfc_path(Path::new(&resolve(
                &fliks_domain::media::path::join(&r.folder, &r.rel.replace('\\', "/")),
                "/",
            ))),
            LinkedFile {
                media: r.media,
                folder: r.owner,
                title: r.title,
            },
        )
    })
    .collect())
}

/// `POST /api/imports/library/:libraryId/orphans/scan` (rules 60, 70: ACL on the path).
#[utoipa::path(post, path = "/api/imports/library/{libraryId}/orphans/scan", responses((status = 201)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn scan(
    State(st): State<AppState>,
    a: ApiAuthed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Create, Subject::Media)?;
    let PathParams(id) = id?;
    if !accessible_library_ids(&st.db, &a).await?.contains(&id) {
        return Err(AppError::not_found(format!("Library #{id} not found")));
    }
    let lib = require_path(&st, id).await?;
    let mut scanned = vec![];
    for f in &lib.folders {
        let payload = json!({
            "path": resolve(&f.path, "/"),
            "folderId": f.id,
            "libraryId": id,
            "types": lib.types,
            "providerOrder": lib.order,
        });
        scanned.push(run_scan(&st, a.user().map(|u| u.user.id), payload).await?);
    }
    let mut v = scanned_json(&resolve(&lib.path, "/"), Some(&lib.folders), &scanned);
    if !paths_visible(a.perms())
        && let Some(o) = v.as_object_mut()
    {
        o.remove("libraryPath");
        o.remove("folders");
    }
    Ok((StatusCode::CREATED, Json(v)))
}

/// `POST /api/imports/orphans/preview` (rules 61, 71: `settings.access`, absolute paths only).
#[utoipa::path(post, path = "/api/imports/orphans/preview", responses((status = 201)))]
pub async fn preview(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(v): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Create, Subject::Media)?;
    a.require(Action::Manage, Subject::Settings)?;
    let b = Body::new(
        v,
        &["path", "mediaTypes", "preferredProvider", "providerOrder"],
    )?;
    let path = b.required(b.str("path")?, "path", "must be a string")?;
    let types = match b.strings("mediaTypes")? {
        Some(Some(t)) => t
            .iter()
            .map(|t| MediaKind::parse(t))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                AppError::bad_request(vec![format!(
                    "each value in mediaTypes {}",
                    MediaKind::one_of_message()
                )])
            })?,
        _ => MediaKind::ALL.to_vec(),
    };
    let preferred = b
        .str("preferredProvider")?
        .flatten()
        .filter(|p| !p.is_empty());
    let order = match b.0.get("providerOrder") {
        None | Some(Value::Null) => None,
        Some(v) => Some(crate::libraries::order::parse(&st, v, &Default::default())?),
    };
    let clean = crate::libraries::sanitize_path(&path);
    if !Path::new(&clean).is_absolute() {
        return Err(AppError::bad_request("Path must be absolute"));
    }
    let root = resolve(&clean, "/");
    let readable = async {
        let dir = tokio::fs::metadata(&root).await?.is_dir();
        if dir {
            drop(tokio::fs::read_dir(&root).await?);
        }
        Ok::<_, std::io::Error>(dir)
    };
    let why = match tokio::time::timeout(STAT_LIMIT, readable).await {
        Ok(Ok(true)) => None,
        Ok(Ok(false)) => Some("Not a directory"),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Some("Path not found"),
        _ => Some("Path not readable"),
    };
    if let Some(why) = why {
        return Err(AppError::bad_request(format!("{why}: {root}")));
    }
    let payload = match (order, preferred) {
        (Some(o), _) => json!({"path": root, "types": types, "providerOrder": o}),
        (None, p) => json!({"path": root, "types": types, "provider": p}),
    };
    let scanned = run_scan(&st, Some(a.user.id), payload).await?;
    Ok((
        StatusCode::CREATED,
        Json(scanned_json(&root, None, &[scanned])),
    ))
}

/// `GET /api/imports/orphans/cover?path=` (rule 107): the cover of a book, audio or video file not imported yet.
#[utoipa::path(get, path = "/api/imports/orphans/cover", responses((status = 200), (status = 404)))]
pub async fn cover(
    State(st): State<AppState>,
    StreamAuthed(a): StreamAuthed,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    a.require(Action::Create, Subject::Media)?;
    let none = || AppError::bare(StatusCode::NOT_FOUND);
    let path = q
        .get("path")
        .map(|p| crate::libraries::sanitize_path(p))
        .filter(|p| Path::new(p).is_absolute())
        .ok_or_else(none)?;
    let real = dunce::canonicalize(&path).map_err(|_| none())?;
    let name = file_name(&real);
    let (audio, video) = (music::is_music_file(&name), super::is_video(&name));
    if !(audio || video || books::is_book_file(&name)) || !may_read(&st, &a, &real).await? {
        return Err(none());
    }
    let bytes = if audio {
        music::file_cover(&real, library_root(&st, &real).await.as_deref()).await
    } else if video {
        sidecar_poster(&real, library_root(&st, &real).await.as_deref()).await
    } else {
        books::file_cover(&real).await
    }
    .ok_or_else(none)?;
    let mime = image::guess_format(&bytes)
        .map_err(|_| none())?
        .to_mime_type();
    Ok((
        [
            (CONTENT_TYPE, mime),
            (CACHE_CONTROL, "private, max-age=3600"),
        ],
        bytes,
    )
        .into_response())
}

/// The bytes of a video's sidecar poster, a file over 16 MiB left unread.
async fn sidecar_poster(video: &Path, root: Option<&Path>) -> Option<Vec<u8>> {
    let poster = record::video_poster(video, root).await?;
    let big = tokio::fs::metadata(&poster).await.ok()?.len() > 16 << 20;
    if big {
        return None;
    }
    tokio::fs::read(poster).await.ok()
}

/// The library folder a path sits under, none for a folder no library holds.
async fn library_root(st: &AppState, real: &Path) -> Option<PathBuf> {
    let roots: Vec<String> = sqlx::query_scalar(r#"SELECT path FROM library_folders"#)
        .fetch_all(&st.db)
        .await
        .ok()?;
    roots
        .iter()
        .filter_map(|r| dunce::canonicalize(resolve(r, "/")).ok())
        .filter(|r| real.starts_with(r))
        .max_by_key(|r| r.as_os_str().len())
}

/// A settings manager previews any folder (rule 71); anyone else reads under a library they can access.
async fn may_read(st: &AppState, a: &Authed, real: &Path) -> Result<bool, AppError> {
    if a.perms.can(Action::Manage, &Subject::Settings) {
        return Ok(true);
    }
    let ids = accessible_library_ids(&st.db, a).await?;
    let roots: Vec<String> =
        sqlx::query_scalar(r#"SELECT path FROM library_folders WHERE "libraryId" = ANY($1)"#)
            .bind(&ids)
            .fetch_all(&st.db)
            .await?;
    Ok(roots
        .iter()
        .any(|r| dunce::canonicalize(resolve(r, "/")).is_ok_and(|r| real.starts_with(r))))
}

#[utoipa::path(post, path = "/api/imports/library/orphans/relink", responses((status = 201)))]
pub async fn relink(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(v): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Create, Subject::Media)?;
    let mut d = parse_relink(v, "")?;
    d.priority = Priority::Interactive;
    check_transfer(&a, &d)?;
    Ok((StatusCode::CREATED, Json(relink_orphans(&st, &a, d).await?)))
}

#[utoipa::path(post, path = "/api/imports/library/orphans/relink-batch", responses((status = 201)))]
pub async fn relink_batch(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(v): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Create, Subject::Media)?;
    let b = Body::new(v, &["items"])?;
    let items = match b.0.get("items") {
        Some(Value::Array(a)) => a.clone(),
        _ => {
            return Err(AppError::bad_request(vec![
                "items must be an array".to_owned(),
            ]));
        }
    };
    let parsed = items
        .iter()
        .enumerate()
        .map(|(i, v)| parse_relink(v.clone(), &format!("items.{i}.")))
        .collect::<Result<Vec<_>, _>>()?;
    for d in &parsed {
        check_transfer(&a, d)?;
    }
    let n = parsed.len();
    let library = parsed.first().map_or(0, |d| d.library_id);
    let origin = Origin {
        kind: tasks::OriginKind::Library,
        user_id: Some(a.user.id),
        reference: None,
    };
    let new = NewTask::new("LibraryImport")
        .origin(origin)
        .payload(json!({"libraryId": library, "userId": a.user.id, "items": items}));
    let task = tasks::enqueue(&st, new)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "queued": n, "taskId": task.id })),
    ))
}

/// Runs one folder walk as an `OrphanScan` task and awaits its result.
async fn run_scan(
    st: &AppState,
    user: Option<i32>,
    payload: Value,
) -> Result<Arc<Scanned>, AppError> {
    let root = payload["path"].as_str().unwrap_or_default().to_owned();
    let new = NewTask::new("OrphanScan")
        .origin(Origin::manual(user))
        .subject(serde_json::to_value(Subj::titled(&root)).unwrap_or_default())
        .payload(payload);
    let ended = tasks::run_now_and_wait(st, new)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if ended.state != TaskState::Done {
        return Err(AppError::internal(format!(
            "The scan of {root} did not finish"
        )));
    }
    st.ingest
        .scans
        .get(ended.row.id)
        .ok_or_else(|| AppError::internal(format!("The scan of {root} is gone")))
}

/// The `OrphanScan` body: one folder walk; the groups wait in `Shared::scans` for the route.
pub async fn scan_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let p = &ctx.row.payload;
    let root = p["path"].as_str().unwrap_or_default().to_owned();
    let folder_id = p["folderId"].as_i64().and_then(|n| i32::try_from(n).ok());
    let types: Vec<MediaKind> = p["types"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|t| t.as_str().and_then(MediaKind::parse))
                .collect()
        })
        .unwrap_or_default();
    let order = from_payload(p);
    let library = p["libraryId"].as_i64().and_then(|n| i32::try_from(n).ok());
    let linked = match library {
        Some(lib) => linked_owners(&ctx.st, lib).await?,
        None => HashMap::new(),
    };
    let target = Target {
        root: &root,
        folder_id,
        library,
    };
    let scanned = scan_under(&ctx, target, &types, &order, &linked, None)
        .await
        .ok_or_else(|| TaskError::Failed("tasks.error.watch_stat_timeout".into()))?;
    let counts = json!({"scanned": scanned.scanned_files, "orphans": scanned.orphan_count});
    ctx.st.ingest.scans.put(ctx.row.id, scanned);
    Ok(Some(counts))
}

/// One key per orphan group (rule 64): a title with a folder by its root and folder, a movie or a loose file by its first file.
pub(crate) fn import_key(item: &Value) -> String {
    let (lib, kind) = (
        &item["libraryId"],
        item["type"].as_str().unwrap_or_default(),
    );
    let folder = item["folderName"].as_str().unwrap_or_default();
    match item["files"][0]["filePath"].as_str() {
        Some(path) if kind == "movie" || (folder.is_empty() && kind != "series") => {
            format!("import:{lib}:{kind}:{path}")
        }
        // Two library folders can each hold a folder of that name.
        _ => {
            let root = item["folderId"]
                .as_i64()
                .map(|id| id.to_string())
                .or_else(|| item["scanRoot"].as_str().map(str::to_owned))
                .unwrap_or_default();
            format!("import:{lib}:{kind}:{root}:{folder}")
        }
    }
}

/// The `LibraryTitle` child of item `index` of a library import batch.
pub(crate) fn batch_child(
    item: &Value,
    index: usize,
    total: usize,
    user: &Value,
    batch: i64,
) -> NewTask {
    let folder = item["folderName"].as_str().unwrap_or_default();
    NewTask::new("LibraryTitle")
        .subject(serde_json::to_value(Subj::titled(folder)).unwrap_or_default())
        .payload(json!({
            "source": "library", "index": index, "item": item, "userId": user, "key": import_key(item),
            "lane": format!("import-batch:{batch}"), "total": total,
        }))
}

/// The `LibraryImport` body: one `LibraryTitle` child per title, in order; a resumed body skips the ones it queued.
pub async fn batch_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let items = ctx.row.payload["items"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let user = ctx.row.payload["userId"].clone();
    let queued: Vec<i64> = sqlx::query_scalar(
        r#"SELECT (payload->>'index')::bigint FROM tasks WHERE "parentId" = $1"#,
    )
    .bind(ctx.row.id)
    .fetch_all(&st.db)
    .await?;
    let total = items.len();
    ctx.report(0, Some(total as u64));
    for (i, item) in items.iter().enumerate() {
        if ctx.cancel.is_cancelled() {
            return Err(TaskError::Cancelled);
        }
        if queued.contains(&(i as i64)) {
            continue;
        }
        let child = batch_child(item, i, total, &user, ctx.row.id);
        ctx.enqueue_child(child).await?;
    }
    ctx.set_phase("children").await?;
    Ok(Some(json!({"counts": {"total": total}})))
}

/// The `LibraryTitle` child of one scanned group of a watched folder; `seen` lists its files' size and mtime.
pub(crate) fn import_child(item: &Value, user: i32, seen: &[Value]) -> NewTask {
    let folder = item["folderName"].as_str().unwrap_or_default();
    let key = import_key(item);
    let name = [folder, item["title"].as_str().unwrap_or_default()]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    NewTask::new("LibraryTitle")
        .subject(serde_json::to_value(Subj::titled(name)).unwrap_or_default())
        .payload(json!({
            "source": "library", "index": 0, "item": item, "userId": user, "key": key,
            "lane": format!("import-watch:{}", item["folderId"]), "total": 1,
            "watch": {"folderId": item["folderId"], "files": seen},
        }))
}

/// The `LibraryTitle` body, one title of a library import (rule 73): a failure fails only its title.
pub async fn import_item_task(ctx: &TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let p = &ctx.row.payload;
    let user = p["userId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| TaskError::Failed("import without a user".into()))?;
    let index = p["index"].as_u64().unwrap_or(0);
    let total = p["total"].as_u64().unwrap_or(0);
    let folder = p["item"]["folderName"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let batch = !p["watch"].is_object();
    if batch {
        batch_progress(st, index, total, folder.clone());
    }
    let mut unfinished: Vec<String> = vec![];
    let mut held: Vec<String> = vec![];
    let mut provider_down = false;
    let outcome = super::post_import::stoppable(ctx.cancel.clone(), async {
        let a = Authed::load(&st.db, user)
            .await?
            .ok_or_else(|| AppError::not_found("The user of this import is gone"))?;
        let mut d = parse_relink(p["item"].clone(), "")?;
        check_transfer(&a, &d)?;
        if p["watch"].is_object() {
            // A title removed since the scan is no longer joined: the files resolve as new.
            if let Some(id) = d.media_id
                && joined_media(st, Some(&a), &d, id).await.is_err()
            {
                d.media_id = None;
            }
            // A manual import that names no file joined this one.
            if d.files.is_empty() {
                let lib = require_path(st, d.library_id).await?;
                d.files = folder_files(st, &lib, &d).await?;
            }
            (unfinished, held) = hold_unfinished(st, &mut d).await;
            if d.files.is_empty() {
                return Ok((!held.is_empty()).then(|| json!({"linked": 0, "alreadyPresent": 0})));
            }
        }
        if let Err(e) = auto_pick(st, &mut d).await {
            if p["watch"].is_object() {
                // A provider that does not answer is not the file's fault: the import waits, it does not fail.
                tracing::warn!(
                    "watch import of \"{folder}\" waits for the providers: {}",
                    e.text()
                );
                provider_down = true;
                return Ok(None);
            }
            return Err(e);
        }
        relink_orphans(st, &a, d).await.map(Some)
    })
    .await;
    if ctx.cancel.is_cancelled() {
        return Err(TaskError::Cancelled);
    }
    // The last title's body ending closes the banner: its follow-ups may wait on a pause.
    if batch && index + 1 >= total {
        batch_progress(st, total, total, String::new());
    }
    let outcome = match outcome {
        Ok(None) => {
            let why = if provider_down {
                PROVIDER_DOWN
            } else {
                INCOMPLETE
            };
            return Err(TaskError::Skipped(why.to_owned()));
        }
        Ok(Some(r)) => Ok(r),
        Err(e) => Err(e),
    };
    let held_whole = !held.is_empty();
    let (failed, result) = match &outcome {
        Ok(r) => {
            let linked = r["linked"].as_i64().unwrap_or(0);
            let none = linked == 0 && r["alreadyPresent"].as_i64().unwrap_or(0) == 0 && !held_whole;
            (none, Some(r.clone()))
        }
        Err(_) => (true, None),
    };
    if let Err(e) = &outcome {
        tracing::warn!("Orphan batch item \"{folder}\" failed: {}", e.text());
    }
    let result = result.map(|mut r| {
        if !unfinished.is_empty() {
            r["incomplete"] = json!(unfinished);
        }
        if held_whole {
            r["held"] = json!(held);
        }
        r
    });
    match (outcome, failed) {
        (Ok(_), false) => Ok(result),
        (Ok(_), true) => Err(TaskError::Failed("tasks.error.nothing_linked".into())),
        (Err(e), _) => Err(TaskError::Failed(e.text())),
    }
}

/// A watch import that found nothing finished yet: the watcher offers the files again later.
pub const INCOMPLETE: &str = "tasks.skipped.incomplete";
const PROVIDER_DOWN: &str = "tasks.skipped.provider_down";

/// The episode files of a series relinked without a list (rule 72a).
async fn folder_files(
    st: &AppState,
    lib: &Lib,
    d: &RelinkDto,
) -> Result<Vec<RelinkFile>, AppError> {
    let folder = validate_folder_name(&d.folder_name)
        .map_err(|_| AppError::bad_request(format!("Invalid folder name \"{}\"", d.folder_name)))?;
    let (root, linked) = match d.scan_root.as_deref() {
        Some(r) => (
            resolve(&crate::libraries::sanitize_path(r), "/"),
            HashMap::new(),
        ),
        None => (
            resolve(lib.root_of(d.folder_id), "/"),
            linked_owners(st, lib.id).await?,
        ),
    };
    let files = series_files(PathBuf::from(root), folder, &linked).await;
    if files.is_empty() {
        return Err(AppError::bad_request(format!(
            "No episode file in \"{folder}\""
        )));
    }
    Ok(files)
}

/// `library-watch.md` rule 21 on the files of a watch import: the whole ones stay and the others are returned,
/// except that an album or a book held whole keeps none while one of its files is unfinished (second list).
async fn hold_unfinished(st: &AppState, d: &mut RelinkDto) -> (Vec<String>, Vec<String>) {
    let mut unfinished = vec![];
    let mut keep = vec![];
    for f in std::mem::take(&mut d.files) {
        if super::library::unfinished(st, Path::new(&f.path))
            .await
            .is_some()
        {
            unfinished.push(f.path);
        } else {
            keep.push(f);
        }
    }
    if !unfinished.is_empty() && matches!(d.media_type, MediaKind::Album | MediaKind::Book) {
        let held = keep.into_iter().map(|f| f.path).collect();
        return (unfinished, held);
    }
    d.files = keep;
    (unfinished, vec![])
}

/// The `created` and `linked` counts of a library import, summed from the results of its `done` titles when it ends.
pub fn title_rollup(done: &[Value]) -> Value {
    let created = done.iter().filter(|r| r["created"] == true).count();
    let linked: i64 = done.iter().filter_map(|r| r["linked"].as_i64()).sum();
    json!({"created": created, "linked": linked})
}

/// The `OrphanImport` frame of a batch: `current` titles reached out of `total`; `current >= total` closes the banner.
fn batch_progress(st: &AppState, current: u64, total: u64, message: String) {
    st.hub.emit_task(SseEvent::TaskProgress {
        command: "OrphanImport".into(),
        current: Num(current as f64),
        total: Num(total as f64),
        message,
        subject: None,
    });
}

/// A `LibraryImport` ended: the counts its end wrote (`title_rollup` ran before retention) go once to the user
/// who ordered it, also after a stop where the titles never reached are not counted. The banner closes here too.
pub fn batch_ended(
    st: AppState,
    ended: tasks::Ended,
) -> futures_util::future::BoxFuture<'static, ()> {
    Box::pin(async move {
        st.ingest.queue.refresh(&st, None, None).await;
        let row = &ended.row;
        let total = row.payload["items"].as_array().map_or(0, Vec::len);
        batch_progress(&st, total as u64, total as u64, String::new());
        let Some(user) = row.payload["userId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
        else {
            return;
        };
        let count = |k: &str| {
            ended
                .result
                .as_ref()
                .and_then(|r| r.pointer(&format!("/counts/{k}")))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        };
        let (created, linked, failed) = (count("created"), count("linked"), count("failed"));
        tracing::info!(
            "Orphan batch import done: {total} item(s), {created} created, {linked} linked, {failed} failed"
        );
        st.hub.emit_to_user(
            user,
            SseEvent::OrphanImportCompleted {
                created,
                linked,
                failed,
            },
        );
    })
}

/// Rule 73: an `auto` video or comic with no id takes the closest hit (`best_hit`); a book or an album is identified
/// from its files at settle, and no hit above the floor leaves the item unmatched. A failed search skips it.
async fn auto_pick(st: &AppState, d: &mut RelinkDto) -> Result<(), AppError> {
    let Some(title) = d
        .title
        .clone()
        .filter(|_| d.auto && d.external_id.is_none())
    else {
        return Ok(());
    };
    if d.media_type == MediaKind::Album {
        d.reorganize = false;
    }
    if matches!(d.media_type, MediaKind::Book | MediaKind::Album) {
        return Ok(());
    }
    let named = d.provider.as_deref().and_then(|n| st.namespaces().parse(n));
    let search = crate::metadata::Search::text(d.media_type, &title, d.year.map(i64::from));
    let how = crate::metadata::Walk {
        target: None,
        cut: None,
        lang: None,
        alone: false,
        on_empty: true,
    };
    let found =
        crate::metadata::walk_with(st, named.into_iter(), &search, Priority::Background, &how)
            .await;
    let found = match found {
        Err(_) if d.captured && d.last_try => {
            d.reorganize = false;
            return Ok(());
        }
        found => found?,
    };
    match best_hit(&found.hits, &title, d.year) {
        Some(h) => {
            d.external_id = h["externalId"].as_str().map(str::to_owned);
            d.provider = h["provider"].as_str().map(str::to_owned);
        }
        None if d.captured && !d.last_try && found.degraded => {
            return Err(AppError::bad_request("A metadata provider did not answer"));
        }
        None => d.reorganize = false,
    }
    Ok(())
}

/// The hit whose title or original title is at least `MIN_CONFIDENCE` like the folder's, the closest
/// first; a year within one of it breaks ties, then the provider's order. None below the floor.
fn best_hit<'a>(hits: &'a [Value], title: &str, year: Option<i32>) -> Option<&'a Value> {
    let key = |h: &Value| {
        let similarity = ["title", "originalTitle"]
            .iter()
            .filter_map(|k| h[*k].as_str())
            .map(|t| title_similarity(title, t))
            .max()
            .unwrap_or(0);
        let near = year
            .zip(h["year"].as_i64())
            .is_some_and(|(y, hy)| (i64::from(y) - hy).abs() <= 1);
        (similarity, near)
    };
    hits.iter()
        .rev()
        .filter(|h| key(h).0 >= MIN_CONFIDENCE)
        .max_by_key(|h| key(h))
}

fn validated_folder(name: &str, media_type: MediaKind) -> Result<String, AppError> {
    if name.is_empty() {
        match media_type {
            MediaKind::Movie | MediaKind::Book | MediaKind::Comic | MediaKind::Album => {
                return Ok(String::new());
            }
            MediaKind::Series | MediaKind::Podcast => {}
        }
    }
    match media_type {
        MediaKind::Book | MediaKind::Comic | MediaKind::Album | MediaKind::Podcast => {
            validate_folder_path(name)
        }
        _ => validate_folder_name(name),
    }
    .map(str::to_owned)
    .map_err(|_| AppError::bad_request(format!("Invalid folder name \"{name}\"")))
}

/// The title a relink joins (`ingest.md` rule 72): a media of the library and kind the caller can see.
async fn joined_media(
    st: &AppState,
    a: Option<&Authed>,
    d: &RelinkDto,
    id: i32,
) -> Result<MediaRow, AppError> {
    let refused = || {
        AppError::bad_request(format!(
            "mediaId is not a {} of this library",
            d.media_type.as_str()
        ))
    };
    let media = load_media(&st.db, id).await?.ok_or_else(refused)?;
    let age: Option<i16> = sqlx::query_scalar(r#"SELECT "ageRating" FROM media WHERE id = $1"#)
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    let visible = match a {
        Some(a) => crate::libraries::visibility(&st.db, a).await?.allows(
            media.library_id,
            media.media_type.as_str(),
            age,
        ),
        None => true,
    };
    let ok = media.library_id == Some(d.library_id) && media.media_type == d.media_type && visible;
    ok.then_some(media).ok_or_else(refused)
}

/// `relinkOrphans` (rules 76-92).
async fn relink_orphans(st: &AppState, a: &Authed, d: RelinkDto) -> Result<Value, AppError> {
    if !accessible_library_ids(&st.db, a)
        .await?
        .contains(&d.library_id)
    {
        return Err(AppError::not_found(format!(
            "Library #{} not found",
            d.library_id
        )));
    }
    relink_core(st, Some(a), a.user.id, d, &mut vec![]).await
}

/// `relink_orphans` after the library access check; `a` is only needed to import an identified title.
async fn relink_core(
    st: &AppState,
    a: Option<&Authed>,
    user: i32,
    mut d: RelinkDto,
    ids: &mut Vec<i32>,
) -> Result<Value, AppError> {
    let lib = require_path(st, d.library_id).await?;
    if let Some(f) = d.folder_id {
        crate::libraries::assert_folder_in_library(&st.db, lib.id, f).await?;
    }
    if !lib.types.contains(&d.media_type) {
        return Err(AppError::bad_request(format!(
            "Library \"{}\" does not accept {}",
            lib.name, d.media_type
        )));
    }
    if d.files.is_empty() {
        d.files = folder_files(st, &lib, &d).await?;
    }
    let in_place_reorganize = d.reorganize && d.transfer.is_none();
    if d.external_id.is_none() && in_place_reorganize {
        return Err(AppError::bad_request(
            "Reorganize needs an identified title",
        ));
    }
    if d.folder_name.is_empty() && in_place_reorganize {
        return Err(AppError::bad_request(
            "Reorganize needs a title with its own folder",
        ));
    }
    let folder = match d.transfer {
        None => validated_folder(&d.folder_name, d.media_type)?,
        Some(_) => String::new(),
    };
    let (media, created, unmatched_key) = match (&d.media_id, &d.external_id) {
        (Some(id), _) => (joined_media(st, a, &d, *id).await?, false, None),
        (None, Some(_)) => {
            let (m, c) = find_or_import(st, a, user, &d).await?;
            (m, c, None)
        }
        (None, None) => {
            let (m, c, k) = find_or_create_unmatched(st, &d, &lib, user).await?;
            (m, c, Some(k))
        }
    };
    if let Some(episode) = d.recorded.take() {
        recorded::number(st, &media, &episode, &mut d).await?;
    }
    let r = link_files(
        st,
        &d,
        &lib,
        &media,
        &folder,
        created,
        unmatched_key.as_deref(),
        ids,
    )
    .await;
    if unmatched_key.is_some() {
        let mut h = st.ingest.unmatched_holders.lock_clean();
        match h.get(&media.id).copied().unwrap_or(1) {
            n if n > 1 => {
                h.insert(media.id, n - 1);
            }
            _ => {
                h.remove(&media.id);
            }
        }
    }
    let (linked, present, errors) = r?;
    tracing::info!(
        "Orphan relink — media #{} created={created} linked={linked} alreadyPresent={present} errors={}",
        media.id,
        errors.len()
    );
    for e in &errors {
        tracing::warn!("Orphan relink of media #{}: {e}", media.id);
    }
    Ok(json!({
        "mediaId": media.id,
        "created": created,
        "linked": linked,
        "alreadyPresent": present,
        "errors": errors,
    }))
}

mod link;
pub mod recorded;
mod relink_dto;
use link::*;
use relink_dto::*;

#[cfg(test)]
mod tests {
    use super::{best_hit, import_key, parse_relink, record::guess_from_path};
    use std::path::Path;

    #[test]
    fn every_orphan_group_gets_its_own_import_key() {
        let item = |kind: &str, folder: &str, file: &str| json!({"libraryId": 3, "type": kind, "folderName": folder, "files": [{"filePath": file}]});
        let keys = [
            import_key(&item("movie", "", "/l/A.mkv")),
            import_key(&item("movie", "", "/l/B.mkv")),
            import_key(&item("movie", "Pack", "/l/Pack/C.mkv")),
            import_key(&item("movie", "Pack", "/l/Pack/D.mkv")),
        ];
        assert_eq!(
            keys.iter().collect::<std::collections::HashSet<_>>().len(),
            4
        );
        assert_eq!(
            import_key(&item("series", "Show", "/l/Show/S01E01.mkv")),
            import_key(&json!({"libraryId": 3, "type": "series", "folderName": "Show"}))
        );
        let show = |more: serde_json::Value| {
            let mut item = json!({"libraryId": 3, "type": "series", "folderName": "Show"});
            item.as_object_mut()
                .expect("an object")
                .extend(more.as_object().cloned().unwrap_or_default());
            import_key(&item)
        };
        assert_ne!(show(json!({"folderId": 1})), show(json!({"folderId": 2})));
        assert_ne!(
            show(json!({"scanRoot": "/a"})),
            show(json!({"scanRoot": "/b"}))
        );
        assert_eq!(
            show(json!({"folderId": 1, "scanRoot": "/a"})),
            show(json!({"folderId": 1}))
        );
    }

    #[test]
    fn the_auto_pick_needs_a_like_title_then_prefers_the_year_then_the_provider_order() {
        let h = |t: &str, y: i64| json!({"title": t, "year": y});
        let hits = [
            h("Alpha Two", 2001),
            h("Alpha", 1999),
            h("Alpha", 2001),
            h("Beta", 2001),
        ];
        let pick = |t, y| best_hit(&hits, t, y).map(|v| (v["title"].clone(), v["year"].clone()));
        assert_eq!(
            pick("Alpha", Some(2001)),
            Some((json!("Alpha"), json!(2001)))
        );
        assert_eq!(pick("Alpha", None), Some((json!("Alpha"), json!(1999))));
        assert_eq!(pick("Gamma", None), None);
        assert_eq!(
            pick("Gamma", Some(2001)),
            None,
            "a same-year wrong hit is no match"
        );
        assert_eq!(best_hit(&[], "Alpha", None), None);
    }

    #[test]
    fn a_folder_in_the_original_language_matches_the_original_title() {
        let hits =
            [json!({"title": "Spirited Away", "originalTitle": "Sen to Chihiro", "year": 2001})];
        assert!(best_hit(&hits, "Sen to Chihiro", Some(2001)).is_some());
        assert!(best_hit(&hits, "Other Film", Some(2001)).is_none());
    }

    #[test]
    fn a_year_one_off_breaks_a_tie_but_never_beats_the_title() {
        let h = |t: &str, y: i64| json!({"title": t, "year": y});
        let hits = [
            h("Alpha", 2010),
            h("Alpha", 2003),
            h("Alpha Beta Gamma", 2002),
        ];
        let pick = best_hit(&hits, "Alpha", Some(2002)).map(|v| v["year"].clone());
        assert_eq!(pick, Some(json!(2003)));
    }

    #[test]
    fn a_non_ascii_title_matches_itself_only() {
        let hits = [
            json!({"title": "千と千尋の神隠し", "year": 2001}),
            json!({"title": "Spirited Away", "year": 2001}),
        ];
        let pick = |t| best_hit(&hits, t, None).map(|v| v["title"].clone());
        assert_eq!(pick("Spirited Away"), Some(json!("Spirited Away")));
        assert_eq!(pick("千と千尋の神隠し"), Some(json!("千と千尋の神隠し")));
        assert_eq!(pick("Spirited"), None);
    }

    #[test]
    fn a_yearless_file_name_takes_the_title_of_its_folder() {
        let root = Path::new("/m/Movies");
        let g = |p: &str| {
            let e = guess_from_path(root, &root.join(p));
            (e.title, e.year)
        };
        let extra = ("A Little Something Extra".to_owned(), Some(2024));
        assert_eq!(g("A Little Something Extra (2024)/00000.m2ts"), extra);
        assert_eq!(
            g("A Little Something Extra (2024)/BDMV/STREAM/00000.m2ts"),
            extra
        );
        assert_eq!(
            g("Other (2001)/Avatar.2009.2160p.mkv"),
            ("Avatar".to_owned(), Some(2009))
        );
        assert_eq!(g("Avatar.mkv").1, None);
    }
    use serde_json::json;

    fn body(path: &str) -> serde_json::Value {
        json!({"libraryId": 1, "type": "movie", "folderName": "A", "files": [{"filePath": path}]})
    }

    #[test]
    fn relink_file_path_is_sanitized_and_absolute() {
        assert!(parse_relink(body("rel/a.mkv"), "").is_err());
        let d = parse_relink(body(" \u{200B}/m/a.mkv "), "").unwrap();
        assert_eq!(d.files[0].path, "/m/a.mkv");
    }
}
