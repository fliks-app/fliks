//! The image slot a route names: where it is stored, how it is locked and what can fill it.
use crate::{
    http::{AppError, auth::Authed},
    images::paths::{Target, Variant},
    libraries::{accessible_library_ids, assert_media_accessible},
    media::field_sources::Owner,
    metadata::{CandidateSlot, ImageScope},
    state::AppState,
};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind, metadata::field::Field};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Media,
    Group,
    Item,
    Person,
}

impl Level {
    /// The path segment of the level's routes.
    pub fn segment(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::Group => "item-groups",
            Self::Item => "items",
            Self::Person => "persons",
        }
    }
}

/// An id a provider holds for the media or person, and the kind that provider is asked under.
pub(crate) struct Held {
    pub ns: Namespace,
    pub value: String,
    pub kind: MediaKind,
}

pub(crate) struct Slot {
    pub level: Level,
    pub id: i32,
    pub media: Option<i32>,
    pub kind: MediaKind,
    pub name: &'static str,
    pub target: Target,
    pub table: &'static str,
    /// The column holding the URL and the name its lock goes by.
    pub column: &'static str,
    pub field: Option<Field>,
    pub owner: Option<Owner>,
    pub scope: ImageScope,
    pub accept: &'static [CandidateSlot],
    pub current: Option<String>,
    /// Files with an embedded picture: the poster's candidates (file id, width, height).
    pub covers: Vec<(i32, Option<u32>, Option<u32>)>,
    /// The file a frame is captured from: a movie's fanart and an episode's still.
    pub capture: Option<i32>,
}

fn unknown(slot: &str) -> AppError {
    AppError::bad_request(format!("Unknown image slot: {slot}"))
}

/// The first part of an item (its first version, first position).
const FIRST_PART: &str = r#"SELECT p."mediaFileId" FROM item_parts p WHERE p."itemId" = $1
    ORDER BY p.version, p.position LIMIT 1"#;

const COVER: &str = r#"f."streamInfo"->'cover' IS NOT NULL"#;

async fn covers(
    st: &AppState,
    sql: String,
    id: i32,
) -> Result<Vec<(i32, Option<u32>, Option<u32>)>, AppError> {
    let rows: Vec<(i32, Option<i32>, Option<i32>)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(&st.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(f, w, h)| (f, w.map(|w| w as u32), h.map(|h| h as u32)))
        .collect())
}

fn cover_sql(from: &str, key: &str) -> String {
    format!(
        r#"SELECT DISTINCT f.id, (f."streamInfo"->'cover'->>'width')::int, (f."streamInfo"->'cover'->>'height')::int
           FROM media_files f {from} WHERE {key} AND {COVER} ORDER BY f.id"#
    )
}

/// 403, the id's 400, the 404 of the level's own gate, then the 400 of an unknown slot.
pub(crate) async fn resolve(
    st: &AppState,
    a: &Authed,
    level: Level,
    id: i32,
    slot: &str,
) -> Result<Slot, AppError> {
    match level {
        Level::Media => media(st, a, id, slot).await,
        Level::Group => group(st, a, id, slot).await,
        Level::Item => item(st, a, id, slot).await,
        Level::Person => person(st, a, id, slot).await,
    }
}

