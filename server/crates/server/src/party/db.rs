//! Queries on `watch_parties`, `watch_party_items` and `watch_party_invitees` (`docs/spec/watch-party.md`, Model).
use super::cover::Cover;
use crate::libraries::Visibility;
use chrono::{DateTime, Utc};
use fliks_domain::{
    media::kind::MediaKind,
    party::{CHAT_CAP, Item, Message, Policy},
};
use sqlx::{PgPool, types::Json};
use std::collections::HashMap;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row {
    pub id: i32,
    pub name: String,
    pub owner_id: i32,
    pub host_id: Option<i32>,
    pub media_id: Option<i32>,
    pub media_file_id: Option<i32>,
    pub episode_id: Option<i32>,
    pub item_id: Option<i32>,
    pub playlist_id: Option<i32>,
    pub invite_token: String,
    #[sqlx(try_from = "String")]
    pub policy: Policy,
    pub reactions_enabled: bool,
    pub chat_enabled: bool,
    pub link_sharing: bool,
    pub rotation: bool,
    pub public: bool,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub status: String,
    pub position: f64,
    pub cover: Option<Json<Cover>>,
}

impl Row {
    /// The host the machine boots with: whoever the role was handed to, else the owner.
    pub fn host(&self) -> i32 {
        self.host_id.unwrap_or(self.owner_id)
    }

    /// The playing item, or the programme's head before the start; `None` while it is empty.
    pub fn item(&self) -> Option<Item> {
        Some(Item {
            media_id: self.media_id?,
            media_file_id: self.media_file_id,
            episode_id: self.episode_id,
            item_id: self.item_id,
        })
    }
}

/// The item columns of a row: the playing item once started, else the head of the programme.
const COLS: &str = r#"p.id, p.name, p."ownerId" AS owner_id, p."hostId" AS host_id,
    it."mediaId" AS media_id,
    CASE WHEN p.status = 'scheduled' THEN h."mediaFileId" ELSE p."mediaFileId" END AS media_file_id,
    CASE WHEN it."groupId" IS NOT NULL THEN it.id END AS episode_id, it.id AS item_id,
    p."playlistId" AS playlist_id, p."inviteToken" AS invite_token,
    p.policy, p."reactionsEnabled" AS reactions_enabled, p."chatEnabled" AS chat_enabled,
    p."linkSharing" AS link_sharing, p.rotation, p."public" AS public, p."scheduledAt" AS scheduled_at, p.status, p.position, p.cover"#;

const FROM: &str = r#"watch_parties p LEFT JOIN LATERAL (
    SELECT "itemId", "mediaFileId" FROM watch_party_items
    WHERE "partyId" = p.id ORDER BY position LIMIT 1) h ON true
    LEFT JOIN items it ON it.id = CASE WHEN p.status = 'scheduled' THEN h."itemId" ELSE p."itemId" END"#;

pub struct New<'a> {
    pub name: &'a str,
    pub owner: i32,
    pub programme: &'a [Item],
    pub playlist_id: Option<i32>,
    pub policy: Policy,
    pub reactions_enabled: bool,
    pub chat_enabled: bool,
    pub link_sharing: bool,
    pub rotation: bool,
    pub public: bool,
    pub scheduled_at: DateTime<Utc>,
    pub cover: Option<&'a Cover>,
    /// Return the host's open party on the same item instead of inserting; a live create always inserts.
    pub dedupe: bool,
}

/// The owner's host switches on their latest party, for the next one's defaults.
pub async fn owner_switches(
    db: &PgPool,
    owner: i32,
) -> sqlx::Result<Option<(bool, bool, bool, bool)>> {
    sqlx::query_as(
        r#"SELECT "reactionsEnabled", "chatEnabled", "linkSharing", rotation FROM watch_parties
           WHERE "ownerId" = $1 ORDER BY "createdAt" DESC, id DESC LIMIT 1"#,
    )
    .bind(owner)
    .fetch_optional(db)
    .await
}

