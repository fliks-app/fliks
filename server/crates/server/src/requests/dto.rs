//! Bodies and queries (`requests.md` routes table, rules 28-30): class-validator-shaped messages, 4.x coercions.
use crate::http::{
    AppError,
    validate::{Check, int_param, int4, object},
};
use crate::metadata::books::{ANCHOR, work_id};
use fliks_domain::{
    external_id::{MAX_NUMERIC_ID, Namespace, Namespaces},
    language::parse_language_code,
    media::{
        family::Family,
        kind::MediaKind,
        query::js_number,
        wants::{PROFILE_REQUIRED, WantSpec, parse_wants, parse_wants_profiled},
    },
};
use serde_json::{Map, Value, json};

pub(crate) type Res<T> = Result<T, AppError>;

pub const STATUSES: [&str; 7] = [
    "pending",
    "approved",
    "declined",
    "processing",
    "available",
    "failed",
    "removed",
];
pub const KINDS: [&str; 2] = ["add", "delete"];

/// An optional field: absent, explicit `null` or a value (`PATCH` keeps absent, clears `null`).
#[derive(Debug, PartialEq)]
pub enum Field<T> {
    Absent,
    Null,
    Val(T),
}

impl<T: Copy> Field<T> {
    /// A value or `null` as `Some`, absent as `None`.
    pub fn touched(&self) -> Option<Option<T>> {
        match self {
            Self::Absent => None,
            Self::Null => Some(None),
            Self::Val(v) => Some(Some(*v)),
        }
    }
    pub fn value(&self) -> Option<T> {
        self.touched().flatten()
    }
}

/// `monitorNewSeasons`: a boolean or `null`, on a series request only (rule 33).
fn opt_bool_series(c: &mut Check, series: bool) -> Field<bool> {
    let f = match c.o.get("monitorNewSeasons") {
        None => return Field::Absent,
        Some(Value::Null) => Field::Null,
        Some(Value::Bool(b)) => Field::Val(*b),
        Some(_) => {
            c.err("monitorNewSeasons", "must be a boolean value");
            return Field::Absent;
        }
    };
    if !series {
        c.errs
            .push("monitorNewSeasons applies to a series request".into());
    }
    f
}

/// An optional integer field: absent, `null` or a value.
fn opt_int(c: &mut Check, key: &str, coerced: bool, min: Option<i32>) -> Field<i32> {
    match c.o.get(key) {
        None => Field::Absent,
        Some(Value::Null) => Field::Null,
        Some(v) => c
            .int(key, v, coerced, min, None)
            .map_or(Field::Absent, Field::Val),
    }
}

#[derive(Debug)]
pub struct CreateRequest {
    pub media_type: MediaKind,
    pub delete: bool,
    pub key: super::TitleKey,
    pub title: String,
    pub seasons: Option<Vec<i64>>,
    pub wants: Option<Vec<WantSpec>>,
    /// MusicBrainz recording ids of an album request scoped to some tracks; `None` is the whole album.
    pub recordings: Option<Vec<String>>,
    pub quality_profile_id: Option<i32>,
    pub language_profile_id: Option<i32>,
    pub library_id: Option<i32>,
    pub folder_id: Option<i32>,
    pub monitor_new_seasons: Option<bool>,
    /// The work ids of a series request (`requests.md` rule 58), as sent.
    pub volumes: Option<Vec<String>>,
}

/// The most volumes one series request takes.
pub const MAX_VOLUMES: usize = 200;

impl CreateRequest {
    pub fn key(&self) -> super::TitleKey {
        self.key.clone()
    }
}

const VIDEO_KEYS: [&str; 12] = [
    "mediaType",
    "kind",
    "tmdbId",
    "provider",
    "externalId",
    "title",
    "seasons",
    "qualityProfileId",
    "languageProfileId",
    "libraryId",
    "folderId",
    "monitorNewSeasons",
];
/// A book is an Open Library work asked per edition (`wants`), with no profile of its own.
const BOOK_KEYS: [&str; 10] = [
    "mediaType",
    "kind",
    "provider",
    "externalId",
    "title",
    "wants",
    "libraryId",
    "folderId",
    "volumes",
    "monitorNewSeasons",
];

const ALBUM_KEYS: [&str; 8] = [
    "mediaType",
    "kind",
    "externalId",
    "title",
    "wants",
    "recordings",
    "libraryId",
    "folderId",
];

