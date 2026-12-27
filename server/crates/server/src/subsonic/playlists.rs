//! Plain playlists (`opensubsonic.md` rule 27), over `playlists` and `playlist_items`.
use super::{
    Caller, Params,
    catalog::{self, Filter, SongOrder},
    ids::{self, Id},
    render::{Answer, Obj, SubError},
};
use crate::{
    playlists::{Playlist, Role, assert_role, smart},
    state::AppState,
};
use chrono::{DateTime, Utc};
use fliks_domain::music::playlist_rules::SmartRules;
use serde_json::{Value, json};
use sqlx::{PgConnection, types::Json};
use std::collections::HashMap;

const MAX_NAME: usize = 255;
const ALL: i64 = 100_000;

fn one(key: &str, v: impl Into<Value>) -> Answer {
    let mut o = Obj::new();
    o.insert(key.into(), v.into());
    Ok(o)
}

/// `assert_role`, the video queue excepted: it does not exist here (`playlists.md` rule 62).
async fn member(st: &AppState, c: &Caller, id: i32, min: Role) -> Result<Playlist, SubError> {
    let (playlist, _) = assert_role(&st.db, c.user(), id, min).await?;
    if playlist.is_queue() {
        return Err(SubError::not_found());
    }
    Ok(playlist)
}

fn playlist_id(p: &Params, name: &str) -> Result<i32, SubError> {
    match Id::parse(p.required(name)?) {
        Some(Id::Playlist(n)) => Ok(n),
        _ => Err(SubError::not_found()),
    }
}

fn track_ids(raw: &[&str]) -> Result<Vec<i32>, SubError> {
    raw.iter()
        .map(|s| match Id::parse(s) {
            Some(Id::Track(n)) => Ok(n),
            _ => Err(SubError::not_found()),
        })
        .collect()
}

/// The item ids of a playlist in order, whatever they are.
async fn item_ids(db: impl sqlx::PgExecutor<'_>, id: i32) -> Result<Vec<i32>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT "itemId" FROM playlist_items WHERE "playlistId" = $1 ORDER BY position, id"#,
    )
    .bind(id)
    .fetch_all(db)
    .await
}

/// A smart playlist's tracks are its rules evaluated for the caller, never `playlist_items`.
async fn order(st: &AppState, c: &Caller, id: i32) -> Result<Vec<i32>, sqlx::Error> {
    let smart: Option<(i32, Json<SmartRules>)> = sqlx::query_as(
        r#"SELECT "ownerId", rules FROM playlists WHERE id = $1 AND rules IS NOT NULL"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    match smart {
        Some((owner, Json(rules))) => smart::evaluate(&st.db, owner, &c.visibility, &rules).await,
        None => item_ids(&st.db, id).await,
    }
}

fn read_only() -> SubError {
    SubError::new(50, "A smart playlist is read-only")
}

/// The visible tracks of a playlist, in playlist order.
async fn entries(st: &AppState, c: &Caller, id: i32) -> Result<Vec<Value>, SubError> {
    let order = order(st, c, id).await?;
    let f = Filter {
        ids: Some(order.clone()),
        limit: ALL,
        ..Default::default()
    };
    let rows = catalog::songs(&st.db, c.user(), &c.visibility, &f, SongOrder::Album).await?;
    let songs = catalog::song_values(&st.db, &rows).await?;
    let mut by_item: HashMap<i32, Value> = rows.iter().map(|r| r.item_id).zip(songs).collect();
    Ok(order.iter().filter_map(|i| by_item.remove(i)).collect())
}

/// `id`, name, owner's username, visibility, created, changed and whether it is smart, of a `playlists` row.
type Row = (
    i32,
    String,
    String,
    String,
    DateTime<Utc>,
    DateTime<Utc>,
    bool,
);

fn header(
    (id, name, owner, visibility, created, changed, _): &Row,
    count: i64,
    duration: i64,
) -> Obj {
    let mut o = Obj::new();
    o.insert("id".into(), ids::playlist(*id).into());
    o.insert("name".into(), name.clone().into());
    o.insert("owner".into(), owner.clone().into());
    o.insert("public".into(), (visibility == "public").into());
    o.insert("songCount".into(), count.into());
    o.insert("duration".into(), duration.into());
    o.insert("created".into(), catalog::iso(*created).into());
    o.insert("changed".into(), catalog::iso(*changed).into());
    o
}