async fn media(st: &AppState, a: &Authed, id: i32, slot: &str) -> Result<Slot, AppError> {
    let libs = accessible_library_ids(&st.db, a).await?;
    assert_media_accessible(&st.db, id, &libs).await?;
    let row: (String, Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        r#"SELECT type, "posterUrl", "fanartUrl", "logoUrl" FROM media WHERE id = $1"#,
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let kind = MediaKind::parse(&row.0).ok_or_else(|| crate::libraries::media_not_found(id))?;
    let video = matches!(kind, MediaKind::Movie | MediaKind::Series);
    let (name, field, variant, accept, current): (_, _, _, &[CandidateSlot], _) = match slot {
        "poster" => (
            "poster",
            Field::PosterUrl,
            Variant::Poster,
            &[CandidateSlot::Poster, CandidateSlot::Cover],
            row.1,
        ),
        "fanart" if video => (
            "fanart",
            Field::FanartUrl,
            Variant::Fanart,
            &[CandidateSlot::Fanart],
            row.2,
        ),
        "logo" if video => (
            "logo",
            Field::LogoUrl,
            Variant::Logo,
            &[CandidateSlot::Logo],
            row.3,
        ),
        _ => return Err(unknown(slot)),
    };
    let covers = if name == "poster" {
        covers(st, cover_sql("", r#"f."mediaId" = $1"#), id).await?
    } else {
        vec![]
    };
    let capture = if name == "fanart" && kind == MediaKind::Movie {
        let item: Option<i32> = sqlx::query_scalar(
            r#"SELECT id FROM items WHERE "mediaId" = $1 AND "groupId" IS NULL"#,
        )
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
        match item {
            Some(i) => first_part(st, i).await?,
            None => None,
        }
    } else {
        None
    };
    Ok(Slot {
        level: Level::Media,
        id,
        media: Some(id),
        kind,
        name,
        target: Target::media(id, variant),
        table: "media",
        column: field.as_str(),
        field: Some(field),
        owner: None,
        scope: ImageScope::Work,
        accept,
        current,
        covers,
        capture,
    })
}

async fn first_part(st: &AppState, item: i32) -> Result<Option<i32>, AppError> {
    Ok(sqlx::query_scalar(FIRST_PART)
        .bind(item)
        .fetch_optional(&st.db)
        .await?)
}

async fn group(st: &AppState, a: &Authed, id: i32, slot: &str) -> Result<Slot, AppError> {
    let row: (i32, i32, Option<String>) =
        sqlx::query_as(r#"SELECT "mediaId", number, "posterUrl" FROM item_groups WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&st.db)
            .await?
            .ok_or_else(|| AppError::not_found(format!("Season #{id} not found")))?;
    let libs = accessible_library_ids(&st.db, a).await?;
    assert_media_accessible(&st.db, row.0, &libs).await?;
    if slot != "poster" {
        return Err(unknown(slot));
    }
    let covers = covers(
        st,
        cover_sql(
            r#"JOIN item_parts p ON p."mediaFileId" = f.id JOIN items i ON i.id = p."itemId""#,
            r#"i."groupId" = $1"#,
        ),
        id,
    )
    .await?;
    Ok(Slot {
        level: Level::Group,
        id,
        media: Some(row.0),
        kind: MediaKind::Series,
        name: "poster",
        target: Target::season(id),
        table: "item_groups",
        column: "posterUrl",
        field: None,
        owner: Some(Owner::ItemGroup),
        scope: ImageScope::Season(row.1 as u32),
        accept: &[CandidateSlot::Poster],
        current: row.2,
        covers,
        capture: None,
    })
}

async fn item(st: &AppState, a: &Authed, id: i32, slot: &str) -> Result<Slot, AppError> {
    let row: (i32, String, Option<i32>, Option<i32>, Option<String>) = sqlx::query_as(
        r#"SELECT i."mediaId", m.type, g.number, i.number, i."stillUrl"
           FROM items i JOIN media m ON m.id = i."mediaId"
           LEFT JOIN item_groups g ON g.id = i."groupId" WHERE i.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Item #{id} not found")))?;
    let libs = accessible_library_ids(&st.db, a).await?;
    assert_media_accessible(&st.db, row.0, &libs).await?;
    let (Some(season), Some(episode)) = (row.2, row.3) else {
        return Err(AppError::bad_request(format!(
            "Item #{id} has no image of its own to edit"
        )));
    };
    if slot != "still" {
        return Err(unknown(slot));
    }
    Ok(Slot {
        level: Level::Item,
        id,
        media: Some(row.0),
        kind: MediaKind::Series,
        name: "still",
        target: Target::episode(id),
        table: "items",
        column: "stillUrl",
        field: None,
        owner: Some(Owner::Item),
        scope: ImageScope::Episode(season as u32, episode as u32),
        accept: &[CandidateSlot::Still],
        current: row.4,
        covers: vec![],
        capture: first_part(st, id).await?,
    })
}

async fn person(st: &AppState, a: &Authed, id: i32, slot: &str) -> Result<Slot, AppError> {
    crate::persons::assert_credited(st, a, id).await?;
    if slot != "photo" {
        return Err(unknown(slot));
    }
    let current: Option<String> =
        sqlx::query_scalar(r#"SELECT "avatarUrl" FROM persons WHERE id = $1"#)
            .bind(id)
            .fetch_one(&st.db)
            .await?;
    Ok(Slot {
        level: Level::Person,
        id,
        media: None,
        kind: MediaKind::Movie,
        name: "photo",
        target: Target::person(id),
        table: "persons",
        column: "avatarUrl",
        field: None,
        owner: Some(Owner::Person),
        scope: ImageScope::Person,
        accept: &[CandidateSlot::Photo],
        current,
        covers: vec![],
        capture: None,
    })
}
