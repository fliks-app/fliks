//! Music ingest (`docs/spec/music.md`, section Ingest): the files of an album, its editions, one ungrouped
//! track item per file, the tags read into `track_details` and the credits. Metadata is written by
//! `metadata::music`, never here.
pub mod identify;
pub mod naming;
pub(crate) mod pairing;
pub mod tags;
pub mod tagwrite;

use super::{
    Turned,
    books::{KnownFile, Placed, Registered, Registration},
    library::file_name,
    probe,
    record::Record,
    rescan::{PROBE_VERSION, mtime_ms},
};
use crate::lyrics::discover::Embedded;
use crate::{
    media::{
        field_sources::{Owner, locked_names},
        items::{lock_versions, new_track_item},
        service::{announce_flip, lock_flag},
    },
    metadata::music::{
        people::{self, Credited},
        works::{self, WorkSpec},
    },
    settings,
    state::AppState,
};
use fliks_domain::{
    media::{MUSIC_EXTS, family::Family},
    music::{
        path::album_of_path,
        provider::{self, STATUSES},
        split::{ARTIST_SEPARATORS, GENRE_SEPARATORS, separators},
    },
};
use pairing::{Key, assign};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tags::{AlbumTags, Named, Separators, TrackTags, strip_lyrics};

pub fn format_of(name: &str) -> Option<String> {
    let dot = name.rfind('.').filter(|d| *d > 0)?;
    let ext = name[dot..].to_lowercase();
    MUSIC_EXTS
        .contains(&ext.as_str())
        .then(|| ext[1..].to_owned())
}

/// Whether `name` is an audio file a library of albums owns.
pub fn is_music_file(name: &str) -> bool {
    format_of(name).is_some()
}

/// The separators of the settings `music.artist_separators` and `music.genre_separators` (JSON arrays).
pub async fn separators_of(st: &AppState) -> Separators {
    let get = |k| async move { settings::text(&st.db, k).await.ok().flatten() };
    Separators {
        artists: separators(
            get("music.artist_separators").await.as_deref(),
            &ARTIST_SEPARATORS,
        ),
        genres: separators(
            get("music.genre_separators").await.as_deref(),
            &GENRE_SEPARATORS,
        ),
    }
}

fn stem(rel: &str) -> &str {
    let name = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// What a folder's sample file says: the record that names the album, and the ids its tags carry.
pub struct Sample {
    pub record: Record,
    /// The credited album artists as a line, empty for a compilation that names none.
    pub artist: String,
    pub release_group: Option<String>,
    pub release: Option<String>,
    /// The tagged album artists, in order.
    pub credits: Vec<Named>,
    pub track: String,
    pub compilation: bool,
    pub primary: Option<&'static str>,
}

/// The folders directly under the one `rel` sits in (disc folders left out) that hold music or a disc folder.
fn album_subdirs(root: &Path, rel: &str) -> Vec<String> {
    let dir = fliks_domain::music::group::album_dir(rel);
    let Ok(rd) = std::fs::read_dir(root.join(&dir)) else {
        return vec![];
    };
    let holds_music = |p: &Path| {
        std::fs::read_dir(p).is_ok_and(|rd| {
            rd.flatten().any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                match e.file_type() {
                    Ok(t) if t.is_dir() => fliks_domain::music::group::is_disc_folder(&name),
                    _ => is_music_file(&name),
                }
            })
        })
    };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !fliks_domain::music::group::is_disc_folder(&e.file_name().to_string_lossy()))
        .filter(|e| holds_music(&e.path()))
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if dir.is_empty() {
                name
            } else {
                format!("{dir}/{name}")
            }
        })
        .collect()
}

/// One probe of a file (`rel` under the library folder): the album record of the scan and the creation.
/// An `anchored` Fliks-named folder wins; `single` is the scan's call, else `group` decides it.
pub async fn sample(
    st: &AppState,
    path: &Path,
    rel: Option<&str>,
    (anchored, single): (bool, Option<bool>),
) -> Sample {
    let t = match probe(st, path, false).await {
        Ok(p) => TrackTags::read(&p.info, &separators_of(st).await, stem(&file_name(path))),
        Err(_) => TrackTags::default(),
    };
    let album = AlbumTags::of(std::slice::from_ref(&t));
    let mut record = album_record(std::slice::from_ref(&t));
    let facts = (
        album.artists.clone(),
        t.title.clone().unwrap_or_default(),
        album.compilation,
        t.release_type
            .as_deref()
            .and_then(|r| provider::release_types(r).0),
    );
    let single = match (single, rel) {
        (Some(s), _) => s,
        (None, Some(rel)) if t.album.is_none() => {
            let rel = rel.replace('\\', "/");
            let levels = rel.matches('/').count() + 1;
            let root = path.ancestors().nth(levels).map(Path::to_path_buf);
            match root {
                Some(root) => tokio::task::spawn_blocking(move || {
                    let subdirs = album_subdirs(&root, &rel);
                    fliks_domain::music::group::is_single(&rel, false, &subdirs)
                })
                .await
                .unwrap_or(false),
                None => false,
            }
        }
        _ => false,
    };
    if single {
        let title = t
            .title
            .clone()
            .unwrap_or_else(|| stem(&file_name(path)).to_owned());
        record.insert("title".into(), title.into());
        let credited = album.credited_line();
        let artist = Some(credited)
            .filter(|a| !a.is_empty())
            .or_else(|| rel.and_then(fliks_domain::music::path::single_artist))
            .unwrap_or_default();
        return Sample {
            record,
            artist,
            release_group: t.release_group.clone(),
            release: t.release.clone(),
            credits: facts.0,
            track: facts.1,
            compilation: facts.2,
            primary: facts.3,
        };
    }
    let guess = rel.map(album_of_path).unwrap_or_default();
    let folder = anchored && guess.follows_naming();
    if let Some(title) = guess
        .title
        .filter(|_| folder || !record.contains_key("title"))
    {
        record.insert("title".into(), title.into());
    }
    if let Some(year) = guess
        .year
        .filter(|_| folder || !record.contains_key("year"))
    {
        record.insert("year".into(), year.into());
    }
    let credited = album.credited_line();
    let artist = match guess.artist {
        Some(a) if folder || (credited.is_empty() && !album.compilation) => a,
        _ => credited,
    };
    Sample {
        record,
        artist,
        release_group: t.release_group.clone(),
        release: t.release.clone(),
        credits: facts.0,
        track: facts.1,
        compilation: facts.2,
        primary: facts.3,
    }
}

