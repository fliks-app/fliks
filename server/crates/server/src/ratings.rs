//! `/api/ratings`: a user's own ratings of any media, group or item (`docs/spec/ratings.md`).
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::visibility,
    social::{assert_targets, fk_missing},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/ratings", put(rating_set))
        .route("/api/ratings/{mediaId}", get(ratings_of))
}

/// What is rated: a whole media, one of its groups or one of its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub media: i32,
    pub group: Option<i32>,
    pub item: Option<i32>,
}

/// Rates (`None` clears) and answers whether a row changed. A write with a `source` comes from a sync and only
/// replaces an older rating; the user's own always applies.
pub async fn set(
    db: impl PgExecutor<'_>,
    user: i32,
    to: Target,
    rating: Option<i16>,
    at: DateTime<Utc>,
    source: Option<&str>,
) -> sqlx::Result<bool> {
    let sql = if rating.is_some() {
        r#"INSERT INTO user_ratings AS r ("userId", "mediaId", "groupId", "itemId", rating, "ratedAt", source)
           VALUES ($1, $2, $3, $4, $5, LEAST($6, now()), $7)
           ON CONFLICT ON CONSTRAINT "UQ_user_ratings_target" DO UPDATE
             SET rating = EXCLUDED.rating, "ratedAt" = EXCLUDED."ratedAt", source = EXCLUDED.source, rev = DEFAULT
             WHERE EXCLUDED.source IS NULL OR r."ratedAt" < EXCLUDED."ratedAt""#
    } else {
        r#"UPDATE user_ratings SET rating = $5, "ratedAt" = LEAST($6, now()), source = $7, rev = DEFAULT
           WHERE "userId" = $1 AND "mediaId" = $2 AND "groupId" IS NOT DISTINCT FROM $3
             AND "itemId" IS NOT DISTINCT FROM $4 AND rating IS NOT NULL
             AND ($7::text IS NULL OR "ratedAt" < $6)"#
    };
    let done = sqlx::query(sql)
        .bind(user)
        .bind(to.media)
        .bind(to.group)
        .bind(to.item)
        .bind(rating)
        .bind(at)
        .bind(source)
        .execute(db)
        .await?;
    Ok(done.rows_affected() > 0)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Rating {
    group_id: Option<i32>,
    item_id: Option<i32>,
    rating: i16,
    rated_at: DateTime<Utc>,
}

async fn of_media(db: &PgPool, user: i32, media: i32) -> sqlx::Result<Vec<Rating>> {
    sqlx::query_as(
        r#"SELECT "groupId", "itemId", rating, "ratedAt" FROM user_ratings
           WHERE "userId" = $1 AND "mediaId" = $2 AND rating IS NOT NULL
           ORDER BY "groupId" NULLS FIRST, "itemId" NULLS FIRST"#,
    )
    .bind(user)
    .bind(media)
    .fetch_all(db)
    .await
}

#[utoipa::path(get, path = "/api/ratings/{mediaId}", responses((status = 200)))]
pub async fn ratings_of(
    State(st): State<AppState>,
    a: Authed,
    PathParams(media): PathParams<i32>,
) -> Result<Json<Vec<Rating>>, AppError> {
    Ok(Json(of_media(&st.db, a.user.id, media).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RatingDto {
    media_id: i32,
    group_id: Option<i32>,
    item_id: Option<i32>,
    rating: Option<i16>,
}

#[utoipa::path(put, path = "/api/ratings", responses((status = 200)))]
pub async fn rating_set(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(dto): ValidJson<RatingDto>,
) -> Result<(), AppError> {
    if dto.rating.is_some_and(|r| !(1..=10).contains(&r)) {
        return Err(AppError::bad_request(vec!["rating: 1 to 10".to_owned()]));
    }
    if dto.group_id.is_some() && dto.item_id.is_some() {
        return Err(AppError::bad_request(vec![
            "groupId or itemId, not both".to_owned(),
        ]));
    }
    let vis = visibility(&st.db, &a).await?;
    assert_targets(&st.db, &vis, dto.media_id, dto.group_id, dto.item_id).await?;
    let to = Target {
        media: dto.media_id,
        group: dto.group_id,
        item: dto.item_id,
    };
    set(&st.db, a.user.id, to, dto.rating, Utc::now(), None)
        .await
        .map_err(fk_missing)?;
    Ok(())
}
