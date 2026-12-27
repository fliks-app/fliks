//! `POST /api/imports/letterboxd`: a user's own Letterboxd export (`docs/spec/importers.md` rules 51-56).
use crate::{
    http::{AppError, auth::Authed},
    ingest::books::archive::{EntryError, read_entry},
    libraries::{Visibility, visibility},
    metadata::{Search, Walk, walk_with},
    ratings,
    requests::flow::{self, Asked},
    state::AppState,
};
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use fliks_domain::{
    external_id::Namespace,
    letterboxd::{self, Export, Film},
    media::{kind::MediaKind, wants::fold_name},
    metadata::limiter::Priority,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    time::Duration,
};
use zip::ZipArchive;

const SOURCE: &str = "import:letterboxd";
const PLAYLIST: &str = "Letterboxd watchlist";
const MAX_ZIP: usize = 32 * 1024 * 1024;
const MAX_CSV: u64 = 4 * 1024 * 1024;
const INVALID: &str = "errors.letterboxd_invalid";
/// New requests of one import: an admin's are approved at once, and a long watchlist would start as many downloads.
const MAX_REQUESTS: usize = 10;
/// Titles looked up for them, so an import full of unknown titles still answers.
const MAX_LOOKUPS: usize = 100;
const LOOKUP_CUT: Duration = Duration::from_secs(5);

pub fn body_limit() -> DefaultBodyLimit {
    DefaultBodyLimit::max(MAX_ZIP)
}

fn read(zip: &[u8]) -> Result<Export, AppError> {
    let invalid = || AppError::bad_request(INVALID);
    let mut zip = ZipArchive::new(Cursor::new(zip)).map_err(|_| invalid())?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.into_owned())
        .collect();
    let root = letterboxd::root(names.iter().map(String::as_str)).ok_or_else(invalid)?;
    let mut file = |name: &str| match read_entry(&mut zip, &format!("{root}{name}"), MAX_CSV) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(EntryError::Missing) => Ok(None),
        Err(EntryError::TooLarge) => Err(invalid()),
    };
    let watched = file("watched.csv")?.ok_or_else(invalid)?;
    let (diary, ratings) = (file("diary.csv")?, file("ratings.csv")?);
    let watchlist = file("watchlist.csv")?;
    letterboxd::parse(
        &watched,
        diary.as_deref(),
        ratings.as_deref(),
        watchlist.as_deref(),
    )
    .ok_or_else(invalid)
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i32,
    item: Option<i32>,
    year: i32,
    titles: Vec<String>,
}

#[derive(Clone, Copy)]
struct Movie {
    id: i32,
    item: Option<i32>,
}

enum Found {
    None,
    Several,
    One(Movie),
}

/// The movies the user can open, by folded title and year.
struct Library(HashMap<(String, i32), Vec<Movie>>);

impl Library {
    async fn load(db: &PgPool, vis: &Visibility) -> sqlx::Result<Self> {
        let rows: Vec<Row> = sqlx::query_as(
            r#"SELECT m.id, item_of(m.id, NULL) AS item, m.year,
                      array_remove(ARRAY[m.title, m."originalTitle", m."englishTitle"], NULL)
                        || ARRAY(SELECT jsonb_array_elements_text(m."alternativeTitles")) AS titles
               FROM media m
               WHERE m.type = 'movie' AND m.year IS NOT NULL
                 AND media_visible(m."libraryId", m.type, m."ageRating", $1, $2, $3)"#,
        )
        .bind(&vis.libs)
        .bind(vis.max_age)
        .bind(vis.unrated)
        .fetch_all(db)
        .await?;
        let mut by: HashMap<_, Vec<Movie>> = HashMap::new();
        for r in rows {
            let names: HashSet<String> = r.titles.iter().map(|t| fold_name(t)).collect();
            for name in names.into_iter().filter(|n| !n.is_empty()) {
                by.entry((name, r.year)).or_default().push(Movie {
                    id: r.id,
                    item: r.item,
                });
            }
        }
        Ok(Self(by))
    }

    fn find(&self, f: &Film) -> Found {
        let movies = f.year.and_then(|y| self.0.get(&(fold_name(&f.title), y)));
        match movies.map(Vec::as_slice) {
            None | Some([]) => Found::None,
            Some([one]) => Found::One(*one),
            Some(_) => Found::Several,
        }
    }
}

/// A day without a time is taken at `hour`, and never later than now.
fn at(day: NaiveDate, hour: u32) -> DateTime<Utc> {
    let time = NaiveTime::from_hms_opt(hour, 0, 0).expect("hour");
    day.and_time(time).and_utc().min(Utc::now())
}

#[derive(Serialize)]
pub struct Title {
    title: String,
    year: Option<i32>,
}

#[derive(Serialize, Default)]
pub struct Report {
    plays: usize,
    ratings: usize,
    watchlist: usize,
    requested: usize,
    /// Films no library the user can open holds.
    missing: Vec<Title>,
    /// Films several titles of the library could be.
    ambiguous: Vec<Title>,
}

#[derive(Default)]
struct Unmatched {
    seen: HashSet<Film>,
    missing: Vec<Title>,
    ambiguous: Vec<Title>,
}

