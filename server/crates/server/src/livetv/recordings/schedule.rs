//! What gets recorded (`livetv-recordings.md`): rows against the guide, the rules, who may keep asking.
//! Every entry point that writes holds `Shared::edit`.
use super::{
    Owner, Recording, changed, is_restricted, library_for, owner, poke, restricted_groups,
};
use crate::{
    http::json::iso_ms,
    livetv::{
        channels::Visible,
        guide_reads::{ranked, shifted},
        model::Program,
    },
    state::AppState,
};
use chrono::{DateTime, Duration, Utc};
use fliks_domain::livetv::recording::{self, Entry, SLIDE, episode_key, series_key};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgPool};
use std::collections::{HashMap, HashSet};

/// How far ahead rules look; the guide keeps at most this much.
const AHEAD: Duration = Duration::days(30);

#[derive(Debug, Clone, FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct Channel {
    pub id: i32,
    pub name: String,
    pub group_name: Option<String>,
    pub guide_channel_id: Option<String>,
    pub guide_shift_minutes: i32,
}

#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Rule {
    pub id: i32,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub updated_at: DateTime<Utc>,
    pub user_id: i32,
    pub any_channel: bool,
    pub channel_id: Option<i32>,
    pub title: String,
    #[serde(skip)]
    pub series_key: String,
    pub media_type: String,
    pub new_only: bool,
    pub pad_before: i32,
    pub pad_after: i32,
    pub keep_last: Option<i32>,
    pub delete_watched: bool,
    pub enabled: bool,
}

pub async fn channels(db: &PgPool, ids: &[i32]) -> sqlx::Result<Vec<Channel>> {
    sqlx::query_as(
        r#"SELECT id, name, "groupName", "guideChannelId", "guideShiftMinutes" FROM livetv_channels
           WHERE id = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await
}

/// The guide of `channels` overlapping `[from, to)`, in the times clients see, by channel id.
pub async fn guide_of(
    db: &PgPool,
    channels: &[Channel],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> sqlx::Result<HashMap<i32, Vec<Program>>> {
    let ids: Vec<String> = channels
        .iter()
        .filter_map(|c| c.guide_channel_id.clone())
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let reach = Duration::minutes(i64::from(
        channels
            .iter()
            .map(|c| c.guide_shift_minutes.unsigned_abs())
            .max()
            .unwrap_or(0),
    ));
    let mut rows: HashMap<String, Vec<Program>> = HashMap::new();
    for p in ranked(db, &ids, from - reach, to + reach).await? {
        rows.entry(p.guide_channel_id.clone()).or_default().push(p);
    }
    Ok(channels
        .iter()
        .map(|c| {
            let guide = c.guide_channel_id.as_deref();
            let rows = guide
                .and_then(|g| rows.get(g))
                .map_or(&[][..], Vec::as_slice);
            let mine = shifted(rows, guide, c.guide_shift_minutes)
                .into_iter()
                .filter(|p| p.starts_at < to && p.ends_at > from)
                .collect();
            (c.id, mine)
        })
        .collect())
}

pub fn keys_of(p: &Program) -> (String, Option<String>) {
    (
        series_key(p.series_id.as_deref(), &p.title),
        episode_key(
            p.season_number,
            p.episode_number,
            p.series_id.as_deref(),
            p.subtitle.as_deref(),
        ),
    )
}

/// The row of an airing, or the active one already there with the longer padding:
/// its id, `true` when new, and the library it lands in.
pub async fn upsert(
    c: &mut PgConnection,
    ch: &Channel,
    p: &Program,
    media_type: &str,
    pads: (i32, i32),
    restricted: bool,
    library: i32,
) -> sqlx::Result<(i32, bool, Option<i32>)> {
    let (series, episode) = keys_of(p);
    sqlx::query_as(
        r#"INSERT INTO livetv_recordings ("channelId", "channelName", "groupName", "guideChannelId", title, subtitle,
             description, "iconUrl", "seasonNumber", "episodeNumber", "seriesKey", "episodeKey", year, "mediaType",
             "startsAt", "endsAt", "padBefore", "padAfter", restricted, "libraryId")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)
           ON CONFLICT ("channelId", "startsAt") WHERE state IN ('scheduled', 'recording') DO UPDATE SET
             "padBefore" = GREATEST(livetv_recordings."padBefore", EXCLUDED."padBefore"),
             "padAfter" = GREATEST(livetv_recordings."padAfter", EXCLUDED."padAfter")
           RETURNING id, (xmax = 0), "libraryId""#,
    )
    .bind(ch.id)
    .bind(&ch.name)
    .bind(&ch.group_name)
    .bind(&ch.guide_channel_id)
    .bind(&p.title)
    .bind(&p.subtitle)
    .bind(&p.description)
    .bind(&p.icon_url)
    .bind(p.season_number)
    .bind(p.episode_number)
    .bind(series)
    .bind(episode)
    .bind(p.year)
    .bind(media_type)
    .bind(p.starts_at)
    .bind(p.ends_at)
    .bind(pads.0)
    .bind(pads.1)
    .bind(restricted)
    .bind(library)
    .fetch_one(c)
    .await
}