const ROW: &str = r#"SELECT p.id, p.name, u.username, p.visibility::text, p."createdAt", p."updatedAt",
     p.rules IS NOT NULL
   FROM playlists p JOIN users u ON u.id = p."ownerId""#;

fn sum(entries: &[Value]) -> (i64, i64) {
    let duration = entries.iter().filter_map(|e| e["duration"].as_i64()).sum();
    (entries.len() as i64, duration)
}

/// Track count and duration of the plain playlists among `ids` in one query; smart ones are absent, as are those with no visible track.
async fn totals(
    st: &AppState,
    c: &Caller,
    ids: &[i32],
) -> Result<HashMap<i32, (i64, i64)>, sqlx::Error> {
    let visible = catalog::track_visible(2, 3, 4);
    let rows: Vec<(i32, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT pl.id, count(f.id), COALESCE(sum(round(COALESCE(td."durationMs" / 1000.0,
             (f."streamInfo"->>'durationSeconds')::numeric, 0))), 0)::bigint
           FROM playlists pl
           JOIN playlist_items pi ON pi."playlistId" = pl.id
           JOIN items i ON i.id = pi."itemId"
           JOIN editions e ON e.id = i."editionId"
           JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
           JOIN track_details td ON td."itemId" = i.id
           JOIN LATERAL (SELECT mf.id, mf."streamInfo" FROM media_files mf WHERE mf.id = track_file(i.id)) f ON true
           WHERE pl.id = ANY($1) AND pl.rules IS NULL AND {visible}
           GROUP BY pl.id"#
    )))
    .bind(ids)
    .bind(&c.visibility.libs)
    .bind(c.visibility.max_age)
    .bind(c.visibility.unrated)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().map(|(id, n, d)| (id, (n, d))).collect())
}

pub async fn list(st: &AppState, c: &Caller) -> Answer {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"{ROW} WHERE p.queue IS NULL AND (p."ownerId" = $1 OR EXISTS (SELECT 1 FROM playlist_shares s WHERE s."playlistId" = p.id AND s."userId" = $1))
           ORDER BY lower(p.name), p.id"#
    )))
    .bind(c.user())
    .fetch_all(&st.db)
    .await?;
    let ids: Vec<i32> = rows.iter().map(|r| r.0).collect();
    let mut totals = totals(st, c, &ids).await?;
    let mut out = vec![];
    for row in &rows {
        let (count, duration) = if row.6 {
            sum(&entries(st, c, row.0).await?)
        } else {
            totals.remove(&row.0).unwrap_or((0, 0))
        };
        out.push(Value::Object(header(row, count, duration)));
    }
    one("playlists", json!({"playlist": out}))
}

async fn full(st: &AppState, c: &Caller, id: i32, min: Role) -> Result<Obj, SubError> {
    member(st, c, id, min).await?;
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!("{ROW} WHERE p.id = $1")))
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    let e = entries(st, c, id).await?;
    let (count, duration) = sum(&e);
    let mut o = header(&row, count, duration);
    o.insert("entry".into(), e.into());
    Ok(o)
}

pub async fn get(st: &AppState, c: &Caller, p: &Params) -> Answer {
    one(
        "playlist",
        full(st, c, playlist_id(p, "id")?, Role::Viewer).await?,
    )
}

async fn check_tracks(st: &AppState, c: &Caller, items: &[i32]) -> Result<(), SubError> {
    let mut unique = items.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if catalog::visible_tracks(&st.db, &c.visibility, &unique)
        .await?
        .len()
        != unique.len()
    {
        return Err(SubError::not_found());
    }
    Ok(())
}

