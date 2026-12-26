//! Watch-history and favorites import (`docs/spec/media-servers.md` rules 13-21); the user, matching and write rules Plex shares.
use super::{
    db::Server,
    emby::{Conn, Item, Mode},
};
use crate::{
    events::event::{ImportErrors, ImportUnmapped, UnmappedUser},
    users::{Imported, imported_user},
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};

const TICKS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Default)]
pub struct Stats {
    pub users: i64,
    pub users_created: i64,
    pub imported: i64,
    pub favorites: i64,
    pub skipped: i64,
    pub errors: ImportErrors,
    pub unmapped: ImportUnmapped,
}

/// Id lookups shared across the users of one run, misses included.
#[derive(Default)]
pub struct Caches {
    media: HashMap<(MediaKind, Namespace, String), Option<i32>>,
    series_tmdb: HashMap<String, Option<i32>>,
}

/// What one item writes (rule 18).
pub struct Plan {
    pub position: f64,
    pub duration: f64,
    pub completed: bool,
    pub hidden: bool,
    pub date: DateTime<Utc>,
}

/// `new Date(raw)` for the shapes Emby sends; an unparsable value is skipped.
fn parse_date(raw: Option<&str>) -> Option<DateTime<Utc>> {
    let raw = raw?.trim();
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.to_utc())
        .ok()
        .or_else(|| {
            let naive = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .or_else(|| {
                    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                        .ok()?
                        .and_hms_opt(0, 0, 0)
                })?;
            Some(naive.and_utc())
        })
}

pub fn plan(item: &Item, in_resume: bool, now: DateTime<Utc>) -> Plan {
    let date = parse_date(item.last_played.as_deref())
        .or_else(|| parse_date(item.date_created.as_deref()))
        .or_else(|| parse_date(item.premiere.as_deref()))
        .unwrap_or(now);
    Plan {
        position: (item.position_ticks / TICKS_PER_SECOND).floor(),
        duration: (item.run_ticks / TICKS_PER_SECOND).floor(),
        completed: !in_resume && item.played,
        hidden: !in_resume && !item.played && item.position_ticks > 0.0,
        date,
    }
}