/// Asking by hand takes back an earlier "leave".
pub async fn request_by_hand(c: &mut PgConnection, recording: i32, user: i32) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE livetv_recording_requests SET "left" = false WHERE "recordingId" = $1 AND "userId" = $2"#)
        .bind(recording)
        .bind(user)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        r#"INSERT INTO livetv_recording_requests ("recordingId", "userId", kind) VALUES ($1, $2, 'hand')
           ON CONFLICT ("recordingId", "userId", "ruleId") WHERE "userId" IS NOT NULL DO NOTHING"#,
    )
    .bind(recording)
    .bind(user)
    .execute(c)
    .await
    .map(drop)
}

/// A rule never adds back someone who left; `true` when it added its owner.
async fn request_by_rule(c: &mut PgConnection, recording: i32, rule: &Rule) -> sqlx::Result<bool> {
    let done = sqlx::query(
        r#"INSERT INTO livetv_recording_requests ("recordingId", "userId", "ruleId", kind)
           SELECT $1, $2, $3, 'rule' WHERE NOT EXISTS
             (SELECT 1 FROM livetv_recording_requests WHERE "recordingId" = $1 AND "userId" = $2 AND "left")
           ON CONFLICT ("recordingId", "userId", "ruleId") WHERE "userId" IS NOT NULL DO NOTHING"#,
    )
    .bind(recording)
    .bind(rule.user_id)
    .bind(rule.id)
    .execute(c)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Whether one of `libraries` already holds this numbered episode.
async fn on_disk(db: &PgPool, p: &Program, libraries: &[i32]) -> sqlx::Result<bool> {
    let (Some(season), Some(episode)) = (p.season_number, p.episode_number) else {
        return Ok(false);
    };
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media m JOIN item_groups g ON g."mediaId" = m.id
             JOIN items e ON e."groupId" = g.id
             WHERE m.type = 'series' AND lower(m.title) = lower($1) AND m."libraryId" = ANY($4)
               AND g."number" = $2 AND e."number" = $3
               AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id))"#,
    )
    .bind(&p.title)
    .bind(season)
    .bind(episode)
    .bind(libraries)
    .fetch_one(db)
    .await
}

/// What a rule reads: its owner, every channel they see and those of them it looks at.
struct Scope {
    owner: Owner,
    seen: Vec<i32>,
    channels: Vec<Channel>,
}

/// `None` when its owner may record nothing.
async fn scope(db: &PgPool, rule: &Rule) -> sqlx::Result<Option<Scope>> {
    let Some(owner) = owner(db, rule.user_id).await? else {
        return Ok(None);
    };
    let visible = Visible::new(rule.user_id, &owner.denied);
    let seen: Vec<i32> = visible
        .list(db, None)
        .await?
        .0
        .iter()
        .map(|c| c.id)
        .collect();
    let ids: Vec<i32> = match rule.channel_id {
        _ if rule.any_channel => seen.clone(),
        Some(id) => seen.iter().copied().filter(|i| *i == id).collect(),
        None => vec![],
    };
    let mut channels = channels(db, &ids).await?;
    // The order the owner lists them in, so a repeat airs on their first one.
    channels.sort_by_key(|c| ids.iter().position(|i| *i == c.id));
    Ok(Some(Scope {
        owner,
        seen,
        channels,
    }))
}