/// Appends the tracks the playlist does not hold yet, in order.
async fn append(
    tx: &mut PgConnection,
    playlist: i32,
    user: i32,
    items: &[i32],
) -> Result<(), sqlx::Error> {
    for item in items {
        sqlx::query(
            r#"INSERT INTO playlist_items ("playlistId", "itemId", position, "addedById")
               SELECT $1, $2, COALESCE(max(position) + 1, 0), $3 FROM playlist_items WHERE "playlistId" = $1
               ON CONFLICT ("playlistId", "itemId") DO NOTHING"#,
        )
        .bind(playlist)
        .bind(item)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(r#"UPDATE playlists SET "updatedAt" = now() WHERE id = $1"#)
        .bind(playlist)
        .execute(tx)
        .await?;
    Ok(())
}

async fn lock(tx: &mut PgConnection, id: i32) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT id FROM playlists WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(tx)
        .await
        .map(drop)
}

fn clean_name(raw: &str) -> String {
    raw.trim().chars().take(MAX_NAME).collect()
}

pub async fn create(st: &AppState, c: &Caller, p: &Params) -> Answer {
    let items = track_ids(&p.all("songId"))?;
    check_tracks(st, c, &items).await?;
    let id = if p.get("playlistId").is_some() {
        let id = playlist_id(p, "playlistId")?;
        let min = if p.get("name").is_some() {
            Role::Administrator
        } else {
            Role::Editor
        };
        if member(st, c, id, min).await?.is_smart() {
            return Err(read_only());
        }
        let mut tx = st.db.begin().await?;
        lock(&mut tx, id).await?;
        let held = item_ids(&mut *tx, id).await?;
        let replaced: Vec<i32> = catalog::visible_tracks(&st.db, &c.visibility, &held)
            .await?
            .into_iter()
            .map(|(item, _)| item)
            .collect();
        sqlx::query(r#"DELETE FROM playlist_items WHERE "playlistId" = $1 AND "itemId" = ANY($2)"#)
            .bind(id)
            .bind(&replaced)
            .execute(&mut *tx)
            .await?;
        if let Some(name) = p.get("name") {
            sqlx::query("UPDATE playlists SET name = $2 WHERE id = $1")
                .bind(id)
                .bind(clean_name(name))
                .execute(&mut *tx)
                .await?;
        }
        append(&mut tx, id, c.user(), &items).await?;
        tx.commit().await?;
        id
    } else {
        let name = clean_name(p.required("name")?);
        let mut tx = st.db.begin().await?;
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO playlists (name, "ownerId") VALUES ($1, $2) RETURNING id"#,
        )
        .bind(name)
        .bind(c.user())
        .fetch_one(&mut *tx)
        .await?;
        append(&mut tx, id, c.user(), &items).await?;
        tx.commit().await?;
        id
    };
    one("playlist", full(st, c, id, Role::Viewer).await?)
}

pub async fn update(st: &AppState, c: &Caller, p: &Params) -> Answer {
    let id = playlist_id(p, "playlistId")?;
    let add = track_ids(&p.all("songIdToAdd"))?;
    check_tracks(st, c, &add).await?;
    let renames = p.get("name").is_some() || p.get("public").is_some();
    let min = if renames {
        Role::Administrator
    } else {
        Role::Editor
    };
    let playlist = member(st, c, id, min).await?;
    if playlist.is_smart() && (!add.is_empty() || p.get("songIndexToRemove").is_some()) {
        return Err(read_only());
    }
    let public = p.get("public").map(|v| v == "true");
    if public == Some(true) && c.a.user.share_disabled {
        return Err(SubError::new(50, "Sharing is disabled for this user"));
    }
    let mut tx = st.db.begin().await?;
    lock(&mut tx, id).await?;
    let entries = entries(st, c, id).await?;
    let mut remove = vec![];
    for raw in p.all("songIndexToRemove") {
        let at = raw
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|i| entries.get(i))
            .ok_or_else(SubError::not_found)?;
        if let Some(Id::Track(n)) = at["id"].as_str().and_then(Id::parse) {
            remove.push(n);
        }
    }
    if let Some(name) = p.get("name") {
        sqlx::query("UPDATE playlists SET name = $2 WHERE id = $1")
            .bind(id)
            .bind(clean_name(name))
            .execute(&mut *tx)
            .await?;
    }
    if let Some(public) = public {
        sqlx::query(
            "UPDATE playlists SET visibility = (CASE WHEN $2 THEN 'public' WHEN visibility = 'public' THEN 'private' ELSE visibility::text END)::playlists_visibility_enum WHERE id = $1",
        )
        .bind(id)
        .bind(public)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(r#"DELETE FROM playlist_items WHERE "playlistId" = $1 AND "itemId" = ANY($2)"#)
        .bind(id)
        .bind(&remove)
        .execute(&mut *tx)
        .await?;
    append(&mut tx, id, c.user(), &add).await?;
    tx.commit().await?;
    Ok(Default::default())
}

pub async fn delete(st: &AppState, c: &Caller, p: &Params) -> Answer {
    let id = playlist_id(p, "id")?;
    member(st, c, id, Role::Owner).await?;
    sqlx::query("DELETE FROM playlists WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await?;
    Ok(Default::default())
}
