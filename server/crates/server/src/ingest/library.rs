//! `LibraryIngestService.ingest` (`ingest.md` rules 17-33): files into a media's folder, never
//! replacing what is there unless asked, then the rows, the event and the post-import queue.
use super::{
    MediaRow, Probed, Turned, books, fsx, load_media, naming_formats, probe,
    transfer::{self, Method},
};
use crate::scene::Mapping;
use crate::{
    events::{
        DomainEvent,
        event::{EpisodeRef, ImportSource},
    },
    media::items::{self, Link},
    state::AppState,
};
use fliks_domain::release::parsing::season_episode::ParsedSeasonEpisode;
use fliks_domain::{
    media::{VIDEO_EXTS, family::Family, kind::MediaKind},
    naming::{
        self, BookNameTokens, EpisodeNumbers, HasTitle, MovieFile, SeriesFile,
        extract_release_group, match_special_by_title, parse_episode_numbers,
    },
};
use fliks_engine_core::api::{MediaInfo, SourceScan};
use serde_json::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use tokio::sync::OwnedMutexGuard;

pub struct File {
    pub path: PathBuf,
    pub episode_id: Option<i32>,
}

pub struct Request {
    pub media_id: i32,
    pub files: Vec<File>,
    pub transfer: Method,
    pub fallback_quality: Option<String>,
    pub release_name: Option<String>,
    /// A recording: its `release_name` states a quality, nothing was downloaded.
    pub captured: bool,
    pub force: bool,
    pub uniquify_on_collision: bool,
    /// The library folder the files go to instead of the media's own.
    pub folder_id: Option<i32>,
    pub replace_existing: bool,
    /// A book file's language: the new files join the edition of that language (`book-ingest.md` rule 7).
    pub language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Imported {
    pub file_id: i32,
    pub relative_path: String,
    pub quality: String,
    pub episode_id: Option<i32>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub episode_end: Option<i32>,
    pub source_path: PathBuf,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub imported: Vec<Imported>,
    pub already_present: Vec<String>,
    pub errors: Vec<Turned>,
    /// Files whose release is at fault (truncated, not a regular file, no episode to map): a verdict, not core state.
    pub refused: Vec<Turned>,
    /// Files refused for now (a series' scene mapping not known yet): the caller retries them.
    pub retry: Vec<Turned>,
    /// Album files left out because they are tracks nobody asked for (`music.unrequested_tracks`).
    pub skipped: Vec<PathBuf>,
}

/// An episode row with its season, as rule 20 reads it.
#[derive(Debug, Clone)]
pub struct Ep {
    pub id: i32,
    pub season_number: i32,
    pub episode_number: i32,
    pub end: Option<i32>,
    pub title: Option<String>,
    pub air_date: Option<String>,
}

impl HasTitle for Ep {
    fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn stem_of(p: &Path) -> String {
    transfer::split_ext(&file_name(p)).0.to_owned()
}

/// The caller holds the media's lock (`guard`).
pub async fn ingest(
    st: &AppState,
    _guard: &OwnedMutexGuard<()>,
    mut req: Request,
) -> Result<Outcome, String> {
    let _moves = st.folder_moves.read().await;
    let media = load_media(&st.db, req.media_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Media #{} not found", req.media_id))?;
    let own = match req.folder_id {
        Some(id) => folder_by_id(st, id).await.map_err(|e| e.to_string())?,
        None => media.folder.clone(),
    };
    let folder = own
        .filter(|f| !f.path.is_empty())
        .ok_or_else(|| format!("Media #{} is not anchored to a library folder", media.id))?;
    if !media.has_folder() {
        return Err(format!(
            "Media #{} has no folder of its own, refusing to place files at the library root",
            media.id
        ));
    }
    let mut out = Outcome::default();
    if req.files.is_empty() {
        return Ok(out);
    }
    let book = super::registers(media.media_type);
    let root = fsx::Root::open(&folder.path)
        .map_err(|e| format!("Library root \"{}\": {e}", folder.path))?;
    let mdir = media.dir_in(&root)?;
    let formats = naming_formats(&st.db).await.map_err(|e| e.to_string())?;
    let allowed = transfer::companion_exts(&st.db)
        .await
        .map_err(|e| e.to_string())?;
    let mut chosen = select(&media, std::mem::take(&mut req.files)).await;
    if media.media_type == MediaKind::Album && super::music::skips_unrequested(st).await {
        let paths: Vec<PathBuf> = chosen.iter().map(|f| f.path.clone()).collect();
        out.skipped = super::music::unrequested(st, media.id, &paths).await?;
        chosen.retain(|f| !out.skipped.contains(&f.path));
    }
    let parts = if media.media_type == MediaKind::Book {
        book_parts(&chosen)
    } else {
        Default::default()
    };
    let roots = if req.transfer == Method::Move {
        library_roots(&st.db).await?
    } else {
        vec![]
    };
    let mut family = Family::Video;
    let hold = book.then(|| st.ingest.settle.hold(media.id));
    for f in chosen {
        if super::post_import::stopped() {
            break;
        }
        // A book's files go to the folder of their family (`book-ingest.md` rule 8).
        let target = if book && req.folder_id.is_none() {
            let family = if media.media_type == MediaKind::Comic {
                Some(Family::Image)
            } else {
                books::classify(&file_name(&f.path)).map(|c| c.0)
            };
            match family {
                Some(family) => {
                    books::folder_for(&st.db, media.id, family, req.language.as_deref())
                        .await
                        .map_err(|e| e.to_string())?
                }
                None => None,
            }
            .filter(|t| t.id != folder.id)
        } else {
            None
        };
        let other = match &target {
            Some(t) => {
                let r = fsx::Root::open(&t.path)
                    .map_err(|e| format!("Library root \"{}\": {e}", t.path))?;
                let d = media.dir_in(&r)?;
                Some((r, d, t.id))
            }
            None => None,
        };
        if req.transfer == Method::Move
            && let Ok((src, _)) = fsx::regular_source(&f.path)
            && let Some(o) = linked_to_other(&st.db, &roots, media.id, &src).await?
        {
            out.errors.push(Turned::new(
                &f.path,
                format!("source is linked to media #{o}"),
            ));
            continue;
        }
        let ctx = Ctx {
            st,
            media: &media,
            root: other.as_ref().map_or(&root, |o| &o.0),
            folder_id: other.as_ref().map_or(folder.id, |o| o.2),
            mdir: other.as_ref().map_or(&mdir, |o| &o.1),
            formats: &formats,
            allowed: &allowed,
            req: &req,
            scene: Default::default(),
        };
        if media.media_type == MediaKind::Book
            && books::classify(&file_name(&f.path)).is_some_and(|c| c.0 == Family::Audio)
            && let Err(e) = probe(st, &f.path, false).await
        {
            out.retry.push(Turned::new(&f.path, e));
            continue;
        }
        if book {
            match ctx.one_book(&f, parts.get(&f.path).copied()).await? {
                // Registered as it lands: a watch finds every placed part linked already.
                Placed::Book(b) => {
                    let reg = super::register_files(
                        st,
                        media.media_type,
                        media.id,
                        &[b],
                        req.language.as_deref(),
                        req.files.iter().find_map(|f| f.episode_id),
                    )
                    .await?;
                    out.errors.extend(reg.conflicts);
                    for r in reg.files {
                        family = r.family;
                        out.imported.push(Imported {
                            file_id: r.file_id,
                            relative_path: r.rel,
                            quality: r.format,
                            episode_id: None,
                            season_number: None,
                            episode_number: None,
                            episode_end: None,
                            source_path: f.path.clone(),
                        });
                    }
                }
                Placed::Present => out
                    .already_present
                    .push(f.path.to_string_lossy().into_owned()),
                Placed::Error(e) => out.errors.push(Turned::new(&f.path, e)),
                Placed::Refused(e) => out.refused.push(Turned::new(&f.path, e)),
                Placed::Retry(e) => out.retry.push(Turned::new(&f.path, e)),
                Placed::Imported(_) => {}
            }
            continue;
        }
        match ctx.one(&f).await? {
            Placed::Book(_) => {}
            Placed::Imported(i) => out.imported.push(i),
            Placed::Present => out
                .already_present
                .push(f.path.to_string_lossy().into_owned()),
            Placed::Error(e) => out.errors.push(Turned::new(&f.path, e)),
            Placed::Refused(e) => out.refused.push(Turned::new(&f.path, e)),
            Placed::Retry(e) => out.retry.push(Turned::new(&f.path, e)),
        }
    }
    drop(hold);
    if out.imported.is_empty() {
        return Ok(out);
    }
    if book {
        st.ingest.settle.schedule(st, media.id).await;
    }
    let (carried, replaced) = if req.replace_existing && !book {
        remove_superseded(st, &media, &out.imported).await
    } else {
        (vec![], HashSet::new())
    };
    let new_ids: Vec<i32> = out.imported.iter().map(|i| i.file_id).collect();
    let held = held_by_other_files(st, media.id, &new_ids).await;
    let episodes: Vec<EpisodeRef> = out
        .imported
        .iter()
        .filter_map(|i| Some((i.season_number?, i.episode_number?, i.episode_end)))
        .flat_map(|(s, e, end)| (e..=end.unwrap_or(e).max(e)).map(move |n| (s, n)))
        .filter(|k| !replaced.contains(k) && !held.contains(k))
        .map(|(s, e)| EpisodeRef {
            season_number: i64::from(s),
            episode_number: i64::from(e),
        })
        .collect();
    let one = (out.imported.len() == 1).then(|| &out.imported[0]);
    st.hub.emit_domain(DomainEvent::MediaFilesImported {
        media_id: i64::from(media.id),
        family,
        season_number: one.and_then(|i| i.season_number).map(i64::from),
        episode_number: one.and_then(|i| i.episode_number).map(i64::from),
        episodes,
        source: if req.release_name.is_some() && !req.captured {
            ImportSource::Download
        } else {
            ImportSource::Disk
        },
    });
    super::post_import::follow_up(st, carried).await;
    Ok(out)
}

async fn folder_by_id(st: &AppState, id: i32) -> sqlx::Result<Option<crate::libraries::Folder>> {
    let row = sqlx::query!(
        r#"SELECT id, path FROM library_folders WHERE id = ANY($1) ORDER BY id"#,
        &[id]
    )
    .fetch_optional(&st.db)
    .await?;
    Ok(row.map(|f| crate::libraries::Folder {
        id: f.id,
        path: f.path,
    }))
}

/// Rule 19 (largest file by its real size; on a tie the later one) unless a series season pack.
async fn select(media: &MediaRow, files: Vec<File>) -> Vec<File> {
    if (media.has_seasons() && files.len() > 1) || super::registers(media.media_type) {
        return files;
    }
    let mut best: Option<(u64, File)> = None;
    for f in files {
        let s = tokio::fs::metadata(&f.path).await.map_or(0, |m| m.len());
        if best.as_ref().is_none_or(|(b, _)| s >= *b) {
            best = Some((s, f));
        }
    }
    best.map(|(_, f)| f).into_iter().collect()
}

/// The source's scan, waited for as long as the engine reads: its own limit follows the file's size.
/// `None` when the scan failed or the file changed under it.
async fn scan_source(st: &AppState, src: &Path, info: &MediaInfo) -> Option<(SourceScan, String)> {
    let scanned = crate::stream::scan_now(st, src, info).await;
    if scanned.is_none() {
        tracing::warn!("\"{}\" could not be scanned to its end", src.display());
    }
    scanned
}

fn has_duration(info: &MediaInfo) -> bool {
    info.duration_seconds.is_some_and(|d| d > 0.0)
}

/// `(readable end, declared duration)` when the data ends short of the declared duration by more
/// than `max(120 s, 5 %)` (`ingest.md` rule 21a). A clock break is another defect, not a cut file.
fn truncated(info: &MediaInfo, scan: &SourceScan) -> Option<(f64, f64)> {
    truncated_with(info, scan, |declared| (declared * 0.05).max(120.0))
}

fn truncated_with(
    info: &MediaInfo,
    scan: &SourceScan,
    tolerance: fn(f64) -> f64,
) -> Option<(f64, f64)> {
    let declared = info.duration_seconds?;
    let readable = scan.end - info.format_start_seconds.unwrap_or(0.0);
    (scan.break_seconds.is_none() && declared - readable > tolerance(declared))
        .then_some((readable.max(0.0), declared))
}

/// How a format is proven whole (`library-watch.md` rule 21).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Video,
    Audio,
    Epub,
    Archive,
    Pdf,
    Fb2,
    Mobi,
    /// A listed format no structure proves: it never counts as whole.
    Unproven,
}

/// The proof a file gets, read from the classifiers that list it, so a listed file always has one.
fn format_of(name: &str) -> Option<Format> {
    if super::is_video(name) {
        return Some(Format::Video);
    }
    let book = super::books::classify(name);
    if super::music::is_music_file(name) || book.as_ref().is_some_and(|b| b.0 == Family::Audio) {
        return Some(Format::Audio);
    }
    let format = book
        .map(|b| b.1)
        .or_else(|| super::comics::format_of(name).map(str::to_owned))?;
    Some(match format.as_str() {
        "epub" => Format::Epub,
        "cbz" | "cbr" | "cb7" | "cbt" => Format::Archive,
        "pdf" => Format::Pdf,
        "fb2" => Format::Fb2,
        "mobi" | "azw3" | "azw" => Format::Mobi,
        _ => Format::Unproven,
    })
}

/// How much of the end of a pdf or an fb2 holds its trailer.
const TRAILER: u64 = 1024;

/// Blocking: whether the last KiB of the file holds `marker`.
fn ends_with_marker(path: &Path, marker: &[u8]) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut tail = Vec::new();
    f.seek(SeekFrom::Start(len.saturating_sub(TRAILER))).is_ok()
        && f.read_to_end(&mut tail).is_ok()
        && tail.windows(marker.len()).any(|w| w == marker)
}

/// Blocking: a PalmDB header (mobi, azw3) declares its records and the last one starts inside the file.
fn pdb_whole(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut head = [0u8; 78];
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    let records = u64::from(u16::from_be_bytes([head[76], head[77]]));
    if records == 0 || 78 + records * 8 > len {
        return false;
    }
    let mut last = [0u8; 4];
    f.seek(SeekFrom::Start(78 + (records - 1) * 8)).is_ok()
        && f.read_exact(&mut last).is_ok()
        && u64::from(u32::from_be_bytes(last)) < len
}

/// Blocking: whether the format's own structure reads to its end.
fn structure_whole(format: Format, path: &Path) -> bool {
    match format {
        Format::Epub => super::books::archive::read_epub(path).is_some(),
        Format::Archive => crate::comics::archive::page_count(path).is_ok(),
        Format::Pdf => ends_with_marker(path, b"%%EOF"),
        Format::Fb2 => ends_with_marker(path, b"</FictionBook>"),
        Format::Mobi => pdb_whole(path),
        Format::Video | Format::Audio => true,
        Format::Unproven => false,
    }
}

/// Why a file a watch found cannot be linked yet (`library-watch.md` rule 21): sparse, unreadable, with no
/// duration or scan to judge it by, or cut short. It fails closed: a copy that cannot be proven whole waits.
pub(crate) async fn unfinished(st: &AppState, path: &Path) -> Option<String> {
    let p = path.to_owned();
    let sparse = tokio::task::spawn_blocking(move || {
        std::fs::File::open(p).is_ok_and(|f| super::fsx::is_sparse(&f))
    });
    if sparse.await.unwrap_or(false) {
        return Some("sparse".to_owned());
    }
    let Some(format) = format_of(&file_name(path)) else {
        return Some("unknown format".to_owned());
    };
    if !matches!(format, Format::Video | Format::Audio) {
        let p = path.to_owned();
        let whole = tokio::task::spawn_blocking(move || structure_whole(format, &p));
        return (!whole.await.unwrap_or(false)).then(|| "unreadable".to_owned());
    }
    let has_stream = |i: &MediaInfo| match format {
        Format::Video => !i.video.is_empty(),
        _ => !i.audio.is_empty(),
    };
    let probed = match super::probe(st, path, false).await {
        Ok(p) if has_stream(&p.info) => p,
        Ok(_) => return Some("unprobeable".to_owned()),
        Err(e) => return Some(e),
    };
    // An estimated duration says nothing of the end: the settle and the sparse test decide.
    if format != Format::Video && probed.info.duration_estimated {
        return None;
    }
    if !has_duration(&probed.info) {
        return Some("no declared duration".to_owned());
    }
    let Some((scan, _)) = scan_source(st, path, &probed.info).await else {
        return Some("scan failed".to_owned());
    };
    truncated_with(&probed.info, &scan, |_| 5.0)
        .map(|(end, declared)| format!("data ends at {} of {}", clock(end), clock(declared)))
}

fn clock(secs: f64) -> String {
    let s = secs.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Why a file's episode could not be resolved: a retry may succeed, the file cannot be placed,
/// or the import failed.
enum Refusal {
    Retry(String),
    Refused(String),
    Failed(String),
}

impl From<String> for Refusal {
    fn from(e: String) -> Self {
        Self::Failed(e)
    }
}

enum Placed {
    Imported(Imported),
    Book(books::Placed),
    Present,
    Error(String),
    Refused(String),
    Retry(String),
}

struct Ctx<'a> {
    st: &'a AppState,
    media: &'a MediaRow,
    root: &'a fsx::Root,
    folder_id: i32,
    mdir: &'a Path,
    formats: &'a naming::NamingFormats,
    allowed: &'a [String],
    req: &'a Request,
    /// The series' scene mapping, read once for the whole pack.
    scene: tokio::sync::OnceCell<Mapping>,
}

/// Rule 4: one component, at most 255 bytes, the base truncated at a character boundary.
pub fn file_component(base: &str, ext: &str) -> Result<String, String> {
    let ext_l = ext.to_lowercase();
    if !VIDEO_EXTS.contains(&ext_l.as_str()) {
        return Err(format!("not a video extension: \"{ext}\""));
    }
    component(base, ext)
}

/// The name check of `file_component` without the extension list, for the files of a book.
fn component(base: &str, ext: &str) -> Result<String, String> {
    let base = base.trim();
    let mut cut = 255usize.saturating_sub(ext.len()).min(base.len());
    while !base.is_char_boundary(cut) {
        cut -= 1;
    }
    let base = base[..cut].trim_end();
    if base.is_empty()
        || base == "."
        || base == ".."
        || base
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control())
    {
        return Err(format!("invalid file name \"{base}{ext}\""));
    }
    Ok(format!("{base}{ext}"))
}