async fn expand_rule(
    st: &AppState,
    rule: &Rule,
    scope: &Scope,
    guide: &HashMap<i32, Vec<Program>>,
) -> sqlx::Result<bool> {
    let Scope {
        owner: who,
        seen,
        channels,
    } = scope;
    let mut airings: Vec<(&Channel, &Program)> = channels
        .iter()
        .flat_map(|c| guide.get(&c.id).into_iter().flatten().map(move |p| (c, p)))
        .filter(|(_, p)| keys_of(p).0 == rule.series_key && (p.is_new || !rule.new_only))
        .collect();
    airings.sort_by_key(|(_, p)| p.starts_at);
    let restricted = restricted_groups(&st.db).await?;
    let mut any = false;
    for (ch, p) in airings {
        let closed = is_restricted(&restricted, ch.group_name.as_deref());
        let Some(library) = library_for(&st.db, closed, &rule.media_type).await? else {
            continue;
        };
        if !who.libraries.contains(&library) {
            continue;
        }
        let (series, episode) = keys_of(p);
        // Only what the owner may see counts; a failed airing keeps its requesters from a second try.
        let known: Option<(i32, String)> = sqlx::query_as(
            r#"SELECT id, state FROM livetv_recordings r
               WHERE "seriesKey" = $1 AND CASE WHEN $2::text IS NULL THEN "startsAt" = $3 ELSE "episodeKey" = $2 END
                 AND CASE
                   WHEN state IN ('scheduled', 'recording') THEN "channelId" = ANY($4) AND "libraryId" = ANY($5)
                   WHEN state IN ('importing', 'done') THEN "libraryId" = ANY($5)
                   ELSE EXISTS (SELECT 1 FROM livetv_recording_requests q WHERE q."recordingId" = r.id
                          AND q."userId" = $6 AND (q."left" OR (state = 'failed' AND "channelId" = $7 AND "startsAt" = $3)))
                 END
               ORDER BY state IN ('scheduled', 'recording') DESC, id LIMIT 1"#,
        )
        .bind(series)
        .bind(episode)
        .bind(p.starts_at)
        .bind(seen)
        .bind(&who.libraries)
        .bind(rule.user_id)
        .bind(ch.id)
        .fetch_optional(&st.db)
        .await?;
        // Read before the transaction: it needs a second connection.
        let joined = match known {
            Some((id, state)) if state == "scheduled" || state == "recording" => Some(id),
            Some(_) => continue,
            None if on_disk(&st.db, p, &who.libraries).await? => continue,
            None => None,
        };
        let mut tx = st.db.begin().await?;
        let id = match joined {
            Some(id) => id,
            None => {
                let pads = (rule.pad_before, rule.pad_after);
                let (id, new, joined) =
                    upsert(&mut tx, ch, p, &rule.media_type, pads, closed, library).await?;
                if !new && !joined.is_some_and(|l| who.libraries.contains(&l)) {
                    continue;
                }
                id
            }
        };
        if request_by_rule(&mut tx, id, rule).await? {
            sqlx::query(
                r#"UPDATE livetv_recordings SET "padBefore" = GREATEST("padBefore", $2),
                   "padAfter" = GREATEST("padAfter", $3) WHERE id = $1"#,
            )
            .bind(id)
            .bind(rule.pad_before)
            .bind(rule.pad_after)
            .execute(&mut *tx)
            .await?;
            any = true;
        }
        tx.commit().await?;
    }
    Ok(any)
}

/// Schedules what the enabled rules match, `only` one of them or all. The caller holds `edit`.
pub async fn expand(st: &AppState, only: Option<i32>) -> sqlx::Result<bool> {
    let rules: Vec<Rule> = sqlx::query_as(
        r#"SELECT * FROM livetv_recording_rules WHERE enabled AND ($1::int IS NULL OR id = $1) ORDER BY id"#,
    )
    .bind(only)
    .fetch_all(&st.db)
    .await?;
    let mut scoped = vec![];
    for rule in &rules {
        match scope(&st.db, rule).await {
            Ok(s) => scoped.extend(s.map(|s| (rule, s))),
            Err(e) => tracing::warn!("recording rule #{} not expanded: {e}", rule.id),
        }
    }
    let read: HashMap<i32, &Channel> = scoped
        .iter()
        .flat_map(|(_, s)| &s.channels)
        .map(|c| (c.id, c))
        .collect();
    let read: Vec<Channel> = read.into_values().cloned().collect();
    let now = Utc::now();
    let guide = guide_of(&st.db, &read, now, now + AHEAD).await?;
    let mut any = false;
    for (rule, scope) in scoped {
        match expand_rule(st, rule, &scope, &guide).await {
            Ok(added) => any |= added,
            Err(e) => tracing::warn!("recording rule #{} not expanded: {e}", rule.id),
        }
    }
    Ok(any)
}