/// What the tags of a file say of its album, for the grouping: one probe of it.
pub async fn group_entry(
    st: &AppState,
    path: &Path,
    rel: &str,
) -> fliks_domain::music::group::Entry {
    let mut e = fliks_domain::music::group::Entry {
        rel: rel.to_owned(),
        ..Default::default()
    };
    if let Ok(p) = probe(st, path, false).await {
        let t = TrackTags::read(&p.info, &Separators::default(), stem(&file_name(path)));
        (e.album, e.artist) = (t.album.clone(), t.group_artist());
    }
    e
}

/// The most frequent value, the first on a tie.
pub(super) fn most_common<T: Clone + Eq + std::hash::Hash>(
    items: impl Iterator<Item = T>,
) -> Option<T> {
    let mut counts: Vec<(T, usize)> = vec![];
    for i in items {
        match counts.iter_mut().find(|(v, _)| *v == i) {
            Some((_, n)) => *n += 1,
            None => counts.push((i, 1)),
        }
    }
    counts
        .into_iter()
        .rev()
        .max_by_key(|(_, n)| *n)
        .map(|(v, _)| v)
}

/// The `file` record of an album: its title, year and genres, as the majority of its files say.
pub fn album_record(tags: &[TrackTags]) -> Record {
    let a = AlbumTags::of(tags);
    let mut m = Record::new();
    if let Some(t) = a.album.clone() {
        m.insert("title".into(), t.into());
    }
    if let Some(y) = a.displayed_year() {
        m.insert("year".into(), y.into());
    }
    if !a.genres.is_empty() {
        m.insert("genres".into(), json!(a.genres));
    }
    m
}

/// The stored tags of every file of the media, in file order.
pub async fn stored_tags(st: &AppState, media: i32) -> sqlx::Result<Vec<(i32, String, TrackTags)>> {
    let seps = separators_of(st).await;
    let rows: Vec<(i32, String, Option<Value>)> = sqlx::query_as(
        r#"SELECT id, "relativePath", "streamInfo" FROM media_files WHERE "mediaId" = $1 ORDER BY id"#,
    )
    .bind(media)
    .fetch_all(&st.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, rel, info)| {
            let info = info
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_else(empty_info);
            let t = TrackTags::read(&info, &seps, stem(&rel)).with_folder_disc(&rel);
            (id, rel, t)
        })
        .collect())
}

fn empty_info() -> fliks_engine_core::api::MediaInfo {
    serde_json::from_value(json!({"video": [], "audio": [], "subtitles": []})).expect("static")
}

/// What a curated album's tags (MusicBrainz ids in most of its files: Picard, beets) hold that a provider's
/// values never replace: its titles, credits, numbers and, when the tags name it, its first release date.
pub struct Curated {
    pub first_release: bool,
}

pub async fn curated(st: &AppState, media: i32, applied: (&str, &str)) -> Option<Curated> {
    let all = stored_tags(st, media).await.ok()?;
    let tags: Vec<&TrackTags> = all.iter().map(|(_, _, t)| t).collect();
    names(&tags, applied).then(|| Curated {
        first_release: tags.iter().any(|t| t.original_date.is_some()),
    })
}

/// Whether most of the tags name the `release` or the `group` applied to the album.
fn names(tags: &[&TrackTags], (release, group): (&str, &str)) -> bool {
    let most = |f: fn(&TrackTags) -> Option<&String>, id: &str| {
        let n = tags
            .iter()
            .filter(|t| f(t).is_some_and(|x| x == id))
            .count();
        n * 2 > tags.len()
    };
    most(|t| t.release.as_ref(), release) || most(|t| t.release_group.as_ref(), group)
}

/// The file record of a media: what the tags of its files say, no probe.
pub async fn records(st: &AppState, media: i32) -> Option<Record> {
    let all = stored_tags(st, media).await.ok()?;
    let tags: Vec<TrackTags> = all.into_iter().map(|(_, _, t)| t).collect();
    let r = album_record(&tags);
    (!r.is_empty()).then_some(r)
}

