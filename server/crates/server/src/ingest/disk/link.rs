//! Linking disk files to media: the orphan relink, the import confirm and the unmatched-media find or create.
use super::*;
use crate::{
    ingest::books,
    media::service::{
        album_import::{Created, Wanted, album_titled, create_album_or_held},
        book_import::book_or_held,
    },
    metadata::{books::held, music::people::Credited},
};
use fliks_domain::{
    external_id::Namespace,
    media::{family::Family, wants::WantSpec},
    music::matcher::normalize,
};

/// Rules 82-87 under the media's lock.
#[allow(clippy::too_many_arguments)]
pub(super) async fn link_files(
    st: &AppState,
    d: &RelinkDto,
    lib: &Lib,
    media: &MediaRow,
    folder: &str,
    created: bool,
    unmatched_key: Option<&str>,
    ids: &mut Vec<i32>,
) -> Result<(i64, i64, Vec<String>), AppError> {
    if let Some(l) = media.library_id
        && l != d.library_id
    {
        return Err(AppError::bad_request(mw::ANOTHER_LIBRARY));
    }
    let guard = st.ingest.media.lock(media.id).await;
    let (mut errors, mut slot) = (vec![], false);
    let moved = if d.reorganize || d.transfer.is_some() {
        relink_moved(st, &guard, d, lib, media, &mut errors, &mut slot, ids).await
    } else {
        relink_in_place(st, &guard, d, lib, media, folder, &mut errors, &mut slot)
            .await
            .map(|linked| (linked, 0))
    };
    let (linked, present) = match moved {
        Ok(n) => n,
        Err(e) => {
            drop(guard);
            if let Some(key) = unmatched_key.filter(|_| created) {
                drop_unmatched_if_empty(st, media.id, key).await?;
            }
            return Err(e);
        }
    };
    let identified = media.tmdb_id.is_some()
        || media.tvdb_id.is_some()
        || media.imdb_id.is_some()
        || crate::media::external_ids::has_plugin_id(&st.db, media.id).await?;
    if media.has_seasons()
        && slot
        && identified
        && let Err(e) = mw::refresh_series_episodes(st, media, d.priority).await
    {
        tracing::warn!("Orphan relink: refreshSeriesEpisodes failed — {}", e.text());
    }
    drop(guard);
    if let Some(key) = unmatched_key.filter(|_| created && linked == 0 && present == 0) {
        drop_unmatched_if_empty(st, media.id, key).await?;
    }
    Ok((linked, present, errors))
}

#[allow(clippy::too_many_arguments)]
async fn relink_moved(
    st: &AppState,
    guard: &tokio::sync::OwnedMutexGuard<()>,
    d: &RelinkDto,
    lib: &Lib,
    media: &MediaRow,
    errors: &mut Vec<String>,
    slot: &mut bool,
    ids: &mut Vec<i32>,
) -> Result<(i64, i64), AppError> {
    let (mut linked, mut present) = (0i64, 0i64);
    let mut kept = vec![];
    for f in &d.files {
        // An in-place reorganize moves files that are already in this library, nothing else.
        if d.transfer.is_none()
            && !fsx::Root::open(lib.root_of(d.folder_id))
                .is_ok_and(|r| dunce::canonicalize(&f.path).is_ok_and(|p| r.contains(&p, false)))
        {
            errors.push(format!(
                "{}: file outside the library root",
                file_name(Path::new(&f.path))
            ));
            continue;
        }
        kept.push(f);
    }
    let eps = if media.has_seasons() {
        let mut slots = Slots::load(st, media.id).await?;
        let paths: Vec<_> = kept
            .iter()
            .map(|f| (Path::new(&f.path), caller_nums(f.season, f.episode, f.end)))
            .collect();
        let (eps, created) = resolve_episodes(st, &mut slots, media.id, &paths).await?;
        *slot |= created;
        // Before the files are named after their episode.
        if let Some((title, aired)) = &d.new_title {
            let ids: Vec<i32> = eps.iter().flatten().filter_map(|e| e.0).collect();
            super::recorded::name_new(&st.db, &ids, title, *aired).await?;
        }
        eps
    } else {
        vec![Some((None, None)); kept.len()]
    };
    let mut entries = vec![];
    for (f, ep) in kept.into_iter().zip(eps) {
        let name = file_name(Path::new(&f.path));
        let Some((episode_id, _)) = ep else {
            errors.push(format!("{name}: no SxxEyy pattern found"));
            continue;
        };
        entries.push((
            f.path.clone(),
            episode_id,
            parse_release_quality(&name).quality.name,
        ));
    }
    if !entries.is_empty() {
        let r = confirm_import(
            st,
            guard,
            media.id,
            lib,
            entries,
            d.transfer.unwrap_or(Method::Move),
            d.transfer.is_none() || d.uniquify,
            // A rename in place never moves a file to another folder of the library.
            d.transfer
                .is_none()
                .then(|| lib.folder_of(d.folder_id).map(|f| f.id))
                .flatten(),
            d.release_name.as_deref(),
            d.captured,
        )
        .await?;
        linked = r.0.len() as i64;
        present = r.1;
        errors.extend(r.2);
        ids.extend(r.0);
    }
    Ok((linked, present))
}

