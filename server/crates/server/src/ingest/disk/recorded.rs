//! A recording linked into its library (`livetv-recordings.md`, rule D15).
use super::*;
use chrono::NaiveDate;
use fliks_domain::livetv::recording::{Known, episode_number};

pub struct Episode {
    pub season: Option<i32>,
    pub number: Option<i32>,
    pub subtitle: Option<String>,
    pub aired: NaiveDate,
}

pub struct Import<'a> {
    pub path: &'a str,
    pub library_id: i32,
    /// The title an earlier file of this recording joined.
    pub media_id: Option<i32>,
    pub media_type: MediaKind,
    pub title: &'a str,
    pub year: Option<i32>,
    /// The first requester: who the title is added by.
    pub user: i32,
    pub scan_root: &'a str,
    /// Restricted: never another library's title.
    pub restricted: bool,
    /// The libraries any requester reads.
    pub visible: &'a [i32],
    pub episode: Option<Episode>,
    /// The task's last attempt: a title that cannot be identified goes in unmatched.
    pub last: bool,
}

fn dto(i: &Import<'_>) -> RelinkDto {
    RelinkDto {
        library_id: i.library_id,
        media_type: i.media_type,
        external_id: None,
        provider: None,
        title: Some(i.title.to_owned()),
        year: i.year,
        quality_profile_id: None,
        language_profile_id: None,
        folder_name: i.title.replace(['/', '\\'], " "),
        scan_root: Some(i.scan_root.to_owned()),
        reorganize: false,
        transfer: Some(Method::Link),
        folder_id: None,
        media_id: i.media_id,
        files: vec![RelinkFile {
            path: i.path.to_owned(),
            season: None,
            episode: None,
            end: None,
        }],
        auto: true,
        priority: Priority::Background,
        uniquify: true,
        release_name: Some("HDTV".to_owned()),
        monitored: false,
        captured: true,
        last_try: i.last,
        new_title: None,
        recorded: None,
    }
}

/// Links one file into the library; `(media, media file)`, `None` when its title has no folder.
pub async fn import(st: &AppState, i: Import<'_>) -> Result<Option<(i32, i32)>, AppError> {
    let mut d = dto(&i);
    d.recorded = i.episode;
    if d.media_id.is_none() {
        auto_pick(st, &mut d).await?;
        placed(st, &mut d, i.restricted, i.visible).await?;
    }
    match earlier(st, d.library_id, Path::new(i.path)).await? {
        Some(Earlier::Linked(media, file)) => return Ok(Some((media, file))),
        Some(Earlier::Loose(path)) => d.files[0].path = path,
        None => {}
    }
    let mut ids = vec![];
    let out = relink_core(st, None, i.user, d, &mut ids).await?;
    let media = out["mediaId"].as_i64().and_then(|m| i32::try_from(m).ok());
    if let Some((media, file)) = media.zip(ids.first()) {
        return Ok(Some((media, *file)));
    }
    if let Some(id) = media
        && load_media(&st.db, id)
            .await?
            .is_some_and(|m| !m.has_folder())
    {
        return Ok(None);
    }
    Err(AppError::bad_request(format!(
        "Not linked: {}",
        out["errors"]
    )))
}

/// What an attempt that stopped half way left of `source` in the library.
enum Earlier {
    Linked(i32, i32),
    Loose(String),
}

async fn earlier(st: &AppState, library: i32, source: &Path) -> Result<Option<Earlier>, AppError> {
    let lib = require_path(st, library).await?;
    let roots: Vec<(i32, PathBuf)> = lib
        .folders
        .iter()
        .map(|f| (f.id, PathBuf::from(resolve(&f.path, "/"))))
        .collect();
    let source = source.to_path_buf();
    let found = tokio::task::spawn_blocking(move || twin(&roots, &source))
        .await
        .map_err(|e| AppError::bad_request(e.to_string()))?;
    let Some((folder, root, path)) = found else {
        return Ok(None);
    };
    let linked: Option<(i32, i32)> = match fsx::rel_under(&root, &path) {
        Some(rel) => sqlx::query_as(
            r#"SELECT "mediaId", id FROM media_files WHERE "folderId" = $1 AND "relativePath" = $2"#,
        )
        .bind(folder)
        .bind(rel)
        .fetch_optional(&st.db)
        .await?,
        None => None,
    };
    Ok(Some(match linked {
        Some((media, file)) => Earlier::Linked(media, file),
        None => Earlier::Loose(path.to_string_lossy().into_owned()),
    }))
}

