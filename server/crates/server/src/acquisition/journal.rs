//! The acquisition event journal (`plugins.md` rule 77): every search and transfer transition of a title and
//! its units, appended here and read back as the per-unit status.
use super::sweep::clean;
use crate::http::{AppError, auth::Authed, validate::PathParams};
use crate::libraries::visibility;
use crate::state::AppState;
use axum::{
    Router,
    extract::{Query, State},
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection, PgPool, types::Json};
use std::collections::{BTreeMap, HashMap};

#[derive(utoipa::OpenApi)]
#[openapi(paths(media_journal))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/media/{id}/acquisition-journal", get(media_journal))
}

/// Rejection codes kept per search, by count.
const TOP: usize = 3;

/// Events older than this are pruned.
const RETENTION_DAYS: i32 = 180;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rejection {
    pub code: String,
    pub count: i32,
}

/// What one search saw, counted from the providers' answers before any truncation.
#[derive(Default)]
pub(super) struct Tally {
    pub searched: bool,
    pub found: i32,
    pub eligible: i32,
    codes: BTreeMap<String, i32>,
    /// The earliest instant a cooling provider answers again.
    pub cooling: Option<DateTime<Utc>>,
}

impl Tally {
    /// Counts one provider's list: every release, the clean ones, the codes of the rest.
    pub(super) fn count(&mut self, list: &Value) {
        for r in list.as_array().into_iter().flatten() {
            self.found += 1;
            if clean(r) {
                self.eligible += 1;
                continue;
            }
            let mut codes: Vec<&str> = r["rejections"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["code"].as_str())
                .collect();
            if codes.is_empty() {
                if r["blocklisted"] == true {
                    codes.push("BLOCKLISTED");
                }
                if r["allowed"] == false {
                    codes.push("QUALITY_NOT_ALLOWED");
                }
            }
            codes.sort_unstable();
            codes.dedup();
            for c in codes {
                *self.codes.entry(c.to_owned()).or_default() += 1;
            }
        }
    }

    /// The earliest cooldown wins.
    pub(super) fn cool(&mut self, at: DateTime<Utc>) {
        self.cooling = Some(self.cooling.map_or(at, |c| c.min(at)));
    }

    fn top(&self) -> Vec<Rejection> {
        let mut all: Vec<Rejection> = self
            .codes
            .iter()
            .map(|(code, count)| Rejection {
                code: code.clone(),
                count: *count,
            })
            .collect();
        all.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));
        all.truncate(TOP);
        all
    }
}

/// The journal's event kinds, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Search,
    Grabbed,
    Started,
    Stalled,
    Downloaded,
    ImportFailed,
    Imported,
    Failed,
    Removed,
    RetryImport,
    ManualImport,
    Blocklisted,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Grabbed => "grabbed",
            Self::Started => "started",
            Self::Stalled => "stalled",
            Self::Downloaded => "downloaded",
            Self::ImportFailed => "import_failed",
            Self::Imported => "imported",
            Self::Failed => "failed",
            Self::Removed => "removed",
            Self::RetryImport => "retry_import",
            Self::ManualImport => "manual_import",
            Self::Blocklisted => "blocklisted",
        }
    }

    /// The event of a transfer entering `state`; none for a state that is no milestone.
    pub(super) fn of_state(state: &str, new: bool) -> Option<Self> {
        Some(match state {
            "queued" | "paused" if new => Self::Grabbed,
            "active" if new => Self::Started,
            "stalled" if new => Self::Grabbed,
            "stalled" => Self::Stalled,
            "importing" => Self::Downloaded,
            "import_failed" => Self::ImportFailed,
            "imported" => Self::Imported,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

/// A unit of a title: its season (group) and episode, track or issue (item); none for the whole title.
pub type UnitKey = (Option<i32>, Option<i32>);

pub struct Event<'a> {
    pub media: i32,
    pub unit: UnitKey,
    pub family: Option<&'a str>,
    pub language: &'a str,
    pub kind: Kind,
    pub queue: Option<i32>,
    pub data: Value,
}

/// A search's `data`: what the providers answered and when the next search is due.
pub(super) fn search_data(outcome: &str, tally: &Tally, next_at: Option<DateTime<Utc>>) -> Value {
    json!({
        "outcome": outcome,
        "found": tally.found,
        "eligible": tally.eligible,
        "rejections": tally.top(),
        "nextAt": next_at.map(iso),
    })
}

/// Two searches are the same when outcome, counts and rejections (codes and counts) agree (`nextAt` moves every pass).
fn same_search(a: &Value, b: &Value) -> bool {
    let codes = |v: &Value| -> Vec<(String, Value)> {
        v["rejections"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r["code"].as_str()?.to_owned(), r["count"].clone())))
            .collect()
    };
    ["outcome", "found", "eligible"]
        .iter()
        .all(|k| a[k] == b[k])
        && codes(a) == codes(b)
}

