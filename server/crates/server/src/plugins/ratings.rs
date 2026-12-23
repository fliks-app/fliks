//! `ratings.*` host calls (`plugins.md` rule 85): the ratings of the users who linked the plugin.
use super::imports::{db_err, host_err};
use super::runtime::HostError;
use super::runtime::fliks::plugin::{
    ratings as w,
    types::{ExternalId, UnitRef},
};
use super::watched::{MAX_PAGE, by_episode_ids, linked};
use crate::http::auth::Authed;
use crate::libraries::{Visibility, visibility};
use crate::ratings::Target;
use crate::state::AppState;
use chrono::DateTime;
use fliks_domain::{
    external_id::{ExternalProvider, Namespace},
    media::kind::MediaKind,
};
use sqlx::PgPool;

#[derive(sqlx::FromRow)]
struct Row {
    rev: i64,
    rating: Option<i16>,
    at: DateTime<chrono::Utc>,
    kind: String,
    group: Option<i32>,
    number: Option<f64>,
    label: Option<String>,
    provs: Vec<String>,
    vals: Vec<String>,
    iprovs: Vec<String>,
    ivals: Vec<String>,
}

fn ids(provs: Vec<String>, vals: Vec<String>) -> Vec<ExternalId> {
    provs
        .into_iter()
        .zip(vals)
        .map(|(provider, value)| ExternalId { provider, value })
        .collect()
}

/// The number, disc and label of an item whatever its kind; a comic issue has no group, as in an acquisition unit.
pub(super) const UNIT: &str = r#"CASE WHEN ci."itemId" IS NULL THEN COALESCE(g."number", td."discNumber") END AS "group",
  COALESCE(i."number", td."trackNumber", pe."number", ci."sortNumber")::float8 AS "number",
  CASE ci.kind WHEN 'issue' THEN ci.label ELSE ci.kind || ' ' || ci.label END AS label"#;
pub(super) const DETAILS: &str = r#"LEFT JOIN track_details td ON td."itemId" = i.id
  LEFT JOIN podcast_episodes pe ON pe."itemId" = i.id
  LEFT JOIN comic_issues ci ON ci."itemId" = i.id"#;
/// `x`: the ids of the media `m`.
pub(super) const WORK_IDS: &str = r#"CROSS JOIN LATERAL (
    SELECT COALESCE(array_agg(e.provider ORDER BY e.provider), '{}') AS provs,
           COALESCE(array_agg(e.value ORDER BY e.provider), '{}') AS vals
    FROM media_external_ids e WHERE e."mediaId" = m.id) x"#;
/// `y`: the ids of the item `i` itself; needs `DETAILS`.
pub(super) const ITEM_IDS: &str = r#"CROSS JOIN LATERAL (
    SELECT COALESCE(array_agg(e.p ORDER BY e.p), '{}') AS provs, COALESCE(array_agg(e.v ORDER BY e.p), '{}') AS vals
    FROM (SELECT provider AS p, value AS v FROM item_external_ids WHERE "itemId" = i.id
          UNION ALL SELECT 'musicbrainz', td."recordingMbid"::text WHERE td."recordingMbid" IS NOT NULL
          UNION ALL SELECT 'isrc', td.isrc WHERE td.isrc IS NOT NULL) e) y"#;

pub async fn list(
    st: &AppState,
    plugin: &str,
    user: u32,
    after: u64,
    limit: u32,
) -> Result<w::RatingPage, HostError> {
    let user = linked(&st.db, plugin, user).await?;
    let after = i64::try_from(after).unwrap_or(i64::MAX);
    let sql = format!(
        r#"SELECT * FROM (
             SELECT r.rev, r.rating, r."ratedAt" AS at, m.type AS kind, r."itemId", {UNIT},
                    x.provs, x.vals, y.provs AS iprovs, y.vals AS ivals
             FROM user_ratings r
             JOIN media m ON m.id = r."mediaId"
             LEFT JOIN items i ON i.id = r."itemId"
             LEFT JOIN item_groups g ON g.id = COALESCE(r."groupId", i."groupId")
             {DETAILS} {WORK_IDS} {ITEM_IDS}
             WHERE r."userId" = $1 AND r.source IS NULL AND r.rev > $2
               AND r.rev < COALESCE((SELECT min(n.rev) FROM user_ratings n
                                     WHERE n."userId" = $1 AND n.source IS NULL AND n.rev > $2
                                       AND n."updatedAt" > now() - interval '5 seconds'), 9223372036854775807)) s
           WHERE cardinality(iprovs) > 0
              OR (cardinality(provs) > 0 AND ("itemId" IS NULL OR "number" IS NOT NULL))
           ORDER BY rev LIMIT $3"#
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user)
        .bind(after)
        .bind(i64::from(limit.clamp(1, MAX_PAGE)))
        .fetch_all(&st.db)
        .await
        .map_err(db_err)?;
    let next = rows.last().map_or(after, |r| r.rev);
    let ratings = rows
        .into_iter()
        .map(|r| {
            let group = r.group.and_then(|g| u32::try_from(g).ok());
            w::Rating {
                kind: r.kind,
                ids: ids(r.provs, r.vals),
                unit: (group.is_some() || r.number.is_some()).then_some(UnitRef {
                    group,
                    number: r.number,
                    end_number: None,
                    label: r.label,
                    absolute: None,
                }),
                item_ids: ids(r.iprovs, r.ivals),
                value: r.rating.map(|v| v.unsigned_abs().into()),
                rated_at_ms: r.at.timestamp_millis(),
            }
        })
        .collect();
    Ok(w::RatingPage {
        ratings,
        next_after: u64::try_from(next).unwrap_or_default(),
    })
}