/// Another name of the same file under `roots`; looked for only when the file has one.
#[cfg(unix)]
fn twin(roots: &[(i32, PathBuf)], source: &Path) -> Option<(i32, PathBuf, PathBuf)> {
    use std::os::unix::fs::MetadataExt;
    let want = std::fs::metadata(source).ok().filter(|m| m.nlink() > 1)?;
    for (folder, root) in roots {
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                match entry.file_type() {
                    Ok(t) if t.is_dir() && !hidden => dirs.push(entry.path()),
                    Ok(t) if t.is_file() => {
                        let same = entry
                            .metadata()
                            .is_ok_and(|m| (m.dev(), m.ino()) == (want.dev(), want.ino()));
                        if same && entry.path() != source {
                            return Some((*folder, root.clone(), entry.path()));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

#[cfg(not(unix))]
fn twin(_: &[(i32, PathBuf)], _: &Path) -> Option<(i32, PathBuf, PathBuf)> {
    None
}

/// A title another library holds takes the file when a requester reads it; else it is left unmatched.
async fn placed(
    st: &AppState,
    d: &mut RelinkDto,
    restricted: bool,
    visible: &[i32],
) -> Result<(), AppError> {
    let Some((provider, ext)) = d.provider.as_deref().zip(d.external_id.as_deref()) else {
        return Ok(());
    };
    let Some(ns) = st.namespaces().parse(provider) else {
        return Ok(());
    };
    let Some(ext) = st.namespaces().normalize(ns, ext) else {
        return Ok(());
    };
    let found = crate::media::external_ids::find(&st.db, d.media_type, ns, &ext).await?;
    let Some(media) = (match found {
        Some(id) => load_media(&st.db, id).await?,
        None => None,
    }) else {
        return Ok(());
    };
    match media.library_id {
        Some(l) if l != d.library_id => {
            if !restricted && visible.contains(&l) {
                (d.library_id, d.media_id) = (l, Some(media.id));
            } else {
                (d.external_id, d.provider) = (None, None);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Where a recording of the series `tmdb` lands: `(library, joined title, left unmatched)`.
#[cfg(test)]
pub async fn placement(
    st: &AppState,
    library: i32,
    tmdb: &str,
    restricted: bool,
    visible: &[i32],
) -> (i32, Option<i32>, bool) {
    let mut d = dto(&Import {
        path: "x",
        library_id: library,
        media_id: None,
        media_type: MediaKind::Series,
        title: "Show",
        year: None,
        user: 0,
        scan_root: "x",
        restricted,
        visible,
        episode: None,
        last: false,
    });
    (d.external_id, d.provider) = (Some(tmdb.to_owned()), Some("tmdb".to_owned()));
    placed(st, &mut d, restricted, visible).await.unwrap();
    (d.library_id, d.media_id, d.external_id.is_none())
}

/// Numbers the recorded episode against the title it joins.
pub(super) async fn number(
    st: &AppState,
    media: &MediaRow,
    episode: &Episode,
    d: &mut RelinkDto,
) -> Result<(), AppError> {
    type Row = (i32, i32, Option<String>, Option<NaiveDate>, bool);
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT g."number", e."number", e.title, e."airDate",
             EXISTS (SELECT 1 FROM media_file_items f WHERE f."episodeId" = e.id)
           FROM item_groups g JOIN items e ON e."groupId" = g.id WHERE g."mediaId" = $1"#,
    )
    .bind(media.id)
    .fetch_all(&st.db)
    .await?;
    let known: Vec<Known> = rows
        .iter()
        .map(|(season, number, title, aired, held)| Known {
            season: *season,
            number: *number,
            title: title.as_deref(),
            aired: *aired,
            held: *held,
        })
        .collect();
    let guide = episode.season.zip(episode.number);
    let unmatched = media.tmdb_id.is_none()
        && media.tvdb_id.is_none()
        && media.imdb_id.is_none()
        && !crate::media::external_ids::has_plugin_id(&st.db, media.id).await?;
    let (season, number) = episode_number(
        guide,
        unmatched,
        episode.subtitle.as_deref(),
        episode.aired,
        &known,
    );
    let title = episode.subtitle.clone();
    d.new_title = Some((
        title.unwrap_or_else(|| episode.aired.to_string()),
        episode.aired,
    ));
    for f in &mut d.files {
        (f.season, f.episode) = (Some(season), Some(number));
    }
    Ok(())
}

/// An episode the recording creates is named after its subtitle, else its date.
pub(super) async fn name_new(
    db: &sqlx::PgPool,
    episodes: &[i32],
    title: &str,
    aired: NaiveDate,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE items SET title = $2, "airDate" = COALESCE("airDate", $3) WHERE title IS NULL AND id = ANY($1)"#,
    )
    .bind(episodes)
    .bind(title)
    .bind(aired)
    .execute(db)
    .await
    .map(drop)
}