/// The party the host already has for this item and start, else a new one (`true`); the match is a
/// time window, so it runs under an advisory lock on host+item.
pub async fn insert(
    db: &PgPool,
    n: &New<'_>,
    invitees: &[i32],
    immediate: bool,
) -> sqlx::Result<(Row, bool)> {
    let mut tx = db.begin().await?;
    let item = n.programme.first().filter(|_| n.dedupe);
    let existing = match item {
        Some(item) => {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!(
                    "party:{}:{}:{:?}:{:?}:{:?}:{:?}",
                    n.owner,
                    item.media_id,
                    item.media_file_id,
                    item.episode_id,
                    item.item_id,
                    n.playlist_id
                ))
                .execute(&mut *tx)
                .await?;
            // Read after the lock: a create queued behind another must see the party it just made.
            let now = Utc::now();
            sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(format!(
                r#"SELECT * FROM (SELECT {COLS} FROM {FROM}) r
           WHERE r.owner_id = $1 AND r.media_id = $2 AND r.media_file_id IS NOT DISTINCT FROM $3
             AND r.episode_id IS NOT DISTINCT FROM $4 AND r.playlist_id IS NOT DISTINCT FROM $5
             AND ($9::int IS NULL OR r.item_id = $9)
             AND CASE WHEN $6 THEN r.status = 'live' OR (r.status = 'scheduled' AND r.scheduled_at <= $7)
                      ELSE r.status = 'scheduled' AND r.scheduled_at = $8 END
           ORDER BY r.id LIMIT 1"#
            )))
            .bind(n.owner)
            .bind(item.media_id)
            .bind(item.media_file_id)
            .bind(item.episode_id)
            .bind(n.playlist_id)
            .bind(immediate)
            .bind(now)
            .bind(n.scheduled_at)
            .bind(item.item_id)
            .fetch_optional(&mut *tx)
            .await?
        }
        None => None,
    };
    if let Some(row) = existing {
        return Ok((row, false));
    }
    let scheduled_at = if immediate {
        Utc::now()
    } else {
        n.scheduled_at
    };
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO watch_parties (name, "ownerId", "playlistId", "inviteToken", policy,
               "reactionsEnabled", "chatEnabled", "linkSharing", rotation, "public", "scheduledAt", cover, status)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'scheduled')
           RETURNING id"#,
    )
    .bind(n.name)
    .bind(n.owner)
    .bind(n.playlist_id)
    .bind(crate::images::paths::new_token())
    .bind(n.policy.as_str())
    .bind(n.reactions_enabled)
    .bind(n.chat_enabled)
    .bind(n.link_sharing)
    .bind(n.rotation)
    .bind(n.public)
    .bind(scheduled_at)
    .bind(n.cover.map(Json))
    .fetch_one(&mut *tx)
    .await?;
    insert_items(
        &mut tx,
        id,
        n.programme,
        &vec![Some(n.owner); n.programme.len()],
    )
    .await?;
    add_invitees_in(&mut tx, id, invitees).await?;
    let row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM {FROM} WHERE p.id = $1"
    )))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((row, true))
}

pub async fn set_cover(
    db: impl sqlx::PgExecutor<'_>,
    party: i32,
    cover: Option<&Cover>,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE watch_parties SET cover = $2 WHERE id = $1")
        .bind(party)
        .bind(cover.map(Json))
        .execute(db)
        .await?;
    Ok(())
}

async fn insert_items(
    tx: &mut sqlx::PgConnection,
    party: i32,
    items: &[Item],
    authors: &[Option<i32>],
) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO watch_party_items ("partyId", position, "itemId", "mediaFileId", "addedBy")
           SELECT $1, (n - 1)::int, COALESCE(i, item_of(m, e)), f, a
           FROM unnest($2::int[], $3::int[], $4::int[], $5::int[], $6::int[])
                WITH ORDINALITY AS t(m, f, e, i, a, n)"#,
    )
    .bind(party)
    .bind(items.iter().map(|i| i.media_id).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.media_file_id).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.episode_id).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.item_id).collect::<Vec<_>>())
    .bind(authors)
    .execute(tx)
    .await?;
    Ok(())
}

/// Replaces the programme (each row with its author) and the cover left over it, in one transaction.
pub async fn set_programme(
    db: &PgPool,
    party: i32,
    items: &[Item],
    authors: &[Option<i32>],
    cover: Option<&Cover>,
) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    set_cover(&mut *tx, party, cover).await?;
    sqlx::query(r#"DELETE FROM watch_party_items WHERE "partyId" = $1"#)
        .bind(party)
        .execute(&mut *tx)
        .await?;
    insert_items(&mut tx, party, items, authors).await?;
    tx.commit().await
}

async fn add_invitees_in(
    tx: &mut sqlx::PgConnection,
    party: i32,
    users: &[i32],
) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO watch_party_invitees ("partyId", "userId")
           SELECT $1, u FROM unnest($2::int[]) AS u ON CONFLICT DO NOTHING"#,
    )
    .bind(party)
    .bind(users)
    .execute(tx)
    .await?;
    Ok(())
}