pub fn create_request(known: &Namespaces, v: Value, can_choose: bool) -> Res<CreateRequest> {
    let o = object(v);
    let work_kind = o
        .get("mediaType")
        .and_then(Value::as_str)
        .and_then(MediaKind::parse)
        .filter(|k| matches!(k, MediaKind::Book | MediaKind::Album));
    let book = work_kind.is_some();
    let keys: &[&str] = match work_kind {
        Some(MediaKind::Album) => &ALBUM_KEYS,
        Some(_) => &BOOK_KEYS,
        None => &VIDEO_KEYS,
    };
    let mut c = Check::new(&o, keys, "");
    let media_type = c.kind("mediaType", false);
    let kind = c.one_of("kind", &KINDS, true);
    let delete = kind.as_deref() == Some("delete");
    let key = match media_type {
        Some(m) if book => book_key(known, &mut c, &o, m),
        Some(m) if !m.is_video() => {
            c.err(
                "mediaType",
                "must be one of the following values: movie, series, book, album",
            );
            None
        }
        Some(m) => video_key(known, &mut c, &o, m),
        None => {
            video_key(known, &mut c, &o, MediaKind::Movie);
            None
        }
    };
    if !o.get("title").is_some_and(Value::is_string) {
        c.err("title", "must be a string");
    }
    for key in ["wants", "recordings"] {
        if book && delete && o.contains_key(key) {
            c.errs.push(format!("property {key} should not exist"));
        }
    }
    let wants = match o.get("wants") {
        Some(w) if book && !delete => {
            match parse_wants_profiled(w, work_kind.unwrap_or(MediaKind::Book)) {
                Ok(w) => Some(w),
                Err(m) if m == PROFILE_REQUIRED => {
                    c.errs.push(m);
                    None
                }
                Err(m) => {
                    c.err("wants", &m);
                    None
                }
            }
        }
        None if book && !delete => {
            c.err("wants", "must be an array");
            None
        }
        _ => None,
    };
    let recordings = if work_kind == Some(MediaKind::Album) && !delete {
        album_recordings(&mut c)
    } else {
        None
    };
    let seasons = if book {
        None
    } else {
        c.int_array("seasons", true)
    };
    let (quality, language) = if book {
        (Field::Absent, Field::Absent)
    } else {
        (
            opt_int(&mut c, "qualityProfileId", true, Some(1)),
            opt_int(&mut c, "languageProfileId", true, None),
        )
    };
    let video = media_type.is_some_and(MediaKind::is_video);
    if video && !delete && can_choose && o.get("qualityProfileId").is_none_or(Value::is_null) {
        c.errs.push(PROFILE_REQUIRED.into());
    }
    let library = opt_int(&mut c, "libraryId", true, None);
    let folder = opt_int(&mut c, "folderId", true, None);
    let volumes = match book && !delete {
        true => volume_ids(&mut c),
        false => None,
    };
    let follow_new = match book {
        true => opt_bool_series(&mut c, volumes.is_some()),
        false => opt_bool_series(&mut c, media_type == Some(MediaKind::Series)),
    };
    let title = o
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let (Some(media_type), Some(key)) = (media_type, key) else {
        return Err(AppError::bad_request(c.errs));
    };
    c.finish(CreateRequest {
        media_type,
        delete,
        key,
        title,
        seasons,
        wants,
        recordings,
        quality_profile_id: quality.value(),
        language_profile_id: language.value(),
        library_id: library.value(),
        folder_id: folder.value(),
        monitor_new_seasons: follow_new.value().filter(|_| !delete),
        volumes,
    })
}

/// `volumes` of a series request: 1 to `MAX_VOLUMES` distinct non-empty ids.
fn volume_ids(c: &mut Check) -> Option<Vec<String>> {
    let ids = c.text_array(
        "volumes",
        |v| Some(v.trim().to_owned()).filter(|v| !v.is_empty()),
        "a work id",
    )?;
    let mut distinct = ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if ids.is_empty() || distinct.len() != ids.len() {
        c.err("volumes", "must contain at least one distinct work id");
        return None;
    }
    if ids.len() > MAX_VOLUMES {
        c.err(
            "volumes",
            &format!("must contain no more than {MAX_VOLUMES} work ids"),
        );
        return None;
    }
    Some(ids)
}

/// `recordings` of an album request: MusicBrainz recording ids, at least one, no duplicate.
fn album_recordings(c: &mut Check) -> Option<Vec<String>> {
    let ids = c.text_array(
        "recordings",
        |v| Namespace::MUSICBRAINZ.core()?.normalize(v),
        "a MusicBrainz recording id",
    )?;
    let mut distinct = ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if ids.is_empty() || distinct.len() != ids.len() {
        c.err("recordings", "must contain at least one distinct recording");
        return None;
    }
    Some(ids)
}