/// Appends an event; a search equal to its unit's latest one bumps that row instead (rule 77).
pub async fn record(tx: &mut PgConnection, e: Event<'_>) -> sqlx::Result<()> {
    if e.kind == Kind::Search {
        let last: Option<(i32, Json<Value>)> = sqlx::query_as(
            r#"SELECT id, data FROM acquisition_events
               WHERE kind = 'search' AND "mediaId" = $1 AND "groupId" IS NOT DISTINCT FROM $2
                 AND "itemId" IS NOT DISTINCT FROM $3 AND family IS NOT DISTINCT FROM $4 AND language = $5
               ORDER BY "lastAt" DESC, id DESC LIMIT 1"#,
        )
        .bind(e.media)
        .bind(e.unit.0)
        .bind(e.unit.1)
        .bind(e.family)
        .bind(e.language)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((id, _)) = last.filter(|(_, old)| same_search(&old.0, &e.data)) {
            sqlx::query(
                r#"UPDATE acquisition_events SET repeat = repeat + 1, "lastAt" = now(), data = $2 WHERE id = $1"#,
            )
            .bind(id)
            .bind(Json(e.data))
            .execute(tx)
            .await?;
            return Ok(());
        }
    }
    sqlx::query(
        r#"INSERT INTO acquisition_events ("mediaId", "groupId", "itemId", family, language, kind, "queueId", data)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
    )
    .bind(e.media)
    .bind(e.unit.0)
    .bind(e.unit.1)
    .bind(e.family)
    .bind(e.language)
    .bind(e.kind.as_str())
    .bind(e.queue)
    .bind(Json(e.data))
    .execute(tx)
    .await?;
    Ok(())
}

/// Records a search; a failed write is logged, never fatal. Searches of a media serialise on its lock.
pub(super) async fn record_search(db: &PgPool, e: Event<'_>) {
    let media = e.media;
    let res = async {
        let mut tx = db.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("acquisition_events:{media}"))
            .execute(&mut *tx)
            .await?;
        record(&mut tx, e).await?;
        tx.commit().await
    }
    .await;
    if let Err(err) = res {
        tracing::warn!("acquisition: search of media#{media} not recorded: {err}");
    }
}

/// The units a transfer covers: its tracks, else its episode, season or the whole title.
pub(super) async fn units_of(
    tx: &mut PgConnection,
    media: i32,
    season: Option<i32>,
    episode: Option<i32>,
    items: &[i32],
) -> sqlx::Result<Vec<UnitKey>> {
    if !items.is_empty() {
        // A claimed item deleted meanwhile has no unit left to journal on.
        let kept: Vec<i32> = sqlx::query_scalar(
            r#"SELECT id FROM items WHERE "mediaId" = $1 AND id = ANY($2) ORDER BY id"#,
        )
        .bind(media)
        .bind(items)
        .fetch_all(&mut *tx)
        .await?;
        return Ok(if kept.is_empty() {
            vec![(None, None)]
        } else {
            kept.into_iter().map(|i| (None, Some(i))).collect()
        });
    }
    let Some(season) = season else {
        return Ok(vec![(None, None)]);
    };
    let group: Option<i32> =
        sqlx::query_scalar(r#"SELECT id FROM item_groups WHERE "mediaId" = $1 AND "number" = $2"#)
            .bind(media)
            .bind(season)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(group) = group else {
        return Ok(vec![(None, None)]);
    };
    let Some(episode) = episode else {
        return Ok(vec![(Some(group), None)]);
    };
    let item: Option<i32> = sqlx::query_scalar(
        r#"SELECT id FROM items WHERE "groupId" = $1 AND "number" = $2 ORDER BY id LIMIT 1"#,
    )
    .bind(group)
    .bind(episode)
    .fetch_optional(tx)
    .await?;
    Ok(vec![(Some(group), item)])
}

/// A transfer transition, recorded on every unit the transfer covers.
pub(super) struct Transition<'a> {
    pub media: i32,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub items: &'a [i32],
    /// The book want `(family, language)` the transfer serves, `""` for any language.
    pub want: Option<(&'a str, &'a str)>,
    pub queue: i32,
    pub kind: Kind,
    pub data: Value,
}

