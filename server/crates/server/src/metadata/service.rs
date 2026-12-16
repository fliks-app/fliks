//! What the media services read from the providers and write back (`media-write.md` rules 16, 17, 53-58):
//! provider choice per library, media and season, cross-references, season overrides and credits.
use super::{MetaError, Override, Upstream};
use crate::libraries::order::{ProviderOrder, Stored, for_kind};
use crate::{
    collections::write::Entry,
    http::AppError,
    media::{external_ids, field_sources::locked_fields},
    state::AppState,
};
use fliks_domain::external_id::{Namespace, Namespaces};
use fliks_domain::media::kind::MediaKind;
use fliks_domain::metadata::{
    field::Field,
    language::Resolved,
    limiter::Priority,
    merge::{FieldOrder, Provenance, merge},
};
use serde_json::{Map, Value};

pub use super::credits::persist_credits;

/// `MetadataDetails` as the media services read it; `raw` keeps the provider JSON for the credits.
#[derive(Debug, Clone, Default)]
pub struct Details {
    pub tmdb_id: Option<i32>,
    pub tvdb_id: Option<i32>,
    pub imdb_id: Option<String>,
    pub title: String,
    pub original_title: Option<String>,
    pub english_title: Option<String>,
    pub overview: Option<String>,
    pub year: Option<f64>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub logo_url: Option<String>,
    pub additional_fanart_urls: Vec<String>,
    pub rating: Option<f64>,
    pub genres: Vec<String>,
    pub runtime: Option<i32>,
    pub release_date: Option<String>,
    pub in_cinemas: Option<String>,
    pub digital_release: Option<String>,
    pub physical_release: Option<String>,
    pub status: String,
    pub alternative_titles: Vec<String>,
    pub tmdb_collection_id: Option<i32>,
    pub tmdb_collection_name: Option<String>,
    pub(crate) raw: Value,
}

pub(crate) fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_owned)
}

