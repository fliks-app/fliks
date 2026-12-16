//! Monitoring writes (rules 27, 32-33, 38-39): apply in a transaction, announce after the commit.
use crate::{events::DomainEvent, requests::MediaRef, state::AppState};
use fliks_domain::media::kind::MediaKind;
use sqlx::PgConnection;

/// What a monitored write really changed, announced once the transaction has committed.
pub struct MonitoredChange {
    monitored: bool,
    media: Vec<MediaRef>,
    seasons: Vec<(MediaRef, i32)>,
    /// Media whose derived flag flipped under a season write or a rescan: the event only, no hook.
    flipped: Vec<(i32, bool)>,
    /// Media the write made something of wanted: their acquisition starts now, not at the next sweep.
    wanted: Vec<i32>,
}

impl MonitoredChange {
    /// An episode monitored alone: nothing flips, only its acquisition starts.
    pub fn wanting(media: i32) -> Self {
        Self {
            monitored: true,
            media: vec![],
            seasons: vec![],
            flipped: vec![],
            wanted: vec![media],
        }
    }

    /// Rule 38/39 events and request hooks, for every media or season whose flag flipped.
    pub async fn announce(self, st: &AppState) {
        if !self.wanted.is_empty() {
            st.hub.emit_domain(DomainEvent::MediaAcquisitionRequested {
                media_ids: self.wanted.iter().map(|&id| i64::from(id)).collect(),
                reason: "monitored".into(),
            });
        }
        let lifecycle = crate::requests::Lifecycle::of(st);
        for m in self.media {
            st.hub.emit_domain(DomainEvent::MediaMonitoredChanged {
                media_id: i64::from(m.id),
                monitored: m.monitored,
            });
            let was = !m.monitored;
            lifecycle.on_media_monitor_change(m, was).await;
        }
        for (id, monitored) in self.flipped {
            st.hub.emit_domain(DomainEvent::MediaMonitoredChanged {
                media_id: i64::from(id),
                monitored,
            });
        }
        for (m, number) in self.seasons {
            st.hub
                .emit_domain(DomainEvent::MediaSeasonMonitoredChanged {
                    media_id: i64::from(m.id),
                    season_number: i64::from(number),
                    monitored: self.monitored,
                });
            lifecycle
                .on_season_monitor_change(m, number, !self.monitored, self.monitored)
                .await;
        }
    }
}

