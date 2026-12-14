//! The `file` record of a group of files: one parser per format, one dispatcher on the kind
//! (`metadata-orchestrator.md` rule 39). Scan guesses and file ids are read back from it.
use super::{books, comics, fsx, library::file_name, transfer::split_ext};
use crate::{importers::nfo, media::service::Artwork, state::AppState};
use fliks_domain::{
    comics::{info, name},
    media::kind::MediaKind,
    nfo::NfoData,
    rating::from_mpaa,
    release::parsing::title::{ExtractedRelease, extract_media_title},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub type Record = Map<String, Value>;

/// Where a group of files lives: `dir` is the folder of its series, `at_root` a title with no folder.
pub struct Group<'a> {
    pub kind: MediaKind,
    pub root: &'a Path,
    pub dir: &'a Path,
    pub sample: &'a Path,
    pub at_root: bool,
}

impl Group<'_> {
    /// `findLocalArtwork` of the group (`ingest.md` rule 68).
    pub async fn artwork(&self) -> Artwork {
        match self.kind {
            MediaKind::Series | MediaKind::Podcast => local_artwork(self.dir, None, false).await,
            _ => {
                let name = file_name(self.sample);
                let dir = self.sample.parent().unwrap_or(self.sample);
                local_artwork(dir, Some(split_ext(&name).0), self.at_root).await
            }
        }
    }
}

/// The sidecar poster of a video file not imported yet, `root` the library folder it sits under when known: its
/// own folder's (`<name>-poster.*`, then `poster.*`, `folder.*`...), else its show folder's above a season folder.
/// The library root's own images are no one's.
pub async fn video_poster(file: &Path, root: Option<&Path>) -> Option<PathBuf> {
    let dir = file.parent()?;
    let at_root = root.is_some_and(|r| r == dir);
    let movie = Group {
        kind: MediaKind::Movie,
        root: root.unwrap_or(dir),
        dir,
        sample: file,
        at_root,
    };
    if let Some(p) = movie.artwork().await.poster {
        return Some(p);
    }
    let show = dir
        .parent()
        .filter(|d| !at_root && root.is_none_or(|r| *d != r))?;
    local_artwork(show, None, false).await.poster
}

/// The first of `cands` that `names` holds as an image (`<cand>.jpg|jpeg|png|webp`, any case), in `dir`.
pub(crate) fn find_image<S: AsRef<str>>(
    dir: &Path,
    names: &[String],
    cands: &[S],
) -> Option<PathBuf> {
    cands.iter().find_map(|c| {
        ["jpg", "jpeg", "png", "webp"].iter().find_map(|e| {
            let want = format!("{}.{e}", c.as_ref()).to_lowercase();
            names
                .iter()
                .find(|n| n.to_lowercase() == want)
                .map(|n| dir.join(n))
        })
    })
}

/// One `readdir`, case-insensitive, read only.
async fn local_artwork(dir: &Path, base: Option<&str>, base_only: bool) -> Artwork {
    let mut names = vec![];
    if let Ok(mut rd) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            names.extend(e.file_name().into_string().ok());
        }
    }
    let pick = |cands: Vec<String>| find_image(dir, &names, &cands);
    let with = |suffix: &str, generic: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = base.map(|b| format!("{b}-{suffix}")).into_iter().collect();
        if !base_only {
            v.extend(generic.iter().map(|s| s.to_string()));
        }
        v
    };
    Artwork {
        poster: pick(with("poster", &["poster", "folder", "cover", "movie"])),
        fanart: pick(with("fanart", &["fanart", "backdrop"])),
        logo: if base_only {
            None
        } else {
            pick(vec!["clearlogo".into(), "logo".into()])
        },
    }
}

/// An id the files name, as the scan offers it for a pick.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileId {
    pub provider: &'static str,
    pub external_id: String,
}

/// The record of a group, `None` for a kind that reads no file.
pub async fn of_group(g: &Group<'_>) -> Option<Record> {
    match g.kind {
        MediaKind::Movie | MediaKind::Series => {
            let found = match g.kind {
                MediaKind::Series => nfo::for_show(g.dir, g.sample).await,
                _ if g.at_root => nfo::file(&g.sample.with_extension("nfo")).await,
                _ => nfo::for_video(g.sample).await,
            };
            Some(video(found.as_ref(), &guess_from_path(g.root, g.sample)))
        }
        MediaKind::Book => {
            let rel = fsx::rel_under(g.root, g.sample)?;
            let (family, _) = books::group::classify(&file_name(g.sample))?;
            Some(books::record_of(family, g.sample, &rel, None).await)
        }
        MediaKind::Comic => {
            let rel = fsx::rel_under(g.root, g.sample)?;
            let format = comics::format_of(&file_name(g.sample))?;
            let read = comics::read_info(g.sample, format).await;
            Some(comic(&name::parse_path(&rel), read.as_ref()))
        }
        MediaKind::Album | MediaKind::Podcast => None,
    }
}

