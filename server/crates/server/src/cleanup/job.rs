//! The `MediaCleanup` job (`cleanup.md` rules 15-24): flag, then act on what is due.
use super::{
    db::{self, Scope},
    rules,
};
use crate::{
    ingest::load_media,
    media::service::{
        delete_media_file, remove_media_folder, remove_media_with_dir, set_media_monitored,
        set_season_monitored,
    },
    notifications,
    requests::services,
    settings,
    state::AppState,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use tokio::sync::OwnedMutexGuard;

type Key = (i32, Option<i32>, Option<i32>);

const MAX_PER_RUN_KEY: &str = "cleanup_max_per_run";
const DEFAULT_MAX_PER_RUN: i64 = 10;

pub async fn run(st: &AppState) -> Result<(), String> {
    let flagged = flag(st).await.map_err(|e| e.to_string())?;
    let max = settings::text(&st.db, MAX_PER_RUN_KEY)
        .await
        .map_err(|e| e.to_string())?
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|n| *n >= 0)
        .unwrap_or(DEFAULT_MAX_PER_RUN);
    let due = db::due(&st.db, max).await.map_err(|e| e.to_string())?;
    let (mut done, mut failed) = (0, 0);
    for d in &due {
        match act(st, d.media, d.scope(), false).await {
            Ok(true) => done += 1,
            Ok(false) => {}
            Err(e) => {
                failed += 1;
                tracing::warn!("MediaCleanup: media #{} not cleaned: {e}", d.media);
            }
        }
    }
    super::retention::run(st).await;
    crate::livetv::recordings::retention::run(st).await;
    tracing::info!(
        "MediaCleanup: {flagged} newly flagged, {done} cleaned, {failed} failed (cap {max})"
    );
    Ok(())
}

/// Syncs `cleanup_candidates` with the enabled rules; the lowest rule id wins a scope. Returns the new flags.
pub async fn flag(st: &AppState) -> sqlx::Result<usize> {
    let mut claimed: HashMap<Key, (i32, Option<i32>)> = HashMap::new();
    for r in db::rules_enabled(&st.db).await? {
        let matched = match rules::matched(&st.db, &r.criteria.0, &r.levels, &r.action).await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("MediaCleanup: rule #{} skipped: {e}", r.id);
                continue;
            }
        };
        for m in matched {
            claimed
                .entry((m.id, m.season_id, m.episode_id))
                .or_insert((r.id, r.grace_days));
        }
    }
    let keys: Vec<Key> = claimed.keys().copied().collect();
    let medias: Vec<i32> = keys.iter().map(|k| k.0).collect();
    let seasons: Vec<Option<i32>> = keys.iter().map(|k| k.1).collect();
    let episodes: Vec<Option<i32>> = keys.iter().map(|k| k.2).collect();
    sqlx::query(
        r#"DELETE FROM cleanup_candidates c WHERE NOT EXISTS (
             SELECT 1 FROM UNNEST($1::int[], $2::int[], $3::int[]) AS t(m, s, e)
             WHERE t.m = c."mediaId" AND t.s IS NOT DISTINCT FROM c."groupId"
               AND t.e IS NOT DISTINCT FROM c."itemId")"#,
    )
    .bind(&medias)
    .bind(&seasons)
    .bind(&episodes)
    .execute(&st.db)
    .await?;
    let rule_ids: Vec<i32> = keys.iter().map(|k| claimed[k].0).collect();
    let graces: Vec<Option<i32>> = keys.iter().map(|k| claimed[k].1).collect();
    let fresh: Vec<i32> = sqlx::query_scalar(
        r#"WITH up AS (
             INSERT INTO cleanup_candidates ("mediaId", "groupId", "itemId", "ruleId", "deleteAt")
             SELECT t.m, t.s, t.e, t.r, now() + make_interval(days => t.g)
             FROM UNNEST($1::int[], $2::int[], $3::int[], $4::int[], $5::int[]) AS t(m, s, e, r, g)
             ON CONFLICT ("mediaId", "groupId", "itemId") DO UPDATE SET "ruleId" = EXCLUDED."ruleId",
               "deleteAt" = COALESCE(cleanup_candidates."deleteAt", EXCLUDED."deleteAt")
             RETURNING id, "deleteAt", (xmax = 0) AS inserted)
           SELECT id FROM up WHERE inserted AND "deleteAt" IS NOT NULL"#,
    )
    .bind(&medias)
    .bind(&seasons)
    .bind(&episodes)
    .bind(&rule_ids)
    .bind(&graces)
    .fetch_all(&st.db)
    .await?;
    remind(st, &fresh).await?;
    Ok(fresh.len())
}