/// Every library folder with its realpath; one that cannot be resolved holds no reachable source.
async fn library_roots(db: &sqlx::PgPool) -> Result<Vec<(i32, PathBuf)>, String> {
    let folders = sqlx::query!(r#"SELECT id, path FROM library_folders"#)
        .fetch_all(db)
        .await
        .map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let real = |f: String| dunce::canonicalize(f).ok();
        folders
            .into_iter()
            .filter_map(|f| Some((f.id, real(f.path)?)))
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The other media whose file row sits at `src`, so that moving it would unlink that row's file.
async fn linked_to_other(
    db: &sqlx::PgPool,
    roots: &[(i32, PathBuf)],
    media: i32,
    src: &Path,
) -> Result<Option<i32>, String> {
    for (folder, root) in roots {
        let Some(rel) = fsx::rel_under(root, src) else {
            continue;
        };
        let owner = sqlx::query_scalar!(
            r#"SELECT "mediaId" FROM media_files
               WHERE "folderId" = $1 AND replace("relativePath", '\', '/') = $2 AND "mediaId" <> $3"#,
            folder,
            rel,
            media
        )
        .fetch_optional(db)
        .await
        .map_err(|e| e.to_string())?;
        if owner.is_some() {
            return Ok(owner);
        }
    }
    Ok(None)
}

/// `(index, count)` of each source file within its version (`book-ingest.md` rule 8).
fn book_parts(files: &[File]) -> std::collections::HashMap<PathBuf, (usize, usize)> {
    use std::path::Component;
    // `group_whole` reads `/`-separated keys; the drive prefix stays so two drives never collide.
    let key = |p: &Path| {
        p.components()
            .filter_map(|c| match c {
                Component::Prefix(x) => Some(x.as_os_str().to_string_lossy()),
                Component::Normal(x) => Some(x.to_string_lossy()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    };
    let by_key: std::collections::HashMap<String, &PathBuf> =
        files.iter().map(|f| (key(&f.path), &f.path)).collect();
    let paths: Vec<String> = files.iter().map(|f| key(&f.path)).collect();
    let mut out = std::collections::HashMap::new();
    for v in books::group::group_whole(&paths)
        .into_iter()
        .flat_map(|w| w.versions)
    {
        for (i, p) in v.files.iter().enumerate() {
            if let Some(&path) = by_key.get(p) {
                out.insert(path.clone(), (i, v.files.len()));
            }
        }
    }
    out
}

impl Ctx<'_> {
    /// A book file: no probe, no scan; placed under `mdir`, registered by the caller.
    async fn one_book(&self, f: &File, part: Option<(usize, usize)>) -> Result<Placed, String> {
        let name = file_name(&f.path);
        let Ok((src, _)) = fsx::regular_source(&f.path) else {
            return Ok(Placed::Refused("source is not a regular file".to_owned()));
        };
        if !crate::ingest::owns(self.media.media_type, &name) {
            let why = super::not_owned_message(self.media.media_type);
            return Ok(Placed::Refused(why.to_string()));
        }
        let m = self.media;
        let ext = transfer::split_ext(&name).1.to_owned();
        // An issue's number and an episode's title live in the file name, so it keeps it; a track's name comes from its tags.
        let mut disc_dir = None;
        let mut base = if matches!(m.media_type, MediaKind::Comic | MediaKind::Podcast) {
            transfer::split_ext(&name).0.to_owned()
        } else if m.media_type == MediaKind::Album {
            let tagged = super::music::naming::track_base(
                self.st,
                (m.id, &m.title, m.year),
                self.formats,
                &src,
            )
            .await;
            match tagged {
                Ok((named, disc)) => {
                    disc_dir = disc;
                    named.unwrap_or_else(|| transfer::split_ext(&name).0.to_owned())
                }
                Err(e) => return Ok(Placed::Retry(e.to_string())),
            }
        } else {
            naming::apply_book_format(
                &self.formats.book,
                &BookNameTokens {
                    title: m.title.clone(),
                    year: m.year.map(i64::from),
                    language: self.req.language.clone(),
                    ..Default::default()
                },
            )
        };
        // The language is in the name so two languages of one format never collide (as `.fr` for a subtitle).
        if let Some(l) = self
            .req
            .language
            .as_deref()
            .filter(|_| !self.formats.book.contains("{Language}"))
        {
            base = format!("{base} ({l})");
        }
        if let Some((i, _)) = part.filter(|(_, n)| *n > 1) {
            base = format!("{base} - {:02}", i + 1);
        }
        let mut file = match component(&base, &ext) {
            Ok(n) => n,
            Err(e) => return Ok(Placed::Error(e.to_string())),
        };
        let dir = match disc_dir.as_deref().map(|d| component(d, "")) {
            Some(Ok(d)) => self.mdir.join(d),
            _ => self.mdir.to_path_buf(),
        };
        let (dest_at, src_at) = (dir.join(&file), src.clone());
        let at_dest = tokio::task::spawn_blocking(move || {
            dunce::canonicalize(dest_at).is_ok_and(|d| d == src_at)
        })
        .await
        .unwrap_or(false);
        if !at_dest {
            if self.collides(&dir, &file).await? {
                if !self.req.uniquify_on_collision {
                    return Ok(Placed::Present);
                }
                match self.free_name(&dir, &base, &ext).await? {
                    Some(n) => file = n,
                    None => return Ok(Placed::Error("no free name up to (99)".to_owned())),
                }
            }
            let dest = dir.join(&file);
            if !self.root.contains(&dir, false) || !dir.starts_with(self.mdir) {
                return Ok(Placed::Error(
                    "destination outside the library root".to_owned(),
                ));
            }
            if let Some(other) = self.owner(&dest).await?.filter(|o| *o != m.id) {
                return Ok(Placed::Error(format!(
                    "destination belongs to media #{other}"
                )));
            }
            if let Some(rel) = fsx::rel_under(self.root.path(), &dest)
                && self.req.language.is_none()
                && m.media_type == MediaKind::Book
                && !books::is_own_work(&self.st.db, m.id, &rel)
                    .await
                    .map_err(|e| e.to_string())?
            {
                return Ok(Placed::Error(
                    "belongs to another work of the folder".to_owned(),
                ));
            }
            tokio::fs::create_dir_all(&dir)
                .await
                .map_err(|e| format!("{name}: {e}"))?;
            tracing::info!("Ingesting \"{}\" -> \"{}\"", src.display(), dest.display());
            let method = self.req.transfer;
            let (s, d) = (src.clone(), dest.clone());
            let stop = super::post_import::stop_token();
            let done = tokio::task::spawn_blocking(move || {
                fsx::cancellable(stop, || transfer::transfer_file(&s, &d, method, false))
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("{name}: {e}"))?;
            if !done {
                return Ok(Placed::Present);
            }
            if m.media_type == MediaKind::Album {
                let src_dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
                let (source_base, new_base) =
                    (stem_of(&src), transfer::split_ext(&file).0.to_owned());
                let (allowed, dest_dir) = (self.allowed.to_vec(), dir.clone());
                let _ = tokio::task::spawn_blocking(move || {
                    transfer::transfer_companions(&transfer::Companions {
                        src_dir: &src_dir,
                        dest_dir: &dest_dir,
                        source_base: &source_base,
                        new_base: &new_base,
                        method,
                        allowed: &allowed,
                    });
                    transfer::transfer_folder_art(&src_dir, &dest_dir, method, &allowed);
                })
                .await;
            }
        }
        let dest = dir.join(&file);
        let rel =
            fsx::rel_under(self.root.path(), &dest).ok_or("computed dest outside media folder")?;
        Ok(Placed::Book(books::Placed {
            folder_id: self.folder_id,
            rel,
            abs: dest,
        }))
    }

    async fn one(&self, f: &File) -> Result<Placed, String> {
        let name = file_name(&f.path);
        let Ok((src, _)) = fsx::regular_source(&f.path) else {
            return Ok(Placed::Refused("source is not a regular file".to_owned()));
        };
        let ep = if self.media.has_seasons() {
            match self.episode(f).await {
                Ok(ep) => ep,
                Err(Refusal::Retry(why)) => return Ok(Placed::Retry(why)),
                Err(Refusal::Refused(why)) => return Ok(Placed::Refused(why)),
                Err(Refusal::Failed(e)) => return Err(e),
            }
        } else {
            None
        };
        let probed = match probe(self.st, &src, false).await {
            Ok(p) => p,
            Err(e) => return Ok(Placed::Retry(e)),
        };
        let release = self.req.release_name.as_deref();
        let quality = probed
            .quality(release.unwrap_or(&name))
            .unwrap_or_else(|| self.req.fallback_quality.clone().unwrap_or_default());
        let group = release.map(extract_release_group);
        let ext = transfer::split_ext(&name).1.to_owned();
        let (dir, base) = self.layout(ep.as_ref(), &quality, group);
        let dir = match dir {
            Ok(d) => d,
            Err(e) => return Ok(Placed::Error(e.to_string())),
        };
        let mut file = match file_component(&base, &ext) {
            Ok(n) => n,
            Err(e) => return Ok(Placed::Error(e.to_string())),
        };
        // Rule 13: a file already at its layout path is linked where it is.
        let (dest_at, src_at) = (dir.join(&file), src.clone());
        let at_dest = tokio::task::spawn_blocking(move || {
            dunce::canonicalize(dest_at).is_ok_and(|d| d == src_at)
        })
        .await
        .unwrap_or(false);
        let mut at_dest = at_dest;
        // A source already under a numbered name there stays, when the plain name is taken.
        if !at_dest
            && self.req.uniquify_on_collision
            && numbered(&file_name(&src), &base, &ext)
            && src.parent().is_some_and(|p| fsx::same_dir(p, &dir))
            && self.collides(&dir, &file).await?
        {
            (file, at_dest) = (file_name(&src), true);
        }
        let src_size = tokio::fs::metadata(&src).await.map_or(0, |m| m.len());
        let mut unchanged_scan = None;
        let readable = !probed.info.video.is_empty();
        let mut proven = readable;
        if !at_dest {
            // A same-size file is a finished import only when a row of this media tracks it.
            let at = dir.join(&file);
            let same_size = self.req.replace_existing
                && !self.req.force
                && tokio::fs::metadata(&at)
                    .await
                    .is_ok_and(|m| m.len() == src_size)
                && self.owner(&at).await? == Some(self.media.id);
            let overwrite = self.req.force || (self.req.replace_existing && !same_size);
            if !overwrite && self.collides(&dir, &file).await? {
                if !self.req.uniquify_on_collision {
                    return Ok(Placed::Present);
                }
                match self.free_name(&dir, &base, &ext).await? {
                    Some(n) => file = n,
                    None => return Ok(Placed::Error("no free name up to (99)".to_owned())),
                }
            }
            let dest = dir.join(&file);
            if !self.root.contains(&dir, false) || !dir.starts_with(self.mdir) {
                return Ok(Placed::Error(
                    "destination outside the library root".to_owned(),
                ));
            }
            if let Some(other) = self.owner(&dest).await?.filter(|o| *o != self.media.id) {
                return Ok(Placed::Error(format!(
                    "destination belongs to media #{other}"
                )));
            }
            let mut scanned = None;
            if proven && has_duration(&probed.info) {
                scanned = scan_source(self.st, &src, &probed.info).await;
                proven = scanned.is_some();
            }
            if let Some((scan, _)) = &scanned
                && let Some((end, declared)) = truncated(&probed.info, scan)
            {
                tracing::warn!(
                    "Refusing \"{}\": data ends at {end:.0}s of {declared:.0}s",
                    src.display()
                );
                return Ok(Placed::Refused(format!(
                    "truncated file, its data ends at {} of the {} its container declares",
                    clock(end),
                    clock(declared)
                )));
            }
            // The scan describes bytes: it carries over to a copy of the same size.
            unchanged_scan = match scanned {
                Some((scan, v)) if crate::stream::version_of(&src).await.as_deref() == Some(&v) => {
                    Some(scan)
                }
                _ => None,
            };
            // A file nobody could check never takes the place of one that plays.
            let replacing = self.req.replace_existing && !self.req.force;
            if replacing
                && !proven
                && (self.collides(&dir, &file).await? || self.replaces(ep.as_ref()).await?)
            {
                return Ok(match readable {
                    true => Placed::Retry("could not be read to its end".to_owned()),
                    false => Placed::Refused("no readable video".to_owned()),
                });
            }
            if let Err(e) = tokio::fs::create_dir_all(&dir).await {
                return Err(format!("{name}: {e}"));
            }
            tracing::info!("Ingesting \"{}\" -> \"{}\"", src.display(), dest.display());
            let method = self.req.transfer;
            let (s, d) = (src.clone(), dest.clone());
            let stop = super::post_import::stop_token();
            let done = tokio::task::spawn_blocking(move || {
                fsx::cancellable(stop, || transfer::transfer_file(&s, &d, method, overwrite))
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("{name}: {e}"))?;
            if !done {
                return Ok(Placed::Present);
            }
            if overwrite || self.req.replace_existing {
                remove_stale_edl(&dest).await;
            }
            let src_dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
            let (source_base, new_base) = (stem_of(&src), transfer::split_ext(&file).0.to_owned());
            let (allowed, dest_dir) = (self.allowed.to_vec(), dir.clone());
            let _ = tokio::task::spawn_blocking(move || {
                transfer::transfer_companions(&transfer::Companions {
                    src_dir: &src_dir,
                    dest_dir: &dest_dir,
                    source_base: &source_base,
                    new_base: &new_base,
                    method,
                    allowed: &allowed,
                })
            })
            .await;
        }
        let dest = dir.join(&file);
        let rel =
            fsx::rel_under(self.root.path(), &dest).ok_or("computed dest outside media folder")?;
        let placed = tokio::fs::metadata(&dest).await.ok();
        let size = placed.as_ref().map_or(src_size, |m| m.len()) as i64;
        let mtime = placed.as_ref().and_then(super::rescan::mtime_ms);
        let file_id = self
            .row(&rel, ep.as_ref(), (size, mtime), &quality, &probed)
            .await?;
        if let Some(scan) = unchanged_scan
            && size as u64 == src_size
            && let Some(version) = crate::stream::version_of(&dest).await
        {
            let prior = probed.info.timestamp_break_seconds.flatten();
            crate::stream::keep_scan(self.st, file_id, &dest, &version, &scan, prior).await;
        }
        Ok(Placed::Imported(Imported {
            file_id,
            relative_path: rel,
            quality,
            episode_id: ep.as_ref().map(|e| e.0.id),
            season_number: ep.as_ref().map(|e| e.0.season_number),
            episode_number: ep.as_ref().map(|e| e.0.episode_number),
            episode_end: ep.as_ref().and_then(|e| e.1),
            source_path: f.path.clone(),
        }))
    }

    /// Rule 8: `(destDir, newBaseName)`; the season folder is one component or empty.
    fn layout(
        &self,
        ep: Option<&(Ep, Option<i32>)>,
        quality: &str,
        group: Option<String>,
    ) -> (Result<PathBuf, String>, String) {
        let m = self.media;
        match m.media_type {
            MediaKind::Movie
            | MediaKind::Book
            | MediaKind::Comic
            | MediaKind::Album
            | MediaKind::Podcast => {
                let base = naming::apply_movie_format(
                    &self.formats.movie,
                    &MovieFile {
                        title: m.title.clone(),
                        original_title: m.original_title.clone(),
                        year: m.year.map(i64::from),
                        quality: quality.to_owned(),
                        release_group: group,
                        tmdb_id: m.tmdb_id.map(i64::from),
                    },
                );
                return (Ok(self.mdir.to_path_buf()), base);
            }
            MediaKind::Series => {}
        }
        let season = ep.map_or(1, |e| e.0.season_number);
        let base = naming::apply_series_format(
            &self.formats.series,
            &SeriesFile {
                series_title: m.title.clone(),
                season: i64::from(season),
                episode: i64::from(ep.map_or(1, |e| e.0.episode_number)),
                episode_title: ep.and_then(|e| e.0.title.clone()),
                quality: quality.to_owned(),
                release_group: group,
                air_date: ep.and_then(|e| e.0.air_date.clone()),
            },
        );
        let folder =
            naming::apply_season_folder_format(&self.formats.season_folder, i64::from(season));
        let dir = match folder.as_str() {
            "" => Ok(self.mdir.to_path_buf()),
            "." | ".." => Err(format!("invalid season folder \"{folder}\"")),
            f if f.chars().any(|c| c == '/' || c == '\\' || c.is_control()) => {
                Err(format!("invalid season folder \"{folder}\""))
            }
            f => Ok(self.mdir.join(f)),
        };
        (dir, base)
    }

    /// The media whose file row sits at `dest`, if any.
    /// Whether the media already has a file the import of `ep` would supersede (rule 30).
    async fn replaces(&self, ep: Option<&(Ep, Option<i32>)>) -> Result<bool, String> {
        if ep.is_none() && self.media.has_seasons() {
            return Ok(false);
        }
        sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM media_files f
                 LEFT JOIN media_file_items fi ON fi."mediaFileId" = f.id
                 LEFT JOIN items e ON e.id = fi."episodeId"
                 LEFT JOIN item_groups s ON s.id = e."groupId"
               WHERE f."mediaId" = $1 AND ($2::int IS NULL OR (s."number" = $2
                 AND e."number" <= $4 AND COALESCE(e."endNumber", e."number") >= $3)))"#,
        )
        .bind(self.media.id)
        .bind(ep.map(|e| e.0.season_number))
        .bind(ep.map(|e| e.0.episode_number))
        .bind(ep.map(|e| e.1.unwrap_or(e.0.episode_number)))
        .fetch_one(&self.st.db)
        .await
        .map_err(|e| e.to_string())
    }

    async fn owner(&self, dest: &Path) -> Result<Option<i32>, String> {
        let Some(rel) = fsx::rel_under(self.root.path(), dest) else {
            return Ok(None);
        };
        sqlx::query_scalar!(
            r#"SELECT "mediaId" FROM media_files WHERE "folderId" = $1 AND "relativePath" = $2"#,
            self.folder_id,
            rel
        )
        .fetch_optional(&self.st.db)
        .await
        .map_err(|e| e.to_string())
    }

    async fn collides(&self, dir: &Path, file: &str) -> Result<bool, String> {
        let dest = dir.join(file);
        if tokio::fs::symlink_metadata(&dest).await.is_ok() {
            return Ok(true);
        }
        let Some(rel) = fsx::rel_under(self.root.path(), &dest) else {
            return Ok(false);
        };
        sqlx::query_scalar!(
            r#"SELECT 1 AS "x!" FROM media_files WHERE "folderId" = $1 AND "relativePath" = $2 LIMIT 1"#,
            self.folder_id,
            rel
        )
        .fetch_optional(&self.st.db)
        .await
        .map(|r| r.is_some())
        .map_err(|e| e.to_string())
    }

    /// `<base> (n)<ext>` for n in 2..=99; `None` when every one is taken.
    async fn free_name(&self, dir: &Path, base: &str, ext: &str) -> Result<Option<String>, String> {
        for n in 2..=99 {
            let Ok(name) = component(&format!("{base} ({n})"), ext) else {
                return Ok(None);
            };
            if !self.collides(dir, &name).await? {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    /// The aired numbers of a name's numbers, for a series with a scene mapping.
    async fn aired(&self, n: EpisodeNumbers) -> Result<EpisodeNumbers, Refusal> {
        let scene = self
            .scene
            .get_or_try_init(|| crate::scene::for_media(self.st, self.media.id))
            .await
            .map_err(|e| e.to_string())?;
        match aired_numbers(scene, n) {
            Aired::Numbers(n) => Ok(n),
            Aired::Ambiguous => Err(Refusal::Refused(
                "the scene number is ambiguous in the series' scene mapping".into(),
            )),
            Aired::Unknown => Err(Refusal::Retry(
                "the scene mapping of this series is not known yet, import it later".into(),
            )),
        }
    }

    /// Rule 20: `(episode, episodeEnd)`; ingest never creates seasons or episodes.
    async fn episode(&self, f: &File) -> Result<Option<(Ep, Option<i32>)>, Refusal> {
        let db = &self.st.db;
        let name = file_name(&f.path);
        let base = transfer::split_ext(&name).0.to_owned();
        let nums = parse_episode_numbers(&base, Some(&f.path.to_string_lossy())).or_else(|| {
            self.req
                .release_name
                .as_deref()
                .and_then(|r| parse_episode_numbers(r, None))
        });
        if let Some(id) = f.episode_id {
            match episode_of_media(db, self.media.id, id)
                .await
                .map_err(|e| e.to_string())?
            {
                Some(e) => {
                    return Ok(Some((
                        e,
                        nums.and_then(|n| n.episode_end).map(|n| n as i32),
                    )));
                }
                None => tracing::warn!(
                    "episode #{id} is not an episode of media #{}",
                    self.media.id
                ),
            }
        }
        if let Some(n) = nums {
            let n = self.aired(n).await?;
            let hit = find_episode(db, self.media.id, n.season as i32, n.episode as i32)
                .await
                .map_err(|e| e.to_string())?;
            let end = n.episode_end.map(|e| e as i32);
            if let Some(e) = &hit
                && end.is_some()
                && e.end != end
            {
                sqlx::query!(
                    r#"UPDATE items SET "endNumber" = $2 WHERE id = $1"#,
                    e.id,
                    end
                )
                .execute(db)
                .await
                .map_err(|e| e.to_string())?;
            }
            return Ok(hit.map(|e| (e, end)));
        }
        let specials = season_episodes(db, self.media.id, 0)
            .await
            .map_err(|e| e.to_string())?;
        Ok(match_special_by_title(&base, &specials).map(|i| (specials[i].clone(), None)))
    }

    async fn row(
        &self,
        rel: &str,
        ep: Option<&(Ep, Option<i32>)>,
        (size, mtime): (i64, Option<i64>),
        quality: &str,
        probed: &Probed,
    ) -> Result<i32, String> {
        let info = serde_json::to_value(&probed.info).map_err(|e| e.to_string())?;
        let link = |file| Link {
            file,
            owner: ep.map(|e| e.0.id),
            last: ep.and_then(|e| e.1),
        };
        // The row, its items and its follow-ups commit together (D1).
        let mut tx = self.st.db.begin().await.map_err(|e| e.to_string())?;
        // An overwritten file is no longer the recording's, so retention never deletes it.
        sqlx::query(
            r#"UPDATE livetv_recordings r SET "mediaFileId" = NULLIF(r."mediaFileId", f.id),
                 "mediaFileIds" = array_remove(r."mediaFileIds", f.id)
               FROM media_files f
               WHERE f."folderId" = $1 AND f."relativePath" = $2 AND f.id = ANY(r."mediaFileIds")"#,
        )
        .bind(self.folder_id)
        .bind(rel)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        let id = sqlx::query_scalar!(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "streamInfo", "mtimeMs", "probeVersion")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
               ON CONFLICT ("folderId", "relativePath") DO UPDATE
               SET size = EXCLUDED.size, quality = EXCLUDED.quality, "streamInfo" = EXCLUDED."streamInfo",
                   "mtimeMs" = EXCLUDED."mtimeMs", "probeVersion" = EXCLUDED."probeVersion"
               WHERE media_files."mediaId" = EXCLUDED."mediaId"
               RETURNING id"#,
            self.media.id,
            self.folder_id,
            rel,
            size,
            quality,
            info,
            mtime,
            super::rescan::PROBE_VERSION
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        items::attach_in(&mut tx, self.media.id, &[link(id)])
            .await
            .map_err(|e| e.to_string())?;
        super::post_import::follow_up_in(&mut tx, self.media.id, &[id], false)
            .await
            .map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        super::post_import::woken(self.st).await;
        Ok(id)
    }
}

/// Whether `name` is `<base> (n)<ext>`.
fn numbered(name: &str, base: &str, ext: &str) -> bool {
    name.strip_prefix(base.trim())
        .and_then(|r| r.strip_suffix(ext))
        .and_then(|r| r.strip_prefix(" (")?.strip_suffix(')'))
        .is_some_and(|n| n.parse::<u8>().is_ok())
}

/// W6: the replaced video's old sidecar, so it is not applied to the new cut.
async fn remove_stale_edl(dest: &Path) {
    let edl = crate::stream::edl_sidecar(&dest.to_string_lossy()).await;
    if let Err(e) = tokio::fs::remove_file(&edl).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("could not remove stale EDL \"{edl}\": {e}");
    }
}

pub async fn episode_of_media(
    db: &sqlx::PgPool,
    media: i32,
    id: i32,
) -> Result<Option<Ep>, sqlx::Error> {
    sqlx::query_as!(
        Ep,
        r#"SELECT e.id, s."number" AS season_number, e."number" AS "episode_number!",
                  e."endNumber" AS end, e.title, e."airDate"::text AS air_date
           FROM items e JOIN item_groups s ON s.id = e."groupId" WHERE e.id = $1 AND s."mediaId" = $2"#,
        id,
        media
    )
    .fetch_optional(db)
    .await
}

pub async fn find_episode(
    db: &sqlx::PgPool,
    media: i32,
    season: i32,
    episode: i32,
) -> Result<Option<Ep>, sqlx::Error> {
    sqlx::query_as!(
        Ep,
        r#"SELECT e.id, s."number" AS season_number, e."number" AS "episode_number!",
                  e."endNumber" AS end, e.title, e."airDate"::text AS air_date
           FROM item_groups s JOIN items e ON e."groupId" = s.id
           WHERE s."mediaId" = $1 AND s."number" = $2 AND e."number" = $3
           ORDER BY s.id, e.id LIMIT 1"#,
        media,
        season,
        episode
    )
    .fetch_optional(db)
    .await
}

pub async fn season_episodes(
    db: &sqlx::PgPool,
    media: i32,
    season: i32,
) -> Result<Vec<Ep>, sqlx::Error> {
    sqlx::query_as!(
        Ep,
        r#"SELECT e.id, s."number" AS season_number, e."number" AS "episode_number!",
                  e."endNumber" AS end, e.title, e."airDate"::text AS air_date
           FROM item_groups s JOIN items e ON e."groupId" = s.id
           WHERE s."mediaId" = $1 AND s."number" = $2 ORDER BY e.id"#,
        media,
        season
    )
    .fetch_all(db)
    .await
}

/// `(season, episode)` still held by a file of `media` outside `files`: not new when `files` land on them.
pub async fn held_by_other_files(st: &AppState, media: i32, files: &[i32]) -> HashSet<(i32, i32)> {
    let rows: sqlx::Result<Vec<(i32, i32, Option<i32>)>> = sqlx::query_as(
        r#"SELECT DISTINCT s."number", e."number", e."endNumber"
           FROM media_files mf JOIN media_file_items fi ON fi."mediaFileId" = mf.id
           JOIN items e ON e.id = fi."episodeId" JOIN item_groups s ON s.id = e."groupId"
           WHERE mf."mediaId" = $1 AND mf.id <> ALL($2)"#,
    )
    .bind(media)
    .bind(files)
    .fetch_all(&st.db)
    .await;
    match rows {
        Ok(rows) => rows
            .into_iter()
            .flat_map(|(s, e, end)| (e..=end.unwrap_or(e).max(e)).map(move |n| (s, n)))
            .collect(),
        Err(e) => {
            tracing::warn!("held episodes lookup failed: {e}");
            HashSet::new()
        }
    }
}

struct Old {
    id: i32,
    relative_path: String,
    episode_id: Option<i32>,
    season_number: Option<i32>,
    episode_number: Option<i32>,
    end: Option<i32>,
}

/// Rules 29-31: the files the new ones replace.
/// Returns the subtitle ids carried over and the episodes whose file was replaced (upgrades).
async fn remove_superseded(
    st: &AppState,
    media: &MediaRow,
    imported: &[Imported],
) -> (Vec<i32>, HashSet<(i32, i32)>) {
    let mut carried = vec![];
    let mut replaced = HashSet::new();
    let new_ids: Vec<i32> = imported.iter().map(|i| i.file_id).collect();
    let olds = sqlx::query_as!(
        Old,
        r#"SELECT mf.id, mf."relativePath" AS relative_path, fi."episodeId" AS episode_id,
                  s."number" AS "season_number?", e."number" AS "episode_number?",
                  e."endNumber" AS end
           FROM media_files mf
           LEFT JOIN LATERAL (SELECT "episodeId" FROM media_file_items WHERE "mediaFileId" = mf.id) fi ON true
           LEFT JOIN items e ON e.id = fi."episodeId"
           LEFT JOIN item_groups s ON s.id = e."groupId"
           WHERE mf."mediaId" = $1 AND mf.id <> ALL($2) ORDER BY mf.id"#,
        media.id,
        &new_ids
    )
    .fetch_all(&st.db)
    .await;
    let olds = match olds {
        Ok(o) => o,
        Err(e) => {
            tracing::warn!("superseded lookup failed: {e}");
            return (carried, replaced);
        }
    };
    let covered: HashSet<(i32, i32)> = imported
        .iter()
        .filter_map(|i| Some((i.season_number?, i.episode_number?, i.episode_end)))
        .flat_map(|(s, e, end)| (e..=end.unwrap_or(e).max(e)).map(move |n| (s, n)))
        .collect();
    for old in olds {
        let r: Result<(), String> = async {
            let heir = match media.media_type {
                MediaKind::Series => match (old.season_number, old.episode_number, old.end) {
                    (Some(s), Some(e), None) => imported.iter().find(|i| {
                        i.season_number == Some(s)
                            && i.episode_number == Some(e)
                            && i.episode_end.is_none()
                    }),
                    _ => None,
                },
                MediaKind::Movie
                | MediaKind::Book
                | MediaKind::Comic
                | MediaKind::Album
                | MediaKind::Podcast => imported.first(),
            };
            if media.media_type == MediaKind::Series {
                let (Some(s), Some(e)) = (old.season_number, old.episode_number) else {
                    return Ok(());
                };
                let span = e..=old.end.unwrap_or(e).max(e);
                if !span.clone().all(|n| covered.contains(&(s, n))) {
                    return Ok(());
                }
            }
            if let Some(h) = heir {
                carried.extend(
                    crate::subtitles::sidecars::carry_over(st, media.id, old.id, h.file_id).await,
                );
            }
            crate::media::service::delete_media_file(st, media, old.id, true)
                .await
                .map_err(|e| format!("{e:?}"))?;
            if let (Some(s), Some(e)) = (old.season_number, old.episode_number) {
                replaced.extend((e..=old.end.unwrap_or(e).max(e)).map(|n| (s, n)));
            }
            if let Some(ep) = old.episode_id
                && let Err(e) = crate::markers::rearm_markers(&st.db, ep).await
            {
                tracing::warn!("could not rearm the markers of item #{ep}: {e}");
            }
            let ep_has_range = imported
                .iter()
                .any(|i| i.episode_id == old.episode_id && i.episode_end.is_some());
            if let (Some(ep), Some(_)) = (old.episode_id, old.end)
                && !ep_has_range
            {
                sqlx::query!(r#"UPDATE items SET "endNumber" = NULL WHERE id = $1"#, ep)
                    .execute(&st.db)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        .await;
        if let Err(e) = r {
            tracing::warn!("could not remove superseded \"{}\": {e}", old.relative_path);
        }
    }
    (carried, replaced)
}

/// `epNums` from a caller's season and episode (both present).
pub fn caller_nums(
    season: Option<i32>,
    episode: Option<i32>,
    end: Option<i32>,
) -> Option<EpisodeNumbers> {
    Some(EpisodeNumbers {
        season: i64::from(season?),
        episode: i64::from(episode?),
        episode_end: end.map(i64::from),
        absolute: false,
    })
}

pub fn info_json(p: &Probed) -> Value {
    serde_json::to_value(&p.info).unwrap_or(Value::Null)
}

/// What a name's numbers are in the library's numbering (`scene-numbering.md` rule 9).
pub(crate) enum Aired {
    Numbers(EpisodeNumbers),
    Ambiguous,
    Unknown,
}

pub(crate) fn aired_numbers(mapping: &Mapping, n: EpisodeNumbers) -> Aired {
    let map = match mapping {
        Mapping::Unmapped => return Aired::Numbers(n),
        Mapping::Mapped(map) => map,
        Mapping::Unknown => return Aired::Unknown,
    };
    let p = ParsedSeasonEpisode {
        season: (!n.absolute).then_some(n.season),
        episode: (!n.absolute).then_some(n.episode),
        episode_end: n.episode_end.filter(|_| !n.absolute),
        absolute: n.absolute.then_some(n.episode),
        ..Default::default()
    };
    match map.translate(&p) {
        Some(t) => Aired::Numbers(EpisodeNumbers {
            season: t.season.unwrap_or(n.season),
            episode: t.episode.unwrap_or(n.episode),
            episode_end: t.episode_end,
            absolute: false,
        }),
        None => Aired::Ambiguous,
    }
}

#[cfg(test)]
mod truncation_tests {
    use super::*;
    use serde_json::json;

    fn info(duration: f64, start: f64) -> MediaInfo {
        serde_json::from_value(json!({"video": [], "audio": [], "subtitles": [],
            "durationSeconds": duration, "formatStartSeconds": start}))
        .unwrap()
    }

    fn scan(end: f64, brk: Option<f64>) -> SourceScan {
        serde_json::from_value(json!({"keyframes": [], "end": end, "breakSeconds": brk,
            "audioConfigChanges": {}}))
        .unwrap()
    }

    #[test]
    fn a_cut_file_is_truncated_and_a_whole_one_is_not() {
        assert!(truncated(&info(4800.0, 0.0), &scan(1764.0, None)).is_some());
        assert!(truncated(&info(4800.0, 0.0), &scan(4799.0, None)).is_none());
        // short of 5 %: 4560 s of 4800 s passes, 4500 s does not
        assert!(truncated(&info(4800.0, 0.0), &scan(4560.0, None)).is_none());
        assert!(truncated(&info(4800.0, 0.0), &scan(4500.0, None)).is_some());
        // under 10 min the floor is 120 s
        assert!(truncated(&info(600.0, 0.0), &scan(500.0, None)).is_none());
        assert!(truncated(&info(600.0, 0.0), &scan(470.0, None)).is_some());
    }

    #[test]
    fn a_start_offset_and_a_clock_break_are_not_truncation() {
        assert!(truncated(&info(3600.0, 36000.0), &scan(39600.0, None)).is_none());
        assert!(truncated(&info(4800.0, 0.0), &scan(100.0, Some(100.0))).is_none());
    }
}

#[cfg(test)]
mod aired_tests {
    use super::*;
    use fliks_domain::release::scene::SceneMap;

    #[test]
    fn an_absolute_file_number_reads_through_the_absolute_order() {
        let map = SceneMap {
            absolute: vec![(1, 1), (2, 1)],
            ..Default::default()
        };
        let n = EpisodeNumbers {
            season: 1,
            episode: 2,
            episode_end: None,
            absolute: true,
        };
        let Aired::Numbers(a) = aired_numbers(&Mapping::Mapped(map), n) else {
            panic!("mapped");
        };
        assert_eq!((a.season, a.episode, a.absolute), (2, 1, false));
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;
    use fliks_domain::media::{AUDIO_EXTS, MUSIC_EXTS, TEXT_EXTS};

    #[test]
    fn every_extension_a_classifier_lists_has_a_proof() {
        let comics = ["cbz", "cb7", "cbr", "cbt", "epub", "pdf"].map(|e| format!(".{e}"));
        for ext in AUDIO_EXTS
            .iter()
            .chain(&MUSIC_EXTS)
            .chain(&TEXT_EXTS)
            .map(|e| (*e).to_owned())
            .chain(comics)
        {
            let format = format_of(&format!("a{ext}"));
            assert!(
                format.is_some_and(|f| f != Format::Unproven),
                "{ext} has no proof"
            );
        }
        assert_eq!(format_of("a.txt"), None);
    }
}