pub(super) async fn transition(tx: &mut PgConnection, t: Transition<'_>) -> sqlx::Result<()> {
    for unit in units_of(tx, t.media, t.season, t.episode, t.items).await? {
        let e = Event {
            media: t.media,
            unit,
            family: t.want.map(|w| w.0),
            language: t.want.map_or("", |w| w.1),
            kind: t.kind,
            queue: Some(t.queue),
            data: t.data.clone(),
        };
        record(tx, e).await?;
    }
    Ok(())
}

#[derive(FromRow)]
struct QueueRow {
    #[sqlx(rename = "mediaId")]
    media: i32,
    season: Option<i32>,
    episode: Option<i32>,
    #[sqlx(rename = "itemIds")]
    items: Option<Vec<i32>>,
    family: Option<String>,
    language: Option<String>,
}

/// A user action on a transfer, on the units its queue row covers; a failed write is logged, never fatal.
pub async fn record_action(db: &PgPool, queue: i32, kind: Kind) {
    let res = async {
        let mut tx = db.begin().await?;
        let row: QueueRow = sqlx::query_as(
            r#"SELECT "mediaId", season, episode, "itemIds", family, language
                   FROM acquisition_queue WHERE id = $1"#,
        )
        .bind(queue)
        .fetch_one(&mut *tx)
        .await?;
        let t = Transition {
            media: row.media,
            season: row.season,
            episode: row.episode,
            items: row.items.as_deref().unwrap_or_default(),
            want: row
                .family
                .as_deref()
                .map(|f| (f, row.language.as_deref().unwrap_or(""))),
            queue,
            kind,
            data: json!({}),
        };
        transition(&mut tx, t).await?;
        tx.commit().await
    }
    .await;
    if let Err(err) = res {
        tracing::warn!(
            "acquisition: {} of queue#{queue} not recorded: {err}",
            kind.as_str()
        );
    }
}

/// Drops the events past the retention, keeping each unit's latest search.
pub async fn prune(db: &PgPool) -> sqlx::Result<u64> {
    sqlx::query(
        r#"DELETE FROM acquisition_events e
           WHERE e."lastAt" < now() - make_interval(days => $1)
             AND NOT (e.kind = 'search' AND NOT EXISTS (
               SELECT 1 FROM acquisition_events n
               WHERE n.kind = 'search' AND n."mediaId" = e."mediaId" AND n."groupId" IS NOT DISTINCT FROM e."groupId"
                 AND n."itemId" IS NOT DISTINCT FROM e."itemId" AND n.family IS NOT DISTINCT FROM e.family
                 AND n.language = e.language AND (n."lastAt", n.id) > (e."lastAt", e.id)))"#,
    )
    .bind(RETENTION_DAYS)
    .execute(db)
    .await
    .map(|r| r.rows_affected())
}

fn iso(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(FromRow)]
struct Row {
    #[sqlx(rename = "mediaId")]
    media_id: i32,
    #[sqlx(rename = "groupId")]
    group_id: Option<i32>,
    #[sqlx(rename = "itemId")]
    item_id: Option<i32>,
    family: Option<String>,
    language: String,
    #[sqlx(rename = "lastAt")]
    last_at: DateTime<Utc>,
    kind: String,
    #[sqlx(rename = "queueId")]
    queue_id: Option<i32>,
    data: Json<Value>,
}

/// The `lastSearch` wire object: times, counts and rejection codes only, the same for every viewer.
/// `failed` stays `[]` for the 7.3 apps.
fn transfer_wire(r: &Row) -> Value {
    json!({"kind": r.kind, "at": iso(r.last_at), "queueId": r.queue_id})
}

fn unit_wire(search: Option<Value>, transfer: Option<Value>) -> Value {
    json!({"lastSearch": search, "transfer": transfer})
}