/// The users newly invited: a link joiner or a kicked user is upgraded, an already invited one skipped.
pub async fn add_invitees(db: &PgPool, party: i32, users: &[i32]) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"INSERT INTO watch_party_invitees ("partyId", "userId")
           SELECT $1, u FROM unnest($2::int[]) AS u
           ON CONFLICT ("partyId", "userId") DO UPDATE SET "source" = 'invite'
           WHERE watch_party_invitees."source" IN ('link', 'public', 'kicked') RETURNING "userId""#,
    )
    .bind(party)
    .bind(users)
    .fetch_all(db)
    .await
}

pub async fn get(db: &PgPool, id: i32) -> sqlx::Result<Option<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM {FROM} WHERE p.id = $1"
    )))
    .bind(id)
    .fetch_optional(db)
    .await
}

pub async fn by_token(db: &PgPool, token: &str) -> sqlx::Result<Option<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {COLS} FROM {FROM} WHERE p."inviteToken" = $1"#
    )))
    .bind(token)
    .fetch_optional(db)
    .await
}

/// Every guest of the party, invitees and link joiners (a kicked user is not one): `(userId,
/// username, source)`.
pub async fn guests(db: &PgPool, party: i32) -> sqlx::Result<Vec<(i32, String, String)>> {
    sqlx::query_as(
        r#"SELECT i."userId", u.username, i."source" FROM watch_party_invitees i
           JOIN users u ON u.id = i."userId"
           WHERE i."partyId" = $1 AND i."source" <> 'kicked' ORDER BY i."userId""#,
    )
    .bind(party)
    .fetch_all(db)
    .await
}

pub async fn guest_ids(db: &PgPool, party: i32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT "userId" FROM watch_party_invitees
           WHERE "partyId" = $1 AND "source" <> 'kicked' ORDER BY "userId""#,
    )
    .bind(party)
    .fetch_all(db)
    .await
}

/// How a guest without a row got in: the party's token, or a public party without it.
#[derive(Clone, Copy)]
pub enum JoinedVia {
    Link,
    Public,
}

/// Remembers a user who joined without being added; an existing row keeps its source.
pub async fn add_joined_guest(
    db: &PgPool,
    party: i32,
    user: i32,
    via: JoinedVia,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO watch_party_invitees ("partyId", "userId", "source") VALUES ($1, $2, $3)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(party)
    .bind(user)
    .bind(match via {
        JoinedVia::Link => "link",
        JoinedVia::Public => "public",
    })
    .execute(db)
    .await?;
    Ok(())
}

/// A kick replaces whatever row the user had: they stop being a guest and the token stops working
/// for them until it is regenerated.
pub async fn kick_guest(db: &PgPool, party: i32, user: i32) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO watch_party_invitees ("partyId", "userId", "source") VALUES ($1, $2, 'kicked')
           ON CONFLICT ("partyId", "userId") DO UPDATE SET "source" = 'kicked'"#,
    )
    .bind(party)
    .bind(user)
    .execute(db)
    .await?;
    Ok(())
}

/// Removes every guest whose `source` is one of `sources`, except `keep` (the live host); they
/// are returned so the caller can drop them from the live party.
pub async fn drop_guests(
    db: &PgPool,
    party: i32,
    sources: &[&str],
    keep: i32,
) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"DELETE FROM watch_party_invitees
           WHERE "partyId" = $1 AND "source" = ANY($2) AND "userId" <> $3 RETURNING "userId""#,
    )
    .bind(party)
    .bind(sources)
    .bind(keep)
    .fetch_all(db)
    .await
}

/// Removes the user's own invitation; false when they have none.
pub async fn drop_guest(db: &PgPool, party: i32, user: i32) -> sqlx::Result<bool> {
    let r = sqlx::query(
        r#"DELETE FROM watch_party_invitees
           WHERE "partyId" = $1 AND "userId" = $2 AND "source" <> 'kicked'"#,
    )
    .bind(party)
    .bind(user)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn clear_kicked(db: &PgPool, party: i32) -> sqlx::Result<()> {
    sqlx::query(r#"DELETE FROM watch_party_invitees WHERE "partyId" = $1 AND "source" = 'kicked'"#)
        .bind(party)
        .execute(db)
        .await?;
    Ok(())
}

async fn has_source(db: &PgPool, party: i32, user: i32, kicked: bool) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM watch_party_invitees
                          WHERE "partyId" = $1 AND "userId" = $2 AND ("source" = 'kicked') = $3)"#,
    )
    .bind(party)
    .bind(user)
    .bind(kicked)
    .fetch_one(db)
    .await
}