/// A video title: `tmdbId`, or the `provider` and `externalId` of a search result, never both.
fn video_key(
    known: &Namespaces,
    c: &mut Check,
    o: &Map<String, Value>,
    media_type: MediaKind,
) -> Option<super::TitleKey> {
    if !o.contains_key("provider") && !o.contains_key("externalId") {
        return tmdb_key(c, o, media_type);
    }
    if o.contains_key("tmdbId") {
        c.err(
            "tmdbId",
            "must not be combined with provider and externalId",
        );
        return None;
    }
    let text = |k: &str| o.get(k).and_then(Value::as_str);
    match (text("provider"), text("externalId")) {
        (Some(p), Some(id)) => match provider_key(known, media_type, p, id) {
            Ok(k) => Some(k),
            Err(m) => {
                c.err("provider", &m);
                None
            }
        },
        (p, e) => {
            if p.is_none() {
                c.err("provider", "must be a string");
            }
            if e.is_none() {
                c.err("externalId", "must be a string");
            }
            None
        }
    }
}

/// A video title of a provider that serves video: TMDB and TVDB ids are canonical integers, a plugin
/// namespace's id is in its own normal form.
fn provider_key(
    known: &Namespaces,
    media_type: MediaKind,
    provider: &str,
    id: &str,
) -> Result<super::TitleKey, String> {
    let p = known
        .parse(provider)
        .filter(|p| p.core().is_none() || *p == Namespace::TMDB || *p == Namespace::TVDB)
        .ok_or_else(|| format!("Unknown provider: {provider}"))?;
    let external_id = match p.core() {
        Some(_) => id
            .trim()
            .parse::<i32>()
            .ok()
            .filter(|n| (1..=MAX_NUMERIC_ID).contains(n))
            .map(|n| n.to_string()),
        None => known.normalize(p, id),
    }
    .ok_or_else(|| format!("Invalid id for provider: {provider}"))?;
    Ok(super::TitleKey {
        media_type,
        provider: p,
        external_id,
    })
}

fn tmdb_key(
    c: &mut Check,
    o: &Map<String, Value>,
    media_type: MediaKind,
) -> Option<super::TitleKey> {
    // `media_external_ids` and `requests` hold nine digits at most
    let tmdb_id = match o.get("tmdbId") {
        Some(v)
            if v.as_f64()
                .is_some_and(|n| n.fract() == 0.0 && n > f64::from(MAX_NUMERIC_ID)) =>
        {
            c.err(
                "tmdbId",
                &format!("must not be greater than {MAX_NUMERIC_ID}"),
            );
            None
        }
        v => c.int("tmdbId", v.unwrap_or(&Value::Null), false, Some(1), None),
    };
    tmdb_id.map(|t| super::TitleKey::tmdb(media_type, t))
}

fn book_key(
    known: &Namespaces,
    c: &mut Check,
    o: &Map<String, Value>,
    media_type: MediaKind,
) -> Option<super::TitleKey> {
    if media_type == MediaKind::Album {
        let id = o
            .get("externalId")
            .and_then(Value::as_str)
            .and_then(|v| Namespace::MUSICBRAINZ.core()?.normalize(v));
        if id.is_none() {
            c.err("externalId", "must be a MusicBrainz release group id");
        }
        return id.map(|external_id| super::TitleKey {
            media_type,
            provider: Namespace::MUSICBRAINZ,
            external_id,
        });
    }
    let (provider, external_id) = book_ref(known, o.get("provider"), o.get("externalId"));
    match (provider, external_id) {
        (Ok(provider), Ok(external_id)) => Some(super::TitleKey {
            media_type,
            provider,
            external_id,
        }),
        (p, e) => {
            if let Err(m) = p {
                c.err("provider", &m);
            }
            if let Err(m) = e {
                c.err("externalId", &m);
            }
            None
        }
    }
}

/// The namespace and id a book is asked by: Open Library work ids by default, else a known namespace's own form.
fn book_ref(
    known: &Namespaces,
    provider: Option<&Value>,
    id: Option<&Value>,
) -> (Result<Namespace, String>, Result<String, String>) {
    let ns = match provider {
        None | Some(Value::Null) => Ok(ANCHOR),
        Some(Value::String(p)) => known
            .parse(p)
            .ok_or_else(|| format!("Unknown provider: {p}")),
        Some(_) => Err("must be a string".into()),
    };
    let id = id.and_then(Value::as_str);
    let id = match (&ns, id) {
        (Ok(n), Some(v)) if *n == ANCHOR => {
            work_id(v).ok_or_else(|| "must be an Open Library work id".to_owned())
        }
        (Ok(n), Some(v)) => known
            .normalize(*n, v)
            .ok_or_else(|| format!("must be a {n} id")),
        (_, None) => Err("must be a string".into()),
        (Err(_), Some(_)) => Err("needs a known provider".into()),
    };
    (ns, id)
}

