//! `PATCH /api/item-groups/:id/metadata`: a season's overview and air date; its poster is unlock-only.
use super::{MAX_OVERVIEW, day, parse, sources, text};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    media::{
        field_sources::{Owner, locked_names, set_locked},
        items::lock_media,
    },
    state::AppState,
};
use axum::{Json, extract::State};
use serde_json::Value;

/// `PATCH /api/item-groups/:id/metadata`: `set` takes `overview` and `airDate`; `unlock` also `posterUrl`.
#[utoipa::path(patch, path = "/api/item-groups/{id}/metadata", responses((status = 200)))]
pub async fn patch_group_metadata(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    let id = super::super::update::season_gate(&st, &a, id).await?;
    let e = parse(
        v,
        &["overview", "airDate"],
        &["overview", "airDate", "posterUrl"],
    )?;
    let overview = text(&e.set, "overview", true, MAX_OVERVIEW)?;
    let air = day(&e.set, "airDate")?;
    let media: i32 = sqlx::query_scalar(r#"SELECT "mediaId" FROM item_groups WHERE id = $1"#)
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    let mut tx = st.db.begin().await?;
    lock_media(&mut tx, media).await?;
    sqlx::query(
        r#"UPDATE item_groups SET overview = CASE WHEN $2 THEN $3 ELSE overview END,
             "airDate" = CASE WHEN $4 THEN $5::text::date ELSE "airDate" END WHERE id = $1"#,
    )
    .bind(id)
    .bind(overview.is_some())
    .bind(overview.flatten())
    .bind(air.is_some())
    .bind(air.flatten())
    .execute(&mut *tx)
    .await?;
    let add: Vec<&str> = e.set.0.keys().map(String::as_str).collect();
    let drop: Vec<&str> = e.unlock.iter().map(String::as_str).collect();
    set_locked(&mut *tx, Owner::ItemGroup, id, &add, &drop).await?;
    tx.commit().await?;
    let mut out = super::super::update::season_json(&st, &a, id).await?;
    out["fieldSources"] = sources(&locked_names(&st.db, Owner::ItemGroup, id).await?);
    Ok(Json(out))
}