#[allow(clippy::too_many_arguments)]
async fn relink_in_place(
    st: &AppState,
    guard: &tokio::sync::OwnedMutexGuard<()>,
    d: &RelinkDto,
    lib: &Lib,
    media: &MediaRow,
    folder: &str,
    errors: &mut Vec<String>,
    slot: &mut bool,
) -> Result<i64, AppError> {
    let mut linked = 0i64;
    let _moves = st.folder_moves.read().await;
    let mut current = load_media(&st.db, media.id)
        .await?
        .unwrap_or_else(|| media.clone());
    let has_files = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM media_files WHERE "mediaId" = $1"#,
        media.id
    )
    .fetch_one(&st.db)
    .await?
        > 0;
    if !has_files && current.folder_name.as_deref().unwrap_or("") != d.folder_name {
        sqlx::query!(
            r#"UPDATE media SET "libraryId" = $2, "folderName" = $3 WHERE id = $1"#,
            media.id,
            lib.id,
            folder
        )
        .execute(&st.db)
        .await?;
        if current.library_id.is_none() {
            crate::media::items::point_wants_at_default_folder(&st.db, media.id).await?;
        }
        current = load_media(&st.db, media.id).await?.unwrap_or(current);
    }
    if current.library_id.is_none() {
        sqlx::query!(
            r#"UPDATE media SET "libraryId" = $2 WHERE id = $1 AND "libraryId" IS NULL"#,
            media.id,
            lib.id
        )
        .execute(&st.db)
        .await?;
        crate::media::items::point_wants_at_default_folder(&st.db, media.id).await?;
        current = load_media(&st.db, media.id).await?.unwrap_or(current);
    }
    if crate::ingest::registers(current.media_type) {
        let mut placed = vec![];
        for f in &d.files {
            let abs = PathBuf::from(resolve(&f.path, "/"));
            match crate::ingest::rescan::locate_in_place(st, &current, &abs).await? {
                Err(e) => errors.push(format!("{}: {e}", file_name(&abs))),
                Ok(l) => placed.push(books::Placed {
                    folder_id: l.folder.id,
                    rel: l.rel,
                    abs: l.real,
                }),
            }
        }
        if !placed.is_empty() {
            match crate::ingest::register_files(
                st,
                current.media_type,
                media.id,
                &placed,
                None,
                None,
            )
            .await
            {
                Ok(done) => {
                    linked += done.files.len() as i64;
                    errors.extend(done.conflicts.iter().map(ToString::to_string));
                    if let Some(first) = done.files.first() {
                        st.hub.emit_domain(DomainEvent::MediaFilesImported {
                            media_id: i64::from(media.id),
                            family: first.family,
                            season_number: None,
                            episode_number: None,
                            episodes: vec![],
                            source: ImportSource::Disk,
                        });
                    }
                }
                Err(e) => errors.push(e),
            }
        }
        return Ok(linked);
    }
    let files: Vec<_> = d
        .files
        .iter()
        .map(|f| {
            (
                PathBuf::from(resolve(&f.path, "/")),
                caller_nums(f.season, f.episode, f.end),
            )
        })
        .collect();
    let l = link_in_place(st, guard, &current, &files).await?;
    errors.extend(l.errors);
    *slot |= l.created;
    if !l.file_ids.is_empty() {
        st.hub.emit_domain(DomainEvent::MediaFilesImported {
            media_id: i64::from(media.id),
            family: Family::Video,
            season_number: None,
            episode_number: None,
            episodes: episodes_of_files(st, media.id, &l.file_ids).await,
            source: ImportSource::Disk,
        });
    }
    if !l.file_ids.is_empty() {
        st.ingest.settle.schedule(st, media.id).await;
    }
    if !l.added.is_empty() {
        crate::media_servers::dispatch_detached(st, "library.rescan");
    }
    Ok(linked + l.file_ids.len() as i64)
}

