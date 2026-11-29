//! `watched.*` host calls and the consent rows behind them (`plugins.md` rules 81-82).
use super::imports::{db_err, host_err};
use super::runtime::HostError;
use super::runtime::fliks::plugin::{types::ExternalId, watched as w};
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

type Row = (i32, DateTime<Utc>, i32, Option<i32>, Option<i32>);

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
        r#"SELECT h.id, h."playedAt", i."mediaId", g."number", i."number"
           FROM playback_history h
           JOIN items i ON i.id = h."itemId"
           JOIN media m ON m.id = i."mediaId"
           LEFT JOIN item_groups g ON g.id = i."groupId"
           WHERE h."userId" = $1 AND h.source IS NULL AND h.id > $2
             AND (m.type = 'movie' OR (m.type = 'series' AND g."number" IS NOT NULL AND i."number" IS NOT NULL))
             AND EXISTS (SELECT 1 FROM media_external_ids e WHERE e."mediaId" = i."mediaId")
           ORDER BY h.id LIMIT $3"#,
    )
    .bind(user)
    .bind(after)
    .bind(i64::from(limit.clamp(1, MAX_PAGE)))
    .fetch_all(&st.db)
    .await
    .map_err(db_err)?;
    let mut next = after;
    let mut plays = Vec::with_capacity(rows.len());
    for (id, at, media, season, episode) in rows {
        next = i64::from(id);
        let ids = crate::media::external_ids::refs(&st.db, media)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(|e| ExternalId {
                provider: e.provider,
                value: e.value,
            })
            .collect();
        plays.push(w::WatchPlay {
            ids,
            season: season.and_then(|n| u32::try_from(n).ok()),
            episode: episode.and_then(|n| u32::try_from(n).ok()),
            played_at_ms: at.timestamp_millis(),
        });
    }
    Ok(w::WatchPage {
        plays,
        next_after_id: u64::try_from(next).unwrap_or_default(),
    })
}

/// The item a play names: the first of its tmdb, tvdb and imdb ids that the library holds.
async fn resolve(db: &PgPool, play: &w::WatchPlay) -> Result<Option<i32>, HostError> {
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
    let mut media = None;
    for e in &play.ids {
        let Some(p @ (Namespace::TMDB | Namespace::TVDB | Namespace::IMDB)) =
            Namespace::parse(&e.provider)
        else {
            continue;
        };
        let Some(value) = p.core().and_then(|c| c.normalize(&e.value)) else {
            continue;
        };
        media = crate::media::external_ids::find(db, kind, p, &value)
            .await
            .map_err(db_err)?;
        if media.is_some() {
            break;
        }
    }
    let Some(media) = media else {
        return Ok(None);
    };
    let (Some(season), Some(episode)) = (play.season, play.episode) else {
        return crate::playback::item_of(db, media, None)
            .await
            .map_err(db_err);
    };
    let n = |v: u32| i32::try_from(v).map_err(|_| host_err("ERR_VALIDATION", "number too large"));
    sqlx::query_scalar(
        r#"SELECT e.id FROM items e JOIN item_groups s ON s.id = e."groupId"
           WHERE s."mediaId" = $1 AND s."number" = $2 AND e."number" = $3
           ORDER BY e.id LIMIT 1"#,
    )
    .bind(media)
    .bind(n(season)?)
    .bind(n(episode)?)
    .fetch_optional(db)
    .await
    .map_err(db_err)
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
    let Some(item) = resolve(&st.db, &play).await? else {
        return Ok(false);
    };
    crate::playback::complete_synced(&st.db, user, item, at, &format!("plugin:{plugin}"))
        .await
        .map_err(db_err)
}