fn search_wire(r: &Row) -> Value {
    let d = &r.data.0;
    json!({
        "at": iso(r.last_at),
        "outcome": d["outcome"],
        "found": d["found"],
        "eligible": d["eligible"],
        "rejections": d["rejections"],
        "nextAt": d["nextAt"],
        "failed": [],
    })
}

const COLS: &str =
    r#""mediaId", "groupId", "itemId", family, language, "lastAt", kind, "queueId", data"#;

/// The latest search of each of these media, whatever its unit or family.
pub async fn latest_of(db: &PgPool, media: &[i32]) -> sqlx::Result<HashMap<i32, Value>> {
    Ok(latest_by_media(db, media)
        .await?
        .into_iter()
        .filter_map(|(m, (search, _))| search.map(|s| (m, s)))
        .collect())
}

/// `{lastSearch, transfer}` of each of these media over all its units, for its card.
pub async fn acquisition_of(db: &PgPool, media: &[i32]) -> sqlx::Result<HashMap<i32, Value>> {
    let mut latest = latest_by_media(db, media).await?;
    Ok(media
        .iter()
        .map(|m| {
            let (search, transfer) = latest.remove(m).unwrap_or_default();
            (*m, unit_wire(search, transfer))
        })
        .collect())
}

async fn latest_by_media(
    db: &PgPool,
    media: &[i32],
) -> sqlx::Result<HashMap<i32, (Option<Value>, Option<Value>)>> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT DISTINCT ON ("mediaId", kind = 'search') {COLS} FROM acquisition_events
           WHERE "mediaId" = ANY($1) ORDER BY "mediaId", kind = 'search', "lastAt" DESC, id DESC"#
    )))
    .bind(media)
    .fetch_all(db)
    .await?;
    let mut out: HashMap<i32, (Option<Value>, Option<Value>)> = HashMap::new();
    for r in &rows {
        let e = out.entry(r.media_id).or_default();
        if r.kind == "search" {
            e.0 = Some(search_wire(r));
        } else {
            e.1 = Some(transfer_wire(r));
        }
    }
    Ok(out)
}

/// The latest search of these wants, by (media, family, language) with `''` for no language.
pub async fn of_wants(
    db: &PgPool,
    media: &[i32],
) -> sqlx::Result<HashMap<(i32, String, String), Value>> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {COLS} FROM acquisition_events WHERE kind = 'search' AND "mediaId" = ANY($1) AND family IS NOT NULL
           ORDER BY "mediaId", "lastAt" DESC, id DESC"#
    )))
    .bind(media)
    .fetch_all(db)
    .await?;
    let mut out = HashMap::new();
    for r in &rows {
        let key = (
            r.media_id,
            r.family.clone().unwrap_or_default(),
            r.language.clone(),
        );
        out.entry(key).or_insert_with(|| search_wire(r));
    }
    Ok(out)
}

/// The per-unit status of one media: each unit's latest search and latest transfer event.
#[derive(Default)]
pub struct Status {
    units: HashMap<UnitKey, (Option<Value>, Option<Value>)>,
    wants: HashMap<(String, String), (Option<Value>, Option<Value>)>,
}

impl Status {
    /// `{lastSearch, transfer}` of a unit, both null when it was never acquired.
    pub fn unit(&self, group: Option<i32>, item: Option<i32>) -> Value {
        let (search, transfer) = self.units.get(&(group, item)).cloned().unwrap_or_default();
        unit_wire(search, transfer)
    }

    /// A book's want: its latest search and latest transfer.
    pub fn want(&self, family: &str, language: &str) -> Value {
        let (search, transfer) = self
            .wants
            .get(&(family.to_owned(), language.to_owned()))
            .cloned()
            .unwrap_or_default();
        unit_wire(search, transfer)
    }
}

pub async fn status(db: &PgPool, media: i32) -> sqlx::Result<Status> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {COLS} FROM acquisition_events WHERE "mediaId" = $1 ORDER BY "lastAt" DESC, id DESC"#
    )))
    .bind(media)
    .fetch_all(db)
    .await?;
    let mut s = Status::default();
    for r in &rows {
        let search = r.kind == "search";
        let wire = || {
            if search {
                search_wire(r)
            } else {
                transfer_wire(r)
            }
        };
        let slot = |e: &mut (Option<Value>, Option<Value>)| {
            let cell = if search { &mut e.0 } else { &mut e.1 };
            cell.get_or_insert_with(wire);
        };
        slot(s.units.entry((r.group_id, r.item_id)).or_default());
        if let Some(f) = &r.family {
            slot(s.wants.entry((f.clone(), r.language.clone())).or_default());
        }
    }
    Ok(s)
}