pub async fn is_invitee(db: &PgPool, party: i32, user: i32) -> sqlx::Result<bool> {
    has_source(db, party, user, false).await
}

pub async fn is_kicked(db: &PgPool, party: i32, user: i32) -> sqlx::Result<bool> {
    has_source(db, party, user, true).await
}

/// `live` first, then `scheduledAt` ascending.
/// Own and guest parties, plus the public ones (`public`, unless kicked) and every one (`all`).
pub async fn listed(db: &PgPool, user: i32, public: bool, all: bool) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {COLS} FROM {FROM}
           WHERE p.status IN ('scheduled', 'live')
             AND (p."ownerId" = $1 OR EXISTS (SELECT 1 FROM watch_party_invitees i
                                            WHERE i."partyId" = p.id AND i."userId" = $1
                                              AND i."source" <> 'kicked')
                  OR ($2 AND p."public" AND NOT EXISTS (SELECT 1 FROM watch_party_invitees k
                                            WHERE k."partyId" = p.id AND k."userId" = $1
                                              AND k."source" = 'kicked'))
                  OR $3)
           ORDER BY (p.status = 'live') DESC, p."scheduledAt" ASC NULLS LAST, p.id"#
    )))
    .bind(user)
    .bind(public)
    .bind(all)
    .fetch_all(db)
    .await
}

/// The parties not yet ended that play `media`.
pub async fn open_ids_playing(db: &PgPool, media: i32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT id FROM watch_parties
           WHERE "itemId" IN (SELECT id FROM items WHERE "mediaId" = $1) AND status <> 'ended'"#,
    )
    .bind(media)
    .fetch_all(db)
    .await
}

/// The parties not yet ended that play one of `items`.
pub async fn open_ids_playing_items(db: &PgPool, items: &[i32]) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT id FROM watch_parties WHERE "itemId" = ANY($1) AND status <> 'ended'"#,
    )
    .bind(items)
    .fetch_all(db)
    .await
}

/// The parties not yet ended that `owner` owns.
pub async fn open_ids_owned(db: &PgPool, owner: i32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(r#"SELECT id FROM watch_parties WHERE "ownerId" = $1 AND status <> 'ended'"#)
        .bind(owner)
        .fetch_all(db)
        .await
}

/// Remembers who holds the host role, so a restart keeps it.
pub async fn set_host(db: &PgPool, id: i32, host: i32) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE watch_parties SET "hostId" = $2 WHERE id = $1"#)
        .bind(id)
        .bind(host)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn live_rows(db: &PgPool) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM {FROM} WHERE p.status = 'live'"
    )))
    .fetch_all(db)
    .await
}

pub async fn scheduled_rows(db: &PgPool) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {COLS} FROM {FROM} WHERE p.status = 'scheduled' AND p."scheduledAt" IS NOT NULL"#
    )))
    .fetch_all(db)
    .await
}

pub async fn update_settings(
    db: &PgPool,
    id: i32,
    name: &str,
    policy: Policy,
    switches: (bool, bool, bool, bool, bool),
    scheduled_at: Option<DateTime<Utc>>,
    token: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE watch_parties SET name = $2, policy = $3, "reactionsEnabled" = $4,
               "chatEnabled" = $5, "linkSharing" = $6, rotation = $7, "public" = $8,
               "scheduledAt" = $9, "inviteToken" = $10
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(name)
    .bind(policy.as_str())
    .bind(switches.0)
    .bind(switches.1)
    .bind(switches.2)
    .bind(switches.3)
    .bind(switches.4)
    .bind(scheduled_at)
    .bind(token)
    .execute(db)
    .await?;
    Ok(())
}

/// Goes live on the programme row `at` (an item id; the head when `None`), which becomes the playing
/// item and is returned. `None` when the party is not `scheduled` or the row is missing: nothing changed.
pub async fn set_live(db: &PgPool, id: i32, at: Option<i32>) -> sqlx::Result<Option<Item>> {
    let row: Option<(i32, Option<i32>, Option<i32>, i32)> = sqlx::query_as(
        r#"UPDATE watch_parties p SET status = 'live', "startedAt" = now(),
               "itemId" = h."itemId", "mediaFileId" = h."mediaFileId"
           FROM (SELECT "itemId", "mediaFileId" FROM watch_party_items
                 WHERE "partyId" = $1 AND ($2::int IS NULL OR "itemId" = $2)
                 ORDER BY position LIMIT 1) h
           WHERE p.id = $1 AND p.status = 'scheduled'
           RETURNING (SELECT i."mediaId" FROM items i WHERE i.id = h."itemId"), h."mediaFileId",
                     (SELECT i.id FROM items i WHERE i.id = h."itemId" AND i."groupId" IS NOT NULL), h."itemId""#,
    )
    .bind(id)
    .bind(at)
    .fetch_optional(db)
    .await?;
    Ok(
        row.map(|(media_id, media_file_id, episode_id, item_id)| Item {
            media_id,
            media_file_id,
            episode_id,
            item_id: Some(item_id),
        }),
    )
}