/// Inserts or updates the rows of `files`, then lays out the media's tracks (rules of `music.md`, Ingest). A
/// conflict is a file another media owns, or one the engine cannot read.
pub async fn register(st: &AppState, media: i32, files: &[Placed]) -> Result<Registration, String> {
    register_with(st, media, files, false).await
}

/// `register`, `force` reading the tags of known files again into their tracks.
pub async fn register_with(
    st: &AppState,
    media: i32,
    files: &[Placed],
    force: bool,
) -> Result<Registration, String> {
    let mut out = vec![];
    let mut conflicts = vec![];
    let mut found = vec![];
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
        found.push((id, f.abs.clone(), Some(embedded(&p.info))));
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
    let ids: Vec<i32> = out.iter().map(|r| r.file_id).collect();
    lay_out(st, media, &ids, force).await?;
    crate::lyrics::discover::after_layout(st, &found).await;
    for r in &out {
        st.ingest.queue.enqueue(st, r.file_id).await;
    }
    st.ingest.settle.schedule(st, media).await;
    Ok(Registration {
        files: out,
        conflicts,
    })
}

/// The lyrics tags of a file, probed again (`streamInfo` keeps none).
pub async fn embedded_of(st: &AppState, path: &Path) -> Embedded {
    match probe(st, path, false).await {
        Ok(p) => embedded(&p.info),
        Err(_) => Embedded::default(),
    }
}

fn embedded(info: &fliks_engine_core::api::MediaInfo) -> Embedded {
    let t = info.tags.as_ref();
    Embedded {
        lyrics: t.and_then(|t| t.lyrics.clone()),
        synced: t.and_then(|t| t.synced_lyrics.clone()),
    }
}

/// A file changed on disk: its probe and its technical facts again; `force` reads its tags into the track too.
pub async fn refresh(
    st: &AppState,
    media: i32,
    base: &Path,
    rows: &[&KnownFile],
) -> Result<i64, String> {
    let mut changed = vec![];
    let mut found = vec![];
    let mut reidentify = vec![];
    for r in rows {
        let abs: PathBuf = base.join(r.rel.replace('\\', "/"));
        let Ok(meta) = tokio::fs::metadata(&abs).await else {
            continue;
        };
        let mtime = mtime_ms(&meta);
        let same_bytes = r.size == meta.len() as i64 && mtime.is_some() && r.mtime_ms == mtime;
        if same_bytes && r.probe_version == Some(PROBE_VERSION) {
            found.push((r.id, abs, None));
            continue;
        }
        let p = match probe(st, &abs, false).await {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("Rescan[album #{media}]: {} not probed: {e}", r.rel);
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
        if !same_bytes {
            reidentify.push((r.id, abs.clone()));
        }
        changed.push(r.id);
        found.push((r.id, abs, Some(embedded(&p.info))));
    }
    if !changed.is_empty() {
        lay_out(st, media, &changed, false).await?;
        st.ingest.settle.schedule(st, media).await;
    }
    crate::lyrics::discover::after_layout(st, &found).await;
    // Last: the engine can hold this Low decode for a whole playback.
    for (id, path) in reidentify {
        if let Err(e) = crate::karaoke::store::reidentify(st, id, &path).await {
            tracing::warn!("Rescan[album #{media}]: audio of file #{id} not identified again: {e}");
        }
    }
    Ok(changed.len() as i64)
}

/// The setting `music.unrequested_tracks`: `skip` keeps the tracks nobody asked for out of the library.
pub async fn skips_unrequested(st: &AppState) -> bool {
    settings::text(&st.db, "music.unrequested_tracks")
        .await
        .ok()
        .flatten()
        .is_some_and(|v| v == "skip")
}

/// The `files` that would land on an unmonitored track of an album that has a monitored one.
pub async fn unrequested(
    st: &AppState,
    media: i32,
    files: &[PathBuf],
) -> Result<Vec<PathBuf>, String> {
    let mut c = st.db.acquire().await.map_err(|e| e.to_string())?;
    let wanted: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM items WHERE "mediaId" = $1 AND monitored)"#,
    )
    .bind(media)
    .fetch_one(&mut *c)
    .await
    .map_err(|e| e.to_string())?;
    let Some(edition) = held_edition(&mut c, media)
        .await
        .map_err(|e| e.to_string())?
        .filter(|_| wanted)
    else {
        return Ok(vec![]);
    };
    let (mut free, mut next) = Default::default();
    load_free(&mut c, edition, &mut free, &mut next)
        .await
        .map_err(|e| e.to_string())?;
    let free: Vec<&Free> = free[&edition].iter().collect();
    let seps = separators_of(st).await;
    let mut out = vec![];
    for path in files {
        let Ok(p) = probe(st, path, false).await else {
            continue;
        };
        let name = file_name(path);
        let tags =
            TrackTags::read(&p.info, &seps, stem(&name)).with_folder_disc(&path.to_string_lossy());
        let key = Key::of(&tags);
        if free.iter().any(|f| !f.monitored && f.key.pairs(&key))
            && !free.iter().any(|f| f.monitored && f.key.pairs(&key))
        {
            out.push(path.clone());
        }
    }
    Ok(out)
}

struct FileRow {
    id: i32,
    rel: String,
    info: Option<Value>,
    has_part: bool,
}

/// An edition's tracks the files have not claimed: a file that moved takes its old track back.
struct Free {
    item: i32,
    key: Key,
    monitored: bool,
}