/// One line of the journal endpoint: an acquisition event, or a request lifecycle line of the title.
pub struct JournalItem {
    pub at: DateTime<Utc>,
    pub last_at: DateTime<Utc>,
    pub repeat: i32,
    pub kind: String,
    /// Orders lines of the same instant, newest first.
    pub rank: i32,
    pub unit: Option<Value>,
    pub data: Value,
    pub queue: Option<Value>,
    pub request: Option<Value>,
}

impl JournalItem {
    fn wire(self) -> Value {
        json!({"at": iso(self.at), "lastAt": iso(self.last_at), "repeat": self.repeat, "kind": self.kind,
               "unit": self.unit, "data": self.data, "queue": self.queue, "request": self.request})
    }
}

/// What the caller may see of the journal: transfer releases (`media.grab`) and requesters' names.
pub struct Viewer {
    pub grabber: bool,
    pub sees_names: bool,
    pub user: i32,
}

#[derive(FromRow)]
struct Entry {
    at: DateTime<Utc>,
    #[sqlx(rename = "lastAt")]
    last_at: DateTime<Utc>,
    repeat: i32,
    kind: String,
    season: Option<i32>,
    episode: Option<i32>,
    #[sqlx(rename = "itemId")]
    item_id: Option<i32>,
    data: Json<Value>,
    #[sqlx(rename = "queueId")]
    queue_id: Option<i32>,
    #[sqlx(rename = "sourceTitle")]
    source_title: Option<String>,
    quality: Option<String>,
    size: Option<i64>,
}

/// The newest `limit` journal events of a media, or of one unit when `unit` names a group or an item,
/// with the release of their transfer for a `media.grab` holder; and how many there are in all.
pub async fn events(
    db: &PgPool,
    media: i32,
    unit: UnitKey,
    who: &Viewer,
    limit: i64,
) -> sqlx::Result<(Vec<JournalItem>, i64)> {
    let total: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM acquisition_events e
           WHERE e."mediaId" = $1 AND ($2::int IS NULL OR e."groupId" = $2) AND ($3::int IS NULL OR e."itemId" = $3)"#,
    )
    .bind(media)
    .bind(unit.0)
    .bind(unit.1)
    .fetch_one(db)
    .await?;
    let rows: Vec<Entry> = sqlx::query_as(
        r#"SELECT e."at", e."lastAt", e.repeat, e.kind, g."number" AS season, i."number" AS episode,
                  e."itemId", CASE WHEN $4 THEN e.data ELSE e.data - 'error' END AS data, CASE WHEN $4 THEN q.id END AS "queueId",
                  CASE WHEN $4 THEN q.title END AS "sourceTitle", CASE WHEN $4 THEN q.quality END AS quality,
                  CASE WHEN $4 THEN q.size END AS size
           FROM acquisition_events e
           LEFT JOIN item_groups g ON g.id = e."groupId"
           LEFT JOIN items i ON i.id = e."itemId" AND i."groupId" IS NOT NULL
           LEFT JOIN acquisition_queue q ON q.id = e."queueId"
           WHERE e."mediaId" = $1 AND ($2::int IS NULL OR e."groupId" = $2) AND ($3::int IS NULL OR e."itemId" = $3)
           ORDER BY e."lastAt" DESC, e.id DESC LIMIT $5"#,
    )
    .bind(media)
    .bind(unit.0)
    .bind(unit.1)
    .bind(who.grabber)
    .bind(limit)
    .fetch_all(db)
    .await?;
    let items = rows
        .into_iter()
        .map(|r| JournalItem {
            at: r.at,
            last_at: r.last_at,
            repeat: r.repeat,
            kind: r.kind,
            rank: 2,
            unit: (r.season.is_some() || r.item_id.is_some()).then(
                || json!({"seasonNumber": r.season, "episodeNumber": r.episode, "itemId": r.item_id}),
            ),
            data: r.data.0,
            queue: r.queue_id.map(
                |id| json!({"id": id, "sourceTitle": r.source_title, "quality": r.quality, "size": r.size}),
            ),
            request: None,
        })
        .collect();
    Ok((items, total))
}

