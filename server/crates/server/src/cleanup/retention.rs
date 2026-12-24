//! Per-show podcast retention (`docs/spec/cleanup.md`): keep the latest N episodes and drop the played ones.
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    ingest::load_media,
    libraries::{assert_media_visible, visibility},
    media::service::{body::Body, delete_media_file},
    state::AppState,
};
use axum::{Json, extract::State};
use fliks_domain::acl::{Action, Subject};
use serde_json::{Value, json};

/// The episodes with a file that `keep_last` and `delete_played` release: past the latest N by
/// publication, or played (completed by someone and left unfinished by no one).
async fn expired(st: &AppState, media: i32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"WITH eps AS (
             SELECT i.id, row_number() OVER (ORDER BY COALESCE(e."publishedAt", i."airDate"::timestamptz) DESC NULLS LAST, i.id DESC) AS rank
             FROM items i LEFT JOIN podcast_episodes e ON e."itemId" = i.id
             WHERE i."mediaId" = $1 AND EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id))
           SELECT eps.id FROM eps, podcast_details d WHERE d."mediaId" = $1
             AND ((d."keepLast" IS NOT NULL AND eps.rank > d."keepLast")
               OR (d."deletePlayed"
                   AND EXISTS (SELECT 1 FROM playback_states s WHERE s."itemId" = eps.id AND s.completed)
                   AND NOT EXISTS (SELECT 1 FROM playback_states s WHERE s."itemId" = eps.id AND NOT s.completed)))"#,
    )
    .bind(media)
    .fetch_all(&st.db)
    .await
}

/// Unmonitors the expired episodes so the sweep leaves them be, then deletes their files; a file that
/// fails stays for the next run and never stops the others.
pub async fn apply(st: &AppState, media: i32) -> Result<usize, String> {
    let _lock = st.ingest.media.lock(media).await;
    let items = expired(st, media).await.map_err(|e| e.to_string())?;
    if items.is_empty() {
        return Ok(0);
    }
    sqlx::query("UPDATE items SET monitored = false WHERE id = ANY($1)")
        .bind(&items)
        .execute(&st.db)
        .await
        .map_err(|e| e.to_string())?;
    let files: Vec<i32> = sqlx::query_scalar(
        r#"SELECT DISTINCT p."mediaFileId" FROM item_parts p WHERE p."itemId" = ANY($1)"#,
    )
    .bind(&items)
    .fetch_all(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    delete_files(st, media, &files).await?;
    Ok(items.len())
}

/// Deletes `files` of `media`, whose lock the caller holds; one that fails never stops the others.
pub async fn delete_files(st: &AppState, media: i32, files: &[i32]) -> Result<(), String> {
    let row = load_media(&st.db, media)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("media not found")?;
    let mut failed = vec![];
    for f in files {
        if let Err(e) = delete_media_file(st, &row, *f, true).await {
            failed.push(format!("file #{f}: {}", e.text()));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("; "))
    }
}

/// The retention of every show that sets one; a failing show never stops the others.
pub async fn run(st: &AppState) {
    let shows: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "mediaId" FROM podcast_details WHERE "keepLast" IS NOT NULL OR "deletePlayed" ORDER BY "mediaId""#,
    )
    .fetch_all(&st.db)
    .await
    .unwrap_or_default();
    for id in shows {
        match apply(st, id).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("MediaCleanup: {n} podcast episode(s) of media #{id} expired"),
            Err(e) => tracing::warn!("MediaCleanup: podcast #{id} retention failed: {e}"),
        }
    }
}

#[utoipa::path(put, path = "/api/media/{id}/retention", responses((status = 200)))]
pub async fn retention_put(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams(id) = id?;
    let vis = visibility(&st.db, &a).await?;
    assert_media_visible(&st.db, id, &vis, &a.kinds).await?;
    let podcast: bool = sqlx::query_scalar("SELECT type = 'podcast' FROM media WHERE id = $1")
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    if !podcast {
        return Err(AppError::bad_request("only a podcast has a retention"));
    }
    let b = Body::new(v, &["keepLast", "deletePlayed"])?;
    let keep = b.int("keepLast")?.flatten();
    if keep.is_some_and(|k| !(1..=10_000).contains(&k)) {
        return Err(AppError::bad_request(vec![
            "keepLast must be between 1 and 10000".to_owned(),
        ]));
    }
    let played = b.required(
        b.bool("deletePlayed")?,
        "deletePlayed",
        "must be a boolean value",
    )?;
    sqlx::query(
        r#"INSERT INTO podcast_details ("mediaId", "keepLast", "deletePlayed") VALUES ($1, $2, $3)
           ON CONFLICT ("mediaId") DO UPDATE SET "keepLast" = $2, "deletePlayed" = $3"#,
    )
    .bind(id)
    .bind(keep)
    .bind(played)
    .execute(&st.db)
    .await?;
    if let Err(e) = apply(&st, id).await {
        tracing::warn!("podcast #{id} retention not applied: {e}");
    }
    Ok(Json(json!({"keepLast": keep, "deletePlayed": played})))
}