#[derive(Debug)]
pub struct UpdateRequest {
    pub quality_profile_id: Field<i32>,
    pub language_profile_id: Field<i32>,
    pub library_id: Field<i32>,
    pub wants: Option<Vec<WantSpec>>,
    pub monitor_new_seasons: Field<bool>,
}

/// The kind of the row decides where `monitorNewSeasons` is allowed, so the flow checks it.
pub fn update_request(v: Value) -> Res<UpdateRequest> {
    let o = object(v);
    let mut c = Check::new(
        &o,
        &[
            "qualityProfileId",
            "languageProfileId",
            "libraryId",
            "wants",
            "monitorNewSeasons",
        ],
        "",
    );
    let wants = o
        .get("wants")
        .and_then(|w| match parse_wants(w, MediaKind::Book) {
            Ok(w) => Some(w),
            Err(m) => {
                c.err("wants", &m);
                None
            }
        });
    let u = UpdateRequest {
        wants,
        quality_profile_id: opt_int(&mut c, "qualityProfileId", true, None),
        language_profile_id: opt_int(&mut c, "languageProfileId", true, None),
        library_id: opt_int(&mut c, "libraryId", true, None),
        monitor_new_seasons: opt_bool_series(&mut c, true),
    };
    c.finish(u)
}

/// An approval's body: `wholeAlbum` widens a track request to the whole album, the rest edits the row (rule 23).
#[derive(Default)]
pub struct Approve {
    pub whole: bool,
    pub edits: super::db::Edits,
}

/// The row's kind decides where `monitorNewSeasons` and the profiles are allowed, so the flow checks it.
pub fn approve(v: Value) -> Res<Approve> {
    let o = object(v);
    let mut c = Check::new(
        &o,
        &[
            "wholeAlbum",
            "qualityProfileId",
            "languageProfileId",
            "libraryId",
            "folderId",
            "monitorNewSeasons",
        ],
        "",
    );
    let whole = match c.get("wholeAlbum") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            c.err("wholeAlbum", "must be a boolean value");
            false
        }
    };
    let edits = super::db::Edits {
        quality_profile_id: opt_int(&mut c, "qualityProfileId", true, Some(1)).value(),
        language_profile_id: opt_int(&mut c, "languageProfileId", true, Some(1)).value(),
        library_id: opt_int(&mut c, "libraryId", true, Some(1)).value(),
        folder_id: opt_int(&mut c, "folderId", true, Some(1)).value(),
        monitor_new_seasons: opt_bool_series(&mut c, true).value(),
    };
    c.finish(Approve { whole, edits })
}

/// `reason` of a decline: `@IsOptional @IsString @MaxLength(2000)`.
pub fn decline(v: Value) -> Res<Option<String>> {
    let o = object(v);
    let mut c = Check::new(&o, &["reason"], "");
    let reason = c.get("reason").and_then(|r| match r.as_str() {
        Some(s) if s.chars().count() <= 2000 => Some(s.to_owned()),
        Some(_) => {
            c.err("reason", "must be shorter than or equal to 2000 characters");
            None
        }
        None => {
            c.err("reason", "must be shorter than or equal to 2000 characters");
            c.err("reason", "must be a string");
            None
        }
    });
    c.finish(reason)
}

/// `message` of a comment: `@IsString @MinLength(1)`.
pub fn comment(v: Value) -> Res<String> {
    let o = object(v);
    let mut c = Check::new(&o, &["message"], "");
    let m = match o.get("message") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::String(_)) => {
            c.err("message", "must be longer than or equal to 1 characters");
            String::new()
        }
        _ => {
            c.err("message", "must be longer than or equal to 1 characters");
            c.err("message", "must be a string");
            String::new()
        }
    };
    c.finish(m)
}

#[derive(Debug, Default)]
pub struct List {
    pub status: Option<String>,
    pub kind: Option<String>,
    pub user_id: Option<i32>,
    pub title: Option<(String, String)>,
    pub media_type: Option<MediaKind>,
    pub page: i64,
    pub limit: i64,
}