#[derive(sqlx::FromRow)]
struct Due {
    id: i32,
    media: i32,
    title: String,
    delete_at: String,
    days_left: i32,
    thresholds: Vec<i32>,
    last: Option<i32>,
    season: Option<i32>,
    episode: Option<i32>,
}

/// Sends `media.leaving_soon` for the newly flagged candidates and each threshold newly crossed (rules 27-28).
async fn remind(st: &AppState, fresh: &[i32]) -> sqlx::Result<()> {
    let rows: Vec<Due> = sqlx::query_as(
        r#"SELECT c.id, c."mediaId" AS media, m.title, iso_ms(c."deleteAt") AS delete_at,
             CEIL(EXTRACT(EPOCH FROM (c."deleteAt" - now())) / 86400)::int AS days_left,
             r."reminderDays" AS thresholds, c."lastReminderDays" AS last,
             s."number" AS season, e."number" AS episode
           FROM cleanup_candidates c JOIN media m ON m.id = c."mediaId"
           JOIN cleanup_rules r ON r.id = c."ruleId"
           LEFT JOIN item_groups s ON s.id = c."groupId" LEFT JOIN items e ON e.id = c."itemId"
           WHERE c."deleteAt" > now()"#,
    )
    .fetch_all(&st.db)
    .await?;
    for d in rows {
        let crossed = d
            .thresholds
            .iter()
            .copied()
            .filter(|t| *t >= d.days_left)
            .min();
        let new = crossed.is_some_and(|t| d.last.is_none_or(|l| t < l));
        if !new && !fresh.contains(&d.id) {
            continue;
        }
        if let Some(t) = crossed.filter(|_| new) {
            sqlx::query(r#"UPDATE cleanup_candidates SET "lastReminderDays" = $2 WHERE id = $1"#)
                .bind(d.id)
                .bind(t)
                .execute(&st.db)
                .await?;
        }
        let mut p = notifications::payload!({"title": d.title, "mediaId": d.media, "deleteAt": d.delete_at, "daysLeft": d.days_left});
        scope_numbers(&mut p, d.season, d.episode);
        services::notify(st, "media.leaving_soon", p, None);
    }
    Ok(())
}

/// Adds `seasonNumber` / `episodeNumber` to a notification payload when scoped.
fn scope_numbers(payload: &mut Map<String, Value>, season: Option<i32>, episode: Option<i32>) {
    if let Some(s) = season {
        payload.insert("seasonNumber".into(), json!(s));
    }
    if let Some(e) = episode {
        payload.insert("episodeNumber".into(), json!(e));
    }
}

/// Runs the action of a scope's candidate under the media lock; `Ok(false)` when it is gone or, unless
/// `explicit` (delete-now), no longer due.
pub async fn act(st: &AppState, id: i32, scope: Scope, explicit: bool) -> Result<bool, String> {
    let lock = st.ingest.media.lock(id).await;
    let Some((action, delete_series_when_empty)) =
        db::candidate_action(&st.db, id, scope, !explicit)
            .await
            .map_err(|e| e.to_string())?
    else {
        return Ok(false);
    };
    // a flag-only rule has no action of its own: an explicit delete-now removes the media
    let action = match action.as_str() {
        "none" if explicit => "delete".to_owned(),
        "none" => return Ok(false),
        _ => action,
    };
    if scope.season.is_some() {
        act_scope(st, id, scope, &action, delete_series_when_empty, lock).await?;
    } else if action == "delete_files_unmonitor" {
        unmonitor_whole(st, id, &action, lock).await?;
    } else {
        remove_whole(st, id, &action, lock).await?;
    }
    Ok(true)
}

async fn unmonitor_whole(
    st: &AppState,
    id: i32,
    action: &str,
    lock: OwnedMutexGuard<()>,
) -> Result<(), String> {
    let media = load_media(&st.db, id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("media not found")?;
    let files: Vec<i32> =
        sqlx::query_scalar(r#"SELECT id FROM media_files WHERE "mediaId" = $1 ORDER BY id"#)
            .bind(id)
            .fetch_all(&st.db)
            .await
            .map_err(|e| e.to_string())?;
    for f in files {
        delete_media_file(st, &media, f, true)
            .await
            .map_err(|e| e.text())?;
    }
    set_media_monitored(st, &[id], false)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query(r#"DELETE FROM cleanup_candidates WHERE "mediaId" = $1 AND "groupId" IS NULL AND "itemId" IS NULL"#)
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(|e| e.to_string())?;
    drop(lock);
    services::notify(
        st,
        "media.cleaned_up",
        notifications::payload!({"title": media.title, "mediaId": id, "action": action}),
        None,
    );
    Ok(())
}

/// Deletes the media row and its folder; the lock is held until the folder is gone.
async fn remove_whole(
    st: &AppState,
    id: i32,
    action: &str,
    lock: OwnedMutexGuard<()>,
) -> Result<(), String> {
    let (media, dirs) = remove_media_with_dir(st, &lock, id)
        .await
        .map_err(|e| e.text())?;
    let mut failed = None;
    for dir in dirs {
        if let Err(e) = remove_media_folder(dir).await {
            failed.get_or_insert(e);
        }
    }
    if let Some(e) = failed {
        return Err(e);
    }
    drop(lock);
    services::notify(
        st,
        "media.cleaned_up",
        notifications::payload!({"title": media.title, "mediaId": id, "action": action}),
        None,
    );
    Ok(())
}

/// Season or episode scope (`cleanup.md` rule 16b): delete its files, unmonitor it, then the series if empty.
async fn act_scope(
    st: &AppState,
    id: i32,
    scope: Scope,
    action: &str,
    delete_series_when_empty: bool,
    lock: OwnedMutexGuard<()>,
) -> Result<(), String> {
    let err = |e: sqlx::Error| e.to_string();
    let media = load_media(&st.db, id)
        .await
        .map_err(err)?
        .ok_or("media not found")?;
    let (season, episode): (Option<i32>, Option<i32>) = sqlx::query_as(
        r#"SELECT (SELECT "number" FROM item_groups WHERE id = $1),
                  (SELECT "number" FROM items WHERE id = $2)"#,
    )
    .bind(scope.season)
    .bind(scope.episode)
    .fetch_one(&st.db)
    .await
    .map_err(err)?;
    let files: Vec<i32> = sqlx::query_scalar(
        r#"SELECT f.id FROM media_files f WHERE f."mediaId" = $1
        AND ($2::int IS NULL OR EXISTS (SELECT 1 FROM item_parts p WHERE p."mediaFileId" = f.id AND p."itemId" = $2))
        AND ($3::int IS NULL OR EXISTS (SELECT 1 FROM item_parts p JOIN items i ON i.id = p."itemId" WHERE p."mediaFileId" = f.id AND i."groupId" = $3))
        ORDER BY f.id"#,
    )
    .bind(id)
    .bind(scope.episode)
    .bind(scope.season)
    .fetch_all(&st.db)
    .await
    .map_err(err)?;
    for f in files {
        delete_media_file(st, &media, f, true)
            .await
            .map_err(|e| e.text())?;
    }
    if let Some(episode) = scope.episode {
        sqlx::query("UPDATE items SET monitored = false WHERE id = $1")
            .bind(episode)
            .execute(&st.db)
            .await
            .map_err(err)?;
    } else if let Some(season) = scope.season {
        set_season_monitored(st, season, false).await.map_err(err)?;
    }
    sqlx::query(
        r#"DELETE FROM cleanup_candidates WHERE "mediaId" = $1 AND "groupId" = $2
        AND ($3::int IS NULL OR "itemId" = $3)"#,
    )
    .bind(id)
    .bind(scope.season)
    .bind(scope.episode)
    .execute(&st.db)
    .await
    .map_err(err)?;
    let empty = !sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (SELECT 1 FROM media_files WHERE "mediaId" = $1)"#,
    )
    .bind(id)
    .fetch_one(&st.db)
    .await
    .map_err(err)?;
    let mut p = notifications::payload!({"title": media.title, "mediaId": id, "action": action});
    scope_numbers(&mut p, season, episode);
    services::notify(st, "media.cleaned_up", p, None);
    if delete_series_when_empty && empty {
        remove_whole(st, id, "delete", lock).await?;
    }
    Ok(())
}