pub async fn set_ended(db: &PgPool, id: i32) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE watch_parties SET status = 'ended', "endedAt" = now(),
               cover = CASE WHEN cover->>'kind' = 'upload' THEN NULL ELSE cover END
           WHERE id = $1 AND status <> 'ended'"#,
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

/// Stores the position of every playing `live` party between two transitions.
pub async fn persist_positions(db: &PgPool, positions: &[(i32, f64)]) -> sqlx::Result<()> {
    let (ids, at): (Vec<i32>, Vec<f64>) = positions.iter().copied().unzip();
    sqlx::query(
        r#"UPDATE watch_parties p SET position = v.position
           FROM unnest($1::int[], $2::float8[]) AS v(id, position)
           WHERE p.id = v.id AND p.status = 'live'"#,
    )
    .bind(ids)
    .bind(at)
    .execute(db)
    .await?;
    Ok(())
}

/// Forgets the files `files` on every open party and programme row that pins it.
pub async fn clear_file(db: &PgPool, files: &[i32]) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE watch_parties SET "mediaFileId" = NULL
           WHERE "mediaFileId" = ANY($1) AND status <> 'ended'"#,
    )
    .bind(files)
    .execute(db)
    .await?;
    sqlx::query(
        r#"UPDATE watch_party_items SET "mediaFileId" = NULL WHERE "mediaFileId" = ANY($1)"#,
    )
    .bind(files)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn persist(db: &PgPool, id: i32, position: f64, item: &Item) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE watch_parties SET position = $2, "itemId" = COALESCE($6, item_of($3, $5)), "mediaFileId" = $4
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(position)
    .bind(item.media_id)
    .bind(item.media_file_id)
    .bind(item.episode_id)
    .bind(item.item_id)
    .execute(db)
    .await?;
    Ok(())
}

/// Appends a chat message; a repeat of the same id is ignored.
pub async fn save_message(db: &PgPool, party: i32, m: &Message) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO watch_party_messages ("partyId", id, "userId", username, text, system, "sentAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING"#,
    )
    .bind(party)
    .bind(m.id as i64)
    .bind(m.user_id)
    .bind(&m.username)
    .bind(&m.text)
    .bind(m.system.as_ref().map(|s| serde_json::to_value(s).expect("typed")))
    .bind(DateTime::from_timestamp_millis(m.sent_at_ms).unwrap_or_default())
    .execute(db)
    .await?;
    Ok(())
}

/// Drops the chat of a party that ended: nothing reads it again.
pub async fn clear_chat(db: &PgPool, party: i32) -> sqlx::Result<()> {
    sqlx::query(r#"DELETE FROM watch_party_messages WHERE "partyId" = $1"#)
        .bind(party)
        .execute(db)
        .await?;
    Ok(())
}

/// The last `CHAT_CAP` messages, oldest first.
pub async fn load_chat(db: &PgPool, party: i32) -> sqlx::Result<Vec<Message>> {
    type R = (
        i64,
        Option<i32>,
        Option<String>,
        String,
        Option<serde_json::Value>,
        DateTime<Utc>,
    );
    let rows: Vec<R> = sqlx::query_as(
        r#"SELECT id, "userId", username, text, system, "sentAt" FROM watch_party_messages
           WHERE "partyId" = $1 ORDER BY id DESC LIMIT $2"#,
    )
    .bind(party)
    .bind(CHAT_CAP as i64)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .rev()
        .map(|(id, user_id, username, text, system, at)| Message {
            id: id as u64,
            user_id,
            username,
            text,
            system: system.and_then(|v| serde_json::from_value(v).ok()),
            sent_at_ms: at.timestamp_millis(),
        })
        .collect())
}

pub async fn usernames(db: &PgPool, ids: &[i32]) -> sqlx::Result<HashMap<i32, String>> {
    let rows: Vec<(i32, String)> =
        sqlx::query_as("SELECT id, username FROM users WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().collect())
}

/// The subset of `users` the owner follows with an accepted follow.
pub async fn followed(db: &PgPool, owner: i32, users: &[i32]) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT "followingId" FROM user_follows
           WHERE "followerId" = $1 AND "followingId" = ANY($2) AND status = 'accepted'"#,
    )
    .bind(owner)
    .bind(users)
    .fetch_all(db)
    .await
}