/// The events of a media (or unit) merged with `lines`, the request lifecycle of its title, newest first,
/// one page of them and the total. The lines belong to the title, so a unit scope has none.
pub async fn page(
    db: &PgPool,
    media: i32,
    unit: UnitKey,
    lines: Vec<JournalItem>,
    who: &Viewer,
    (offset, limit): (usize, usize),
) -> sqlx::Result<(Vec<Value>, usize)> {
    // The page of the merge lies within the newest `offset + limit` events and all the lines.
    let (mut all, events_total) = events(db, media, unit, who, (offset + limit) as i64).await?;
    let mut total = events_total as usize;
    if unit == (None, None) {
        total += lines.len();
        all.extend(lines);
    }
    all.sort_by(|a, b| {
        (b.last_at, b.rank)
            .cmp(&(a.last_at, a.rank))
            .then(b.at.cmp(&a.at))
    });
    let items = all
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(JournalItem::wire)
        .collect();
    Ok((items, total))
}

fn id_of(v: &Value, key: &str) -> Option<i32> {
    v[key].as_i64().and_then(|n| i32::try_from(n).ok())
}

/// Sets `acquisition` on a media's detail: the media, and for a video each season and each episode.
pub fn attach_video(media: &mut Value, s: &Status) {
    media["acquisition"] = s.unit(None, None);
    for season in media["seasons"].as_array_mut().into_iter().flatten() {
        let group = id_of(season, "id");
        season["acquisition"] = s.unit(group, None);
        for e in season["episodes"].as_array_mut().into_iter().flatten() {
            e["acquisition"] = s.unit(group, id_of(e, "id"));
        }
    }
}

/// Sets `acquisition` on each track or issue of `units`, by its `itemId`.
pub fn attach_items(units: &mut Value, s: &Status) {
    for u in units.as_array_mut().into_iter().flatten() {
        u["acquisition"] = s.unit(None, id_of(u, "itemId"));
    }
}

/// The wants of a book: `[{family, language, hasFile, lastSearch, transfer}]`, `language` null for any.
pub async fn book_wants(db: &PgPool, media: i32, s: &Status) -> sqlx::Result<Value> {
    Ok(crate::media::wants::list(db, media)
        .await?
        .into_iter()
        .map(|w| {
            let mut v = s.want(&w.family, w.language.as_deref().unwrap_or_default());
            v["family"] = w.family.into();
            v["language"] = w.language.into();
            v["hasFile"] = w.satisfied.into();
            v
        })
        .collect())
}

/// The deepest page the endpoint serves.
const MAX_PAGE: i64 = 10_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalQuery {
    group_id: Option<i32>,
    item_id: Option<i32>,
    page: Option<i64>,
    page_size: Option<i64>,
}