pub(crate) fn n(v: &Value, k: &str) -> Option<i32> {
    v.get(k)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

impl Details {
    /// The provider's record as it came.
    pub fn raw(&self) -> &Value {
        &self.raw
    }

    /// The image URLs a `MediaImages` task downloads, in the record's own keys.
    pub fn images_record(&self) -> Value {
        serde_json::json!({
            "posterUrl": self.poster_url, "fanartUrl": self.fanart_url, "logoUrl": self.logo_url,
            "additionalFanartUrls": self.additional_fanart_urls,
        })
    }

    /// What `persist_credits` reads of the record: the cast and crew and the detail columns, not the rest.
    pub fn credits_record(&self) -> Value {
        const KEYS: [&str; 12] = [
            "cast",
            "crew",
            "budget",
            "revenue",
            "tagline",
            "popularity",
            "voteCount",
            "originalLanguage",
            "productionCountries",
            "productionCompanies",
            "videos",
            "keywords",
        ];
        Value::Object(
            KEYS.iter()
                .filter_map(|k| Some(((*k).to_owned(), self.raw.get(*k)?.clone())))
                .collect(),
        )
    }

    /// The collections the record names: its `collection` entries, else the TMDB pair (name `''` when
    /// it gives none).
    pub fn collection(&self) -> Vec<Entry> {
        let listed = self
            .raw
            .as_object()
            .map(Entry::of_record)
            .unwrap_or_default();
        match (listed.is_empty(), self.tmdb_collection_id) {
            (true, Some(id)) => vec![Entry {
                name: self.tmdb_collection_name.clone().unwrap_or_default(),
                ids: vec![("tmdb".into(), id.to_string())],
                ..Entry::default()
            }],
            _ => listed,
        }
    }

    /// The record's certification for `region` and its minimum age (`fliks_domain::rating`).
    pub fn content_rating(&self, region: &str) -> Option<(String, Option<i16>)> {
        fliks_domain::rating::resolve(self.raw.get("certifications")?, region)
    }

    pub fn from_value(v: &Value) -> Self {
        Self {
            tmdb_id: n(v, "tmdbId"),
            tvdb_id: n(v, "tvdbId"),
            imdb_id: s(v, "imdbId"),
            title: s(v, "title").unwrap_or_default(),
            original_title: s(v, "originalTitle"),
            english_title: s(v, "englishTitle"),
            overview: s(v, "overview"),
            year: v.get("year").and_then(Value::as_f64),
            poster_url: s(v, "posterUrl"),
            fanart_url: s(v, "fanartUrl"),
            logo_url: s(v, "logoUrl"),
            additional_fanart_urls: strings(v, "additionalFanartUrls"),
            rating: v.get("rating").and_then(Value::as_f64),
            genres: strings(v, "genres"),
            runtime: n(v, "runtime"),
            release_date: s(v, "releaseDate"),
            in_cinemas: s(v, "inCinemas"),
            digital_release: s(v, "digitalRelease"),
            physical_release: s(v, "physicalRelease"),
            status: s(v, "status").unwrap_or_default(),
            alternative_titles: strings(v, "alternativeTitles"),
            tmdb_collection_id: n(v, "tmdbCollectionId"),
            tmdb_collection_name: s(v, "tmdbCollectionName"),
            raw: v.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SeasonDetails {
    pub season_number: i32,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub poster_url: Option<String>,
    pub episodes: Vec<EpisodeDetails>,
}

#[derive(Debug, Clone, Default)]
pub struct EpisodeDetails {
    pub episode_number: i32,
    pub title: String,
    pub english_title: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime: Option<i32>,
    pub still_url: Option<String>,
    /// `externalIds` of the record: the episode's own ids (`provider`, `value`); none when the record
    /// has no such key, an empty list when it lists none.
    pub external_ids: Option<Vec<(String, String)>>,
}

impl SeasonDetails {
    fn from_value(v: &Value) -> Self {
        Self {
            season_number: n(v, "seasonNumber").unwrap_or_default(),
            overview: s(v, "overview"),
            air_date: s(v, "airDate"),
            poster_url: s(v, "posterUrl"),
            episodes: v
                .get("episodes")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(EpisodeDetails::from_value).collect())
                .unwrap_or_default(),
        }
    }
}

impl EpisodeDetails {
    fn from_value(v: &Value) -> Self {
        Self {
            episode_number: n(v, "episodeNumber").unwrap_or_default(),
            title: s(v, "title").unwrap_or_default(),
            english_title: s(v, "englishTitle")
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty()),
            overview: s(v, "overview"),
            air_date: s(v, "airDate"),
            runtime: n(v, "runtime"),
            still_url: s(v, "stillUrl"),
            external_ids: v.get("externalIds").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(|e| Some((s(e, "provider")?, s(e, "value")?)))
                    .collect()
            }),
        }
    }
}

/// A title as read from its provider; `seasons` is every season with full episode lists (series).
#[derive(Debug, Clone)]
pub struct Found {
    /// The namespace that served the title and the id it was read by.
    pub provider: Source,
    pub details: Details,
    pub seasons: Vec<SeasonDetails>,
    /// The media's locked fields, left out of `details`.
    pub locked: Vec<Field>,
    pub provenance: Provenance,
    /// The metadata region the record was read for, which picks its certification.
    pub region: String,
}

/// What `importMedia` / `importFromTmdb` look up (`media-write.md` rules 16-17).
#[derive(Debug, Clone)]
pub struct Lookup {
    pub media_type: MediaKind,
    /// `None` = default provider.
    pub provider: Option<String>,
    pub external_id: String,
    pub library_id: i32,
}

/// 404 only for `detail` (the title the caller asked for), else 503 naming the provider.
fn fail(p: Namespace, e: Upstream, detail: bool) -> AppError {
    tracing::warn!("metadata request failed on {}: {e}", p.as_str());
    super::routes::fail(p, &e, detail)
}

fn fail_meta(p: Namespace, e: MetaError, detail: bool) -> AppError {
    match e {
        MetaError::Upstream(e) => fail(p, e, detail),
        MetaError::Db(e) => e.into(),
    }
}

fn ext_i64(external_id: &str) -> Result<i64, AppError> {
    external_id
        .parse()
        .map_err(|_| AppError::bad_request("externalId must be a numeric string"))
}