/// The episodes the given files hold that no other file of the media holds; a lookup failure is logged and yields none.
async fn episodes_of_files(st: &AppState, media: i32, files: &[i32]) -> Vec<EpisodeRef> {
    let held = crate::ingest::library::held_by_other_files(st, media, files).await;
    let rows: sqlx::Result<Vec<(i32, i32)>> = sqlx::query_as(
        r#"SELECT DISTINCT g."number", e."number" FROM media_file_items fi
           JOIN items e ON e.id = fi."episodeId" JOIN item_groups g ON g.id = e."groupId"
           WHERE fi."mediaFileId" = ANY($1)"#,
    )
    .bind(files)
    .fetch_all(&st.db)
    .await;
    match rows {
        Ok(rows) => rows
            .into_iter()
            .filter(|k| !held.contains(k))
            .map(|(s, e)| EpisodeRef {
                season_number: i64::from(s),
                episode_number: i64::from(e),
            })
            .collect(),
        Err(e) => {
            tracing::warn!("linked episodes lookup failed: {e}");
            vec![]
        }
    }
}

/// An unmatched media nobody else holds and without a file is dropped again.
async fn drop_unmatched_if_empty(st: &AppState, media_id: i32, key: &str) -> Result<(), AppError> {
    let _k = st.ingest.unmatched.lock(key.to_owned()).await;
    let holders = st
        .ingest
        .unmatched_holders
        .lock_clean()
        .get(&media_id)
        .copied();
    let files = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM media_files WHERE "mediaId" = $1"#,
        media_id
    )
    .fetch_one(&st.db)
    .await?;
    if holders == Some(1) && files == 0 {
        sqlx::query!("DELETE FROM media WHERE id = $1", media_id)
            .execute(&st.db)
            .await?;
    }

    Ok(())
}

