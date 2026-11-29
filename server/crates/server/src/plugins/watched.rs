//! `watched.*` host calls and the consent rows behind them (`plugins.md` rules 81-82).
use super::imports::{db_err, host_err};
use super::runtime::HostError;
use super::runtime::fliks::plugin::{types::ExternalId, watched as w};
use crate::http::auth::Authed;
use crate::libraries::{Visibility, visibility};
use crate::state::AppState;
use chrono::{DateTime, Utc};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind};
use sqlx::PgPool;

const MAX_PAGE: u32 = 500;

pub async fn linked_users(db: &PgPool, plugin: &str) -> sqlx::Result<Vec<u32>> {
    let ids: Vec<i32> = sqlx::query_scalar(
        r#"SELECT l."userId" FROM plugin_user_links l JOIN users u ON u.id = l."userId"
           WHERE l."pluginId" = $1 AND u.enabled ORDER BY 1"#,
    )
    .bind(plugin)
    .fetch_all(db)
    .await?;
    Ok(ids
        .into_iter()
        .filter_map(|i| u32::try_from(i).ok())
        .collect())
}

/// The consent check of every per-user call; `user` as the core's id.
async fn linked(db: &PgPool, plugin: &str, user: u32) -> Result<i32, HostError> {
    let denied = || {
        host_err(
            "ERR_DENIED",
            format!("user {user} has not linked this plugin"),
        )
    };
    let id = i32::try_from(user).map_err(|_| denied())?;
    let ok: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM plugin_user_links l JOIN users u ON u.id = l."userId"
                          WHERE l."pluginId" = $1 AND l."userId" = $2 AND u.enabled)"#,
    )
    .bind(plugin)
    .bind(id)
    .fetch_one(db)
    .await
    .map_err(db_err)?;
    ok.then_some(id).ok_or_else(denied)
}

type Row = (
    i32,
    DateTime<Utc>,
    Option<i32>,
    Option<i32>,
    Vec<String>,
    Vec<String>,
    Vec<String>,
    Vec<String>,
);

pub async fn list(
    st: &AppState,
    plugin: &str,
    user: u32,
    after: u64,
    limit: u32,
) -> Result<w::WatchPage, HostError> {
    let user = linked(&st.db, plugin, user).await?;
    let after = i64::try_from(after).unwrap_or(i64::MAX);
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT h.id, h."playedAt", g."number", i."number", x.provs, x.vals, y.provs, y.vals
           FROM playback_history h
           JOIN items i ON i.id = h."itemId"
           JOIN media m ON m.id = i."mediaId"
           LEFT JOIN item_groups g ON g.id = i."groupId"
           CROSS JOIN LATERAL (SELECT array_agg(e.provider ORDER BY e.provider) AS provs,
                                      array_agg(e.value ORDER BY e.provider) AS vals
                               FROM media_external_ids e WHERE e."mediaId" = i."mediaId") x
           CROSS JOIN LATERAL (SELECT COALESCE(array_agg(e.provider ORDER BY e.provider), '{}') AS provs,
                                      COALESCE(array_agg(e.value ORDER BY e.provider), '{}') AS vals
                               FROM item_external_ids e WHERE e."itemId" = i.id) y
           WHERE h."userId" = $1 AND h.source IS NULL AND h.id > $2
             AND h.id < COALESCE((SELECT min(r.id) FROM playback_history r
                                  WHERE r."userId" = $1 AND r.source IS NULL AND r.id > $2
                                    AND r."createdAt" > now() - interval '5 seconds'), 2147483647)
             AND (m.type = 'movie' OR (m.type = 'series' AND g."number" IS NOT NULL AND i."number" IS NOT NULL))
             AND x.provs IS NOT NULL
           ORDER BY h.id LIMIT $3"#,
    )
    .bind(user)
    .bind(after)
    .bind(i64::from(limit.clamp(1, MAX_PAGE)))
    .fetch_all(&st.db)
    .await
    .map_err(db_err)?;
    let mut next = after;
    let plays = rows
        .into_iter()
        .map(|(id, at, season, episode, provs, vals, eprovs, evals)| {
            next = i64::from(id);
            let ids = |p: Vec<String>, v: Vec<String>| {
                p.into_iter()
                    .zip(v)
                    .map(|(provider, value)| ExternalId { provider, value })
                    .collect()
            };
            w::WatchPlay {
                ids: ids(provs, vals),
                episode_ids: ids(eprovs, evals),
                season: season.and_then(|n| u32::try_from(n).ok()),
                episode: episode.and_then(|n| u32::try_from(n).ok()),
                played_at_ms: at.timestamp_millis(),
            }
        })
        .collect();
    Ok(w::WatchPage {
        plays,
        next_after_id: u64::try_from(next).unwrap_or_default(),
    })
}