/// The fileless tracks of `media` that an open or finished queue row targets by item.
async fn targeted(c: &mut PgConnection, media: i32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT DISTINCT unnest("itemIds") FROM acquisition_queue
           WHERE "mediaId" = $1 AND "itemIds" IS NOT NULL AND state NOT IN ('failed', 'removed')"#,
    )
    .bind(media)
    .fetch_all(&mut *c)
    .await
}

/// The album's audio edition, when it has one.
async fn held_edition(c: &mut PgConnection, media: i32) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar(
        r#"SELECT id FROM editions WHERE "mediaId" = $1 AND family = 'audio' ORDER BY id LIMIT 1"#,
    )
    .bind(media)
    .fetch_optional(&mut *c)
    .await
}

/// Loads the free tracks and the last position of `edition` once.
async fn load_free(
    c: &mut PgConnection,
    edition: i32,
    free: &mut HashMap<i32, Vec<Free>>,
    next: &mut HashMap<i32, i32>,
) -> sqlx::Result<()> {
    let std::collections::hash_map::Entry::Vacant(slot) = free.entry(edition) else {
        return Ok(());
    };
    type Row = (
        i32,
        i32,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<String>,
        bool,
    );
    let list: Vec<Row> = sqlx::query_as(
        r#"SELECT i.id, td."discNumber", td."trackNumber", td."recordingMbid"::text, td.isrc, td."durationMs",
                  i.title, i.monitored
           FROM items i JOIN track_details td ON td."itemId" = i.id
           WHERE i."editionId" = $1
             AND NOT EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id)
           ORDER BY i.id"#,
    )
    .bind(edition)
    .fetch_all(&mut *c)
    .await?;
    slot.insert(
        list.into_iter()
            .map(
                |(item, disc, number, recording, isrc, duration_ms, title, monitored)| Free {
                    item,
                    key: Key::new(
                        (recording, isrc),
                        (disc, number),
                        duration_ms,
                        title.as_deref(),
                    ),
                    monitored,
                },
            )
            .collect(),
    );
    let max: i32 = sqlx::query_scalar(
        r#"SELECT COALESCE(max(td.position), 0) FROM track_details td JOIN items i ON i.id = td."itemId"
           WHERE i."editionId" = $1"#,
    )
    .bind(edition)
    .fetch_one(&mut *c)
    .await?;
    next.insert(edition, max);
    Ok(())
}

fn edition_status(t: &TrackTags) -> Option<&'static str> {
    let s = t.release_status.as_deref()?.trim().to_lowercase();
    STATUSES.iter().find(|k| **k == s).copied()
}

fn barcode(t: &TrackTags) -> Option<String> {
    t.barcode
        .clone()
        .filter(|b| (8..=14).contains(&b.len()) && b.bytes().all(|c| c.is_ascii_digit()))
}

/// The album's edition, made with the facts these tags give when the album has none.
async fn edition_for(c: &mut PgConnection, media: i32, t: &TrackTags) -> sqlx::Result<i32> {
    if let Some(id) = held_edition(c, media).await? {
        return Ok(id);
    }
    sqlx::query_scalar(
        r#"INSERT INTO editions ("mediaId", family, publisher, status, media, barcode, "catalogNumber")
           VALUES ($1, 'audio', $2, $3, $4, $5, $6) RETURNING id"#,
    )
    .bind(media)
    .bind(&t.label)
    .bind(edition_status(t))
    .bind(t.media.as_deref().map(provider::medium))
    .bind(barcode(t))
    .bind(&t.catalog)
    .fetch_one(&mut *c)
    .await
}

pub(crate) fn credited(n: &Named) -> Credited {
    Credited {
        name: n.name.clone(),
        mbid: n.mbid.clone(),
        ..Credited::default()
    }
}

/// The credits and works of a track as its tags name them.
async fn describe(c: &mut PgConnection, item: i32, t: &TrackTags) -> sqlx::Result<()> {
    let artists: Vec<Credited> = if t.artists.is_empty() {
        t.album_artists.iter().map(credited).collect()
    } else {
        t.artists.iter().map(credited).collect()
    };
    if !locked_names(&mut *c, Owner::Item, item)
        .await?
        .iter()
        .any(|l| l == "artists")
    {
        people::replace_track_credits(c, item, "artist", &artists).await?;
    }
    let named = |n: &String| Credited {
        name: n.clone(),
        ..Credited::default()
    };
    let composers: Vec<Credited> = t.composers.iter().map(named).collect();
    people::replace_track_credits(c, item, "composer", &composers).await?;
    let conductors: Vec<Credited> = t.conductor.iter().map(named).collect();
    people::replace_track_credits(c, item, "conductor", &conductors).await?;
    let performers: Vec<Credited> = t
        .performers
        .iter()
        .map(|(name, instrument)| Credited {
            name: name.clone(),
            instrument: instrument.clone(),
            ..Credited::default()
        })
        .collect();
    people::replace_track_credits(c, item, "performer", &performers).await?;
    let composer = composers.first().cloned();
    let work = match (&t.movement, &t.work) {
        (Some(m), parent) => Some(WorkSpec {
            mbid: t.work_id.clone(),
            title: m.clone(),
            parent_title: parent.clone(),
            composer,
            ..WorkSpec::default()
        }),
        (None, Some(w)) => Some(WorkSpec {
            mbid: t.work_id.clone(),
            title: w.clone(),
            composer,
            ..WorkSpec::default()
        }),
        _ => None,
    };
    if let Some(w) = work {
        works::set_track_works(c, item, &[w]).await?;
    }
    Ok(())
}