impl Unmatched {
    /// The movie of `f`; a film without one is listed once.
    fn movie(&mut self, lib: &Library, f: &Film) -> Option<Movie> {
        let list = match lib.find(f) {
            Found::One(movie) => return Some(movie),
            Found::None => &mut self.missing,
            Found::Several => &mut self.ambiguous,
        };
        if self.seen.insert(f.clone()) {
            list.push(Title {
                title: f.title.clone(),
                year: f.year,
            });
        }
        None
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportQuery {
    #[serde(default)]
    request_missing: bool,
}

#[utoipa::path(post, path = "/api/imports/letterboxd", responses((status = 201)))]
pub async fn letterboxd_import(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Query<ImportQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<Report>), AppError> {
    let export = tokio::task::spawn_blocking(move || read(&body))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??;
    let vis = visibility(&st.db, &a).await?;
    let lib = Library::load(&st.db, &vis).await?;
    let user = a.user.id;
    let (mut out, mut un) = (Report::default(), Unmatched::default());
    for (film, day) in &export.plays {
        if let Some(item) = un.movie(&lib, film).and_then(|m| m.item) {
            let logged =
                crate::playback::complete_synced(&st.db, &st.hub, user, item, at(*day, 12), SOURCE)
                    .await?;
            out.plays += usize::from(logged);
        }
    }
    for (film, points, day) in &export.ratings {
        if let Some(movie) = un.movie(&lib, film) {
            let to = ratings::Target {
                media: movie.id,
                group: None,
                item: None,
            };
            // The day's start: a rating given in Fliks that day stays the newer one.
            let rated =
                ratings::set(&st.db, user, to, Some(*points), at(*day, 0), Some(SOURCE)).await?;
            out.ratings += usize::from(rated);
        }
    }
    let (mut items, mut wanted) = (vec![], vec![]);
    for film in &export.watchlist {
        match un.movie(&lib, film) {
            Some(m) => items.extend(m.item.and_then(|i| u32::try_from(i).ok())),
            None if matches!(lib.find(film), Found::None) => wanted.push(film),
            None => {}
        }
    }
    out.watchlist = items.len();
    if !items.is_empty() {
        let id = u32::try_from(user).map_err(|e| AppError::internal(e.to_string()))?;
        crate::acquisition::playlist_sync(&st, SOURCE, id, PLAYLIST, &items)
            .await
            .map_err(|e| AppError::internal(e.message))?;
    }
    if q.request_missing {
        out.requested = request(&st, &a, &wanted).await?;
    }
    (out.missing, out.ambiguous) = (un.missing, un.ambiguous);
    Ok((StatusCode::CREATED, Json(out)))
}

/// Requests the watchlist films the library lacks, as the user; one they asked for before is not asked again.
async fn request(st: &AppState, a: &Authed, films: &[&Film]) -> Result<usize, AppError> {
    let mut made = 0;
    for film in films.iter().take(MAX_LOOKUPS) {
        let tmdb = match lookup(st, film).await {
            Ok(Some(id)) => id,
            Ok(None) => continue,
            Err(e) => {
                tracing::warn!("letterboxd: requests stopped, search failed: {}", e.text());
                break;
            }
        };
        let before: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM requests WHERE "userId" = $1 AND "mediaType" = 'movie'
                              AND provider = 'tmdb' AND "externalId" = $2)"#,
        )
        .bind(a.user.id)
        .bind(tmdb.to_string())
        .fetch_one(&st.db)
        .await?;
        if before {
            continue;
        }
        match flow::ask(st, a, MediaKind::Movie, tmdb, &film.title).await? {
            Asked::Created => made += 1,
            Asked::Quota => break,
            Asked::Already => {}
            Asked::Refused(why) => tracing::info!(tmdb, "letterboxd request refused: {why}"),
        }
        if made == MAX_REQUESTS {
            break;
        }
    }
    Ok(made)
}

/// The TMDB id of the one film with this exact title and year.
async fn lookup(st: &AppState, f: &Film) -> Result<Option<i32>, AppError> {
    let Some(year) = f.year else {
        return Ok(None);
    };
    let search = Search::text(MediaKind::Movie, &f.title, Some(i64::from(year)));
    // Letterboxd names films in English.
    let how = Walk::search(None, LOOKUP_CUT, Some("en"), true);
    let first = std::iter::once(Namespace::TMDB);
    let hits = walk_with(st, first, &search, Priority::Interactive, &how)
        .await?
        .hits;
    let wanted = fold_name(&f.title);
    let named = |h: &Value| {
        ["title", "originalTitle"]
            .iter()
            .any(|k| h[*k].as_str().is_some_and(|t| fold_name(t) == wanted))
    };
    let ids: HashSet<i32> = hits
        .iter()
        .filter(|h| h["year"].as_i64() == Some(i64::from(year)) && named(h))
        .filter_map(|h| h["externalId"].as_str()?.parse().ok())
        .collect();
    Ok(match ids.len() {
        1 => ids.into_iter().next(),
        _ => None,
    })
}