#[utoipa::path(get, path = "/api/media/{id}/acquisition-journal", responses((status = 200)))]
pub async fn media_journal(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    Query(q): Query<JournalQuery>,
) -> Result<axum::Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let id = id?.0;
    let vis = visibility(&st.db, &a).await?;
    crate::libraries::assert_media_visible(&st.db, id, &vis, &a.kinds).await?;
    let size = q.page_size.unwrap_or(25).clamp(1, 100);
    let number = q.page.unwrap_or(1).clamp(1, MAX_PAGE);
    let who = Viewer {
        grabber: a.perms.can(Action::Grab, &Subject::Media),
        sees_names: a.perms.can(Action::Manage, &Subject::FliksRequest),
        user: a.user.id,
    };
    let lines = crate::requests::timeline(&st.db, id, &who).await?;
    let (items, total) = page(
        &st.db,
        id,
        (q.group_id, q.item_id),
        lines,
        &who,
        (((number - 1) * size) as usize, size as usize),
    )
    .await?;
    Ok(axum::Json(json!({"items": items, "total": total})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(codes: &[&str]) -> Value {
        json!({"allowed": true, "rejections": codes.iter().map(|c| json!({"code": c})).collect::<Vec<_>>()})
    }

    #[test]
    fn it_counts_everything_found_and_keeps_the_top_three_codes() {
        let mut t = Tally::default();
        t.count(&json!([
            rel(&[]),
            rel(&["SIZE_TOO_HIGH", "LANGUAGE_NOT_ALLOWED"]),
            rel(&["SIZE_TOO_HIGH"]),
            rel(&["SIZE_TOO_HIGH", "MIN_SEEDERS"]),
            rel(&["MIN_SEEDERS"]),
            rel(&["TITLE_MISMATCH"]),
            {"blocklisted": true, "allowed": true, "rejections": []},
            {"allowed": false, "rejections": []},
        ]));
        t.count(&json!(null));
        assert_eq!((t.found, t.eligible), (8, 1));
        let top: Vec<_> = t.top().into_iter().map(|r| (r.code, r.count)).collect();
        assert_eq!(
            top,
            [
                ("SIZE_TOO_HIGH".to_owned(), 3),
                ("MIN_SEEDERS".to_owned(), 2),
                ("BLOCKLISTED".to_owned(), 1)
            ]
        );
    }

    #[test]
    fn the_earliest_cooldown_wins() {
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let mut t = Tally::default();
        t.cool(at("2026-01-01T10:00:00Z"));
        t.cool(at("2026-01-01T08:00:00Z"));
        t.cool(at("2026-01-01T09:00:00Z"));
        assert_eq!(t.cooling, Some(at("2026-01-01T08:00:00Z")));
    }

    #[test]
    fn a_search_repeats_on_outcome_counts_and_rejections_not_on_next_at() {
        let s = |outcome, found, codes: &[(&str, i32)], next| {
            json!({"outcome": outcome, "found": found, "eligible": 0, "nextAt": next,
                   "rejections": codes.iter().map(|(c, n)| json!({"code": c, "count": n})).collect::<Vec<_>>()})
        };
        let a = s("none", 4, &[("SIZE_TOO_HIGH", 4)], "t1");
        assert!(same_search(
            &a,
            &s("none", 4, &[("SIZE_TOO_HIGH", 4)], "t2")
        ));
        assert!(!same_search(
            &a,
            &s("none", 5, &[("SIZE_TOO_HIGH", 4)], "t1")
        ));
        assert!(!same_search(
            &a,
            &s("busy", 4, &[("SIZE_TOO_HIGH", 4)], "t1")
        ));
        assert!(!same_search(&a, &s("none", 4, &[("MIN_SEEDERS", 4)], "t1")));
        assert!(!same_search(
            &a,
            &s("none", 4, &[("SIZE_TOO_HIGH", 3)], "t1")
        ));
    }

    #[test]
    fn a_state_change_records_its_milestone_only() {
        assert_eq!(Kind::of_state("queued", true), Some(Kind::Grabbed));
        assert_eq!(Kind::of_state("active", true), Some(Kind::Started));
        assert_eq!(Kind::of_state("active", false), None);
        assert_eq!(Kind::of_state("importing", false), Some(Kind::Downloaded));
        assert_eq!(Kind::of_state("paused", false), None);
        assert_eq!(Kind::of_state("stalled", true), Some(Kind::Grabbed));
        assert_eq!(Kind::of_state("stalled", false), Some(Kind::Stalled));
    }

    async fn series(db: &PgPool) {
        sqlx::raw_sql(
            r#"INSERT INTO libraries (name, "mediaTypes") VALUES ('l', '["series"]');
               INSERT INTO media (id, title, type) VALUES (1, 'Show', 'series');
               INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'video');
               INSERT INTO item_groups (id, "mediaId", "number") VALUES (1, 1, 1);
               INSERT INTO items (id, "mediaId", "editionId", "groupId", "number") VALUES (1, 1, 1, 1, 1);"#,
        )
        .execute(db)
        .await
        .unwrap();
    }

    fn search(unit: UnitKey, found: i32, next: &str) -> Event<'static> {
        Event {
            media: 1,
            unit,
            family: Some("video"),
            language: "",
            kind: Kind::Search,
            queue: None,
            data: json!({"outcome": "none", "found": found, "eligible": 0, "rejections": [], "nextAt": next}),
        }
    }

    async fn count(db: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM acquisition_events")
            .fetch_one(db)
            .await
            .unwrap()
    }

    #[sqlx::test(migrations = false)]
    async fn a_unit_search_collapses_repeats_and_keeps_other_units_apart(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        series(&db).await;
        for (unit, found, next) in [
            ((None, None), 0, "a"),
            ((Some(1), Some(1)), 0, "a"),
            ((Some(1), Some(1)), 0, "b"),
            ((Some(1), Some(1)), 2, "c"),
        ] {
            record_search(&db, search(unit, found, next)).await;
        }
        assert_eq!(count(&db).await, 3);
        let s = status(&db, 1).await.unwrap();
        assert_eq!(s.unit(None, None)["lastSearch"]["found"], 0);
        assert_eq!(s.unit(None, None)["lastSearch"]["failed"], json!([]));
        assert_eq!(s.unit(Some(1), Some(1))["lastSearch"]["found"], 2);
        let (repeat, data): (i32, Json<Value>) = sqlx::query_as(
            r#"SELECT repeat, data FROM acquisition_events WHERE "itemId" = 1 ORDER BY id LIMIT 1"#,
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!((repeat, data.0["nextAt"].as_str()), (2, Some("b")));
        sqlx::query("DELETE FROM items WHERE id = 1")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(count(&db).await, 1);
    }

    #[sqlx::test(migrations = false)]
    async fn pruning_keeps_the_latest_search_of_a_unit(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        series(&db).await;
        sqlx::raw_sql(
            r#"INSERT INTO acquisition_events ("mediaId", family, kind, "lastAt", data) VALUES
                 (1, 'video', 'search', now() - interval '400 days', '{}'),
                 (1, 'video', 'search', now() - interval '300 days', '{}'),
                 (1, NULL, 'grabbed', now() - interval '300 days', '{}'),
                 (1, NULL, 'grabbed', now(), '{}')"#,
        )
        .execute(&db)
        .await
        .unwrap();
        assert_eq!(prune(&db).await.unwrap(), 2);
        assert_eq!(count(&db).await, 2);
    }

    #[sqlx::test(migrations = false)]
    async fn the_page_merges_events_and_request_lines_newest_first(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        series(&db).await;
        sqlx::raw_sql(
            r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'alice', false), (2, 'bob', true);
               INSERT INTO requests ("mediaType", provider, "externalId", title, "userId", "mediaId", status,
                                     "approvedById", "createdAt", "decidedAt") VALUES
                 ('series', 'tmdb', '1', 'Show', 1, 1, 'approved', 1, now() - interval '10 hours', now() - interval '9 hours');
               INSERT INTO requests ("mediaType", provider, "externalId", title, "userId", "mediaId", status,
                                     "approvedById", "declinedReason", "createdAt", "decidedAt") VALUES
                 ('series', 'tmdb', '1', 'Show', 1, 1, 'declined', 2, 'no room', now() - interval '8 hours', now() - interval '7 hours');
               INSERT INTO acquisition_events ("mediaId", family, kind, at, "lastAt", data)
                 VALUES (1, 'video', 'search', now() - interval '1 hour', now() - interval '1 hour', '{}')"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let who = |user, names| Viewer {
            grabber: false,
            sees_names: names,
            user,
        };
        let manager = who(2, true);
        let lines = crate::requests::timeline(&db, 1, &manager).await.unwrap();
        let (items, total) = page(&db, 1, (None, None), lines, &manager, (0, 10))
            .await
            .unwrap();
        let kinds: Vec<_> = items.iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!(total, 5);
        assert_eq!(
            kinds,
            ["search", "declined", "requested", "approved", "requested"]
        );
        assert_eq!(items[1]["request"]["reason"], "no room");
        assert_eq!(items[1]["request"]["by"], "bob");
        assert_eq!(items[3]["request"]["auto"], true);

        let lines = crate::requests::timeline(&db, 1, &manager).await.unwrap();
        let (items, total) = page(&db, 1, (None, None), lines, &manager, (1, 2))
            .await
            .unwrap();
        let kinds: Vec<_> = items.iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!((total, kinds), (5, vec!["declined", "requested"]));

        let stranger = who(9, false);
        let lines = crate::requests::timeline(&db, 1, &stranger).await.unwrap();
        assert!(
            lines
                .iter()
                .all(|l| l.request.as_ref().unwrap()["by"].is_null())
        );
        let (unit, total) = page(&db, 1, (Some(1), None), lines, &stranger, (0, 10))
            .await
            .unwrap();
        assert_eq!(
            (unit.len(), total),
            (0, 0),
            "a unit scope carries no request line"
        );
    }
}