/// A track of a provider-linked album keeps its disc and number: the provider is authoritative.
async fn write_details(
    c: &mut PgConnection,
    item: i32,
    t: &TrackTags,
    linked: bool,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE items SET title = COALESCE($2, title) WHERE id = $1 AND NOT 'title' = ANY("lockedFields")"#,
    )
    .bind(item)
    .bind(&t.title)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        r#"UPDATE track_details SET
             "discNumber" = CASE WHEN $11 OR 'discNumber' = ANY(i."lockedFields") THEN "discNumber" ELSE $2 END,
             "discTitle" = CASE WHEN $11 THEN "discTitle" ELSE $3 END,
             "trackNumber" = CASE WHEN $11 OR 'trackNumber' = ANY(i."lockedFields") THEN "trackNumber" ELSE $4 END,
             "recordingMbid" = COALESCE($5::uuid, "recordingMbid"),
             "releaseTrackMbid" = COALESCE($6::uuid, "releaseTrackMbid"), isrc = COALESCE($7, isrc),
             "durationMs" = $8, gain = $9, peak = $10
           FROM items i WHERE "itemId" = $1 AND i.id = "itemId""#,
    )
    .bind(item)
    .bind(t.disc_number())
    .bind(&t.disc_title)
    .bind(t.track.filter(|n| (0..=9999).contains(n)))
    .bind(&t.recording)
    .bind(&t.release_track)
    .bind(&t.isrc)
    .bind(t.duration_ms)
    .bind(t.gain.filter(|g| g.abs() <= 100.0).map(|g| g as f32))
    .bind(t.peak.filter(|p| *p > 0.0 && *p <= 100.0).map(|p| p as f32))
    .bind(linked)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Rules of `music.md`, Ingest: the editions, tracks and parts of every file the media has; a file that has no
/// part gets one, a file in `fresh` gets its technical facts again (and its tags with `force`). Every
/// `item_parts` write is under the versions lock.
async fn lay_out(st: &AppState, media: i32, fresh: &[i32], force: bool) -> Result<(), String> {
    let seps = separators_of(st).await;
    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    lock_versions(&mut tx, media)
        .await
        .map_err(|e| e.to_string())?;
    let was = lock_flag(&mut tx, media).await.map_err(|e| e.to_string())?;
    let rows: Vec<FileRow> = sqlx::query_as::<_, (i32, String, Option<Value>, bool)>(
        r#"SELECT f.id, f."relativePath", f."streamInfo",
                  EXISTS (SELECT 1 FROM item_parts p WHERE p."mediaFileId" = f.id)
           FROM media_files f WHERE f."mediaId" = $1 ORDER BY f.id"#,
    )
    .bind(media)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| e.to_string())?
    .into_iter()
    .map(|(id, rel, info, has_part)| FileRow {
        id,
        rel,
        info,
        has_part,
    })
    .collect();
    let mut todo: Vec<(&FileRow, TrackTags)> = rows
        .iter()
        .map(|r| {
            let info = r
                .info
                .clone()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_else(empty_info);
            (
                r,
                TrackTags::read(&info, &seps, stem(&r.rel)).with_folder_disc(&r.rel),
            )
        })
        .collect();
    todo.sort_by_key(|(r, t)| {
        (
            t.disc_number(),
            t.track.unwrap_or(i32::MAX),
            r.rel.to_lowercase(),
        )
    });
    let linked: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM album_details WHERE "mediaId" = $1 AND "releaseGroupMbid" IS NOT NULL)"#,
    )
    .bind(media)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    let targets = targeted(&mut tx, media).await.map_err(|e| e.to_string())?;
    let mut free: HashMap<i32, Vec<Free>> = HashMap::new();
    let mut next: HashMap<i32, i32> = HashMap::new();
    let mut edition_of: HashMap<i32, i32> = HashMap::new();
    let mut unfiled: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, (r, t)) in todo.iter().enumerate() {
        if r.has_part {
            continue;
        }
        let edition = edition_for(&mut tx, media, t)
            .await
            .map_err(|e| e.to_string())?;
        load_free(&mut tx, edition, &mut free, &mut next)
            .await
            .map_err(|e| e.to_string())?;
        edition_of.insert(r.id, edition);
        unfiled.entry(edition).or_default().push(i);
    }
    let mut heir_of: HashMap<i32, i32> = HashMap::new();
    for (edition, at) in &unfiled {
        let tracks = &free[edition];
        let files: Vec<Key> = at.iter().map(|i| Key::of(&todo[*i].1)).collect();
        let keys: Vec<Key> = tracks.iter().map(|f| f.key.clone()).collect();
        let mut got = assign(&files, &keys);
        // The one targeted track left free takes the one file left over, unless their lengths differ.
        let aimed: Vec<usize> = (0..tracks.len())
            .filter(|j| targets.contains(&tracks[*j].item) && !got.contains(&Some(*j)))
            .collect();
        let left: Vec<usize> = (0..got.len()).filter(|n| got[*n].is_none()).collect();
        if let ([j], [n]) = (&aimed[..], &left[..])
            && files[*n].compatible(&keys[*j])
        {
            got[*n] = Some(*j);
        }
        for (n, j) in got.iter().enumerate() {
            if let Some(j) = j {
                heir_of.insert(todo[at[n]].0.id, tracks[*j].item);
            }
        }
    }
    let mut editions = None;
    for (r, t) in &todo {
        if r.has_part {
            if fresh.contains(&r.id) {
                let item: Option<i32> = sqlx::query_scalar(
                    r#"SELECT "itemId" FROM item_parts WHERE "mediaFileId" = $1 ORDER BY version LIMIT 1"#,
                )
                .bind(r.id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                if let Some(item) = item {
                    if force {
                        write_details(&mut tx, item, t, linked)
                            .await
                            .map_err(|e| e.to_string())?;
                        describe(&mut tx, item, t)
                            .await
                            .map_err(|e| e.to_string())?;
                    } else {
                        sqlx::query(
                            r#"UPDATE track_details SET "durationMs" = COALESCE($2, "durationMs"),
                                 gain = COALESCE($3, gain), peak = COALESCE($4, peak) WHERE "itemId" = $1"#,
                        )
                        .bind(item)
                        .bind(t.duration_ms)
                        .bind(t.gain.filter(|g| g.abs() <= 100.0).map(|g| g as f32))
                        .bind(t.peak.filter(|p| *p > 0.0 && *p <= 100.0).map(|p| p as f32))
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                }
            }
            continue;
        }
        let edition = edition_of[&r.id];
        editions = Some(edition);
        let heir = heir_of.get(&r.id).copied();
        let paired = heir.is_some();
        let item = match heir {
            Some(item) => item,
            None => {
                let item = new_track_item(
                    &mut tx,
                    (media, edition),
                    t.title.as_deref(),
                    was.unwrap_or(true),
                )
                .await
                .map_err(|e| e.to_string())?;
                let position = next.entry(edition).or_default();
                *position += 1;
                sqlx::query(
                    r#"INSERT INTO track_details ("itemId", "mediaId", position, "orphanedAt")
                       VALUES ($1, $2, $3, CASE WHEN $4 THEN now() END)"#,
                )
                .bind(item)
                .bind(media)
                .bind(*position)
                .bind(linked)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                item
            }
        };
        write_details(&mut tx, item, t, linked && paired)
            .await
            .map_err(|e| e.to_string())?;
        describe(&mut tx, item, t)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query(
            r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position)
               VALUES ($1, $2, $3, (SELECT COALESCE(max(version) + 1, 0) FROM item_parts WHERE "itemId" = $1), 0)"#,
        )
        .bind(item)
        .bind(r.id)
        .bind(media)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        crate::lyrics::store::rebind(&mut tx, item, r.id, t.duration_ms)
            .await
            .map_err(|e| e.to_string())?;
    }
    let all: Vec<TrackTags> = todo.iter().map(|(_, t)| t.clone()).collect();
    album_facts(&mut tx, media, &all, editions)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    announce_flip(st, media, was)
        .await
        .map_err(|e| e.to_string())
}