fn entry<'a>(p: &'a Program, (series, episode): &'a (String, Option<String>)) -> Entry<'a> {
    Entry {
        starts: p.starts_at,
        title: &p.title,
        series_key: series,
        episode_key: episode.as_deref(),
    }
}

async fn follow(c: &mut PgConnection, row: &Recording, p: &Program) -> sqlx::Result<bool> {
    // On air: only its times may still move.
    if row.state == "recording" {
        let done = sqlx::query(
            r#"UPDATE livetv_recordings SET "startsAt" = $2, "endsAt" = $3
               WHERE id = $1 AND state = 'recording' AND ("startsAt", "endsAt") IS DISTINCT FROM ($2, $3)"#,
        )
        .bind(row.id)
        .bind(p.starts_at)
        .bind(p.ends_at)
        .execute(c)
        .await?;
        return Ok(done.rows_affected() > 0);
    }
    let (_, episode) = keys_of(p);
    let done = sqlx::query(
        r#"UPDATE livetv_recordings SET "startsAt" = $2, "endsAt" = $3, title = $4, subtitle = $5,
             description = $6, "iconUrl" = $7, "seasonNumber" = $8, "episodeNumber" = $9, "episodeKey" = $10, year = $11
           WHERE id = $1 AND state IN ('scheduled', 'recording')
             AND ("startsAt", "endsAt", title, subtitle, "seasonNumber", "episodeNumber")
                 IS DISTINCT FROM ($2, $3, $4, $5, $8, $9)"#,
    )
    .bind(row.id)
    .bind(p.starts_at)
    .bind(p.ends_at)
    .bind(&p.title)
    .bind(&p.subtitle)
    .bind(&p.description)
    .bind(&p.icon_url)
    .bind(p.season_number)
    .bind(p.episode_number)
    .bind(episode)
    .bind(p.year)
    .execute(c)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Writes all moves at once: two rows may swap starts, so each leaves for a free value first.
async fn follow_all(st: &AppState, moves: &[(&Recording, &Program)]) -> sqlx::Result<bool> {
    let mut tx = st.db.begin().await?;
    for (row, p) in moves {
        if p.starts_at != row.starts_at {
            sqlx::query(
                r#"UPDATE livetv_recordings SET "startsAt" = to_timestamp(-id)
                   WHERE id = $1 AND state IN ('scheduled', 'recording')"#,
            )
            .bind(row.id)
            .execute(&mut *tx)
            .await?;
        }
    }
    let mut any = false;
    for (row, p) in moves {
        any |= follow(&mut tx, row, p).await?;
    }
    tx.commit().await?;
    Ok(any)
}

/// Moves the active rows to where the guide now puts their programme (rule D6).
async fn reconcile(st: &AppState) -> sqlx::Result<bool> {
    let now = Utc::now();
    let mut rows: Vec<Recording> = super::active(&st.db)
        .await?
        .into_iter()
        .filter(|r| r.channel_id.is_some() && r.padded_end() > now)
        .collect();
    let Some(first) = rows.iter().map(|r| r.starts_at).min() else {
        return Ok(false);
    };
    let last = rows.iter().map(|r| r.ends_at).max().unwrap_or(first);
    let ids: Vec<i32> = rows.iter().filter_map(|r| r.channel_id).collect();
    let channels = channels(&st.db, &ids).await?;
    let guide = guide_of(&st.db, &channels, first - SLIDE, last + SLIDE).await?;
    let by_hand: HashSet<i32> = sqlx::query_scalar(
        r#"SELECT "recordingId" FROM livetv_recording_requests WHERE kind = 'hand' AND NOT "left""#,
    )
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    // Exact matches first, so a moving row never takes the slot of one that stayed.
    rows.sort_by_key(|r| {
        let stays = guide
            .get(&r.channel_id.unwrap_or_default())
            .is_some_and(|g| {
                g.iter().any(|p| {
                    p.starts_at == r.starts_at
                        && p.title == r.title
                        && keys_of(p).1 == r.episode_key
                })
            });
        !stays
    });
    // The slots of rows that stay where they are; matched again until no move lands on one.
    let mut held: HashSet<(i32, DateTime<Utc>)> = HashSet::new();
    let moves = loop {
        let mut moves: Vec<(&Recording, &Program)> = vec![];
        for row in &rows {
            let channel = row.channel_id.unwrap_or_default();
            let Some(programmes) = guide.get(&channel) else {
                continue;
            };
            let programmes: Vec<&Program> = programmes
                .iter()
                .filter(|p| {
                    row.state != "recording"
                        || (p.starts_at < row.ends_at && p.ends_at > row.starts_at)
                })
                .collect();
            let keys: Vec<_> = programmes.iter().map(|p| keys_of(p)).collect();
            let entries: Vec<Entry> = programmes
                .iter()
                .zip(&keys)
                .map(|(p, k)| entry(p, k))
                .collect();
            let taken: Vec<DateTime<Utc>> = held
                .iter()
                .filter(|(c, t)| *c == channel && *t != row.starts_at)
                .map(|(_, t)| *t)
                .chain(
                    moves
                        .iter()
                        .filter(|(o, _)| o.channel_id == row.channel_id)
                        .map(|(_, p)| p.starts_at),
                )
                .collect();
            let me = Entry {
                starts: row.starts_at,
                title: &row.title,
                series_key: &row.series_key,
                episode_key: row.episode_key.as_deref(),
            };
            if let Some(i) = recording::find(me, &entries, &taken) {
                moves.push((row, programmes[i]));
            }
        }
        let stuck: Vec<(i32, DateTime<Utc>)> = rows
            .iter()
            .filter(|r| !moves.iter().any(|(m, _)| m.id == r.id))
            .filter_map(|r| Some((r.channel_id?, r.starts_at)))
            .filter(|(c, t)| {
                !held.contains(&(*c, *t))
                    && moves
                        .iter()
                        .any(|(m, p)| m.channel_id == Some(*c) && p.starts_at == *t)
            })
            .collect();
        if stuck.is_empty() {
            break moves;
        }
        held.extend(stuck);
    };
    let matched: HashSet<i32> = moves.iter().map(|(r, _)| r.id).collect();
    let mut any = follow_all(st, &moves).await?;
    // Only rules wanted it and the guide now shows something else there.
    for row in rows
        .iter()
        .filter(|r| r.state == "scheduled" && !matched.contains(&r.id) && !by_hand.contains(&r.id))
    {
        let replaced = guide
            .get(&row.channel_id.unwrap_or_default())
            .is_some_and(|g| {
                g.iter()
                    .any(|p| p.starts_at < row.ends_at && p.ends_at > row.starts_at)
            });
        if !replaced {
            continue;
        }
        let done =
            sqlx::query("DELETE FROM livetv_recordings WHERE id = $1 AND state = 'scheduled'")
                .bind(row.id)
                .execute(&st.db)
                .await;
        match done {
            Ok(d) => any |= d.rows_affected() > 0,
            Err(e) => tracing::warn!("recording #{} not reconciled: {e}", row.id),
        }
    }
    Ok(any)
}

/// A rule or a row whose channel was deleted never becomes "any channel".
async fn channels_gone(db: &PgPool) -> sqlx::Result<bool> {
    sqlx::query(
        r#"UPDATE livetv_recording_rules SET enabled = false WHERE enabled AND NOT "anyChannel" AND "channelId" IS NULL"#,
    )
    .execute(db)
    .await?;
    let done = sqlx::query(
        r#"UPDATE livetv_recordings SET state = 'failed', reason = 'channel_gone'
           WHERE "channelId" IS NULL AND state IN ('scheduled', 'recording')"#,
    )
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// After a guide sync, and after a channel's guide, shift or existence changes.
pub async fn guide_changed(st: &AppState) {
    let done = {
        let _edit = st.livetv.recordings.edit.lock().await;
        async {
            let gone = channels_gone(&st.db).await?;
            let moved = reconcile(st).await?;
            let added = expand(st, None).await?;
            Ok::<bool, sqlx::Error>(gone || moved || added)
        }
        .await
    };
    match done {
        Ok(true) => changed(st),
        Ok(false) => poke(st),
        Err(e) => tracing::warn!("recordings not reconciled with the guide: {e}"),
    }
}

/// Rows left without a requester: forgotten while only scheduled, else cancelled. Someone who left
/// keeps the row as cancelled, so the episode is not scheduled again.
pub async fn drop_unwanted(c: &mut PgConnection, ids: &[i32]) -> sqlx::Result<()> {
    const UNWANTED: &str = r#"r.id = ANY($1) AND r.state IN ('scheduled', 'recording') AND NOT EXISTS
        (SELECT 1 FROM livetv_recording_requests q WHERE q."recordingId" = r.id AND NOT q."left")"#;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"DELETE FROM livetv_recordings r WHERE {UNWANTED} AND r.state = 'scheduled' AND NOT EXISTS
             (SELECT 1 FROM livetv_recording_requests q WHERE q."recordingId" = r.id AND q."left")"#
    )))
    .bind(ids)
    .execute(&mut *c)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE livetv_recordings r SET state = 'cancelled', reason = NULL WHERE {UNWANTED}"
    )))
    .bind(ids)
    .execute(c)
    .await
    .map(drop)
}