/// The Fliks user for an external one; `None` (counted or listed in `stats`) when none may be written to.
pub async fn user_for(
    db: &PgPool,
    server: &Server,
    external_id: &str,
    name: &str,
    stats: &mut Stats,
) -> Option<i32> {
    stats.users += 1;
    if name.trim().is_empty() {
        tracing::warn!("watch-history import: user \"\": missing name");
        stats.errors.push("user \"\": missing name".into());
        return None;
    }
    let provider = format!("{}:{}", server.r#type, server.id);
    match imported_user(db, &provider, external_id, name, &server.r#type).await {
        Ok(Imported::Known(id)) => Some(id),
        Ok(Imported::Created(id)) => {
            stats.users_created += 1;
            Some(id)
        }
        Ok(Imported::NameTaken) => {
            stats.unmapped.push(UnmappedUser {
                provider,
                external_id: external_id.to_owned(),
                username: name.to_owned(),
            });
            None
        }
        Err(e) => {
            tracing::warn!(error = %e, "watch-history import: user \"{name}\"");
            stats.errors.push(format!("user \"{name}\": {e}"));
            None
        }
    }
}

/// Imports every Emby or Jellyfin user's history; a `listUsers` failure is the error.
pub async fn import_server(db: &PgPool, server: &Server) -> Result<Stats, String> {
    let conn = Conn::new(&server.r#type, &server.url, server.api_key.as_deref());
    let users = conn
        .users()
        .await
        .map_err(|e| format!("listUsers failed: {e}"))?;
    let mut stats = Stats::default();
    let mut caches = Caches::default();
    for user in users {
        let name = user.name.as_deref().unwrap_or_default();
        let Some(user_id) = user_for(db, server, &user.id, name, &mut stats).await else {
            continue;
        };
        match import_user(db, &conn, &user.id, user_id, &mut caches, &mut stats).await {
            Ok(()) => {}
            Err(e) => {
                tracing::warn!(error = %e, "watch-history import: user \"{name}\"");
                stats.errors.push(format!("user \"{name}\": {e}"));
            }
        }
    }
    Ok(stats)
}

/// Pages of 500 until an empty page or the reported total.
async fn fetch_all(conn: &Conn, user: &str, mode: Mode) -> Result<Vec<Item>, String> {
    let (mut out, mut offset) = (vec![], 0);
    loop {
        let (items, total) = conn.page(user, mode, offset).await?;
        if items.is_empty() {
            break;
        }
        offset += items.len();
        out.extend(items);
        if offset >= total {
            break;
        }
    }
    Ok(out)
}

async fn import_user(
    db: &PgPool,
    conn: &Conn,
    emby_id: &str,
    user_id: i32,
    caches: &mut Caches,
    stats: &mut Stats,
) -> Result<(), String> {
    let resume = fetch_all(conn, emby_id, Mode::Resume).await?;
    let resume_ids: HashSet<String> = resume.iter().map(|i| i.id.clone()).collect();
    let played = fetch_all(conn, emby_id, Mode::Played).await?;
    let resumable = fetch_all(conn, emby_id, Mode::Resumable).await?;
    let favorites = fetch_all(conn, emby_id, Mode::Favorite).await?;
    let mut seen = HashSet::new();
    for item in resume.iter().chain(&played).chain(&resumable) {
        if !seen.insert(item.id.clone()) {
            continue;
        }
        let in_resume = resume_ids.contains(&item.id);
        if !item.played && item.position_ticks == 0.0 && !in_resume {
            stats.skipped += 1;
            continue;
        }
        match apply(db, conn, emby_id, user_id, item, in_resume, caches).await {
            Ok(true) => stats.imported += 1,
            Ok(false) => stats.skipped += 1,
            Err(e) => item_error(stats, item, e),
        }
    }
    for item in &favorites {
        match like(db, conn, emby_id, user_id, item, caches).await {
            Ok(true) => stats.favorites += 1,
            Ok(false) => stats.skipped += 1,
            Err(e) => item_error(stats, item, e),
        }
    }
    Ok(())
}

fn item_error(stats: &mut Stats, item: &Item, e: String) {
    tracing::warn!(error = %e, "watch-history import: item \"{}\"", item.id);
    stats.errors.push(format!("item {}: {e}", item.id));
}

fn tmdb_of(raw: Option<&str>) -> Option<i32> {
    raw?.trim()
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 1)?
        .try_into()
        .ok()
}

/// The media of `kind` holding one of these ids, tried in order.
async fn find_media(
    db: &PgPool,
    c: &mut Caches,
    kind: MediaKind,
    ids: &[(Namespace, String)],
) -> sqlx::Result<Option<i32>> {
    for (ns, value) in ids {
        let key = (kind, *ns, value.clone());
        let found = match c.media.get(&key) {
            Some(m) => *m,
            None => {
                let m = crate::media::external_ids::find(db, kind, *ns, value).await?;
                c.media.insert(key, m);
                m
            }
        };
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

pub async fn movie_item(
    db: &PgPool,
    c: &mut Caches,
    ids: &[(Namespace, String)],
) -> sqlx::Result<Option<i32>> {
    match find_media(db, c, MediaKind::Movie, ids).await? {
        Some(media) => crate::playback::item_of(db, media, None).await,
        None => Ok(None),
    }
}

/// The episode of the series holding one of `ids`; a multi-episode file matches by its first number.
pub async fn episode_item(
    db: &PgPool,
    c: &mut Caches,
    ids: &[(Namespace, String)],
    season: i64,
    number: i64,
) -> sqlx::Result<Option<i32>> {
    let (Ok(season), Ok(number)) = (i32::try_from(season), i32::try_from(number)) else {
        return Ok(None);
    };
    let Some(series) = find_media(db, c, MediaKind::Series, ids).await? else {
        return Ok(None);
    };
    sqlx::query_scalar!(
        r#"SELECT e.id FROM items e JOIN item_groups s ON s.id = e."groupId"
           WHERE s."mediaId" = $1 AND s."number" = $2 AND e."number" = $3
           ORDER BY e.id LIMIT 1"#,
        series,
        season,
        number
    )
    .fetch_optional(db)
    .await
}

/// The TMDB id of the series an episode or season belongs to, misses cached.
async fn series_tmdb(conn: &Conn, user: &str, series: &str, c: &mut Caches) -> Option<i32> {
    if let Some(t) = c.series_tmdb.get(series) {
        return *t;
    }
    let raw = conn.item(user, series).await.and_then(|i| i.tmdb);
    let t = raw
        .filter(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|r| r.parse::<i32>().ok())
        .filter(|t| *t != 0);
    c.series_tmdb.insert(series.to_owned(), t);
    t
}

/// `true` when a like was added, `false` for an unmatched item or one already liked.
async fn like(
    db: &PgPool,
    conn: &Conn,
    emby_user: &str,
    user_id: i32,
    item: &Item,
    c: &mut Caches,
) -> Result<bool, String> {
    let sql = |e: sqlx::Error| e.to_string();
    let (kind, tmdb) = match (item.kind.as_str(), &item.series_id) {
        ("Movie", _) => (MediaKind::Movie, tmdb_of(item.tmdb.as_deref())),
        ("Series", _) => (MediaKind::Series, tmdb_of(item.tmdb.as_deref())),
        ("Season" | "Episode", Some(series)) => (
            MediaKind::Series,
            series_tmdb(conn, emby_user, series, c).await,
        ),
        _ => return Ok(false),
    };
    let Some(tmdb) = tmdb else {
        return Ok(false);
    };
    let ids = [(Namespace::TMDB, tmdb.to_string())];
    let Some(media) = find_media(db, c, kind, &ids).await.map_err(sql)? else {
        return Ok(false);
    };
    let (mut group, mut episode) = (None, None);
    match item.kind.as_str() {
        "Season" => {
            let Some(number) = item.episode.and_then(|n| i32::try_from(n).ok()) else {
                return Ok(false);
            };
            group = sqlx::query_scalar!(
                r#"SELECT id FROM item_groups WHERE "mediaId" = $1 AND "number" = $2"#,
                media,
                number
            )
            .fetch_optional(db)
            .await
            .map_err(sql)?;
            if group.is_none() {
                return Ok(false);
            }
        }
        "Episode" => {
            let (Some(season), Some(number)) = (item.season, item.episode) else {
                return Ok(false);
            };
            episode = episode_item(db, c, &ids, season, number)
                .await
                .map_err(sql)?;
            if episode.is_none() {
                return Ok(false);
            }
        }
        _ => {}
    }
    let done = sqlx::query!(
        r#"INSERT INTO likes ("userId", "mediaId", "groupId", "itemId")
           VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING"#,
        user_id,
        media,
        group,
        episode
    )
    .execute(db)
    .await
    .map_err(sql)?;
    Ok(done.rows_affected() > 0)
}

/// `true` when a row was written, `false` for an unmatched item or one Fliks played more recently.
async fn apply(
    db: &PgPool,
    conn: &Conn,
    emby_user: &str,
    user_id: i32,
    item: &Item,
    in_resume: bool,
    c: &mut Caches,
) -> Result<bool, String> {
    let sql = |e: sqlx::Error| e.to_string();
    let p = plan(item, in_resume, Utc::now());
    let found = if item.kind == "Movie" {
        let Some(tmdb) = tmdb_of(item.tmdb.as_deref()) else {
            return Ok(false);
        };
        movie_item(db, c, &[(Namespace::TMDB, tmdb.to_string())])
            .await
            .map_err(sql)?
    } else {
        let Some(series_emby) = &item.series_id else {
            return Ok(false);
        };
        let tmdb = series_tmdb(conn, emby_user, series_emby, c).await;
        let (Some(tmdb), Some(season), Some(number)) = (tmdb, item.season, item.episode) else {
            return Ok(false);
        };
        episode_item(
            db,
            c,
            &[(Namespace::TMDB, tmdb.to_string())],
            season,
            number,
        )
        .await
        .map_err(sql)?
    };
    let Some(found) = found else {
        return Ok(false);
    };
    write(db, user_id, found, &p).await.map_err(sql)
}

/// The database decides whether Fliks' newer state wins.
pub async fn write(db: &PgPool, user: i32, item: i32, p: &Plan) -> sqlx::Result<bool> {
    let row = sqlx::query_scalar!(
        r#"INSERT INTO playback_states ("userId", "itemId", "positionSeconds", "durationSeconds",
               completed, "hiddenFromContinueWatching", "lastPlayedAt", "playedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
           ON CONFLICT ("userId", "itemId") DO UPDATE SET
               "positionSeconds" = EXCLUDED."positionSeconds",
               "durationSeconds" = CASE WHEN EXCLUDED."durationSeconds" > 0
                   THEN EXCLUDED."durationSeconds" ELSE playback_states."durationSeconds" END,
               completed = EXCLUDED.completed,
               -- The same play can hide an item, never undo a "hide" made in Fliks.
               "hiddenFromContinueWatching" = EXCLUDED."hiddenFromContinueWatching"
                   OR (playback_states."lastPlayedAt" = EXCLUDED."lastPlayedAt"
                       AND playback_states."hiddenFromContinueWatching"),
               "lastPlayedAt" = EXCLUDED."lastPlayedAt", "playedAt" = EXCLUDED."playedAt"
           WHERE playback_states."lastPlayedAt" <= EXCLUDED."lastPlayedAt"
           RETURNING id"#,
        user,
        item,
        p.position,
        p.duration,
        p.completed,
        p.hidden,
        p.date
    )
    .fetch_optional(db)
    .await?;
    Ok(row.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        "2030-01-01T00:00:00Z".parse().unwrap()
    }

    fn item(v: serde_json::Value) -> Item {
        Item::from_json(&v)
    }

    #[test]
    fn resume_beats_played_and_a_rewatch_is_not_completed() {
        let it =
            item(json!({"Id":"1","UserData":{"Played":true,"PlaybackPositionTicks":600_000_000}}));
        let p = plan(&it, true, now());
        assert!(!p.completed && !p.hidden);
        assert_eq!(p.position, 60.0);
        let p = plan(&it, false, now());
        assert!(p.completed && !p.hidden);
    }

    #[test]
    fn partial_progress_outside_resume_is_hidden() {
        let it =
            item(json!({"Id":"1","UserData":{"Played":false,"PlaybackPositionTicks":10_000_000}}));
        let p = plan(&it, false, now());
        assert!(p.hidden && !p.completed);
        assert!(!plan(&it, true, now()).hidden);
    }

    #[test]
    fn date_falls_back_through_the_chain() {
        let both = item(
            json!({"UserData":{"LastPlayedDate":"2020-01-02T03:04:05.0000000Z"},
            "DateCreated":"2019-01-01T00:00:00Z","PremiereDate":"2018-01-01T00:00:00Z"}),
        );
        assert_eq!(
            plan(&both, false, now()).date.to_rfc3339(),
            "2020-01-02T03:04:05+00:00"
        );
        let bad = item(
            json!({"UserData":{"LastPlayedDate":"nope"},"DateCreated":"2019-01-01T00:00:00Z"}),
        );
        assert_eq!(plan(&bad, false, now()).date.year_str(), "2019");
        let prem = item(json!({"PremiereDate":"2018-05-06"}));
        assert_eq!(plan(&prem, false, now()).date.year_str(), "2018");
        assert_eq!(plan(&item(json!({})), false, now()).date, now());
    }

    #[test]
    fn ticks_convert_and_duration_defaults_to_zero() {
        let it = item(json!({"RunTimeTicks": 36_005_000_000.0_f64}));
        let p = plan(&it, false, now());
        assert_eq!((p.duration, p.position), (3600.0, 0.0));
        assert_eq!(plan(&item(json!({})), false, now()).duration, 0.0);
    }

    #[test]
    fn tmdb_ids_are_integers_from_one() {
        assert_eq!(tmdb_of(Some(" 12 ")), Some(12));
        for bad in ["0", "-3", "12.5", "1e3", "0x1f", "", "abc"] {
            assert_eq!(tmdb_of(Some(bad)), None, "{bad}");
        }
        assert_eq!(tmdb_of(None), None);
    }

    trait YearStr {
        fn year_str(&self) -> String;
    }
    impl YearStr for DateTime<Utc> {
        fn year_str(&self) -> String {
            self.format("%Y").to_string()
        }
    }
}