/// Rule 27: sets `monitored` on the media and, in a few statements whatever the size, on their seasons and
/// episodes (no season hook for the children). A series' own flag follows its seasons (rule 31): `true` monitors
/// every season but the specials, `false` every one, and both set the new-seasons policy. The prior state is read
/// in one query that locks the media before any season (the lock order of every series writer).
pub async fn apply_media_monitored(
    c: &mut PgConnection,
    ids: &[i32],
    monitored: bool,
) -> Result<MonitoredChange, sqlx::Error> {
    let before = sqlx::query!(
        r#"SELECT m.id, m.type AS "media_type!", m.monitored AS was,
                  EXISTS (SELECT 1 FROM track_details td WHERE td."mediaId" = m.id AND td."orphanedAt" IS NULL) AS "tracked!"
           FROM media m WHERE m.id = ANY($1) ORDER BY m.id FOR NO KEY UPDATE OF m"#,
        ids
    )
    .fetch_all(&mut *c)
    .await?;
    let series: Vec<i32> = before
        .iter()
        .filter(|r| r.media_type == "series")
        .map(|r| r.id)
        .collect();
    let others: Vec<i32> = before
        .iter()
        .filter(|r| r.media_type != "series")
        .map(|r| r.id)
        .collect();
    // An album with tracks follows them; one without has nothing to derive from and stands on its flag.
    let derived: Vec<(i32, bool)> = before
        .iter()
        .filter(|r| r.media_type == "album" && r.tracked)
        .map(|r| (r.id, r.was))
        .collect();
    let derived_ids: Vec<i32> = derived.iter().map(|(id, _)| *id).collect();
    let mut media = before
        .iter()
        .filter(|r| r.was != monitored && !derived_ids.contains(&r.id))
        .map(|r| {
            Ok(MediaRef {
                id: r.id,
                media_type: crate::db::kind(&r.media_type)?,
                monitored,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let changed: Vec<i32> = media.iter().map(|m| m.id).collect();
    sqlx::query!(
        r#"UPDATE media SET monitored = $1, "updatedAt" = now() WHERE id = ANY($2) AND NOT (id = ANY($3))"#,
        monitored,
        &changed,
        &series
    )
    .execute(&mut *c)
    .await?;
    sqlx::query!(
        r#"UPDATE item_groups SET monitored = $1
           WHERE ("mediaId" = ANY($2) OR "mediaId" = ANY($3) AND ($1 = false OR "number" > 0))
             AND monitored IS DISTINCT FROM $1"#,
        monitored,
        &others,
        &series
    )
    .execute(&mut *c)
    .await?;
    sqlx::query!(
        r#"UPDATE items SET monitored = $1
           WHERE "groupId" IN (SELECT id FROM item_groups
             WHERE "mediaId" = ANY($2) OR "mediaId" = ANY($3) AND ($1 = false OR "number" > 0))"#,
        monitored,
        &others,
        &series
    )
    .execute(&mut *c)
    .await?;
    sqlx::query!(
        r#"UPDATE media SET "monitorNewSeasons" = $1 WHERE id = ANY($2) AND "monitorNewSeasons" IS DISTINCT FROM $1"#,
        monitored,
        &series
    )
    .execute(&mut *c)
    .await?;
    let touched = sqlx::query_scalar!(
        r#"UPDATE items SET monitored = $1
           WHERE "mediaId" = ANY($2) AND monitored IS DISTINCT FROM $1
             AND EXISTS (SELECT 1 FROM track_details td WHERE td."itemId" = items.id AND td."orphanedAt" IS NULL)
           RETURNING "mediaId" AS "media!""#,
        monitored,
        &derived_ids
    )
    .fetch_all(&mut *c)
    .await?;
    sqlx::query!(
        r#"UPDATE media SET "updatedAt" = now() WHERE id = ANY($1)"#,
        &touched
    )
    .execute(&mut *c)
    .await?;
    for (id, was) in derived {
        let after = media_flag(&mut *c, id).await?.unwrap_or(was);
        if after != was {
            media.push(MediaRef {
                id,
                media_type: MediaKind::Album,
                monitored: after,
            });
        }
    }
    Ok(MonitoredChange {
        monitored,
        media,
        seasons: vec![],
        flipped: vec![],
        wanted: if monitored {
            before.iter().map(|r| r.id).collect()
        } else {
            vec![]
        },
    })
}

/// Rules 32-33: sets `monitored` on a season and every episode of it. A flip of the series' derived flag is
/// announced as an event only: the season hook already settles the requests.
pub async fn apply_season_monitored(
    c: &mut PgConnection,
    season_id: i32,
    monitored: bool,
) -> Result<MonitoredChange, sqlx::Error> {
    let media = sqlx::query_scalar!(
        r#"SELECT "mediaId" FROM item_groups WHERE id = $1"#,
        season_id
    )
    .fetch_optional(&mut *c)
    .await?;
    let media_before = match media {
        Some(m) => sqlx::query!(
            r#"SELECT type AS "media_type!", monitored FROM media WHERE id = $1 FOR NO KEY UPDATE"#,
            m
        )
        .fetch_optional(&mut *c)
        .await?
        .map(|r| (m, r.media_type, r.monitored)),
        None => None,
    };
    let was = sqlx::query!(
        r#"SELECT "number" AS number, monitored AS was FROM item_groups WHERE id = $1"#,
        season_id
    )
    .fetch_optional(&mut *c)
    .await?;
    sqlx::query!(
        "UPDATE item_groups SET monitored = $2 WHERE id = $1 AND monitored IS DISTINCT FROM $2",
        season_id,
        monitored
    )
    .execute(&mut *c)
    .await?;
    sqlx::query!(
        r#"UPDATE items SET monitored = $1 WHERE "groupId" = $2"#,
        monitored,
        season_id
    )
    .execute(&mut *c)
    .await?;
    let mut seasons = vec![];
    let mut wanted = vec![];
    let mut flipped = vec![];
    if let (Some((id, kind, before)), Some(w)) = (media_before, was) {
        let after = sqlx::query_scalar!("SELECT monitored FROM media WHERE id = $1", id)
            .fetch_one(&mut *c)
            .await?;
        if after != before {
            flipped.push((id, after));
        }
        if monitored {
            wanted.push(id);
        }
        if w.was != monitored {
            seasons.push((
                MediaRef {
                    id,
                    media_type: crate::db::kind(&kind)?,
                    monitored: after,
                },
                w.number,
            ));
        }
    }
    Ok(MonitoredChange {
        monitored,
        media: vec![],
        seasons,
        flipped,
        wanted,
    })
}

/// Locks the album and reads its flag, before a write of its tracks; see `flip_since`.
pub async fn lock_flag(c: &mut PgConnection, id: i32) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar!(
        "SELECT monitored FROM media WHERE id = $1 FOR NO KEY UPDATE",
        id
    )
    .fetch_optional(&mut *c)
    .await
}

/// The event-only change of an album whose derived flag differs from `before` (as a season write does).
pub async fn flip_since(
    c: &mut PgConnection,
    id: i32,
    before: Option<bool>,
) -> sqlx::Result<MonitoredChange> {
    let after = media_flag(&mut *c, id).await?;
    let flipped = match (before, after) {
        (Some(b), Some(a)) if a != b => vec![(id, a)],
        _ => vec![],
    };
    Ok(MonitoredChange {
        monitored: after.unwrap_or(false),
        media: vec![],
        seasons: vec![],
        flipped,
        wanted: vec![],
    })
}

/// Sets the tracks `items` (every non-orphaned one when `None`) of the album `id`; `None` when an item is not
/// one of its tracks.
pub async fn apply_items_monitored(
    c: &mut PgConnection,
    id: i32,
    items: Option<&[i32]>,
    monitored: bool,
) -> sqlx::Result<Option<MonitoredChange>> {
    let before = lock_flag(c, id).await?;
    if let Some(items) = items {
        let held: i64 = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM track_details WHERE "mediaId" = $1 AND "itemId" = ANY($2)"#,
            id,
            items
        )
        .fetch_one(&mut *c)
        .await?;
        let mut distinct = items.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        if held != distinct.len() as i64 {
            return Ok(None);
        }
    }
    let set = sqlx::query!(
        r#"UPDATE items SET monitored = $3
           WHERE "mediaId" = $1 AND monitored IS DISTINCT FROM $3
             AND ($2::int[] IS NULL OR id = ANY($2))
             AND ($2::int[] IS NOT NULL OR EXISTS (
               SELECT 1 FROM track_details td WHERE td."itemId" = items.id AND td."orphanedAt" IS NULL))"#,
        id,
        items,
        monitored
    )
    .execute(&mut *c)
    .await?
    .rows_affected();
    let mut change = flip_since(c, id, before).await?;
    if monitored && set > 0 {
        change.wanted.push(id);
    }
    Ok(Some(change))
}

/// The single owner of media monitoring outside a larger write: apply, commit, announce.
pub async fn set_media_monitored(
    st: &AppState,
    ids: &[i32],
    monitored: bool,
) -> Result<(), sqlx::Error> {
    let mut tx = st.db.begin().await?;
    let change = apply_media_monitored(&mut tx, ids, monitored).await?;
    tx.commit().await?;
    change.announce(st).await;
    Ok(())
}

pub async fn set_season_monitored(
    st: &AppState,
    season_id: i32,
    monitored: bool,
) -> Result<(), sqlx::Error> {
    let mut tx = st.db.begin().await?;
    let change = apply_season_monitored(&mut tx, season_id, monitored).await?;
    tx.commit().await?;
    change.announce(st).await;
    Ok(())
}

/// The media's `monitored` flag, read around a write that can flip a series' derived value; `None` once the media is gone.
pub async fn media_flag(db: impl sqlx::PgExecutor<'_>, id: i32) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar!("SELECT monitored FROM media WHERE id = $1", id)
        .fetch_optional(db)
        .await
}

/// Emits `media.monitored.changed` when the flag read before a refresh or rescan differs from the current one.
pub async fn announce_flip(st: &AppState, id: i32, before: Option<bool>) -> sqlx::Result<()> {
    if let (Some(before), Some(after)) = (before, media_flag(&st.db, id).await?)
        && after != before
    {
        st.hub.emit_domain(DomainEvent::MediaMonitoredChanged {
            media_id: i64::from(id),
            monitored: after,
        });
    }
    Ok(())
}