/// What the tags give the album and its editions while no provider has spoken: the details row, the album
/// artists, the counts and the format of an edition.
async fn album_facts(
    c: &mut PgConnection,
    media: i32,
    tags: &[TrackTags],
    edition: Option<i32>,
) -> sqlx::Result<()> {
    let identified: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_external_ids WHERE "mediaId" = $1 AND kind = 'album' AND provider = 'musicbrainz')"#,
    )
    .bind(media)
    .fetch_one(&mut *c)
    .await?;
    sqlx::query(
        r#"INSERT INTO album_details ("mediaId") VALUES ($1) ON CONFLICT ("mediaId") DO NOTHING"#,
    )
    .bind(media)
    .execute(&mut *c)
    .await?;
    if !identified && !tags.is_empty() {
        let (primary, mut secondary) = tags
            .iter()
            .find_map(|t| t.release_type.as_deref().map(provider::release_types))
            .unwrap_or_default();
        let album = AlbumTags::of(tags);
        let compilation = album.compilation;
        if compilation && !secondary.contains(&"compilation") {
            secondary.push("compilation");
        }
        let first = tags
            .iter()
            .filter_map(|t| provider::partial_date(t.original_date.as_deref()?))
            .min();
        sqlx::query(
            r#"UPDATE album_details SET "primaryType" = COALESCE($2, "primaryType"), "isCompilation" = $3,
                 "secondaryTypes" = $4 WHERE "mediaId" = $1"#,
        )
        .bind(media)
        .bind(primary)
        .bind(compilation)
        .bind(&secondary)
        .execute(&mut *c)
        .await?;
        crate::metadata::music::apply::set_first_release(&mut *c, media, first).await?;
        let mut artists: Vec<Credited> = album.artists.iter().map(credited).collect();
        if compilation && artists.is_empty() {
            artists = vec![people::various_artists()];
        }
        people::replace_album_artists(c, media, &artists).await?;
    }
    if let Some(e) = edition {
        sqlx::query(
            r#"UPDATE editions e SET
                 "trackCount" = COALESCE(e."trackCount", n.tracks), "discCount" = COALESCE(e."discCount", n.discs),
                 format = COALESCE(e.format, n.format)
               FROM (SELECT count(*)::int AS tracks, GREATEST(max(td."discNumber"), 1) AS discs,
                            (SELECT CASE WHEN count(DISTINCT f.quality) = 1 THEN min(f.quality) END
                               FROM item_parts p JOIN media_files f ON f.id = p."mediaFileId"
                               JOIN items x ON x.id = p."itemId" WHERE x."editionId" = $1) AS format
                       FROM items i JOIN track_details td ON td."itemId" = i.id WHERE i."editionId" = $1) n
               WHERE e.id = $1"#,
        )
        .bind(e)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// The cover of an audio file not imported yet, `root` the library folder it sits under when known (else
/// the filesystem root): the folder's image, else the embedded picture.
pub async fn file_cover(path: &Path, root: Option<&Path>) -> Option<Vec<u8>> {
    let (p, root) = (
        path.to_path_buf(),
        root.unwrap_or(Path::new("/")).to_path_buf(),
    );
    tokio::task::spawn_blocking(move || {
        let rel = crate::ingest::fsx::rel_under(&root, &p)?;
        sidecar_cover(&root, &rel).or_else(|| embedded_picture(&p))
    })
    .await
    .ok()
    .flatten()
}

/// The first image of the folders `cover_dirs` names for the file at `rel` under `root`.
fn sidecar_cover(root: &Path, rel: &str) -> Option<Vec<u8>> {
    fliks_domain::music::path::cover_dirs(rel)
        .into_iter()
        .find_map(|(dir, bases)| dir_cover(&root.join(dir), bases))
}

/// An image named `bases` in `dir`, a file over 16 MiB skipped by its size before it is read.
fn dir_cover(dir: &Path, bases: &[&str]) -> Option<Vec<u8>> {
    let names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let f = super::record::find_image(dir, &names, bases)?;
    std::fs::metadata(&f)
        .is_ok_and(|m| m.len() <= 16 << 20)
        .then(|| std::fs::read(f).ok())?
}

fn embedded_picture(path: &Path) -> Option<Vec<u8>> {
    use lofty::file::TaggedFileExt;
    let tagged = lofty::read_from_path(path).ok()?;
    let pics = tagged.tags().iter().flat_map(|t| t.pictures());
    pics.min_by_key(|p| p.pic_type() != lofty::picture::PictureType::CoverFront)
        .map(|p| p.data().to_vec())
}

/// A cover picture beside the tracks: the album folder's `cover.*`, `folder.*`, `front.*` or `album.*`, else
/// the folder above's `cover.*` or `front.*` (never the library root).
pub async fn folder_cover(st: &AppState, media: i32) -> Option<Vec<u8>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT lf.path, f."relativePath" FROM media_files f JOIN library_folders lf ON lf.id = f."folderId"
           WHERE f."mediaId" = $1 ORDER BY f.id"#,
    )
    .bind(media)
    .fetch_all(&st.db)
    .await
    .ok()?;
    tokio::task::spawn_blocking(move || {
        rows.iter()
            .find_map(|(root, rel)| sidecar_cover(Path::new(root), &rel.replace('\\', "/")))
    })
    .await
    .ok()
    .flatten()
}