/// What a party shows of its media; the fanart fields are the media DTO's, picked from by the client.
#[derive(Clone)]
pub struct ItemInfo {
    pub title: String,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub additional_fanart_urls: Vec<String>,
    pub still_url: Option<String>,
    pub series_title: Option<String>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub episode_title: Option<String>,
    /// The media's type (`movie`, `series`, `album`, ...).
    pub media_type: String,
}

/// Media title (with `S01E02` for an episode, the track title for a track) and artwork of every
/// `(media, episode, item)` key, in one query; a media that is gone is missing from the map.
pub async fn item_infos(
    db: &PgPool,
    keys: &[(i32, Option<i32>, Option<i32>)],
) -> sqlx::Result<HashMap<(i32, Option<i32>, Option<i32>), ItemInfo>> {
    type Row = (
        i32,
        Option<i32>,
        Option<i32>,
        String,
        Option<String>,
        Option<String>,
        Option<Vec<String>>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<String>,
        bool,
        String,
        String,
    );
    let media: Vec<i32> = keys.iter().map(|k| k.0).collect();
    let episode: Vec<Option<i32>> = keys.iter().map(|k| k.1).collect();
    let item: Vec<Option<i32>> = keys.iter().map(|k| k.2).collect();
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT q.media, q.episode, q.item, m.title, image_url(m."posterUrl"), image_url(m."fanartUrl"),
                  image_urls(m."additionalFanartUrls"), s."number", e."number", image_url(e."stillUrl"), e.title, ti.id IS NOT NULL, COALESCE(ti.title, ''), m.type::text
           FROM unnest($1::int[], $2::int[], $3::int[]) AS q(media, episode, item)
           JOIN media m ON m.id = q.media
           LEFT JOIN items e ON e.id = q.episode
           LEFT JOIN items ti ON ti.id = q.item AND ti."mediaId" = m.id AND m.type = 'album'
           LEFT JOIN item_groups s ON s.id = e."groupId""#,
    )
    .bind(media)
    .bind(episode)
    .bind(item)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                media,
                episode,
                item,
                title,
                poster,
                fanart,
                additional,
                season,
                number,
                still,
                ep_title,
                track,
                track_title,
                media_type,
            )| {
                let series = (episode.is_some() || track).then(|| title.clone());
                let title = match (season, number) {
                    _ if track => track_title,
                    (Some(s), Some(e)) => format!("{title} S{s:02}E{e:02}"),
                    _ => title,
                };
                (
                    (media, episode, item),
                    ItemInfo {
                        title,
                        poster_url: poster,
                        fanart_url: fanart,
                        additional_fanart_urls: additional.unwrap_or_default(),
                        still_url: still,
                        series_title: series,
                        season_number: season,
                        episode_number: number,
                        episode_title: ep_title.filter(|t| !t.is_empty()),
                        media_type,
                    },
                )
            },
        )
        .collect())
}

/// Library, kind and age rating of a media.
pub type Placement = (i32, String, Option<i16>);

/// Whether `vis` shows `media`, given the placement of each media.
pub fn can_open(places: &HashMap<i32, Placement>, vis: &Visibility, media: i32) -> bool {
    places
        .get(&media)
        .is_some_and(|(lib, kind, age)| vis.allows(Some(*lib), kind, *age))
}

/// The placement of each of the media, for access checks done in memory.
pub async fn media_libraries(db: &PgPool, media: &[i32]) -> sqlx::Result<HashMap<i32, Placement>> {
    let rows: Vec<(i32, Option<i32>, String, Option<i16>)> = sqlx::query_as(
        r#"SELECT id, "libraryId", type, "ageRating" FROM media WHERE id = ANY($1)"#,
    )
    .bind(media)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, lib, kind, age)| lib.map(|l| (id, (l, kind, age))))
        .collect())
}

