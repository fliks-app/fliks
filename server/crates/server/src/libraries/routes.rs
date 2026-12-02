use super::{
    accessible_library_ids,
    db::{self, Summary, not_found},
    path,
};
use crate::http::json::{Patch, present};
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller},
        validate::{PathParams, ValidJson, int_param},
    },
    state::AppState,
};
use axum::{
    Json,
    extract::{FromRequest, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use fliks_domain::{
    acl::{Action, Subject},
    media::{family::Family, kind::MediaKind},
    music::profile::MetadataProfile,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, QueryBuilder};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateDto {
    name: String,
    icon: Option<String>,
    color: Option<String>,
    media_types: Option<Vec<String>>,
    preferred_provider: Option<String>,
    metadata_language: Option<String>,
    metadata_region: Option<String>,
    default_quality_profile_id: Option<i32>,
    default_language_profile_id: Option<i32>,
    merge_m4b: Option<bool>,
    merge_m4b_replace: Option<bool>,
    metadata_profile: Option<Value>,
    path: Option<String>,
    user_ids: Option<Vec<i32>>,
    watch_mode: Option<String>,
    watch_poll_seconds: Option<i32>,
    watch_settle_seconds: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateDto {
    #[serde(default, deserialize_with = "present")]
    name: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    path: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    icon: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    color: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    media_types: Patch<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    preferred_provider: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    metadata_language: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    metadata_region: Patch<String>,
    #[serde(default, deserialize_with = "present")]
    default_quality_profile_id: Patch<i32>,
    #[serde(default, deserialize_with = "present")]
    default_language_profile_id: Patch<i32>,
    merge_m4b: Option<bool>,
    merge_m4b_replace: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    metadata_profile: Patch<Value>,
    #[serde(default, deserialize_with = "present")]
    optimize_profile_id: Patch<i32>,
    optimize_new_files: Option<bool>,
    allow_rename: Option<bool>,
    watch_mode: Option<String>,
    watch_poll_seconds: Option<i32>,
    watch_settle_seconds: Option<i32>,
    /// Zero-based index in the library list (rule 3).
    position: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AccessDto {
    user_ids: Vec<i32>,
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::bad_request(vec![msg.into()])
}

fn max_len(field: &str, v: Option<&str>, max: usize) -> Result<(), AppError> {
    match v {
        Some(s) if s.chars().count() > max => Err(bad(format!(
            "{field} must be shorter than or equal to {max} characters"
        ))),
        _ => Ok(()),
    }
}

/// An empty name clears the preference; any other is a namespace a provider serves, or the value
/// already stored (a form sends it back as it got it).
fn check_preferred(st: &AppState, v: Option<&str>, stored: Option<&str>) -> Result<(), AppError> {
    let known = st.namespaces();
    match v.filter(|p| !p.is_empty()) {
        Some(p)
            if Some(p) != stored && crate::media::external_ids::preferred(&known, p).is_none() =>
        {
            Err(bad("preferredProvider must be a provider namespace"))
        }
        _ => Ok(()),
    }
}

/// Books, albums and podcasts all own `.mp3`, `.m4a` and `.flac`, so a library holds one of them.
fn check_media_types(v: &[String]) -> Result<(), AppError> {
    let has = |k: MediaKind| v.iter().any(|t| t == k.as_str());
    if !v.iter().all(|t| MediaKind::parse(t).is_some()) {
        Err(bad(format!(
            "each value in mediaTypes {}",
            MediaKind::one_of_message()
        )))
    } else if has(MediaKind::Album) && has(MediaKind::Book) {
        Err(bad("mediaTypes cannot hold both album and book"))
    } else if has(MediaKind::Podcast) && v.len() > 1 {
        Err(bad("mediaTypes cannot mix podcast with another kind"))
    } else {
        Ok(())
    }
}

/// A watch reads video files: a library of books, comics, music or podcasts has nothing to watch.
fn check_watch_types(mode: Option<&str>, types: &[String]) -> Result<(), AppError> {
    let video = types.iter().any(|t| t == "movie" || t == "series");
    if mode.is_some_and(|m| m != "off") && !video {
        return Err(bad("watchMode needs a library of movies or series"));
    }
    Ok(())
}

const WATCH_MODES: [&str; 4] = ["off", "auto", "notifications", "polling"];

fn check_watch(mode: Option<&str>, poll: Option<i32>, settle: Option<i32>) -> Result<(), AppError> {
    if mode.is_some_and(|m| !WATCH_MODES.contains(&m)) {
        return Err(bad(format!(
            "watchMode must be one of the following values: {}",
            WATCH_MODES.join(", ")
        )));
    }
    if poll.is_some_and(|p| p < 60) {
        return Err(bad("watchPollSeconds must not be less than 60"));
    }
    if settle.is_some_and(|s| !(10..=3600).contains(&s)) {
        return Err(bad("watchSettleSeconds must be between 10 and 3600"));
    }
    Ok(())
}

/// Empty string and `0` clear the override (rules 11-12).
fn or_null(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

/// The normalised metadata profile of a body value; `null` clears it (the default applies).
fn metadata_profile(v: Option<&Value>) -> Result<Option<Value>, AppError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(v) => MetadataProfile::parse(v)
            .map(|p| Some(serde_json::to_value(p).expect("profile serialises")))
            .map_err(bad),
    }
}

fn profile(id: Option<i32>) -> Option<i32> {
    id.filter(|i| *i != 0)
}

/// Body parsing after the policy check, as 4.x runs guards before validation.
pub(super) async fn body<T: serde::de::DeserializeOwned>(req: Request) -> Result<T, AppError> {
    let ValidJson(dto) = ValidJson::<T>::from_request(req, &()).await?;
    Ok(dto)
}

pub(super) fn id_of(PathParams(raw): PathParams<String>) -> Result<i32, AppError> {
    int_param(&raw)
}

/// A caller whose accessible ids lack `id` gets the same 404 as for a missing library.
async fn reachable(db: &PgPool, a: &Authed, id: i32) -> Result<(), AppError> {
    if accessible_library_ids(db, a).await?.contains(&id) {
        Ok(())
    } else {
        Err(not_found(id))
    }
}

async fn one(db: &PgPool, a: &Authed, id: i32) -> Result<Value, AppError> {
    let lib = db::find(db, id).await?.ok_or_else(|| not_found(id))?;
    let mut rows = db::detail(db, vec![lib]).await?;
    Ok(rows.remove(0).json(db::paths_visible(&a.perms)))
}

#[utoipa::path(get, path = "/api/libraries/mine", responses((status = 200)))]
pub async fn mine(State(st): State<AppState>, a: Authed) -> Result<Json<Vec<Summary>>, AppError> {
    a.require(Action::Read, Subject::Library)?;
    let ids = accessible_library_ids(&st.db, &a).await?;
    if ids.is_empty() {
        return Ok(Json(vec![]));
    }
    let mut rows = db::summaries(&st.db, &ids).await?;
    rows.retain(|l| a.kinds.sees_library(&l.media_types.0));
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/api/libraries", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn list(State(st): State<AppState>, a: ApiAuthed) -> Result<Json<Vec<Value>>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let ids = accessible_library_ids(&st.db, &a).await?;
    if ids.is_empty() {
        return Ok(Json(vec![]));
    }
    let mut libs = db::list(&st.db, &ids).await?;
    libs.retain(|l| a.kinds().sees_library(&l.media_types.0));
    let rows = db::detail(&st.db, libs).await?;
    let paths = db::paths_visible(a.perms());
    Ok(Json(rows.into_iter().map(|r| r.json(paths)).collect()))
}

#[utoipa::path(get, path = "/api/libraries/{id}", responses((status = 200)))]
pub async fn get_one(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let id = id_of(id)?;
    reachable(&st.db, &a, id).await?;
    Ok(Json(one(&st.db, &a, id).await?))
}

#[utoipa::path(post, path = "/api/libraries", responses((status = 201)))]
pub async fn create(
    State(st): State<AppState>,
    a: Authed,
    req: Request,
) -> Result<Response, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let dto: CreateDto = body(req).await?;
    check_preferred(&st, dto.preferred_provider.as_deref(), None)?;
    max_len("icon", dto.icon.as_deref(), 48)?;
    max_len("color", dto.color.as_deref(), 32)?;
    max_len("metadataLanguage", dto.metadata_language.as_deref(), 8)?;
    max_len("metadataRegion", dto.metadata_region.as_deref(), 8)?;
    let media_types = dto.media_types.unwrap_or_else(|| {
        MediaKind::ALL
            .into_iter()
            .filter(|k| k.families().contains(&Family::Video))
            .map(|k| k.as_str().to_owned())
            .collect()
    });
    check_media_types(&media_types)?;
    check_watch(
        dto.watch_mode.as_deref(),
        dto.watch_poll_seconds,
        dto.watch_settle_seconds,
    )?;
    check_watch_types(dto.watch_mode.as_deref(), &media_types)?;
    let watching = dto.watch_mode.as_deref().is_some_and(|m| m != "off");
    let metadata_profile = metadata_profile(dto.metadata_profile.as_ref())?;
    let mut tx = st.db.begin().await?;
    let id = sqlx::query_scalar!(
        r#"INSERT INTO libraries (name, icon, color, "mediaTypes", "preferredProvider", "metadataLanguage",
        "metadataRegion", "defaultQualityProfileId", "defaultLanguageProfileId", "mergeM4b", "mergeM4bReplace",
        "watchMode", "watchPollSeconds", "watchSettleSeconds", "watchUserId")
        VALUES ($1, COALESCE(NULLIF($2, ''), 'library'), COALESCE(NULLIF($3, ''), 'primary'), $4, $5, $6, $7, $8, $9, $10, $11,
        COALESCE($12, 'off'), COALESCE($13, 300), COALESCE($14, 60), $15) RETURNING id"#,
        dto.name,
        dto.icon,
        dto.color,
        serde_json::json!(media_types),
        dto.preferred_provider,
        or_null(dto.metadata_language.as_deref()),
        or_null(dto.metadata_region.as_deref()),
        profile(dto.default_quality_profile_id),
        profile(dto.default_language_profile_id),
        dto.merge_m4b.unwrap_or(false),
        dto.merge_m4b_replace.unwrap_or(false),
        dto.watch_mode,
        dto.watch_poll_seconds,
        dto.watch_settle_seconds,
        watching.then_some(a.user.id),
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db::constraint)?;
    if let Some(p) = metadata_profile {
        sqlx::query(r#"UPDATE libraries SET "metadataProfile" = $2 WHERE id = $1"#)
            .bind(id)
            .bind(p)
            .execute(&mut *tx)
            .await?;
    }
    // Access before path: a rejected request must not leave a directory behind.
    if let Some(ids) = dto.user_ids.filter(|ids| !ids.is_empty()) {
        replace_access(&mut tx, id, &ids).await?;
    }
    if let Some(p) = dto.path.filter(|p| !p.is_empty()) {
        path::assign(&mut tx, id, &p).await?;
    }
    tx.commit().await?;
    st.hub.invalidate_scopes();
    st.watch.refresh(&st, id);
    Ok((StatusCode::CREATED, Json(one(&st.db, &a, id).await?)).into_response())
}

#[utoipa::path(patch, path = "/api/libraries/{id}", responses((status = 200)))]
pub async fn update(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
    req: Request,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let id = id_of(id)?;
    let dto: UpdateDto = body(req).await?;
    if dto.name == Some(None) {
        return Err(bad("name must be a string"));
    }
    if dto.path == Some(None) {
        return Err(bad("path must be a string"));
    }
    if dto.media_types == Some(None) {
        return Err(bad("mediaTypes must be an array"));
    }
    if let Some(Some(t)) = &dto.media_types {
        check_media_types(t)?;
    }
    let profile_value = match &dto.metadata_profile {
        Some(v) => Some(metadata_profile(v.as_ref())?),
        None => None,
    };
    if dto.position.is_some_and(|p| p < 0) {
        return Err(bad("position must not be less than 0"));
    }
    max_len("icon", dto.icon.clone().flatten().as_deref(), 48)?;
    max_len("color", dto.color.clone().flatten().as_deref(), 32)?;
    max_len(
        "metadataLanguage",
        dto.metadata_language.clone().flatten().as_deref(),
        8,
    )?;
    max_len(
        "metadataRegion",
        dto.metadata_region.clone().flatten().as_deref(),
        8,
    )?;
    check_watch(
        dto.watch_mode.as_deref(),
        dto.watch_poll_seconds,
        dto.watch_settle_seconds,
    )?;
    let _moves = match dto.path {
        Some(_) => Some(st.folder_moves.write().await),
        None => None,
    };
    let mut tx = st.db.begin().await?;
    // Same order as `folders::add` and `path::assign`: the folders lock before the library row.
    if dto.path.is_some() {
        super::folders::lock(&mut tx).await?;
    }
    let Some(before) = sqlx::query!(
        r#"SELECT "mergeM4b" AS merge_m4b, "watchMode" AS watch_mode, "watchUserId" AS watch_user_id,
                  "mediaTypes" AS media_types
           FROM libraries WHERE id = $1 FOR NO KEY UPDATE"#,
        id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Err(not_found(id));
    };
    let was_merging = before.merge_m4b;
    let stored_types: Vec<String> =
        serde_json::from_value(before.media_types.clone()).unwrap_or_default();
    let types = dto.media_types.clone().flatten().unwrap_or(stored_types);
    check_watch_types(
        dto.watch_mode
            .as_deref()
            .or(Some(before.watch_mode.as_str())),
        &types,
    )?;
    // Whoever switches the watch on lends their rights to its imports.
    let watch_user = dto
        .watch_mode
        .as_deref()
        .filter(|m| *m != "off")
        .filter(|_| before.watch_mode == "off" || before.watch_user_id.is_none())
        .map(|_| a.user.id);
    let stored: Option<String> =
        sqlx::query_scalar(r#"SELECT "preferredProvider" FROM libraries WHERE id = $1"#)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    check_preferred(
        &st,
        dto.preferred_provider.clone().flatten().as_deref(),
        stored.as_deref(),
    )?;
    patch(&mut tx, id, &dto, profile_value, watch_user)
        .await
        .map_err(db::constraint)?;
    let orphan_new_files = sqlx::query_scalar::<_, bool>(
        r#"SELECT "optimizeNewFiles" AND "optimizeProfileId" IS NULL FROM libraries WHERE id = $1"#,
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if orphan_new_files {
        return Err(bad("optimizeNewFiles needs an optimizeProfileId"));
    }
    if let Some(Some(p)) = &dto.path {
        path::assign(&mut tx, id, p).await?;
    }
    if let Some(at) = dto.position {
        move_to(&mut tx, id, at).await?;
    }
    tx.commit().await?;
    st.hub.invalidate_scopes();
    st.watch.refresh(&st, id);
    if dto.merge_m4b == Some(true) && !was_merging {
        crate::ingest::books::merge::spawn_library(&st, id);
    }
    Ok(Json(one(&st.db, &a, id).await?))
}

/// `UPDATE ... SET <given fields>, "updatedAt" = now()`, skipped when no field is given (rule 12).
async fn patch(
    c: &mut PgConnection,
    id: i32,
    dto: &UpdateDto,
    metadata_profile: Option<Option<Value>>,
    watch_user: Option<i32>,
) -> Result<(), sqlx::Error> {
    let mut q = QueryBuilder::new("UPDATE libraries SET ");
    let mut sets = q.separated(", ");
    macro_rules! set {
        ($col:literal, $v:expr) => {
            if let Some(v) = $v {
                sets.push(concat!("\"", $col, "\" = "));
                sets.push_bind_unseparated(v);
            }
        };
    }
    set!("name", dto.name.clone());
    // An older client sends `null` for "no icon": it stores the column default, like an empty string.
    for (col, v) in [("icon", &dto.icon), ("color", &dto.color)] {
        match v.as_ref().map(|v| v.as_deref().filter(|v| !v.is_empty())) {
            Some(Some(v)) => {
                sets.push(format!("\"{col}\" = "));
                sets.push_bind_unseparated(v.to_owned());
            }
            Some(None) => {
                sets.push(format!("\"{col}\" = DEFAULT"));
            }
            None => {}
        }
    }
    set!(
        "mediaTypes",
        dto.media_types.clone().map(|t| serde_json::json!(t))
    );
    set!("preferredProvider", dto.preferred_provider.clone());
    set!(
        "metadataLanguage",
        dto.metadata_language
            .as_ref()
            .map(|v| or_null(v.as_deref()).map(str::to_owned))
    );
    set!(
        "metadataRegion",
        dto.metadata_region
            .as_ref()
            .map(|v| or_null(v.as_deref()).map(str::to_owned))
    );
    set!(
        "defaultQualityProfileId",
        dto.default_quality_profile_id.map(profile)
    );
    set!(
        "defaultLanguageProfileId",
        dto.default_language_profile_id.map(profile)
    );
    set!("mergeM4b", dto.merge_m4b);
    set!("mergeM4bReplace", dto.merge_m4b_replace);
    set!("optimizeProfileId", dto.optimize_profile_id.map(profile));
    set!("optimizeNewFiles", dto.optimize_new_files);
    if dto.optimize_new_files == Some(true) {
        sets.push(r#""optimizeNewFilesSince" = CASE WHEN "optimizeNewFiles" THEN "optimizeNewFilesSince" ELSE now() END"#);
    }
    set!("allowRename", dto.allow_rename);
    set!("watchMode", dto.watch_mode.clone());
    set!("watchPollSeconds", dto.watch_poll_seconds);
    set!("watchSettleSeconds", dto.watch_settle_seconds);
    set!("watchUserId", watch_user);
    set!("metadataProfile", metadata_profile.clone());
    let given = dto.name.is_some()
        || dto.icon.is_some()
        || dto.color.is_some()
        || dto.media_types.is_some()
        || dto.preferred_provider.is_some()
        || dto.metadata_language.is_some()
        || dto.metadata_region.is_some()
        || dto.default_quality_profile_id.is_some()
        || dto.default_language_profile_id.is_some()
        || dto.merge_m4b.is_some()
        || dto.merge_m4b_replace.is_some()
        || dto.optimize_profile_id.is_some()
        || dto.optimize_new_files.is_some()
        || dto.allow_rename.is_some()
        || dto.watch_mode.is_some()
        || dto.watch_poll_seconds.is_some()
        || dto.watch_settle_seconds.is_some()
        || metadata_profile.is_some();
    if !given {
        return Ok(());
    }
    sets.push("\"updatedAt\" = now()");
    q.push(" WHERE id = ").push_bind(id);
    q.build().execute(c).await.map(drop)
}

/// Replace-all of a library's access rows; unknown or duplicate user ids are 400.
async fn replace_access(c: &mut PgConnection, id: i32, ids: &[i32]) -> Result<(), AppError> {
    if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(bad("userIds must not contain duplicate values"));
    }
    let known = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM users WHERE id = ANY($1)"#,
        ids
    )
    .fetch_one(&mut *c)
    .await?;
    if known != ids.len() as i64 {
        return Err(bad("userIds must reference existing users"));
    }
    sqlx::query!(
        r#"DELETE FROM library_user_access WHERE "libraryId" = $1"#,
        id
    )
    .execute(&mut *c)
    .await?;
    sqlx::query!(
        r#"INSERT INTO library_user_access ("libraryId", "userId")
        SELECT $1, u FROM unnest($2::int[]) WITH ORDINALITY AS t(u, n) ORDER BY n"#,
        id,
        ids
    )
    .execute(c)
    .await?;
    Ok(())
}

#[utoipa::path(get, path = "/api/libraries/{id}/access", responses((status = 200)))]
pub async fn access_get(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Result<Json<Vec<i32>>, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let id = id_of(id)?;
    reachable(&st.db, &a, id).await?;
    Ok(Json(
        db::user_ids(&st.db, &[id])
            .await?
            .remove(&id)
            .unwrap_or_default(),
    ))
}

#[utoipa::path(put, path = "/api/libraries/{id}/access", responses((status = 200)))]
pub async fn access_put(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
    req: Request,
) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let id = id_of(id)?;
    let AccessDto { user_ids } = body(req).await?;
    let before = db::user_ids(&st.db, &[id])
        .await?
        .remove(&id)
        .unwrap_or_default();
    let mut tx = st.db.begin().await?;
    let exists = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM libraries WHERE id = $1) AS "e!""#,
        id
    )
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(not_found(id));
    }
    replace_access(&mut tx, id, &user_ids).await?;
    tx.commit().await?;
    st.hub.invalidate_scopes();
    for removed in revoked(before, &user_ids) {
        let engine = st.engine.clone();
        tokio::spawn(async move { engine.revoke_owner(removed).await });
    }
    Ok(StatusCode::OK)
}