/// `ListRequestsDto`: a repeated key is an array, which every validator rejects.
pub fn list(q: &[(String, String)]) -> Res<List> {
    const KNOWN: [&str; 9] = [
        "status",
        "kind",
        "userId",
        "tmdbId",
        "provider",
        "externalId",
        "mediaType",
        "page",
        "limit",
    ];
    let mut errs: Vec<String> = vec![];
    for (k, _) in q {
        let msg = format!("property {k} should not exist");
        if !KNOWN.contains(&k.as_str()) && !errs.contains(&msg) {
            errs.push(msg);
        }
    }
    let all = |k: &str| {
        q.iter()
            .filter(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
    };
    let mut text = |k: &str, allowed: &[&str]| -> Option<String> {
        match all(k).as_slice() {
            [] => None,
            [v] if allowed.contains(v) => Some((*v).to_owned()),
            _ => {
                errs.push(format!(
                    "{k} must be one of the following values: {}",
                    allowed.join(", ")
                ));
                None
            }
        }
    };
    let status = text("status", &STATUSES);
    let kind = text("kind", &KINDS);
    let media_type = text("mediaType", &MediaKind::NAMES).and_then(|m| MediaKind::parse(&m));
    let mut int = |k: &str, min: Option<i32>, max: Option<i32>| -> Option<i32> {
        let one = match all(k).as_slice() {
            [] => return None,
            [v] => js_number(v),
            _ => None,
        };
        if let Some(m) = max
            && one.is_none_or(|n| n > f64::from(m))
        {
            errs.push(format!("{k} must not be greater than {m}"));
        }
        if let Some(m) = min
            && one.is_none_or(|n| n < f64::from(m))
        {
            errs.push(format!("{k} must not be less than {m}"));
        }
        match one.and_then(int4) {
            Some(i) => Some(i),
            None => {
                errs.push(format!("{k} must be an integer number"));
                None
            }
        }
    };
    let user_id = int("userId", None, None);
    let tmdb_id = int("tmdbId", None, None).filter(|t| *t != 0);
    let page = int("page", Some(1), None);
    let limit = int("limit", Some(1), Some(500));
    if tmdb_id.is_some() && !all("provider").is_empty() {
        errs.push("tmdbId must not be combined with provider and externalId".into());
    }
    let pair = match (all("provider").as_slice(), all("externalId").as_slice()) {
        ([p], [e]) => Some(((*p).to_owned(), (*e).to_owned())),
        ([], []) => None,
        _ => {
            errs.push("provider and externalId must be given once, together".into());
            None
        }
    };
    let title = tmdb_id
        .map(|t| (Namespace::TMDB.as_str().to_owned(), t.to_string()))
        .or(pair);
    if !errs.is_empty() {
        return Err(AppError::bad_request(errs));
    }
    Ok(List {
        status,
        kind,
        user_id,
        title,
        media_type,
        page: i64::from(page.unwrap_or(1)),
        limit: i64::from(limit.unwrap_or(25)),
    })
}

/// The title `title-state` asks about: `tmdbId` of a video kind (canonical integer) or `externalId` of a book.
pub fn title_state(known: &Namespaces, q: &[(String, String)]) -> Res<super::TitleKey> {
    let one = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    if one("mediaType") == Some(MediaKind::Album.as_str()) {
        let id = one("externalId")
            .and_then(|v| Namespace::MUSICBRAINZ.core()?.normalize(v))
            .ok_or_else(|| {
                AppError::bad_request(vec!["externalId must be a MusicBrainz release group id"])
            })?;
        return Ok(super::TitleKey {
            media_type: MediaKind::Album,
            provider: Namespace::MUSICBRAINZ,
            external_id: id,
        });
    }
    if one("mediaType") == Some(MediaKind::Book.as_str()) {
        let (provider, id) = book_ref(
            known,
            one("provider").map(|p| Value::String(p.into())).as_ref(),
            one("externalId").map(|p| Value::String(p.into())).as_ref(),
        );
        return match (provider, id) {
            (Ok(provider), Ok(external_id)) => Ok(super::TitleKey {
                media_type: MediaKind::Book,
                provider,
                external_id,
            }),
            (p, e) => Err(AppError::bad_request(
                p.err()
                    .map(|m| format!("provider {m}"))
                    .into_iter()
                    .chain(e.err().map(|m| format!("externalId {m}")))
                    .collect::<Vec<_>>(),
            )),
        };
    }
    let video = one("mediaType")
        .and_then(MediaKind::parse)
        .filter(|m| m.is_video());
    let bad_type = || {
        AppError::bad_request(vec![
            "mediaType must be one of the following values: movie, series, book, album",
        ])
    };
    if let (Some(p), Some(e)) = (one("provider"), one("externalId")) {
        if one("tmdbId").is_some() {
            return Err(AppError::bad_request(vec![
                "tmdbId must not be combined with provider and externalId",
            ]));
        }
        let m = video.ok_or_else(bad_type)?;
        return provider_key(known, m, p, e)
            .map_err(|m| AppError::bad_request(vec![format!("provider {m}")]));
    }
    let tmdb =
        int_param(one("tmdbId").ok_or_else(|| {
            AppError::bad_request("Validation failed (numeric string is expected)")
        })?)?;
    video
        .map(|m| super::TitleKey::tmdb(m, tmdb))
        .ok_or_else(bad_type)
}

#[derive(Debug)]
pub struct Rule {
    pub name: String,
    pub enabled: bool,
    pub criteria: Value,
}

/// `CreateAutoApprovalRuleDto` (rule 30); criteria keys of rule 28, nulls kept as 4.x stored them.
pub fn rule(v: Value) -> Res<Rule> {
    let o = object(v);
    let mut c = Check::new(&o, &["name", "enabled", "criteria"], "");
    let name = o.get("name").map(|n| match n {
        Value::String(s) => Value::String(s.trim().to_owned()),
        other => other.clone(),
    });
    let name = match name {
        Some(Value::String(s)) if !s.is_empty() => s,
        Some(Value::String(_)) | None | Some(Value::Null) => {
            c.err("name", "should not be empty");
            if !o.get("name").is_some_and(Value::is_string) {
                c.err("name", "must be a string");
            }
            String::new()
        }
        Some(_) => {
            c.err("name", "must be a string");
            String::new()
        }
    };
    let enabled = match o.get("enabled") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            c.err("enabled", "must be a boolean value");
            true
        }
    };
    let criteria = match o.get("criteria") {
        Some(Value::Object(k)) => criteria(k, &mut c.errs),
        None | Some(Value::Null) => {
            c.err("criteria", "should not be null or undefined");
            if o.contains_key("criteria") {
                c.err(
                    "criteria",
                    "nested property criteria must be either object or array",
                );
            }
            json!({})
        }
        Some(_) => {
            c.err(
                "criteria",
                "nested property criteria must be either object or array",
            );
            json!({})
        }
    };
    c.finish(Rule {
        name,
        enabled,
        criteria,
    })
}