fn nonempty(t: Option<&str>) -> Option<String> {
    t.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

fn video(nfo: Option<&NfoData>, ex: &ExtractedRelease) -> Record {
    let mut m = Record::new();
    let mut put = |k: &str, v: Option<Value>| {
        if let Some(v) = v {
            m.insert(k.into(), v);
        }
    };
    put(
        "title",
        nonempty(nfo.and_then(|n| n.title.as_deref()))
            .or(nonempty(Some(&ex.title)))
            .map(Value::from),
    );
    put(
        "year",
        nfo.and_then(|n| n.year)
            .or(ex.year.map(i64::from))
            .map(Value::from),
    );
    let Some(n) = nfo else { return m };
    put("originalTitle", n.original_title.clone().map(Value::from));
    put("overview", n.plot.clone().map(Value::from));
    put("genres", n.genres.clone().map(|g| json!(g)));
    put("runtime", n.runtime.map(Value::from));
    put("rating", n.rating.map(Value::from));
    put("releaseDate", n.premiered.clone().map(Value::from));
    put(
        "certifications",
        n.mpaa
            .as_deref()
            .and_then(from_mpaa)
            .map(|c| json!([{"country": c.country, "value": c.value}])),
    );
    put("tmdbId", n.tmdb_id.filter(|i| *i != 0).map(Value::from));
    put("tvdbId", n.tvdb_id.filter(|i| *i != 0).map(Value::from));
    put(
        "imdbId",
        n.imdb_id.clone().filter(|i| !i.is_empty()).map(Value::from),
    );
    m
}

fn comic(n: &name::ComicName, read: Option<&info::ComicInfo>) -> Record {
    let r = info::resolve(n, read);
    let mut m = Record::new();
    m.insert("title".into(), r.series.into());
    for (k, v) in [
        ("year", r.start_year.map(Value::from)),
        ("publisher", r.publisher.map(Value::from)),
        ("volume", r.volume_no.map(Value::from)),
        ("overview", r.summary.map(Value::from)),
    ] {
        if let Some(v) = v {
            m.insert(k.into(), v);
        }
    }
    m
}

/// The file name's title, unless it has no year and a folder between it and `root` has one
/// (`00000.m2ts` in `Title (2024)/`, a disc's `BDMV/STREAM`).
pub(crate) fn guess_from_path(root: &Path, file: &Path) -> ExtractedRelease {
    let ex = extract_media_title(&file_name(file));
    if ex.year.is_some() {
        return ex;
    }
    file.ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(root) && *d != root)
        .map(|d| extract_media_title(&file_name(d)))
        .find(|f| f.year.is_some())
        .unwrap_or(ex)
}

/// A group's title and year, as its record gives them.
pub fn title_year(r: Option<&Record>) -> (Option<String>, Option<i64>) {
    let r = r.cloned().unwrap_or_default();
    (
        nonempty(r.get("title").and_then(Value::as_str)),
        r.get("year").and_then(Value::as_i64),
    )
}

/// The ids a record names: a video's nfo ids, a book's ISBN-13 and ASIN.
pub fn file_ids(r: &Record) -> Vec<FileId> {
    let id = |provider, v: Option<String>| {
        v.map(|external_id| FileId {
            provider,
            external_id,
        })
    };
    let number = |k: &str| r.get(k).and_then(Value::as_i64).map(|n| n.to_string());
    let text = |k: &str| r.get(k).and_then(Value::as_str).map(str::to_owned);
    [
        id("tmdb", number("tmdbId")),
        id("tvdb", number("tvdbId")),
        id("imdb", text("imdbId")),
        id(
            "isbn",
            r.get("isbn13")
                .and_then(|a| a.get(0))
                .and_then(Value::as_str)
                .map(str::to_owned),
        ),
        id("asin", text("asin")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The file records of a media's files: what its first file (a comic's lowest issue) says; none
/// when that file is unreachable.
pub async fn file_records(st: &AppState, media: i32) -> Vec<Record> {
    let Some(f) = first_file(st, media).await else {
        return vec![];
    };
    if f.kind == MediaKind::Album {
        return super::music::records(st, media).await.into_iter().collect();
    }
    match f.reach().await {
        Some(p) => of_group(&p.group()).await.into_iter().collect(),
        None => vec![],
    }
}

/// The sidecar art of a media's group, none when its first file is unreachable.
pub async fn artwork_of(st: &AppState, media: i32) -> Option<Artwork> {
    let p = first_file(st, media).await?.reach().await?;
    Some(p.group().artwork().await)
}

struct FirstFile {
    kind: MediaKind,
    folder: String,
    rel: String,
    root: String,
}

/// A group whose paths are owned, for a media read back from the database.
struct Place {
    kind: MediaKind,
    root: PathBuf,
    dir: PathBuf,
    sample: PathBuf,
    at_root: bool,
}

impl Place {
    fn group(&self) -> Group<'_> {
        Group {
            kind: self.kind,
            root: &self.root,
            dir: &self.dir,
            sample: &self.sample,
            at_root: self.at_root,
        }
    }
}

async fn first_file(st: &AppState, media: i32) -> Option<FirstFile> {
    let r = sqlx::query!(
        r#"SELECT m.type AS "kind!", COALESCE(m."folderName", '') AS "folder!",
                  f."relativePath" AS rel, lf.path AS root
           FROM media m JOIN media_files f ON f."mediaId" = m.id
           JOIN library_folders lf ON lf.id = f."folderId"
           LEFT JOIN item_parts p ON p."mediaFileId" = f.id
           LEFT JOIN comic_issues ci ON ci."itemId" = p."itemId"
           WHERE m.id = $1
           ORDER BY ci."sortNumber" NULLS LAST, f.id LIMIT 1"#,
        media
    )
    .fetch_optional(&st.db)
    .await
    .ok()??;
    Some(FirstFile {
        kind: MediaKind::parse(&r.kind)?,
        folder: r.folder,
        rel: r.rel,
        root: r.root,
    })
}

impl FirstFile {
    async fn reach(self) -> Option<Place> {
        let root = PathBuf::from(&self.root);
        let sample = root.join(fsx::safe_rel(&self.rel)?);
        if !tokio::fs::try_exists(&sample).await.unwrap_or(false) {
            return None;
        }
        Some(Place {
            kind: self.kind,
            dir: root.join(&self.folder),
            root,
            sample,
            at_root: self.folder.is_empty(),
        })
    }
}
