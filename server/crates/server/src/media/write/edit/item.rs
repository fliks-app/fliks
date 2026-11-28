//! `PATCH /api/items/:id/metadata`: an episode, a track or a comic issue; the episode still is unlock-only.
use super::{MAX_OVERVIEW, MAX_SHORT, MAX_TITLE, bad, day, names, parse, sources, text};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::{accessible_library_ids, assert_media_accessible},
    media::{
        field_sources::{Owner, locked_names, set_locked},
        items::lock_versions,
    },
    metadata::music::people::{Credited, replace_track_credits},
    state::AppState,
};
use axum::{Json, extract::State};
use fliks_domain::acl::{Action, Subject};
use serde_json::Value;
use sqlx::PgConnection;

const ISSUE_KINDS: [&str; 3] = ["issue", "annual", "special"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Episode,
    Track,
    Issue,
}

impl Kind {
    /// The names `set` takes.
    fn set(self) -> &'static [&'static str] {
        match self {
            Self::Episode => &["title", "overview", "airDate", "runtime"],
            Self::Track => &["title", "artists", "trackNumber", "discNumber"],
            Self::Issue => &["label", "sort", "kind", "title", "overview", "airDate"],
        }
    }

    /// The names `unlock` takes: `set`'s and the image.
    fn lockable(self) -> Vec<&'static str> {
        let mut v = self.set().to_vec();
        if self == Self::Episode {
            v.push("stillUrl");
        }
        v
    }
}

async fn write_issue(c: &mut PgConnection, item: i32, b: &super::Body) -> Result<(), AppError> {
    let label = text(b, "label", false, MAX_SHORT)?.flatten();
    let kind = b.one_of("kind", &ISSUE_KINDS)?;
    if kind == Some(None) {
        return Err(bad(format!(
            "set.kind must be one of the following values: {}",
            ISSUE_KINDS.join(", ")
        )));
    }
    let sort = b
        .num("sort")?
        .map(|s| {
            s.filter(|n| n.is_finite() && n.abs() < 10_000.0)
                .and_then(|n| fliks_domain::comics::name::number(&format!("{n}")))
                .ok_or_else(|| {
                    bad("set.sort must be a number between -9999 and 9999 with at most two decimals"
                        .to_owned())
                })
        })
        .transpose()?;
    if label.is_none() && kind.is_none() && sort.is_none() {
        return Ok(());
    }
    let done = sqlx::query(
        r#"UPDATE comic_issues SET "providerKind" = COALESCE("providerKind", kind),
             "providerSort" = COALESCE("providerSort", "sortNumber"),
             "providerLabel" = COALESCE("providerLabel", label),
             label = COALESCE($2, label), kind = COALESCE($3, kind),
             "sortNumber" = COALESCE($4::text::numeric, "sortNumber")
           WHERE "itemId" = $1"#,
    )
    .bind(item)
    .bind(label)
    .bind(kind.flatten())
    .bind(sort)
    .execute(c)
    .await;
    match done {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(AppError::conflict(
            "The volume already has an issue with this kind and sort".to_owned(),
        )),
        r => r.map(drop).map_err(Into::into),
    }
}

async fn write_track(c: &mut PgConnection, item: i32, b: &super::Body) -> Result<(), AppError> {
    if let Some(list) = names(b, "artists", MAX_SHORT)? {
        let list: Vec<Credited> = list
            .into_iter()
            .map(|name| Credited {
                name,
                ..Credited::default()
            })
            .collect();
        replace_track_credits(c, item, "artist", &list).await?;
    }
    let number = b.int("trackNumber")?;
    if number.flatten().is_some_and(|n| !(1..=9999).contains(&n)) {
        return Err(bad("set.trackNumber must be between 1 and 9999".to_owned()));
    }
    let disc = b.int("discNumber")?;
    if disc.is_some_and(|d| d.is_none_or(|d| !(1..=999).contains(&d))) {
        return Err(bad("set.discNumber must be between 1 and 999".to_owned()));
    }
    sqlx::query(
        r#"UPDATE track_details SET "trackNumber" = CASE WHEN $2 THEN $3 ELSE "trackNumber" END,
             "discNumber" = COALESCE($4, "discNumber") WHERE "itemId" = $1"#,
    )
    .bind(item)
    .bind(number.is_some())
    .bind(number.flatten())
    .bind(disc.flatten())
    .execute(c)
    .await?;
    Ok(())
}