/// True when the file and the episode (if given) belong to the media, something plays for it and the pair
/// names an item; a series needs its episode.
pub async fn item_valid(db: &PgPool, item: &Item) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT ($2::int IS NULL OR EXISTS (SELECT 1 FROM media_files WHERE id = $2 AND "mediaId" = $1))
               AND ($3::int IS NULL OR EXISTS (SELECT 1 FROM items e JOIN item_groups s ON s.id = e."groupId"
                                               WHERE e.id = $3 AND s."mediaId" = $1))
               AND ($5::int IS NULL OR EXISTS (SELECT 1 FROM items e WHERE e.id = $5 AND e."mediaId" = $1
                                               AND (e.id = $3 OR ($3 IS NULL AND e."groupId" IS NULL))))
               AND ($3::int IS NOT NULL OR NOT EXISTS (SELECT 1 FROM media WHERE id = $1 AND type = ANY($4)))
               AND (EXISTS (SELECT 1 FROM item_parts p JOIN items e ON e.id = p."itemId"
                            WHERE (e.id = COALESCE($5, $3) OR (COALESCE($5, $3) IS NULL AND e."mediaId" = $1 AND e."groupId" IS NULL)) AND NOT EXISTS (SELECT 1 FROM item_parts q JOIN items j ON j.id = q."itemId" WHERE q."mediaFileId" = p."mediaFileId" AND j."number" < e."number")))
               AND ($5::int IS NOT NULL OR item_of($1, $3) IS NOT NULL)"#,
    )
    .bind(item.media_id)
    .bind(item.media_file_id)
    .bind(item.episode_id)
    .bind(MediaKind::seasonal_names())
    .bind(item.item_id)
    .fetch_one(db)
    .await
}

/// The item a pair names: its `item_id`, else the one `item_of` finds.
pub async fn target_item(db: &PgPool, item: &Item) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar("SELECT COALESCE($1, item_of($2, $3))")
        .bind(item.item_id)
        .bind(item.media_id)
        .bind(item.episode_id)
        .fetch_one(db)
        .await
}

pub use crate::libraries::acl::items_open;

/// Names of the playlists the parties follow.
pub async fn playlist_names(db: &PgPool, ids: &[i32]) -> sqlx::Result<HashMap<i32, String>> {
    let rows: Vec<(i32, String)> =
        sqlx::query_as("SELECT id, name FROM playlists WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().collect())
}

/// A programme or playlist row as a party item; `playable` when the media has a file for it.
pub struct QueueRow {
    pub item: Item,
    pub playable: bool,
    /// Who added the row; unset for a playlist row not in a programme yet.
    pub added_by: Option<i32>,
}

type ProgrammeRow = (i32, Option<i32>, Option<i32>, i32, bool, Option<i32>);

/// The programme in its order.
pub async fn programme_rows(db: &PgPool, party: i32) -> sqlx::Result<Vec<QueueRow>> {
    let rows: Vec<ProgrammeRow> = sqlx::query_as(
        r#"SELECT it."mediaId", i."mediaFileId", CASE WHEN it."groupId" IS NOT NULL THEN it.id END, it.id,
                  (EXISTS (SELECT 1 FROM item_parts p JOIN items e ON e.id = p."itemId" WHERE p."itemId" = i."itemId" AND NOT EXISTS (SELECT 1 FROM item_parts q JOIN items j ON j.id = q."itemId" WHERE q."mediaFileId" = p."mediaFileId" AND j."number" < e."number"))),
                  i."addedBy"
           FROM watch_party_items i JOIN items it ON it.id = i."itemId"
           WHERE i."partyId" = $1 ORDER BY i.position"#,
    )
    .bind(party)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(media_id, media_file_id, episode_id, item_id, playable, added_by)| QueueRow {
                item: Item {
                    media_id,
                    media_file_id,
                    episode_id,
                    item_id: Some(item_id),
                },
                playable,
                added_by,
            },
        )
        .collect())
}

/// Track items as playable queue rows, in the order given.
pub async fn track_rows(db: &PgPool, ids: &[i32]) -> sqlx::Result<Vec<QueueRow>> {
    let rows: Vec<(i32, i32)> = sqlx::query_as(
        r#"SELECT it."mediaId", it.id FROM unnest($1::int[]) WITH ORDINALITY AS t(id, n)
           JOIN items it ON it.id = t.id ORDER BY t.n"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(media_id, item_id)| QueueRow {
            item: Item {
                media_id,
                media_file_id: None,
                episode_id: None,
                item_id: Some(item_id),
            },
            playable: true,
            added_by: None,
        })
        .collect())
}