async fn sweep_in(st: &AppState) -> sqlx::Result<bool> {
    let users: Vec<i32> = sqlx::query_scalar(
        r#"SELECT DISTINCT q."userId" FROM livetv_recording_requests q
           JOIN livetv_recordings r ON r.id = q."recordingId"
           WHERE r.state IN ('scheduled', 'recording') AND q."userId" IS NOT NULL AND NOT q."left""#,
    )
    .fetch_all(&st.db)
    .await?;
    let mut lost = vec![];
    for user in users {
        let denied = match owner(&st.db, user).await? {
            Some(o) if o.denied.is_empty() => continue,
            Some(o) => Some(
                o.denied
                    .iter()
                    .map(|g| fliks_domain::livetv::names::fold_group_key(g))
                    .collect::<HashSet<_>>(),
            ),
            None => None,
        };
        let asked: Vec<(i32, Option<String>)> = sqlx::query_as(
            r#"SELECT r.id, c."groupName" FROM livetv_recordings r
               JOIN livetv_recording_requests q ON q."recordingId" = r.id
               LEFT JOIN livetv_channels c ON c.id = r."channelId"
               WHERE r.state IN ('scheduled', 'recording') AND q."userId" = $1"#,
        )
        .bind(user)
        .fetch_all(&st.db)
        .await?;
        let closed: Vec<i32> = asked
            .into_iter()
            .filter(|(_, g)| {
                denied
                    .as_ref()
                    .is_none_or(|d| is_restricted(d, g.as_deref()))
            })
            .map(|(id, _)| id)
            .collect();
        if closed.is_empty() {
            continue;
        }
        let mut tx = st.db.begin().await?;
        sqlx::query(r#"DELETE FROM livetv_recording_requests WHERE "userId" = $1 AND "recordingId" = ANY($2)"#)
            .bind(user)
            .bind(&closed)
            .execute(&mut *tx)
            .await?;
        drop_unwanted(&mut tx, &closed).await?;
        tx.commit().await?;
        lost.extend(closed);
    }
    // Once restricted, a recording stays so.
    let restricted = restricted_groups(&st.db).await?;
    let open: Vec<(i32, String, Option<String>)> = sqlx::query_as(
        r#"SELECT r.id, r."mediaType", c."groupName" FROM livetv_recordings r
           JOIN livetv_channels c ON c.id = r."channelId"
           WHERE r.state IN ('scheduled', 'recording') AND NOT r.restricted"#,
    )
    .fetch_all(&st.db)
    .await?;
    let mut marked = 0;
    for media_type in ["movie", "series"] {
        let ids: Vec<i32> = open
            .iter()
            .filter(|(_, t, g)| t == media_type && is_restricted(&restricted, g.as_deref()))
            .map(|(id, ..)| *id)
            .collect();
        marked += sqlx::query(
            r#"UPDATE livetv_recordings SET restricted = true, "libraryId" = $2 WHERE id = ANY($1)"#,
        )
        .bind(&ids)
        .bind(library_for(&st.db, true, media_type).await?)
        .execute(&st.db)
        .await?
        .rows_affected();
    }
    Ok(!lost.is_empty() || marked > 0)
}

/// Requesters who are gone, disabled, without `livetv.read` or denied the group leave their rows.
pub async fn sweep(st: &AppState) {
    let done = {
        let _edit = st.livetv.recordings.edit.lock().await;
        sweep_in(st).await
    };
    match done {
        Ok(true) => changed(st),
        Ok(false) => {}
        Err(e) => tracing::warn!("recording access not re-checked: {e}"),
    }
}

/// Channels `sources` become `target`: rules and rows follow; two rows of one airing become one.
pub async fn merged(c: &mut PgConnection, target: i32, sources: &[i32]) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE livetv_recording_rules SET "channelId" = $1 WHERE "channelId" = ANY($2)"#,
    )
    .bind(target)
    .bind(sources)
    .execute(&mut *c)
    .await?;
    // The one recording is kept, else the target's.
    let rows: Vec<(i32, DateTime<Utc>)> = sqlx::query_as(
        r#"SELECT id, "startsAt" FROM livetv_recordings
           WHERE ("channelId" = ANY($2) OR "channelId" = $1) AND state IN ('scheduled', 'recording')
           ORDER BY state = 'recording' DESC, "channelId" = $1 DESC, id"#,
    )
    .bind(target)
    .bind(sources)
    .fetch_all(&mut *c)
    .await?;
    let mut kept: HashMap<DateTime<Utc>, i32> = HashMap::new();
    for (id, starts) in rows {
        let Some(keep) = kept.get(&starts).copied() else {
            kept.insert(starts, id);
            continue;
        };
        sqlx::query(
            r#"INSERT INTO livetv_recording_requests ("recordingId", "userId", "ruleId", kind, "left")
               SELECT $1, "userId", "ruleId", kind, "left" FROM livetv_recording_requests WHERE "recordingId" = $2
               ON CONFLICT ("recordingId", "userId", "ruleId") WHERE "userId" IS NOT NULL DO NOTHING"#,
        )
        .bind(keep)
        .bind(id)
        .execute(&mut *c)
        .await?;
        sqlx::query(r#"UPDATE livetv_recordings SET state = 'cancelled' WHERE id = $1"#)
            .bind(id)
            .execute(&mut *c)
            .await?;
    }
    sqlx::query(r#"UPDATE livetv_recordings SET "channelId" = $1 WHERE "channelId" = ANY($2)"#)
        .bind(target)
        .bind(sources)
        .execute(c)
        .await
        .map(drop)
}

/// Before a user is deleted: they leave the active rows, the finished ones are kept for good.
pub async fn forget_user(c: &mut PgConnection, user: i32) -> sqlx::Result<()> {
    let left: Vec<i32> = sqlx::query_scalar(
        r#"DELETE FROM livetv_recording_requests q USING livetv_recordings r
           WHERE r.id = q."recordingId" AND q."userId" = $1 AND r.state IN ('scheduled', 'recording')
           RETURNING q."recordingId""#,
    )
    .bind(user)
    .fetch_all(&mut *c)
    .await?;
    sqlx::query(r#"UPDATE livetv_recording_requests SET kind = CASE WHEN "left" THEN kind ELSE 'keep' END, "userId" = NULL, "ruleId" = NULL WHERE "userId" = $1"#)
        .bind(user)
        .execute(&mut *c)
        .await?;
    drop_unwanted(c, &left).await
}

/// Before a rule is deleted: the same, for its requests alone.
pub async fn forget_rule(c: &mut PgConnection, rule: i32) -> sqlx::Result<()> {
    let left = withdraw_rule(c, rule, false).await?;
    sqlx::query(
        r#"DELETE FROM livetv_recording_requests q WHERE q."ruleId" = $1 AND EXISTS
             (SELECT 1 FROM livetv_recording_requests o WHERE o."recordingId" = q."recordingId"
                AND o."userId" = q."userId" AND o."ruleId" IS NULL)"#,
    )
    .bind(rule)
    .execute(&mut *c)
    .await?;
    sqlx::query(r#"UPDATE livetv_recording_requests SET kind = 'keep', "ruleId" = NULL WHERE "ruleId" = $1 AND NOT "left""#)
        .bind(rule)
        .execute(&mut *c)
        .await?;
    drop_unwanted(c, &left).await
}

/// Removes a rule's requests from the rows not finished (`scheduled_only` spares the one recording).
pub async fn withdraw_rule(
    c: &mut PgConnection,
    rule: i32,
    scheduled_only: bool,
) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"DELETE FROM livetv_recording_requests q USING livetv_recordings r
           WHERE r.id = q."recordingId" AND q."ruleId" = $1 AND NOT q."left"
             AND (r.state = 'scheduled' OR (NOT $2 AND r.state = 'recording'))
           RETURNING q."recordingId""#,
    )
    .bind(rule)
    .bind(scheduled_only)
    .fetch_all(c)
    .await
}