/// Rule 3: moves `id` to index `at` and numbers every library `0..n-1`.
async fn move_to(c: &mut PgConnection, id: i32, at: i32) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('libraries_position'))")
        .execute(&mut *c)
        .await?;
    let mut ids = sqlx::query_scalar!(
        r#"SELECT id FROM libraries WHERE id <> $1 ORDER BY position NULLS LAST, name COLLATE "C", id"#,
        id
    )
    .fetch_all(&mut *c)
    .await?;
    ids.insert((at as usize).min(ids.len()), id);
    sqlx::query!(
        r#"UPDATE libraries SET position = (n.pos - 1)::int
        FROM unnest($1::int[]) WITH ORDINALITY AS n(id, pos)
        WHERE libraries.id = n.id AND libraries.position IS DISTINCT FROM (n.pos - 1)::int"#,
        &ids
    )
    .execute(c)
    .await?;
    Ok(())
}

/// Rule 22: only users who lost access are revoked; kept and added ones are not.
fn revoked(before: Vec<i32>, after: &[i32]) -> Vec<i32> {
    before.into_iter().filter(|u| !after.contains(u)).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn revokes_only_removed_users() {
        assert_eq!(super::revoked(vec![1, 2, 3], &[2, 4]), vec![1, 3]);
        assert!(super::revoked(vec![], &[1]).is_empty());
    }
}
