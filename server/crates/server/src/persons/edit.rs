//! `PATCH /api/persons/:id/metadata`: a person's name, sort name and biography; the photo is unlock-only.
use super::service::{not_found, person_json};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::visibility,
    media::{
        field_sources::{Owner, locked_names, set_locked},
        write::edit::{parse, sources, text},
    },
    state::AppState,
};
use axum::{Json, extract::State};
use fliks_domain::acl::{Action, Subject};
use serde_json::Value;

const MAX_BIOGRAPHY: usize = 20_000;

/// 404 unless a media the caller reads credits the person.
pub(crate) async fn assert_credited(st: &AppState, a: &Authed, id: i32) -> Result<(), AppError> {
    let vis = visibility(&st.db, a).await?;
    let credited: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_credits c JOIN media m ON m.id = c."mediaId"
                           WHERE c."personId" = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4))
             OR EXISTS (SELECT 1 FROM item_credits c JOIN items i ON i.id = c."itemId" JOIN media m ON m.id = i."mediaId"
                         WHERE c."personId" = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4))"#,
    )
    .bind(id)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_one(&st.db)
    .await?;
    if credited { Ok(()) } else { Err(not_found(id)) }
}

/// `PATCH /api/persons/:id/metadata`: `set` takes `name`, `sortName` and `biography`; `unlock` also `avatarUrl`.
#[utoipa::path(patch, path = "/api/persons/{id}/metadata", responses((status = 200)))]
pub async fn patch_metadata(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams(id) = id?;
    assert_credited(&st, &a, id).await?;
    let e = parse(
        v,
        &["name", "sortName", "biography"],
        &["name", "sortName", "biography", "avatarUrl"],
    )?;
    let name = text(&e.set, "name", false, 255)?;
    let sort = text(&e.set, "sortName", true, 255)?;
    let bio = text(&e.set, "biography", true, MAX_BIOGRAPHY)?;
    let mut tx = st.db.begin().await?;
    sqlx::query(
        r#"UPDATE persons SET name = COALESCE($2, name),
             "sortName" = CASE WHEN $3 THEN $4 ELSE "sortName" END,
             biography = CASE WHEN $5 THEN $6 ELSE biography END WHERE id = $1"#,
    )
    .bind(id)
    .bind(name.flatten())
    .bind(sort.is_some())
    .bind(sort.flatten())
    .bind(bio.is_some())
    .bind(bio.flatten())
    .execute(&mut *tx)
    .await?;
    let add: Vec<&str> = e.set.0.keys().map(String::as_str).collect();
    let drop: Vec<&str> = e.unlock.iter().map(String::as_str).collect();
    set_locked(&mut *tx, Owner::Person, id, &add, &drop).await?;
    tx.commit().await?;
    let mut out = person_json(&st.db, id).await?;
    let sort: Option<String> =
        sqlx::query_scalar(r#"SELECT "sortName" FROM persons WHERE id = $1"#)
            .bind(id)
            .fetch_one(&st.db)
            .await?;
    out["sortName"] = sort.into();
    out["fieldSources"] = sources(&locked_names(&st.db, Owner::Person, id).await?);
    Ok(Json(out))
}