const CRITERIA_KEYS: [&str; 11] = [
    "families",
    "languages",
    "userIds",
    "roleIds",
    "mediaType",
    "libraryIds",
    "genreIds",
    "excludedGenreIds",
    "maxSeasons",
    "yearFrom",
    "yearTo",
];

fn criteria(k: &Map<String, Value>, errs: &mut Vec<String>) -> Value {
    let mut c = Check::new(k, &CRITERIA_KEYS, "criteria.");
    let mut out = Map::new();
    for key in CRITERIA_KEYS {
        match (key, k.get(key)) {
            (_, None) => {}
            (_, Some(Value::Null)) => {
                out.insert(key.into(), Value::Null);
            }
            ("mediaType", Some(_)) => {
                if let Some(m) = c.one_of(key, &MediaKind::NAMES, true) {
                    out.insert(key.into(), m.into());
                }
            }
            ("families", Some(_)) => {
                let family = |s: &str| Family::parse(s).map(|f| f.as_str().to_owned());
                if let Some(f) = c.text_array(key, family, "a media family") {
                    out.insert(key.into(), json!(f));
                }
            }
            ("languages", Some(_)) => {
                if let Some(l) = c.text_array(key, parse_language_code, "a language code") {
                    out.insert(key.into(), json!(l));
                }
            }
            ("maxSeasons", Some(v)) => {
                if let Some(i) = c.int(key, v, false, Some(1), None) {
                    out.insert(key.into(), i.into());
                }
            }
            ("yearFrom" | "yearTo", Some(v)) => {
                if let Some(i) = c.int(key, v, false, Some(1900), Some(2200)) {
                    out.insert(key.into(), i.into());
                }
            }
            (_, Some(_)) => {
                if let Some(a) = c.int_array(key, false) {
                    out.insert(key.into(), json!(a));
                }
            }
        }
    }
    errs.extend(c.errs);
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msgs(r: Res<impl std::fmt::Debug>) -> Value {
        use axum::response::IntoResponse;
        let e = r.expect_err("accepted");
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let body: Value = rt.block_on(async {
            let b = axum::body::to_bytes(e.into_response().into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice(&b).unwrap()
        });
        body["message"].clone()
    }

    #[test]
    fn an_album_is_requested_by_its_release_group() {
        let ok = create_request(
            &Namespaces::default(),
            json!({
                "mediaType": "album", "title": "Salt Meadows",
                "externalId": "11111111-1111-1111-1111-111111111111",
                "wants": [{"family": "audio", "qualityProfileId": 1}]
            }),
            true,
        )
        .unwrap();
        assert_eq!(ok.media_type, MediaKind::Album);
        assert_eq!(ok.key.provider, Namespace::MUSICBRAINZ);
        assert_eq!(ok.wants.unwrap().len(), 1);
        let bad = msgs(create_request(
            &Namespaces::default(),
            json!({"mediaType": "album", "title": "t", "externalId": "tt1", "wants": [{"family": "audio", "qualityProfileId": 1}]}),
            true,
        ));
        assert_eq!(
            bad,
            json!(["externalId must be a MusicBrainz release group id"])
        );
    }

    #[test]
    fn a_comic_cannot_be_requested() {
        let m = msgs(create_request(
            &Namespaces::default(),
            json!({"mediaType": "comic", "tmdbId": 1, "title": "t"}),
            true,
        ));
        assert_eq!(
            m,
            json!(["mediaType must be one of the following values: movie, series, book, album"])
        );
    }

    #[test]
    fn create_messages_follow_nest() {
        assert_eq!(
            msgs(create_request(
                &Namespaces::default(),
                json!({"qualityProfileId": 1}),
                true
            )),
            json!([
                "mediaType must be one of the following values: movie, series, book, comic, album, podcast",
                "tmdbId must not be less than 1",
                "tmdbId must be an integer number",
                "title must be a string"
            ])
        );
        assert_eq!(
            msgs(create_request(
                &Namespaces::default(),
                json!({"mediaType":"movie","tmdbId":"5","title":"t","extra":1,"qualityProfileId":1}),
                true
            )),
            json!([
                "property extra should not exist",
                "tmdbId must not be less than 1",
                "tmdbId must be an integer number"
            ])
        );
    }

    #[test]
    fn a_video_request_needs_a_quality_profile() {
        for body in [
            json!({"mediaType":"movie","tmdbId":5,"title":"t"}),
            json!({"mediaType":"movie","tmdbId":5,"title":"t","qualityProfileId":null}),
        ] {
            assert_eq!(
                msgs(create_request(&Namespaces::default(), body, true)),
                json!(["A quality profile is required"])
            );
        }
        let zero = json!({"mediaType":"movie","tmdbId":5,"title":"t","qualityProfileId":0});
        assert_eq!(
            msgs(create_request(&Namespaces::default(), zero, true)),
            json!(["qualityProfileId must not be less than 1"])
        );
        let del = json!({"mediaType":"movie","kind":"delete","tmdbId":5,"title":"t"});
        assert!(create_request(&Namespaces::default(), del, true).is_ok());
        let member = json!({"mediaType":"movie","tmdbId":5,"title":"t"});
        assert!(create_request(&Namespaces::default(), member, false).is_ok());
    }

    #[test]
    fn create_coerces_numeric_strings_and_keeps_null_as_absent() {
        let c = create_request(
            &Namespaces::default(),
            json!({
                "mediaType":"series","tmdbId":7,"title":"","seasons":["2",3],
                "libraryId":"4","qualityProfileId":"3","languageProfileId":null
            }),
            true,
        )
        .unwrap();
        assert_eq!(c.seasons, Some(vec![2, 3]));
        assert_eq!(
            (c.library_id, c.quality_profile_id, c.language_profile_id),
            (Some(4), Some(3), None)
        );
    }

    #[test]
    fn a_video_names_its_title_by_tmdb_id_or_by_provider_and_id() {
        let by = create_request(
            &Namespaces::default(),
            json!({
                "mediaType":"series","provider":"tvdb","externalId":"81189","title":"t","qualityProfileId":1
            }), true,
        )
        .unwrap();
        assert_eq!(by.key.provider, Namespace::TVDB);
        assert_eq!(by.key.external_id, "81189");
        let both = json!({
            "mediaType":"movie","tmdbId":5,"provider":"tmdb","externalId":"5","title":"t","qualityProfileId":1
        });
        assert_eq!(
            msgs(create_request(&Namespaces::default(), both, true)),
            json!(["tmdbId must not be combined with provider and externalId"])
        );
        let bad = |p: &str, e: &str| {
            msgs(create_request(
                &Namespaces::default(),
                json!({"mediaType":"movie","provider":p,"externalId":e,"title":"t","qualityProfileId":1}),
                true,
            ))
        };
        assert_eq!(bad("nope", "1"), json!(["provider Unknown provider: nope"]));
        assert_eq!(
            bad("tmdb", "007x"),
            json!(["provider Invalid id for provider: tmdb"])
        );
        assert_eq!(
            bad("openlibrary", "1"),
            json!(["provider Unknown provider: openlibrary"])
        );
    }

    #[test]
    fn title_state_and_list_take_either_key() {
        let q = |s: &[(&str, &str)]| -> Vec<(String, String)> {
            s.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
        };
        let k = title_state(
            &Namespaces::default(),
            &q(&[
                ("mediaType", "movie"),
                ("provider", "tmdb"),
                ("externalId", "9"),
            ]),
        )
        .unwrap();
        assert_eq!(k, super::super::TitleKey::tmdb(MediaKind::Movie, 9));
        let l = list(&q(&[("tmdbId", "9")])).unwrap();
        assert_eq!(l.title, Some(("tmdb".into(), "9".into())));
        let l = list(&q(&[("provider", "tvdb"), ("externalId", "3")])).unwrap();
        assert_eq!(l.title, Some(("tvdb".into(), "3".into())));
        assert!(list(&q(&[("provider", "tvdb")])).is_err());
    }

    #[test]
    fn a_plugin_provider_is_known_once_declared() {
        let q = [
            ("mediaType", "movie"),
            ("provider", "org.x:aid"),
            ("externalId", " 7 "),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()));
        let mut known = Namespaces::default();
        assert_eq!(
            msgs(title_state(&known, &q)),
            json!(["provider Unknown provider: org.x:aid"])
        );
        known.declare("org.x:aid", "Aid", "^[1-9][0-9]*$", "preserve");
        let k = title_state(&known, &q).unwrap();
        assert_eq!(
            (k.provider.as_str(), k.external_id.as_str()),
            ("org.x:aid", "7")
        );
    }

    #[test]
    fn update_takes_the_audio_wants_of_an_album_request() {
        let u = update_request(json!({"wants":[{"family":"audio","language":"fr"}]})).unwrap();
        assert_eq!(u.wants.unwrap()[0].language.as_deref(), Some("fr"));
    }

    #[test]
    fn update_tells_null_from_absent() {
        let u = update_request(json!({"libraryId":null,"qualityProfileId":"7"})).unwrap();
        assert_eq!(u.library_id, Field::Null);
        assert_eq!(u.quality_profile_id, Field::Val(7));
        assert_eq!(u.language_profile_id, Field::Absent);
    }

    #[test]
    fn list_defaults_and_bounds() {
        let q = |s: &[(&str, &str)]| -> Vec<(String, String)> {
            s.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
        };
        let l = list(&q(&[("status", "pending")])).unwrap();
        assert_eq!((l.page, l.limit), (1, 25));
        assert_eq!(
            msgs(list(&q(&[
                ("page", "0"),
                ("limit", "501"),
                ("foo", "1"),
                ("userId", "x")
            ]))),
            json!([
                "property foo should not exist",
                "userId must be an integer number",
                "page must not be less than 1",
                "limit must not be greater than 500"
            ])
        );
    }

    #[test]
    fn rule_whitelists_criteria() {
        assert_eq!(
            msgs(rule(
                json!({"name":"  ","criteria":{"yearFrom":5,"foo":1,"userIds":["a"]}})
            )),
            json!([
                "name should not be empty",
                "criteria.property foo should not exist",
                "criteria.each value in userIds must be an integer number",
                "criteria.yearFrom must not be less than 1900"
            ])
        );
        let r = rule(json!({"name":" t ","criteria":{"userIds":[1.0],"mediaType":null}})).unwrap();
        assert_eq!(
            (r.name.as_str(), r.enabled, r.criteria),
            ("t", true, json!({"userIds":[1],"mediaType":null}))
        );
        assert_eq!(
            msgs(rule(json!({"name":"x"}))),
            json!(["criteria should not be null or undefined"])
        );
    }

    #[test]
    fn title_state_validates_both() {
        let q = |s: &[(&str, &str)]| -> Vec<(String, String)> {
            s.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
        };
        assert_eq!(
            title_state(
                &Namespaces::default(),
                &q(&[("tmdbId", "9"), ("mediaType", "movie")])
            )
            .unwrap(),
            super::super::TitleKey::tmdb(MediaKind::Movie, 9)
        );
        assert_eq!(
            title_state(
                &Namespaces::default(),
                &q(&[("externalId", "OL9W"), ("mediaType", "book")])
            )
            .unwrap()
            .external_id,
            "OL9W"
        );
        assert!(
            title_state(
                &Namespaces::default(),
                &q(&[("tmdbId", "9"), ("mediaType", "book")])
            )
            .is_err()
        );
        assert!(
            title_state(
                &Namespaces::default(),
                &q(&[("tmdbId", "09"), ("mediaType", "movie")])
            )
            .is_err()
        );
        assert!(
            title_state(
                &Namespaces::default(),
                &q(&[("tmdbId", "9"), ("mediaType", "x")])
            )
            .is_err()
        );
        assert_eq!(
            msgs(title_state(
                &Namespaces::default(),
                &q(&[
                    ("mediaType", "comic"),
                    ("provider", "tmdb"),
                    ("externalId", "9")
                ])
            )),
            json!(["mediaType must be one of the following values: movie, series, book, album"])
        );
    }
}