/// `PATCH /api/items/:id/metadata`: the names of an episode, a track or a comic issue (the `set` of each kind).
#[utoipa::path(patch, path = "/api/items/{id}/metadata", responses((status = 200)))]
pub async fn patch_item_metadata(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams(id) = id?;
    let row: (i32, String, bool, bool, bool) = sqlx::query_as(
        r#"SELECT i."mediaId", m.type, i."groupId" IS NOT NULL,
             EXISTS (SELECT 1 FROM comic_issues c WHERE c."itemId" = i.id),
             EXISTS (SELECT 1 FROM track_details t WHERE t."itemId" = i.id)
           FROM items i JOIN media m ON m.id = i."mediaId" WHERE i.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Item #{id} not found")))?;
    let (media, ty, grouped, issue, track) = row;
    let libs = accessible_library_ids(&st.db, &a).await?;
    assert_media_accessible(&st.db, media, &libs).await?;
    let kind = match (ty.as_str(), grouped, issue, track) {
        ("series", true, _, _) => Kind::Episode,
        ("album", _, _, true) => Kind::Track,
        ("comic", _, true, _) => Kind::Issue,
        _ => {
            return Err(bad(format!(
                "Item #{id} has no metadata of its own to edit"
            )));
        }
    };
    let e = parse(v, kind.set(), &kind.lockable())?;
    let b = &e.set;
    let title = text(b, "title", kind != Kind::Track, MAX_TITLE)?;
    let overview = text(b, "overview", true, MAX_OVERVIEW)?;
    let air = day(b, "airDate")?;
    let runtime = b.int("runtime")?;
    if runtime
        .flatten()
        .is_some_and(|r| !(0..=100_000).contains(&r))
    {
        return Err(bad("set.runtime must be between 0 and 100000".to_owned()));
    }
    let mut tx = st.db.begin().await?;
    lock_versions(&mut tx, media).await?;
    sqlx::query(
        r#"UPDATE items SET title = CASE WHEN $2 THEN $3 ELSE title END,
             overview = CASE WHEN $4 THEN $5 ELSE overview END,
             "airDate" = CASE WHEN $6 THEN $7::text::date ELSE "airDate" END,
             runtime = CASE WHEN $8 THEN $9 ELSE runtime END WHERE id = $1"#,
    )
    .bind(id)
    .bind(title.is_some())
    .bind(title.flatten())
    .bind(overview.is_some())
    .bind(overview.flatten())
    .bind(air.is_some())
    .bind(air.flatten())
    .bind(runtime.is_some())
    .bind(runtime.flatten())
    .execute(&mut *tx)
    .await?;
    match kind {
        Kind::Issue => write_issue(&mut tx, id, b).await?,
        Kind::Track => write_track(&mut tx, id, b).await?,
        Kind::Episode => {}
    }
    let add: Vec<&str> = b.0.keys().map(String::as_str).collect();
    let drop: Vec<&str> = e.unlock.iter().map(String::as_str).collect();
    set_locked(&mut *tx, Owner::Item, id, &add, &drop).await?;
    tx.commit().await?;
    let mut out = match kind {
        Kind::Episode => super::super::update::episode_json(&st, id).await?,
        Kind::Track => {
            sqlx::query_scalar(
                r#"SELECT jsonb_build_object('id', i.id, 'mediaId', i."mediaId", 'title', i.title,
                     'trackNumber', td."trackNumber", 'discNumber', td."discNumber",
                     'artists', COALESCE((SELECT jsonb_agg(jsonb_build_object('id', p.id, 'name', p.name) ORDER BY c.position)
                       FROM item_credits c JOIN persons p ON p.id = c."personId"
                       WHERE c."itemId" = i.id AND c.role = 'artist'), '[]'::jsonb))
                   FROM items i JOIN track_details td ON td."itemId" = i.id WHERE i.id = $1"#,
            )
            .bind(id)
            .fetch_one(&st.db)
            .await?
        }
        Kind::Issue => {
            sqlx::query_scalar(
                r#"SELECT jsonb_build_object('id', i.id, 'mediaId', i."mediaId", 'title', i.title,
                     'overview', i.overview, 'airDate', i."airDate", 'label', ci.label,
                     'sort', ci."sortNumber"::float8, 'kind', ci.kind)
                   FROM items i JOIN comic_issues ci ON ci."itemId" = i.id WHERE i.id = $1"#,
            )
            .bind(id)
            .fetch_one(&st.db)
            .await?
        }
    };
    out["fieldSources"] = sources(&locked_names(&st.db, Owner::Item, id).await?);
    Ok(Json(out))
}