/// The playlist's rows in its order (`playlists.md` rule 13).
pub async fn playlist_rows(db: &PgPool, playlist: i32) -> sqlx::Result<Vec<QueueRow>> {
    let rows: Vec<(i32, Option<i32>, i32, bool)> = sqlx::query_as(
        r#"SELECT it."mediaId", CASE WHEN it."groupId" IS NOT NULL THEN it.id END, it.id,
                  (EXISTS (SELECT 1 FROM item_parts p JOIN items e ON e.id = p."itemId" WHERE p."itemId" = pi."itemId" AND NOT EXISTS (SELECT 1 FROM item_parts q JOIN items j ON j.id = q."itemId" WHERE q."mediaFileId" = p."mediaFileId" AND j."number" < e."number")))
           FROM playlist_items pi JOIN items it ON it.id = pi."itemId"
           WHERE pi."playlistId" = $1 ORDER BY pi.position, pi.id"#,
    )
    .bind(playlist)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(media_id, episode_id, item_id, playable)| QueueRow {
            item: Item {
                media_id,
                media_file_id: None,
                episode_id,
                item_id: Some(item_id),
            },
            playable,
            added_by: None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fliks_domain::party::{Item, Policy};

    /// An owner and a media with two ungrouped items, the id of the second returned.
    async fn two_ungrouped(pool: &PgPool) -> (i32, i32, i32) {
        crate::db::migrate(pool).await.unwrap();
        let owner: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "isAdmin") VALUES ('u', true) RETURNING id"#,
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let media: i32 = sqlx::query_scalar(
            r#"INSERT INTO media (title, type) VALUES ('m', 'movie') RETURNING id"#,
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let mut second = 0;
        for label in ["a", "b"] {
            second = sqlx::query_scalar(
                r#"WITH e AS (INSERT INTO editions ("mediaId", family, label) VALUES ($1, 'video', $2) RETURNING id)
                   INSERT INTO items ("mediaId", "editionId") SELECT $1, id FROM e RETURNING items.id"#,
            )
            .bind(media)
            .bind(label)
            .fetch_one(pool)
            .await
            .unwrap();
        }
        (owner, media, second)
    }

    #[sqlx::test(migrations = false)]
    async fn a_programme_keeps_the_stored_item_of_an_ambiguous_pair(pool: PgPool) {
        let (owner, media, second) = two_ungrouped(&pool).await;
        let item = Item {
            media_id: media,
            media_file_id: None,
            episode_id: None,
            item_id: Some(second),
        };
        let programme = [item.clone()];
        let new = New {
            name: "p",
            owner,
            programme: &programme,
            playlist_id: None,
            policy: Policy::Everyone,
            reactions_enabled: true,
            chat_enabled: true,
            link_sharing: false,
            rotation: false,
            public: false,
            scheduled_at: Utc::now() + chrono::Duration::hours(1),
            cover: None,
            dedupe: true,
        };
        let (row, _) = insert(&pool, &new, &[], false).await.unwrap();
        assert_eq!(row.item().unwrap().item_id, Some(second));
        let rows = programme_rows(&pool, row.id).await.unwrap();
        assert_eq!(rows[0].item.item_id, Some(second));
        let live = set_live(&pool, row.id, None).await.unwrap().unwrap();
        assert_eq!(live.item_id, Some(second));
        persist(&pool, row.id, 3.0, &live).await.unwrap();
        let kept: Option<i32> =
            sqlx::query_scalar(r#"SELECT "itemId" FROM watch_parties WHERE id = $1"#)
                .bind(row.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(kept, Some(second));
        let bare = Item {
            item_id: None,
            ..item
        };
        assert!(
            !item_valid(&pool, &bare).await.unwrap(),
            "the bare pair names no item"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_track_is_a_row_of_its_own_with_its_title(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L', '["album"]');
               INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
               INSERT INTO media (id, title, type, "libraryId") VALUES (1, 'Album', 'album', 1);
               INSERT INTO editions (id, "mediaId", family) VALUES (1, 1, 'audio');
               INSERT INTO items (id, "mediaId", "editionId", title) VALUES (1, 1, 1, 'One'), (2, 1, 1, 'Two');
               INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality) VALUES (1, 1, 1, 'a.flac', 1, 'FLAC');
               INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (2, 1, 1, 0, 0);"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let track = |item_id| Item {
            media_id: 1,
            media_file_id: None,
            episode_id: None,
            item_id,
        };
        assert!(item_valid(&pool, &track(Some(2))).await.unwrap());
        assert!(
            !item_valid(&pool, &track(Some(1))).await.unwrap(),
            "no file"
        );
        assert!(!item_valid(&pool, &track(None)).await.unwrap());
        let infos = item_infos(&pool, &[(1, None, Some(2))]).await.unwrap();
        let info = &infos[&(1, None, Some(2))];
        assert_eq!(
            (info.title.as_str(), info.series_title.as_deref()),
            ("Two", Some("Album"))
        );
    }
}