/// The items of the first of `ids` (`tmdb`, `tvdb`, `imdb`) that names episodes in a media visible to `vis`.
async fn by_episode_ids(
    db: &PgPool,
    ids: &[ExternalId],
    vis: &Visibility,
) -> Result<Vec<i32>, HostError> {
    for e in ids {
        let Some(p @ (Namespace::TMDB | Namespace::TVDB | Namespace::IMDB)) =
            Namespace::parse(&e.provider)
        else {
            continue;
        };
        let Some(value) = p.core().and_then(|c| c.normalize(&e.value)) else {
            continue;
        };
        let items: Vec<i32> = sqlx::query_scalar(
            r#"SELECT e."itemId" FROM item_external_ids e JOIN items i ON i.id = e."itemId"
               JOIN media m ON m.id = i."mediaId"
               WHERE e.provider = $1 AND e.value = $2
                 AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)
               ORDER BY e."itemId""#,
        )
        .bind(p.as_str())
        .bind(&value)
        .bind(&vis.libs)
        .bind(vis.max_age)
        .bind(vis.unrated)
        .fetch_all(db)
        .await
        .map_err(db_err)?;
        if !items.is_empty() {
            return Ok(items);
        }
    }
    Ok(Vec::new())
}

/// The items a play names: those of every media visible to `vis` holding the first of its tmdb, tvdb and imdb ids
/// that one does.
async fn resolve(
    db: &PgPool,
    play: &w::WatchPlay,
    vis: &Visibility,
) -> Result<Vec<i32>, HostError> {
    let kind = match (play.season, play.episode) {
        (None, None) => MediaKind::Movie,
        (Some(_), Some(_)) => MediaKind::Series,
        _ => {
            return Err(host_err(
                "ERR_VALIDATION",
                "watched.set: season and episode go together",
            ));
        }
    };
    let n = |v: u32| i32::try_from(v).map_err(|_| host_err("ERR_VALIDATION", "number too large"));
    let wanted = play.season.zip(play.episode);
    let wanted = wanted
        .map(|(s, e)| Ok::<_, HostError>((n(s)?, n(e)?)))
        .transpose()?;
    if kind == MediaKind::Series {
        let items = by_episode_ids(db, &play.episode_ids, vis).await?;
        if !items.is_empty() {
            return Ok(items);
        }
    }
    for e in &play.ids {
        let Some(p @ (Namespace::TMDB | Namespace::TVDB | Namespace::IMDB)) =
            Namespace::parse(&e.provider)
        else {
            continue;
        };
        let Some(value) = p.core().and_then(|c| c.normalize(&e.value)) else {
            continue;
        };
        let media = crate::media::external_ids::all_in_libraries(db, kind, p, &value, vis)
            .await
            .map_err(db_err)?;
        if media.is_empty() {
            continue;
        }
        let mut items = Vec::new();
        for m in media {
            let item = match wanted {
                None => crate::playback::item_of(db, m, None).await,
                Some((season, episode)) => {
                    sqlx::query_scalar(
                        r#"SELECT e.id FROM items e JOIN item_groups s ON s.id = e."groupId"
                       WHERE s."mediaId" = $1 AND s."number" = $2 AND e."number" = $3
                       ORDER BY e.id LIMIT 1"#,
                    )
                    .bind(m)
                    .bind(season)
                    .bind(episode)
                    .fetch_optional(db)
                    .await
                }
            }
            .map_err(db_err)?;
            items.extend(item);
        }
        return Ok(items);
    }
    Ok(Vec::new())
}

pub async fn set(
    st: &AppState,
    plugin: &str,
    user: u32,
    play: w::WatchPlay,
) -> Result<bool, HostError> {
    let user = linked(&st.db, plugin, user).await?;
    let at = DateTime::from_timestamp_millis(play.played_at_ms)
        .ok_or_else(|| host_err("ERR_VALIDATION", "watched.set: playedAtMs is out of range"))?;
    let Some(viewer) = Authed::load(&st.db, user).await.map_err(db_err)? else {
        return Ok(false);
    };
    let vis = visibility(&st.db, &viewer).await.map_err(db_err)?;
    let source = format!("plugin:{plugin}");
    let mut changed = false;
    for item in resolve(&st.db, &play, &vis).await? {
        changed |= crate::playback::complete_synced(&st.db, user, item, at, &source)
            .await
            .map_err(db_err)?;
    }
    Ok(changed)
}