/// `confirmImport` (rule 92); the caller holds the media's lock.
#[allow(clippy::too_many_arguments)]
pub(super) async fn confirm_import(
    st: &AppState,
    guard: &tokio::sync::OwnedMutexGuard<()>,
    media_id: i32,
    lib: &Lib,
    entries: Vec<(String, Option<i32>, &'static str)>,
    method: Method,
    uniquify: bool,
    folder_id: Option<i32>,
    release_name: Option<&str>,
    captured: bool,
) -> Result<(Vec<i32>, i64, Vec<String>), AppError> {
    let (mut imported, mut present, mut errors) = (vec![], 0i64, vec![]);
    let formats = naming_formats(&st.db).await?;
    let mut book_files: Vec<library::File> = vec![];
    for (path, episode_id, quality) in entries {
        let name = file_name(Path::new(&path));
        let Some(media) = load_media(&st.db, media_id).await? else {
            errors.push(format!("Media #{media_id} not found"));
            continue;
        };
        match fs::metadata(&path) {
            Err(_) => {
                errors.push(format!("{name}: source file not found"));
                continue;
            }
            Ok(m) if !m.is_file() || !crate::ingest::owns(media.media_type, &name) => {
                errors.push(format!(
                    "{name}: {}",
                    crate::ingest::not_owned_message(media.media_type)
                ));
                continue;
            }
            Ok(_) => {}
        }
        if !lib.types.contains(&media.media_type) {
            errors.push(format!(
                "{name}: library \"{}\" does not accept {}",
                lib.name, media.media_type
            ));
            continue;
        }
        match media.library_id {
            Some(l) if l != lib.id => {
                errors.push(format!("{name}: media already belongs to another library"));
                continue;
            }
            Some(_) => {}
            None => {
                let folder = pin_folder(&st.db, &formats, &media).await?;
                if folder_error(media.media_type, &folder) {
                    errors.push(format!("{name}: invalid folder name \"{folder}\""));
                    continue;
                }
                sqlx::query!(
                    r#"UPDATE media SET "libraryId" = $2, "folderName" = $3 WHERE id = $1"#,
                    media.id,
                    lib.id,
                    folder
                )
                .execute(&st.db)
                .await?;
                crate::media::items::point_wants_at_default_folder(&st.db, media.id).await?;
            }
        }
        let file = library::File {
            path: PathBuf::from(&path),
            episode_id,
        };
        // A book's files are ingested together: the parts of one audiobook are one version.
        if crate::ingest::registers(media.media_type) {
            book_files.push(file);
            continue;
        }
        let r = ingest_files(
            st,
            guard,
            media_id,
            vec![file],
            method,
            quality,
            uniquify,
            folder_id,
            release_name,
            captured,
        )
        .await;
        tally(st, &name, r, &mut imported, &mut present, &mut errors);
    }
    if !book_files.is_empty() {
        let r = ingest_files(
            st, guard, media_id, book_files, method, "", uniquify, folder_id, None, false,
        )
        .await;
        tally(st, "files", r, &mut imported, &mut present, &mut errors);
    }
    Ok((imported, present, errors))
}

#[allow(clippy::too_many_arguments)]
async fn ingest_files(
    st: &AppState,
    guard: &tokio::sync::OwnedMutexGuard<()>,
    media_id: i32,
    files: Vec<library::File>,
    method: Method,
    quality: &str,
    uniquify: bool,
    folder_id: Option<i32>,
    release_name: Option<&str>,
    captured: bool,
) -> Result<library::Outcome, String> {
    library::ingest(
        st,
        guard,
        library::Request {
            captured,
            media_id,
            files,
            transfer: method,
            fallback_quality: Some(quality.to_owned()),
            release_name: release_name.map(str::to_owned),
            force: false,
            uniquify_on_collision: uniquify,
            folder_id,
            replace_existing: false,
            language: None,
        },
    )
    .await
}

fn tally(
    st: &AppState,
    name: &str,
    r: Result<library::Outcome, String>,
    imported: &mut Vec<i32>,
    present: &mut i64,
    errors: &mut Vec<String>,
) {
    match r {
        Ok(o) => {
            imported.extend(o.imported.iter().map(|i| i.file_id));
            *present += o.already_present.len() as i64;
            errors.extend(
                [&o.errors, &o.refused, &o.retry]
                    .into_iter()
                    .flatten()
                    .map(ToString::to_string),
            );
            if !o.imported.is_empty() {
                crate::media_servers::dispatch_detached(st, "library.rescan");
            }
        }
        Err(e) => errors.push(format!("{name}: {e}")),
    }
}

/// The stored naming format of `kind`'s folder, else the naming default.
fn naming_folder_format(f: &naming::NamingFormats, kind: MediaKind) -> &str {
    match kind {
        MediaKind::Movie => &f.movie_folder,
        MediaKind::Series => &f.series_folder,
        MediaKind::Book | MediaKind::Comic | MediaKind::Podcast => &f.book_folder,
        MediaKind::Album => &f.album_folder,
    }
}

pub(super) async fn pin_folder(
    db: &sqlx::PgPool,
    f: &naming::NamingFormats,
    m: &MediaRow,
) -> sqlx::Result<String> {
    if m.media_type == MediaKind::Album {
        let artist: Option<String> = sqlx::query_scalar(
            r#"SELECT p.name FROM media_credits c JOIN persons p ON p.id = c."personId"
               WHERE c."mediaId" = $1 AND c.role = 'artist' ORDER BY c.position LIMIT 1"#,
        )
        .bind(m.id)
        .fetch_optional(db)
        .await?;
        return Ok(mw::album_folder(
            f,
            artist.as_deref(),
            &m.title,
            m.year.map(i64::from),
        ));
    }
    Ok(mw::folder_name(
        naming_folder_format(f, m.media_type),
        m.media_type,
        &mw::FolderOf {
            title: &m.title,
            original_title: m.original_title.as_deref(),
            year: m.year.map(i64::from),
            tmdb_id: m.tmdb_id.map(i64::from),
        },
    ))
}

/// Whether `name` is no valid `folderName` for a media of `kind` (a book's may hold several components).
fn folder_error(kind: MediaKind, name: &str) -> bool {
    match kind {
        MediaKind::Book | MediaKind::Comic | MediaKind::Album | MediaKind::Podcast => {
            naming::validate_folder_path(name).is_err()
        }
        _ => validate_folder_name(name).is_err(),
    }
}

/// A book found on disk is wished in the families of its files only (`books.md` rule 3).
fn disk_wants(d: &RelinkDto) -> Option<Vec<WantSpec>> {
    if d.media_type != MediaKind::Book {
        return None;
    }
    let found: Vec<Family> = d
        .files
        .iter()
        .filter_map(|f| books::classify(&file_name(Path::new(&f.path))).map(|(family, _)| family))
        .collect();
    let wants: Vec<WantSpec> = [Family::Text, Family::Audio]
        .into_iter()
        .filter(|f| found.contains(f))
        .map(|family| WantSpec {
            family,
            language: None,
            quality_profile_id: None,
        })
        .collect();
    (!wants.is_empty()).then_some(wants)
}

/// The id the first available of TMDB, then TVDB, finds for an IMDb id: IMDb has no records of
/// its own. `None` when neither serves the kind.
async fn via_imdb(
    st: &AppState,
    d: &RelinkDto,
    imdb: &str,
) -> Result<Option<(Namespace, String)>, AppError> {
    let serving: Vec<_> = [Namespace::TMDB, Namespace::TVDB]
        .into_iter()
        .filter(|p| st.metadata.serves(*p, d.media_type))
        .collect();
    let Some(first) = serving.first() else {
        return Ok(None);
    };
    let Some(p) = serving.iter().copied().find(|p| st.metadata.answers(*p)) else {
        return Err(AppError::with_message(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            format!("The {} provider is not available", first.as_str()),
        ));
    };
    let lang = crate::metadata::library_language(st, d.library_id).await?;
    let found = st
        .metadata
        .of(p)
        .find_by_kind(Namespace::IMDB, imdb, d.media_type, &lang, d.priority)
        .await
        .map_err(|e| crate::metadata::fail(p, &e, true))?;
    match found {
        Some(id) => Ok(Some((p, id))),
        None => Err(AppError::not_found(format!(
            "No {} has the IMDb id {imdb}",
            d.media_type.as_str()
        ))),
    }
}

/// `findOrImportIdentified` (rule 78): the media of the pick, created when the library has none.
pub(super) async fn find_or_import(
    st: &AppState,
    a: Option<&Authed>,
    user: i32,
    d: &RelinkDto,
) -> Result<(MediaRow, bool), AppError> {
    let raw = d.external_id.clone().unwrap_or_default();
    let name = d.provider.as_deref().unwrap_or(Namespace::TMDB.as_str());
    let unknown = || AppError::bad_request(format!("Unknown provider: {name}"));
    let not_an_id =
        || AppError::bad_request(vec!["externalId is not an id of the provider".to_owned()]);
    let known = st.namespaces();
    // An edition provider's id sits on an edition, not on the media.
    let on_edition = |ns: Namespace| {
        d.media_type == MediaKind::Book && matches!(ns, Namespace::Core(_)) && !ns.is_unique()
    };
    let vis = match a {
        Some(a) => crate::libraries::visibility(&st.db, a).await?,
        None => crate::libraries::Visibility::in_libs(
            crate::libraries::library_ids_of(&st.db, user, true).await?,
        ),
    };
    let lookup = async |ns: Namespace, ext: &str| -> Result<Option<MediaRow>, AppError> {
        let id = if on_edition(ns) {
            match held(&st.db, ns, ext, &[], None).await? {
                Some(h) => h.readable_in(&st.db, &vis).await?.map(|h| h.media),
                None => None,
            }
        } else if ns.is_unique() {
            crate::media::external_ids::find(&st.db, d.media_type, ns, ext).await?
        } else {
            crate::media::external_ids::find_in_library(&st.db, d.media_type, ns, ext, d.library_id)
                .await?
        };
        let Some(m) = (match id {
            Some(id) => load_media(&st.db, id).await?,
            None => None,
        }) else {
            return Ok(None);
        };
        let age: Option<i16> = sqlx::query_scalar(r#"SELECT "ageRating" FROM media WHERE id = $1"#)
            .bind(m.id)
            .fetch_one(&st.db)
            .await?;
        Ok(vis
            .allows(m.library_id, m.media_type.as_str(), age)
            .then_some(m))
    };
    let (ns, ext) = match known.parse(name) {
        Some(Namespace::IMDB) if d.media_type.is_video() => {
            let imdb = known
                .normalize(Namespace::IMDB, raw.trim())
                .ok_or_else(not_an_id)?;
            if let Some(m) = lookup(Namespace::IMDB, &imdb).await? {
                return Ok((m, false));
            }
            via_imdb(st, d, &imdb).await?.ok_or_else(unknown)?
        }
        parsed => {
            let ns = parsed
                .filter(|ns| st.metadata.serves(*ns, d.media_type))
                .ok_or_else(unknown)?;
            (ns, known.normalize(ns, raw.trim()).ok_or_else(not_an_id)?)
        }
    };
    if let Some(m) = lookup(ns, &ext).await? {
        return Ok((m, false));
    }
    let wants = disk_wants(d);
    let imported = async {
        let target =
            mw::resolve_target_in(st, &vis.libs, d.media_type, Some(d.library_id), d.folder_id)
                .await?;
        let creation = mw::Creation {
            monitored: d.monitored,
            kind: d.media_type,
            id: (ns, &ext),
            target: &target,
            profiles: (d.quality_profile_id, d.language_profile_id),
            user: Some(user),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: wants.as_deref(),
            prio: d.priority,
        };
        match d.media_type {
            _ if on_edition(ns) => book_or_held(st, &creation, &vis).await,
            // A group or merged id names the release the library's album may already hold.
            MediaKind::Album => create_album_or_held(st, &creation, true)
                .await
                .map(|c| match c {
                    Created::New(id) => (id, true),
                    Created::Held(id) => (id, false),
                }),
            _ => mw::create_identified(st, &creation)
                .await
                .map(|id| (id, true)),
        }
    }
    .await;
    match imported {
        Ok((id, created)) => Ok((
            load_media(&st.db, id)
                .await?
                .ok_or_else(|| AppError::bad_request("Media not found after import"))?,
            created,
        )),
        Err(e) => match lookup(ns, &ext).await? {
            Some(m) => Ok((m, false)),
            None => Err(e),
        },
    }
}

/// `seriesFolderOf` (rule 69): the outermost ancestor named `folder`, capped at `scan_root`.
pub(super) fn series_folder_of(file: &Path, folder: &str, scan_root: Option<&str>) -> PathBuf {
    let start = file.parent().unwrap_or(file).to_path_buf();
    let cap = scan_root.map(|r| PathBuf::from(resolve(&crate::libraries::sanitize_path(r), "/")));
    let mut best = None;
    let mut cur = Some(start.as_path());
    while let Some(c) = cur {
        if c.file_name().is_some_and(|n| n == folder) {
            best = Some(c.to_path_buf());
        }
        if cap.as_deref() == Some(c) {
            break;
        }
        cur = c.parent();
    }
    best.unwrap_or(start)
}

/// The folder the media lives in: named from the formats on a transfer, else the one the caller gave.
async fn target_folder(
    st: &AppState,
    d: &RelinkDto,
    title: &str,
    year: Option<i32>,
    artist: Option<&str>,
) -> Result<String, AppError> {
    Ok(if d.transfer.is_some() {
        let f = naming_formats(&st.db).await?;
        let named = match d.media_type {
            MediaKind::Album => mw::album_folder(&f, artist, title, year.map(i64::from)),
            _ => mw::folder_name(
                naming_folder_format(&f, d.media_type),
                d.media_type,
                &mw::FolderOf {
                    title,
                    original_title: None,
                    year: year.map(i64::from),
                    tmdb_id: None,
                },
            ),
        };
        if folder_error(d.media_type, &named) {
            return Err(AppError::bad_request(format!(
                "Invalid folder name for \"{title}\""
            )));
        }
        named
    } else {
        d.folder_name.clone()
    })
}

/// The one media of `kind` in the library that holds `folder` as its folder name, with its title; a
/// folder several media hold identifies none of them.
pub(crate) async fn media_in_folder(
    db: &sqlx::PgPool,
    library: i32,
    kind: MediaKind,
    folder: &str,
) -> Result<Option<(i32, String)>, sqlx::Error> {
    if folder.is_empty() {
        return Ok(None);
    }
    let rows = sqlx::query!(
        r#"SELECT id, title FROM media WHERE "libraryId" = $1 AND type = $2 AND "folderName" = $3 ORDER BY id LIMIT 2"#,
        library,
        kind.as_str(),
        folder
    )
    .fetch_all(db)
    .await?;
    Ok(match rows.as_slice() {
        [r] => Some((r.id, r.title.clone())),
        _ => None,
    })
}

/// The media of `kind` that already holds the files of the work `wanted` belongs to, read under the lock of
/// the import: a sibling linked since the scan found no owner is joined, never duplicated. A book is the
/// work of the edition plan; an album the one of the same title in the same directory.
async fn sibling(
    st: &AppState,
    library: i32,
    kind: MediaKind,
    folders: &[i32],
    wanted: &[String],
    title: Option<&str>,
) -> Result<Option<i32>, sqlx::Error> {
    let like = |dir: &str| format!("{}/%", crate::db::like_escape(dir));
    let patterns: Vec<String> = wanted
        .iter()
        .filter_map(|r| r.rsplit_once('/').map(|d| like(d.0)))
        .collect();
    if patterns.is_empty() {
        return Ok(None);
    }
    let rows = sqlx::query!(
        r#"SELECT f."relativePath" AS rel, m.id AS media, m.title,
                  COALESCE(m."folderName", '') AS "folder!"
           FROM media_files f JOIN media m ON m.id = f."mediaId"
           WHERE m."libraryId" = $1 AND m.type = $4 AND f."folderId" = ANY($2)
             AND f."relativePath" LIKE ANY($3)"#,
        library,
        folders,
        &patterns,
        kind.as_str()
    )
    .fetch_all(&st.db)
    .await?;
    if kind == MediaKind::Album {
        let want = fliks_domain::music::matcher::normalize(title.unwrap_or_default());
        let dirs: HashSet<&str> = wanted
            .iter()
            .filter_map(|w| w.rsplit_once('/').map(|d| d.0))
            .collect();
        return Ok(rows
            .iter()
            .filter(|r| {
                !want.is_empty()
                    && fliks_domain::music::matcher::normalize(&r.title) == want
                    && r.rel
                        .rsplit_once('/')
                        .is_some_and(|(d, _)| dirs.contains(d.replace('\\', "/").as_str()))
            })
            .map(|r| r.media)
            .next());
    }
    let owners: HashMap<String, books::plan::Owner> = rows
        .iter()
        .map(|r| {
            (
                r.rel.replace('\\', "/"),
                books::plan::Owner {
                    media: r.media,
                    folder: r.folder.clone(),
                },
            )
        })
        .collect();
    let mut rels: Vec<String> = owners.keys().cloned().collect();
    rels.extend(wanted.iter().map(|w| w.replace('\\', "/")));
    rels.sort();
    rels.dedup();
    Ok(books::plan::plan(&rels, |r| owners.get(r).cloned())
        .into_iter()
        .find(|w| w.files.iter().any(|f| wanted.contains(f)))
        .and_then(|w| w.media))
}

async fn existing_unmatched(
    st: &AppState,
    d: &RelinkDto,
    lib: &Lib,
    folder: &str,
) -> Result<Option<i32>, AppError> {
    // A media is found first by the paths its files hold under the library folder.
    let roots: Vec<&crate::libraries::Folder> = lib
        .folders
        .iter()
        .filter(|f| d.folder_id.is_none_or(|id| id == f.id))
        .collect();
    let wanted: Vec<String> = d
        .files
        .iter()
        .flat_map(|f| {
            let abs = PathBuf::from(resolve(&f.path, "/"));
            roots
                .iter()
                .filter_map(move |r| fsx::rel_under(Path::new(&resolve(&r.path, "/")), &abs))
        })
        .collect();
    let folders: Vec<i32> = roots.iter().map(|f| f.id).collect();
    let held = sqlx::query_scalar!(
        r#"SELECT m.id FROM media m WHERE m."libraryId" = $1 AND m.type = $2 AND m."folderName" = $5
           AND EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id
                       AND f."folderId" = ANY($4) AND f."relativePath" = ANY($3))
           ORDER BY m.id LIMIT 1"#,
        lib.id,
        d.media_type.as_str(),
        &wanted,
        &folders,
        folder
    )
    .fetch_optional(&st.db)
    .await?;
    if held.is_some() {
        return Ok(held);
    }
    // An in-place folder holds several movies; a transfer names its own folder after one.
    let by_folder = d.media_type != MediaKind::Movie || d.transfer.is_some();
    Ok(if !folder.is_empty() && by_folder {
        media_in_folder(&st.db, lib.id, d.media_type, folder)
            .await?
            .map(|(id, _)| id)
    } else if folder.is_empty() && matches!(d.media_type, MediaKind::Book | MediaKind::Album) {
        sibling(
            st,
            lib.id,
            d.media_type,
            &folders,
            &wanted,
            d.title.as_deref(),
        )
        .await?
    } else {
        None
    })
}

/// `findOrCreateUnmatched` (rules 79-81) under the `(library, type, folder)` lock.
pub(super) async fn find_or_create_unmatched(
    st: &AppState,
    d: &RelinkDto,
    lib: &Lib,
    user: i32,
) -> Result<(MediaRow, bool, String), AppError> {
    let sample = PathBuf::from(resolve(&d.files[0].path, "/"));
    let art_dir = match d.media_type {
        MediaKind::Movie | MediaKind::Book | MediaKind::Comic | MediaKind::Album => {
            sample.parent().unwrap_or(&sample).to_path_buf()
        }
        MediaKind::Series if d.transfer.is_some() => {
            series_folder_of(&sample, &d.folder_name, d.scan_root.as_deref())
        }
        MediaKind::Series | MediaKind::Podcast => {
            PathBuf::from(lib.root_of(d.folder_id)).join(&d.folder_name)
        }
    };
    let root_movie = d.folder_name.is_empty();
    let root = d.scan_root.as_deref().map_or_else(
        || PathBuf::from(lib.root_of(d.folder_id)),
        |r| PathBuf::from(resolve(&crate::libraries::sanitize_path(r), "/")),
    );
    let tagged = match d.media_type {
        MediaKind::Album => Some(
            crate::ingest::music::sample(
                st,
                &sample,
                fsx::rel_under(&root, &sample).as_deref(),
                (!d.folder_name.is_empty(), None),
            )
            .await,
        ),
        _ => None,
    };
    let group = record::Group {
        kind: d.media_type,
        root: &root,
        dir: &art_dir,
        sample: &sample,
        at_root: root_movie,
    };
    let record = match &tagged {
        Some(s) => Some(s.record.clone()),
        None => record::of_group(&group).await,
    };
    let (guessed_title, guessed_year) = record::title_year(record.as_ref());
    let typed = d
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty() && Some(*t) != guessed_title.as_deref())
        .map(str::to_owned);
    let title = typed
        .clone()
        .or(guessed_title)
        .unwrap_or_else(|| d.folder_name.clone());
    let year = d.year.or(guessed_year.and_then(|y| i32::try_from(y).ok()));
    let artist = tagged
        .as_ref()
        .map(|s| s.artist.as_str())
        .filter(|a| !a.is_empty());
    let folder = target_folder(st, d, &title, year, artist).await?;
    let transfer_of_album = d.transfer.is_some() && d.media_type == MediaKind::Album;
    let credits: Vec<Credited> = match &tagged {
        Some(s) if !s.credits.is_empty() => s
            .credits
            .iter()
            .map(crate::ingest::music::credited)
            .collect(),
        _ => artist
            .map(|a| {
                vec![Credited {
                    name: a.to_owned(),
                    ..Credited::default()
                }]
            })
            .unwrap_or_default(),
    };
    let key = match credits.first().filter(|_| transfer_of_album) {
        Some(a) => {
            let artist: String = sqlx::query_scalar("SELECT name_key($1)")
                .bind(&a.name)
                .fetch_one(&st.db)
                .await?;
            format!("{}:album:{artist}:{}", lib.id, normalize(&title))
        }
        None => format!("{}:{}:{folder}", lib.id, d.media_type),
    };
    let _lock = st.ingest.unmatched.lock(key.clone()).await;
    let mut existing = existing_unmatched(st, d, lib, &folder).await?;
    // The release the tags name, held by an album as its id or as the alias of a merged one.
    if existing.is_none()
        && let Some(release) = tagged.as_ref().and_then(|s| s.release.as_deref())
        && let Some(held) = crate::metadata::music::aliases::album_of(&st.db, release).await?
    {
        let same =
            sqlx::query_scalar::<_, bool>(r#"SELECT "libraryId" = $2 FROM media WHERE id = $1"#)
                .bind(held)
                .bind(lib.id)
                .fetch_optional(&st.db)
                .await?
                .unwrap_or(false);
        existing = same.then_some(held);
    }
    if existing.is_none()
        && let Some(s) = tagged.as_ref().filter(|_| transfer_of_album)
        && let Some(first) = credits.first()
    {
        let wanted = Wanted {
            artist: &first.name,
            title: &title,
            year,
            release: s.release.as_deref(),
            group: s.release_group.as_deref(),
            primary: s.primary,
            compilation: s.compilation,
            tracks: vec![normalize(&s.track)],
            adopt: false,
        };
        existing = album_titled(&st.db, lib.id, &wanted).await?;
    }
    let (id, created) = match existing {
        Some(id) => (id, false),
        None => {
            if d.transfer.is_none() {
                let outside = || AppError::bad_request("File outside the library root");
                let root = fsx::Root::open(lib.root_of(d.folder_id)).map_err(|_| outside())?;
                let real = dunce::canonicalize(&sample).map_err(|_| outside())?;
                if !root.contains(&real, false) || !root.contains(&art_dir, true) {
                    return Err(outside());
                }
            }
            // An album's cover is read once its files are settled: the folder's first, then the embedded one.
            let artwork = match d.media_type {
                MediaKind::Album => mw::Artwork::default(),
                _ => group.artwork().await,
            };
            let id = mw::create_unmatched(
                st,
                mw::Unmatched {
                    title,
                    year,
                    media_type: d.media_type,
                    library_id: d.library_id,
                    folder_id: d.folder_id,
                    folder_name: folder,
                    quality_profile_id: d.quality_profile_id,
                    language_profile_id: d.language_profile_id,
                    library_default_quality: lib.dq,
                    library_default_language: lib.dl,
                    record,
                    lock_title: typed.is_some(),
                    lock_year: d.year.is_some_and(|y| Some(i64::from(y)) != guessed_year),
                    wants: disk_wants(d),
                    artwork,
                    artists: credits,
                },
                user,
            )
            .await?;
            (id, true)
        }
    };
    let media = load_media(&st.db, id)
        .await?
        .ok_or_else(|| AppError::bad_request("Media not found after import"))?;
    *st.ingest
        .unmatched_holders
        .lock_clean()
        .entry(id)
        .or_default() += 1;
    Ok((media, created, key))
}