/// A caller's `external_id` as `p` stores it: numeric for a core namespace, its `idPattern` for a
/// plugin's. Ids read from storage are not revalidated (`provider-plugins.md` rule 28).
fn checked_id(known: &Namespaces, p: Namespace, external_id: &str) -> Result<String, AppError> {
    if p.core().is_some() {
        ext_i64(external_id)?;
        return Ok(external_id.to_owned());
    }
    known.normalize(p, external_id).ok_or_else(|| {
        AppError::bad_request(format!(
            "externalId is not valid for provider {}",
            p.as_str()
        ))
    })
}

struct Lib {
    preferred: ProviderOrder,
    over: Override,
}

async fn library(st: &AppState, id: Option<i32>) -> Result<Option<Lib>, sqlx::Error> {
    let Some(id) = id else { return Ok(None) };
    Ok(sqlx::query!(
        r#"SELECT "providerOrder" AS "pref: Stored", "metadataLanguage" AS lang, "metadataRegion" AS region
           FROM libraries WHERE id = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await?
    .map(|r| Lib {
        preferred: r.pref.0,
        over: Override {
            language: r.lang,
            region: r.region,
        },
    }))
}

async fn language(st: &AppState, lib: Option<&Lib>) -> Result<Resolved, sqlx::Error> {
    st.metadata.lang.resolve(lib.map(|l| &l.over)).await
}

async fn read_record(
    st: &AppState,
    p: Namespace,
    kind: MediaKind,
    external_id: &str,
    lang: &Resolved,
    prio: Priority,
    detail: bool,
) -> Result<Map<String, Value>, AppError> {
    if p.core().is_some() {
        ext_i64(external_id)?;
    }
    let v = st
        .metadata
        .work(p, kind, external_id, lang, prio)
        .await
        .map_err(|e| fail_meta(p, e, detail))?;
    Ok(match v {
        Value::Object(o) => o,
        _ => Map::new(),
    })
}

async fn read_details(
    st: &AppState,
    p: Namespace,
    kind: MediaKind,
    external_id: &str,
    lang: &Resolved,
    prio: Priority,
) -> Result<Details, AppError> {
    let record = read_record(st, p, kind, external_id, lang, prio, false).await?;
    Ok(Details::from_value(&Value::Object(record)))
}

async fn read_seasons(
    st: &AppState,
    p: Namespace,
    external_id: &str,
    season: Option<u32>,
    lang: &Resolved,
    prio: Priority,
) -> Result<Vec<SeasonDetails>, AppError> {
    if p.core().is_some() {
        ext_i64(external_id)?;
    }
    let v = st
        .metadata
        .children(p, MediaKind::Series, external_id, season, lang, prio)
        .await
        .map_err(|e| fail_meta(p, e, false))?;
    Ok(v.iter().map(SeasonDetails::from_value).collect())
}

/// The id `target` knows this work by: its own id off the details, else an IMDB lookup.
async fn cross_reference_id(
    st: &AppState,
    target: Namespace,
    kind: MediaKind,
    d: &Details,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<String>, AppError> {
    match (target, d.tmdb_id, d.tvdb_id) {
        (Namespace::TMDB, Some(id), _) if id != 0 => return Ok(Some(id.to_string())),
        (Namespace::TVDB, _, Some(id)) if id != 0 => return Ok(Some(id.to_string())),
        _ => {}
    }
    let Some(imdb) = d.imdb_id.as_deref().filter(|i| !i.is_empty()) else {
        return Ok(None);
    };
    let found = st
        .metadata
        .of(target)
        .find_by_kind(Namespace::IMDB, imdb, kind, lang, prio)
        .await
        .map_err(|e| fail(target, e, false))?;
    Ok(found)
}

/// The details and provenance of `records` merged in the order of `first`.
fn merged(
    kind: MediaKind,
    records: &[(Namespace, Map<String, Value>)],
    first: Namespace,
    locked: &[Field],
) -> (Details, Provenance) {
    let (m, provenance) = merge(records, &FieldOrder::new(kind, &[first]), locked);
    (Details::from_value(&Value::Object(m)), provenance)
}

/// `readForLibrary` (rule 16): the details from the provider the library prefers, ids kept from the finder.
async fn read_for_library(
    st: &AppState,
    kind: MediaKind,
    found: Namespace,
    external_id: &str,
    lib: Option<&Lib>,
    lang: &Resolved,
    prio: Priority,
) -> Result<(Namespace, String, Details, Provenance), AppError> {
    let external_id = &checked_id(&st.namespaces(), found, external_id)?;
    let record = read_record(st, found, kind, external_id, lang, prio, true).await?;
    let details = Details::from_value(&Value::Object(record.clone()));
    let keep = |record| {
        let (d, p) = merged(kind, &[(found, record)], found, &[]);
        (found, external_id.clone(), d, p)
    };
    // Rule 26: a plugin's ids never reach a core provider, so a plugin's record is not re-read there.
    let Some(l) = lib
        .filter(|l| !for_kind(&l.preferred, kind).is_empty())
        .filter(|_| found.core().is_some())
    else {
        return Ok(keep(record));
    };
    let names = for_kind(&l.preferred, kind);
    let target = match st.metadata.first_serving(names, kind) {
        Some(p) if p == found => return Ok(keep(record)),
        Some(p) => p,
        None => {
            tracing::warn!(
                "import: library prefers {} but none is available (no API key?) - importing \"{}\" from {}",
                names.join(", "),
                details.title,
                found.as_str()
            );
            return Ok(keep(record));
        }
    };
    let pref = target.as_str();
    let Some(target_id) = cross_reference_id(st, target, kind, &details, lang, prio).await? else {
        tracing::warn!(
            "import: no {pref} id for \"{}\" (cross-reference failed) - importing from {}",
            details.title,
            found.as_str()
        );
        return Ok(keep(record));
    };
    let preferred = read_record(st, target, kind, &target_id, lang, prio, false).await?;
    tracing::info!(
        "import: \"{}\" read from {pref} (id={target_id}) - library preference",
        details.title
    );
    let ids = |r: &Map<String, Value>| -> Map<String, Value> {
        let own = |k: &String| Field::Ids.keys().contains(&k.as_str());
        r.iter()
            .filter(|(k, _)| own(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let (d, p) = merged(
        kind,
        &[(target, preferred), (found, ids(&record))],
        target,
        &[],
    );
    Ok((target, target_id, d, p))
}

/// `importMedia` / `importFromTmdb` reads (rules 16, 17): the title, every season for a series, a missing
/// `tmdbId` filled from the `tvdbId`.
pub async fn import(st: &AppState, l: Lookup, prio: Priority) -> Result<Found, AppError> {
    let kind = l.media_type;
    let finder = st
        .metadata
        .require(&st.namespaces(), l.provider.as_deref())?;
    let lib = library(st, Some(l.library_id)).await?;
    let lang = language(st, lib.as_ref()).await?;
    let (p, id, mut details, provenance) =
        read_for_library(st, kind, finder, &l.external_id, lib.as_ref(), &lang, prio).await?;
    let core_found = finder.core().is_some() && p.core().is_some();
    let seasons = if kind.has_seasons() {
        read_seasons(st, p, &id, None, &lang, prio).await?
    } else {
        vec![]
    };
    if core_found
        && details.tmdb_id.is_none_or(|t| t == 0)
        && st.metadata.available(Namespace::TMDB)
        && let Some(tvdb) = details.tvdb_id.filter(|t| *t != 0)
    {
        let cross = st
            .metadata
            .of(Namespace::TMDB)
            .find_by_kind(Namespace::TVDB, &tvdb.to_string(), kind, &lang, prio)
            .await
            .map_err(|e| fail(Namespace::TMDB, e, false))?;
        if let Some(tmdb) = cross {
            details.tmdb_id = tmdb.parse().ok();
        }
    }
    Ok(Found {
        provider: (p, id),
        details,
        seasons,
        locked: vec![],
        provenance,
        region: lang.region,
    })
}

/// The columns of a media row the resolution reads.
struct Row {
    id: i32,
    title: String,
    kind: MediaKind,
    tmdb_id: Option<i32>,
    tvdb_id: Option<i32>,
    imdb_id: Option<String>,
    preferred: Option<String>,
    library_id: Option<i32>,
}

impl Row {
    fn label(&self) -> String {
        format!("\"{}\" (#{})", self.title, self.id)
    }
}

async fn load(st: &AppState, id: i32) -> Result<Row, AppError> {
    let r = sqlx::query!(
        r#"SELECT m.title, m.type AS "kind!", ids.tmdb, ids.tvdb, ids.imdb,
                  m."preferredProvider" AS pref, m."libraryId" AS lib
           FROM media m
           LEFT JOIN LATERAL (SELECT max(value) FILTER (WHERE provider = $2)::int AS tmdb,
             max(value) FILTER (WHERE provider = $3)::int AS tvdb,
             max(value) FILTER (WHERE provider = $4) AS imdb
           FROM media_external_ids WHERE "mediaId" = m.id) ids ON true
           WHERE m.id = $1"#,
        id,
        external_ids::TMDB,
        external_ids::TVDB,
        external_ids::IMDB
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Media #{id} not found")))?;
    Ok(Row {
        id,
        title: r.title,
        kind: crate::db::kind(&r.kind)?,
        tmdb_id: r.tmdb,
        tvdb_id: r.tvdb,
        imdb_id: r.imdb,
        preferred: r.pref,
        library_id: r.lib,
    })
}

pub type Source = (Namespace, String);

/// Links a cross-referenced id; one another media of the kind holds stays with that media.
async fn set_external(st: &AppState, m: &Row, p: Namespace, ext: i32) -> Result<(), sqlx::Error> {
    let mut c = st.db.acquire().await?;
    match external_ids::link(&mut c, &st.namespaces(), m.id, m.kind, p, &ext.to_string()).await? {
        external_ids::Link::Taken => tracing::warn!(
            "crossRef: {} - {} id {ext} belongs to another title",
            m.label(),
            p.as_str()
        ),
        external_ids::Link::Gone => tracing::info!("crossRef: {} was removed", m.label()),
        external_ids::Link::Linked => {}
    }
    Ok(())
}

/// The id `p` knows `m` by, cross-referencing through the other provider (and writing it back).
async fn external_id_for(
    st: &AppState,
    m: &Row,
    p: Namespace,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<String>, AppError> {
    let direct = match p {
        Namespace::TMDB => m.tmdb_id,
        Namespace::TVDB => m.tvdb_id,
        _ => None,
    };
    if let Some(id) = direct.filter(|i| *i != 0) {
        return Ok(Some(id.to_string()));
    }
    if p.core().is_none() {
        // A plugin's id is only the one stored for it; no other provider cross-references it.
        return Ok(sqlx::query_scalar(
            r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND provider = $2"#,
        )
        .bind(m.id)
        .bind(p.as_str())
        .fetch_optional(&st.db)
        .await?);
    }
    let label = m.label();
    let found = async |via: Namespace, source: Namespace, id: &str| {
        st.metadata
            .of(via)
            .find_by_kind(source, id, m.kind, lang, prio)
            .await
            .map_err(|e| fail(via, e, false))
    };
    let imdb = m.imdb_id.as_deref().filter(|i| !i.is_empty());
    match p {
        Namespace::TVDB => {
            if let Some(imdb) = imdb
                && let Some(id) = found(Namespace::TVDB, Namespace::IMDB, imdb).await?
                && let Ok(n) = id.parse()
            {
                tracing::info!("crossRef: {label} - found tvdbId={id} via IMDB");
                set_external(st, m, p, n).await?;
                return Ok(Some(id));
            }
            if let Some(tmdb) = m
                .tmdb_id
                .filter(|t| *t != 0 && st.metadata.available(Namespace::TMDB))
            {
                let d = read_details(st, Namespace::TMDB, m.kind, &tmdb.to_string(), lang, prio)
                    .await?;
                if let Some(tvdb) = d.tvdb_id.filter(|t| *t != 0) {
                    tracing::info!("crossRef: {label} - found tvdbId={tvdb} via TMDB");
                    set_external(st, m, p, tvdb).await?;
                    return Ok(Some(tvdb.to_string()));
                }
            }
        }
        Namespace::TMDB => {
            if let Some(imdb) = imdb
                && let Some(id) = found(Namespace::TMDB, Namespace::IMDB, imdb).await?
                && let Ok(n) = id.parse()
            {
                tracing::info!("crossRef: {label} - found tmdbId={id} via IMDB");
                set_external(st, m, p, n).await?;
                return Ok(Some(id));
            }
            if let Some(tvdb) = m.tvdb_id.filter(|t| *t != 0)
                && let Some(id) = found(Namespace::TMDB, Namespace::TVDB, &tvdb.to_string()).await?
                && let Ok(n) = id.parse()
            {
                tracing::info!("crossRef: {label} - found tmdbId={id} via TVDB");
                set_external(st, m, p, n).await?;
                return Ok(Some(id));
            }
        }
        _ => {}
    }
    tracing::warn!(
        "crossRef: {label} - cross-reference failed for {}",
        p.as_str()
    );
    Ok(None)
}

/// A plugin's namespace, declared or not: its override is soft, the plugin may be gone.
fn is_plugin(pref: &str) -> bool {
    pref.contains(':')
}

async fn try_preferred(
    st: &AppState,
    m: &Row,
    pref: &str,
    origin: &str,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<Source>, AppError> {
    let label = m.label();
    tracing::info!("resolveProvider: {label} - {origin} prefers {pref}");
    let Some(p) = Namespace::parse(pref).filter(|p| st.metadata.available(*p)) else {
        tracing::warn!(
            "resolveProvider: {label} - {origin} preferred {pref} but not available (no API key?)"
        );
        return Ok(None);
    };
    Ok(external_id_for(st, m, p, lang, prio)
        .await?
        .map(|id| (p, id)))
}

/// `resolveProviderForMedia`: season override, media override (strict, but a plugin's falls through
/// when it cannot be read, rule 27), library preference (soft), then whichever id exists.
async fn resolve_provider(
    st: &AppState,
    m: &Row,
    lib: Option<&Lib>,
    lang: &Resolved,
    season_pref: Option<&str>,
    prio: Priority,
) -> Result<Source, AppError> {
    let label = m.label();
    if let Some(pref) = season_pref.filter(|p| !p.is_empty()) {
        if let Some(r) = try_preferred(st, m, pref, "season", lang, prio).await? {
            return Ok(r);
        }
        if !is_plugin(pref) {
            return Err(AppError::bad_request(format!(
                "Season override \"{pref}\" cannot be resolved for {label}: no matching external ID available (check API key + cross-reference)."
            )));
        }
    }
    if let Some(pref) = m.preferred.as_deref().filter(|p| !p.is_empty()) {
        if let Some(r) = try_preferred(st, m, pref, "media", lang, prio).await? {
            return Ok(r);
        }
        if !is_plugin(pref) {
            return Err(AppError::bad_request(format!(
                "Media override \"{pref}\" cannot be resolved for {label}: no matching external ID available."
            )));
        }
    }
    for pref in lib.map_or(&[][..], |l| for_kind(&l.preferred, m.kind)) {
        if let Some(r) = try_preferred(st, m, pref, "library", lang, prio).await? {
            return Ok(r);
        }
    }
    if let Some(l) = lib.filter(|l| !for_kind(&l.preferred, m.kind).is_empty()) {
        tracing::warn!(
            "resolveProvider: {label} - library preferred {} but no matching ID found, falling back",
            for_kind(&l.preferred, m.kind).join(", ")
        );
    }
    let id = |v: Option<i32>| v.filter(|i| *i != 0);
    if let Some(t) = id(m.tmdb_id).filter(|_| st.metadata.available(Namespace::TMDB)) {
        return Ok((Namespace::TMDB, t.to_string()));
    }
    if let Some(t) = id(m.tvdb_id).filter(|_| st.metadata.available(Namespace::TVDB)) {
        return Ok((Namespace::TVDB, t.to_string()));
    }
    if let Some(t) = id(m.tmdb_id) {
        return Ok((Namespace::TMDB, t.to_string()));
    }
    if m.imdb_id.as_deref().is_some_and(|i| !i.is_empty())
        && st.metadata.available(Namespace::TMDB)
        && let Some(ext) = external_id_for(st, m, Namespace::TMDB, lang, prio).await?
    {
        return Ok((Namespace::TMDB, ext));
    }
    for p in st
        .metadata
        .serving(m.kind)
        .into_iter()
        .filter(|p| p.core().is_none())
    {
        if let Some(ext) = external_id_for(st, m, p, lang, prio).await? {
            return Ok((p, ext));
        }
    }
    Err(AppError::bad_request(
        "No provider ID available for this media",
    ))
}

/// `fetchSingleSeason`: one season, asked of the provider alone and still picked by number
/// since a provider may ignore the filter.
async fn single_season(
    st: &AppState,
    (p, ext): &Source,
    number: i32,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<SeasonDetails>, AppError> {
    let Ok(n) = u32::try_from(number) else {
        return Ok(None);
    };
    let all = read_seasons(st, *p, ext, Some(n), lang, prio).await?;
    Ok(all.into_iter().find(|s| s.season_number == number))
}

/// Rule 56: the media provider's seasons, a season with its own override replaced by that provider's data
/// (the media-level data when the override cannot be resolved or has no such season).
async fn seasons_of(
    st: &AppState,
    m: &Row,
    lib: Option<&Lib>,
    lang: &Resolved,
    media: &Source,
    prio: Priority,
) -> Result<Vec<SeasonDetails>, AppError> {
    let mut seasons = read_seasons(st, media.0, &media.1, None, lang, prio).await?;
    let overridden: Vec<(i32, String)> = sqlx::query!(
        r#"SELECT "number" AS n, "preferredProvider" AS "pref!" FROM item_groups
           WHERE "mediaId" = $1 AND "preferredProvider" IS NOT NULL AND "preferredProvider" <> ''
           ORDER BY id"#,
        m.id
    )
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .filter(|r| r.pref != media.0.as_str())
    .map(|r| (r.n, r.pref))
    .collect();
    for (number, pref) in overridden {
        let resolved = match resolve_provider(st, m, lib, lang, Some(&pref), prio).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(
                    "refreshSeriesEpisodes: season S{number} override \"{pref}\" failed - {e}. Falling back to media-level data."
                );
                continue;
            }
        };
        let Some(data) = single_season(st, &resolved, number, lang, prio).await? else {
            tracing::warn!(
                "refreshSeriesEpisodes: season S{number} override \"{pref}\" returned no matching season (numbering mismatch?). Falling back to media-level data."
            );
            continue;
        };
        match seasons.iter_mut().find(|s| s.season_number == number) {
            Some(slot) => *slot = data,
            None => seasons.push(data),
        }
    }
    Ok(seasons)
}

/// The seasons TVDB lists for a media's TVDB id, in its library's language.
pub async fn tvdb_seasons(
    st: &AppState,
    media_id: i32,
    tvdb_id: i32,
    prio: Priority,
) -> Result<Vec<SeasonDetails>, AppError> {
    let m = load(st, media_id).await?;
    let lib = library(st, m.library_id).await?;
    let lang = language(st, lib.as_ref()).await?;
    read_seasons(st, Namespace::TVDB, &tvdb_id.to_string(), None, &lang, prio).await
}

/// Rescan and relink entry point: the seasons only, no details.
pub async fn seasons_for_media(
    st: &AppState,
    media_id: i32,
    prio: Priority,
) -> Result<Vec<SeasonDetails>, AppError> {
    let m = load(st, media_id).await?;
    let lib = library(st, m.library_id).await?;
    let lang = language(st, lib.as_ref()).await?;
    let media = resolve_provider(st, &m, lib.as_ref(), &lang, None, prio).await?;
    seasons_of(st, &m, lib.as_ref(), &lang, &media, prio).await
}

/// The media's provider and its record. An id the library's preferred provider no longer knows
/// (404) falls back to the resolution without that preference (rule 46).
async fn source_record(
    st: &AppState,
    m: &Row,
    lib: Option<&Lib>,
    lang: &Resolved,
    prio: Priority,
) -> Result<(Source, Map<String, Value>), AppError> {
    let media = resolve_provider(st, m, lib, lang, None, prio).await?;
    match read_record(st, media.0, m.kind, &media.1, lang, prio, true).await {
        Err(e) if e.status() == axum::http::StatusCode::NOT_FOUND => {
            let other = resolve_provider(st, m, None, lang, None, prio).await?;
            if other == media {
                return Err(e);
            }
            tracing::warn!(
                "refreshMetadata: {} - {} {} not found, falling back to {} {}",
                m.label(),
                media.0.as_str(),
                media.1,
                other.0.as_str(),
                other.1
            );
            let record = read_record(st, other.0, m.kind, &other.1, lang, prio, true).await?;
            Ok((other, record))
        }
        r => Ok((media, r?)),
    }
}

/// `refreshMetadata` reads (rule 53): details from the resolved provider, seasons for a series.
pub async fn for_media(st: &AppState, media_id: i32, prio: Priority) -> Result<Found, AppError> {
    let m = load(st, media_id).await?;
    let lib = library(st, m.library_id).await?;
    let lang = language(st, lib.as_ref()).await?;
    let (media, record) = source_record(st, &m, lib.as_ref(), &lang, prio).await?;
    tracing::info!(
        "refreshMetadata: \"{}\" using provider={} externalId={}",
        m.title,
        media.0.as_str(),
        media.1
    );
    let locked = locked_fields(&st.db, m.id).await?;
    let mut records = vec![(media.0, record)];
    let files = crate::ingest::record::file_records(st, m.id).await;
    records.extend(files.into_iter().map(|r| (Namespace::FILE, r)));
    let (details, provenance) = merged(m.kind, &records, media.0, &locked);
    let seasons = if m.kind.has_seasons() {
        seasons_of(st, &m, lib.as_ref(), &lang, &media, prio).await?
    } else {
        vec![]
    };
    Ok(Found {
        provider: media,
        details,
        seasons,
        locked,
        provenance,
        region: lang.region,
    })
}

/// What the ratings backfill reads of a media's provider record.
pub struct Certified {
    /// The record has a `certifications` key (a provider that delivers them), whatever it holds.
    pub carried: bool,
    /// The provider, label and minimum age of the entry for the media's metadata region.
    pub rating: Option<(Namespace, String, Option<i16>)>,
}

/// The certification a media's provider lists (the ratings backfill): one record read, no seasons.
pub async fn certification(
    st: &AppState,
    media_id: i32,
    prio: Priority,
) -> Result<Certified, AppError> {
    let m = load(st, media_id).await?;
    let lib = library(st, m.library_id).await?;
    let lang = language(st, lib.as_ref()).await?;
    let (media, record) = source_record(st, &m, lib.as_ref(), &lang, prio).await?;
    let carried = record.contains_key("certifications");
    let rating = Details::from_value(&Value::Object(record))
        .content_rating(&lang.region)
        .map(|(value, age)| (media.0, value, age));
    Ok(Certified { carried, rating })
}

/// Rule 55: the episode as its season's provider lists it; `None` when the provider has no such episode.
pub async fn episode(
    st: &AppState,
    episode_id: i32,
    prio: Priority,
) -> Result<Option<EpisodeDetails>, AppError> {
    let row = sqlx::query!(
        r#"SELECT e."number" AS "number!", s."number" AS season, s."preferredProvider" AS pref,
                  s."mediaId" AS "media_id!"
           FROM items e JOIN item_groups s ON s.id = e."groupId" WHERE e.id = $1"#,
        episode_id
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Episode #{episode_id} not found")))?;
    let m = load(st, row.media_id).await?;
    let lib = library(st, m.library_id).await?;
    let lang = language(st, lib.as_ref()).await?;
    let resolved = resolve_provider(st, &m, lib.as_ref(), &lang, row.pref.as_deref(), prio).await?;
    let season = single_season(st, &resolved, row.season, &lang, prio).await?;
    Ok(season.and_then(|s| {
        s.episodes
            .into_iter()
            .find(|e| e.episode_number == row.number)
    }))
}