/// The visible tracks of the first recording id or ISRC of `ids` that names any.
async fn by_track_ids(
    db: &PgPool,
    ids: &[ExternalId],
    vis: &Visibility,
) -> Result<Vec<i32>, HostError> {
    for e in ids {
        let (p, column) = match ExternalProvider::parse(&e.provider) {
            Some(p @ ExternalProvider::MusicBrainz) => (p, r#"td."recordingMbid" = $1::uuid"#),
            Some(p @ ExternalProvider::Isrc) => (p, "td.isrc = $1"),
            _ => continue,
        };
        let Some(value) = p.normalize(&e.value) else {
            continue;
        };
        let items: Vec<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            r#"SELECT td."itemId" FROM track_details td JOIN media m ON m.id = td."mediaId"
               WHERE {column} AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
               ORDER BY td."itemId""#
        )))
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

/// The target `unit` names in `media`: the media itself, a group by its number, else an item.
async fn in_media(
    db: &PgPool,
    media: i32,
    unit: Option<&UnitRef>,
) -> Result<Option<Target>, HostError> {
    let whole = Target {
        media,
        group: None,
        item: None,
    };
    let Some(u) = unit else {
        return Ok(Some(whole));
    };
    let group = u.group.map(i64::from);
    let Some(number) = u.number else {
        let id: Option<i32> = sqlx::query_scalar(
            r#"SELECT id FROM item_groups WHERE "mediaId" = $1 AND "number" = $2"#,
        )
        .bind(media)
        .bind(group)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
        return Ok(id.map(|g| Target {
            group: Some(g),
            ..whole
        }));
    };
    let sql = format!(
        r#"SELECT id FROM (SELECT i.id, {UNIT} FROM items i LEFT JOIN item_groups g ON g.id = i."groupId" {DETAILS}
             WHERE i."mediaId" = $1) s
           WHERE "number" = $2 AND ($3::bigint IS NULL OR "group" = $3)
             AND ($4::text IS NULL OR label IS NULL OR lower(label) = lower($4))
           ORDER BY "group" NULLS FIRST, id LIMIT 1"#
    );
    let id: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(media)
        .bind(number)
        .bind(group)
        .bind(&u.label)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    Ok(id.map(|i| Target {
        item: Some(i),
        ..whole
    }))
}

/// What a rating names in the libraries of `vis`: the items of its own ids, else `unit` in every media holding the
/// first of `ids` that one does.
async fn resolve(
    db: &PgPool,
    kind: MediaKind,
    r: &w::Rating,
    vis: &Visibility,
) -> Result<Vec<Target>, HostError> {
    let items = match kind {
        MediaKind::Album => by_track_ids(db, &r.item_ids, vis).await?,
        MediaKind::Series => by_episode_ids(db, &r.item_ids, vis).await?,
        _ => Vec::new(),
    };
    if !items.is_empty() {
        let rows: Vec<(i32, i32)> =
            sqlx::query_as(r#"SELECT id, "mediaId" FROM items WHERE id = ANY($1) ORDER BY id"#)
                .bind(items)
                .fetch_all(db)
                .await
                .map_err(db_err)?;
        return Ok(rows
            .into_iter()
            .map(|(id, media)| Target {
                media,
                group: None,
                item: Some(id),
            })
            .collect());
    }
    // The item's ids matched nothing and no unit says which one it is: never rate the whole work instead.
    if !r.item_ids.is_empty() && r.unit.is_none() {
        return Ok(Vec::new());
    }
    for e in &r.ids {
        let Some(p) = Namespace::parse(&e.provider) else {
            continue;
        };
        let value = match p.core() {
            Some(c) => c.normalize(&e.value),
            None => Some(e.value.clone()),
        };
        let Some(value) = value else { continue };
        let media = crate::media::external_ids::all_in_libraries(db, kind, p, &value, vis)
            .await
            .map_err(db_err)?;
        if media.is_empty() {
            continue;
        }
        let mut out = Vec::new();
        for m in media {
            out.extend(in_media(db, m, r.unit.as_ref()).await?);
        }
        return Ok(out);
    }
    Ok(Vec::new())
}

pub async fn set(st: &AppState, plugin: &str, user: u32, r: w::Rating) -> Result<bool, HostError> {
    let user = linked(&st.db, plugin, user).await?;
    let bad = |m: &str| host_err("ERR_VALIDATION", format!("ratings.set: {m}"));
    let at = DateTime::from_timestamp_millis(r.rated_at_ms)
        .ok_or_else(|| bad("ratedAtMs is out of range"))?;
    let value = match r.value {
        None => None,
        Some(v @ 1..=10) => Some(v as i16),
        Some(_) => return Err(bad("value: 1 to 10")),
    };
    let kind = MediaKind::parse(&r.kind).ok_or_else(|| bad("unknown kind"))?;
    if let Some(u) = &r.unit {
        if matches!(kind, MediaKind::Movie | MediaKind::Series) {
            super::units::video(Some(u))?;
        }
        if u.group.is_none() && u.number.is_none() {
            return Err(bad("a unit needs a group or a number"));
        }
    }
    let Some(viewer) = Authed::load(&st.db, user).await.map_err(db_err)? else {
        return Ok(false);
    };
    let vis = visibility(&st.db, &viewer).await.map_err(db_err)?;
    let source = format!("plugin:{plugin}");
    let mut changed = false;
    for to in resolve(&st.db, kind, &r, &vis).await? {
        changed |= crate::ratings::set(&st.db, user, to, value, at, Some(&source))
            .await
            .map_err(db_err)?;
    }
    Ok(changed)
}