/// The folder's cover, else the embedded one (it takes no poster a file wrote), replacing a poster only a
/// provider wrote.
async fn cover(st: &AppState, media: i32) {
    if super::books::cover_open(&st.db, media, true).await
        && let Some(bytes) = folder_cover(st, media).await
    {
        super::books::store_cover_over(st, media, &bytes, true).await;
    }
    super::books::embedded_cover(st, media).await;
}

/// Settles an album once its post-import work is done: its file record merged, its identification while it
/// holds no id, then the cover (the folder's first, then the embedded one: the engine can hold that job a whole
/// playback). False when the identification met a provider outage and asked to run again.
pub async fn settled(st: &AppState, media: i32) -> bool {
    let mut complete = true;
    if let Err(e) = crate::media::service::fields::merge_unmatched(st, media).await {
        tracing::warn!("Post-import[album #{media}]: file merge failed: {e}");
    }
    match identify::identify_media(st, media).await {
        Ok(identify::Outcome::Merged(into)) => {
            cover(st, into).await;
            return true;
        }
        Ok(_) => {}
        Err(e) => {
            tracing::warn!(
                "Post-import[album #{media}]: identification failed: {}",
                e.text()
            );
            if e.is_outage() {
                st.ingest.settle.schedule(st, media).await;
                complete = false;
            }
        }
    }
    cover(st, media).await;
    crate::lyrics::providers::enqueue_missing(st, Some(media)).await;
    if tagwrite::enabled(st).await
        && let Err(e) = tagwrite::write_album_tags(st, media).await
    {
        tracing::warn!("Post-import[album #{media}]: tags not written: {e}");
    }
    complete
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_files_are_the_audio_a_library_of_albums_owns() {
        for n in ["a.flac", "A.WAV", "b.dsf", "c.m4a", "d.aif"] {
            assert!(is_music_file(n), "{n}");
        }
        for n in ["a.epub", "cover.jpg", "a.mkv", ".mp3", "a"] {
            assert!(!is_music_file(n), "{n}");
        }
        assert_eq!(format_of("x.FLAC").as_deref(), Some("flac"));
    }

    #[test]
    fn the_record_of_an_album_is_what_most_of_its_files_say() {
        let t = |album: &str, year: i32, genre: &str| TrackTags {
            album: Some(album.into()),
            year: Some(year),
            genres: vec![genre.into()],
            ..Default::default()
        };
        let r = album_record(&[
            t("Alpha", 1999, "Rock"),
            t("Alpha", 1999, "rock"),
            t("Other", 2001, "Pop"),
        ]);
        assert_eq!(r["title"], "Alpha");
        assert_eq!(r["year"], 1999);
        assert_eq!(r["genres"], json!(["Rock", "Pop"]));
        assert!(album_record(&[]).is_empty());
    }

    #[sqlx::test(migrations = false)]
    async fn a_file_without_musicbrainz_tags_keeps_the_ids_of_its_track(db: sqlx::PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let (rec, rt) = (
            "11111111-1111-4111-8111-111111111111",
            "22222222-2222-4222-8222-222222222222",
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'M', '["album"]');
               INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (1, 'A', 'album', 1, 'a');
               INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'audio');
               INSERT INTO items (id, "mediaId", "editionId", title) VALUES (1, 1, 1, 'One');
               INSERT INTO track_details ("itemId", "mediaId", position, "recordingMbid", "releaseTrackMbid", isrc)
                 VALUES (1, 1, 1, '{rec}', '{rt}', 'FRABC2400001')"#
        )))
        .execute(&db)
        .await
        .unwrap();
        let mut c = db.acquire().await.unwrap();
        write_details(&mut c, 1, &TrackTags::default(), false)
            .await
            .unwrap();
        let row: (Option<String>, Option<String>, Option<String>) = sqlx::query_as(
            r#"SELECT "recordingMbid"::text, "releaseTrackMbid"::text, isrc FROM track_details"#,
        )
        .fetch_one(&mut *c)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                Some(rec.into()),
                Some(rt.into()),
                Some("FRABC2400001".into())
            )
        );
    }
    async fn album_db(db: &sqlx::PgPool) -> AppState {
        crate::db::migrate(db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'M', '["album"]');
               INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
               INSERT INTO media (id, title, type, "libraryId", "folderName", monitored) VALUES
                 (1, 'off', 'album', 1, 'a', false), (2, 'on', 'album', 1, 'b', true);
               INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'audio'), (2, 2, 'audio')"#,
        )
        .execute(db)
        .await
        .unwrap();
        AppState::new(
            db.clone(),
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        )
    }

    async fn file(db: &sqlx::PgPool, media: i32, name: &str) -> i32 {
        sqlx::query_scalar(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "streamInfo")
               VALUES ($1, 1, $2, 1, 'flac', '{}') RETURNING id"#,
        )
        .bind(media)
        .bind(name)
        .fetch_one(db)
        .await
        .unwrap()
    }

    #[sqlx::test(migrations = false)]
    async fn a_new_track_is_monitored_as_its_album_is(db: sqlx::PgPool) {
        let st = album_db(&db).await;
        for (media, name) in [(1, "01 - One.flac"), (2, "01 - Two.flac")] {
            let id = file(&db, media, name).await;
            lay_out(&st, media, &[id], false).await.unwrap();
        }
        let got: Vec<(i32, bool)> =
            sqlx::query_as(r#"SELECT i."mediaId", i.monitored FROM items i ORDER BY i."mediaId""#)
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(got, [(1, false), (2, true)]);
        let flags: Vec<bool> = sqlx::query_scalar("SELECT monitored FROM media ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
        assert_eq!(
            flags,
            [false, true],
            "a file does not monitor an unmonitored album"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_layout_and_the_monitoring_route_do_not_deadlock(db: sqlx::PgPool) {
        let st = album_db(&db).await;
        for n in 1..=12 {
            sqlx::query(
                r#"WITH i AS (INSERT INTO items ("mediaId", "editionId", title, monitored)
                                VALUES (2, 2, $1, true) RETURNING id)
                   INSERT INTO track_details ("itemId", "mediaId", position, "trackNumber", "discNumber")
                   SELECT id, 2, $2, $2, 1 FROM i"#,
            )
            .bind(format!("Song{n}"))
            .bind(n)
            .execute(&db)
            .await
            .unwrap();
            let id = file(&db, 2, &format!("{n:02} - Song{n}.flac")).await;
            let toggle = async {
                let mut tx = db.begin().await.unwrap();
                crate::media::service::apply_items_monitored(&mut tx, 2, None, n % 2 == 0)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            };
            let fresh = [id];
            let (laid, ()) = tokio::join!(lay_out(&st, 2, &fresh, true), toggle);
            laid.unwrap();
        }
        let paired: i64 = sqlx::query_scalar("SELECT count(*) FROM item_parts")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(paired, 12, "each file took the track made for it");
    }

    #[test]
    fn tags_make_an_album_curated_only_for_the_release_applied() {
        let tag = |r: &str| TrackTags {
            release: Some(r.into()),
            ..TrackTags::default()
        };
        let (a, b) = (tag("r1"), tag("r1"));
        let c = TrackTags::default();
        assert!(names(&[&a, &b, &c], ("r1", "g")));
        assert!(!names(&[&a, &b, &c], ("r2", "g")));
        assert!(!names(&[&a, &c, &c], ("r1", "g")));
    }
}
