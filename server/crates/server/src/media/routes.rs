use super::{
    aggregates, books, calendar as cal, comics, facets, hydrate, list, music,
    params::{Calendar, Recent, Search, bare},
    podcasts, related, streams, tracking,
};
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller},
        validate::PathParams,
    },
    libraries::{Visibility, assert_media_visible, media_not_found, paths_visible, visibility},
    metadata::attribution,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use fliks_domain::{
    acl::{Action, Subject},
    media::{kind::MediaKind, query::js_number},
};
use serde_json::{Value, json};

type Pairs = Query<Vec<(String, String)>>;

pub fn router() -> Router<AppState> {
    super::write::routes(Router::new())
        .route("/api/media", get(find))
        .route("/api/media/recently-added", get(recent))
        .route("/api/media/counts", get(count))
        .route("/api/media/counts-by-library", get(count_by_library))
        .route("/api/counts", get(sidebar_counts))
        .route("/api/media/qualities", get(quality_table))
        .route("/api/media/genres", get(genre_list))
        .route("/api/media/facets", get(facet_list))
        .route("/api/media/collections", get(collection_list))
        .route("/api/media/calendar", get(calendar_entries))
        .route("/api/media/{id}", get(get_media))
        .route("/api/media/{id}/tracking", get(track))
        .route("/api/media/{id}/similar", get(similar_media))
        .route("/api/media/{id}/collection", get(media_collection))
        .route("/api/media/{id}/cast", get(media_cast))
        .route("/api/media/{id}/crew", get(media_crew))
        .route("/api/media/{id}/streams/{mediaFileId}", get(media_streams))
        .route("/api/media-files/{mediaFileId}", get(media_file_owner))
        .route(
            "/api/media/{id}/editions/{editionId}/chapters",
            get(edition_chapters),
        )
}

/// Guards run before the pipes: 401, then 403, then the id's 400, then the library ACL's 404.
async fn gate(
    st: &AppState,
    a: &impl Caller,
    id: Result<PathParams<i32>, AppError>,
) -> Result<(i32, Visibility), AppError> {
    a.require(Action::Read, Subject::Media)?;
    let PathParams(id) = id?;
    let vis = visibility(&st.db, a).await?;
    assert_media_visible(&st.db, id, &vis, a.kinds()).await?;
    Ok((id, vis))
}

#[utoipa::path(get, path = "/api/media", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn find(
    State(st): State<AppState>,
    a: ApiAuthed,
    Query(q): Pairs,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let p = Search::parse(&q)?;
    let vis = visibility(&st.db, &a).await?;
    let page = list::find_all(
        &st.db,
        &p,
        &vis,
        a.kinds(),
        a.user_id(),
        paths_visible(a.perms()),
    )
    .await?;
    Ok(Json(json!({"data": page.data, "total": page.total})))
}

#[utoipa::path(get, path = "/api/media/recently-added", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn recent(
    State(st): State<AppState>,
    a: ApiAuthed,
    Query(q): Pairs,
) -> Result<Json<Vec<Value>>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let p = Recent::parse(&q)?;
    let vis = visibility(&st.db, &a).await?;
    Ok(Json(
        list::recently_added(
            &st.db,
            &p,
            &vis,
            a.kinds(),
            a.user_id(),
            paths_visible(a.perms()),
        )
        .await?,
    ))
}

#[utoipa::path(get, path = "/api/media/counts", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn count(State(st): State<AppState>, a: ApiAuthed) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let vis = visibility(&st.db, &a).await?;
    Ok(Json(aggregates::counts(&st.db, &vis, a.kinds()).await?))
}

#[utoipa::path(get, path = "/api/media/counts-by-library", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn count_by_library(
    State(st): State<AppState>,
    a: ApiAuthed,
) -> Result<Json<aggregates::ByLibrary>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let vis = visibility(&st.db, &a).await?;
    Ok(Json(
        aggregates::counts_by_library(&st.db, &vis, a.kinds()).await?,
    ))
}

#[utoipa::path(get, path = "/api/media/qualities", params(crate::profiles::FamilyQuery), responses((status = 200)))]
pub async fn quality_table(
    a: Authed,
    Query(q): Query<crate::profiles::FamilyQuery>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    Ok(Json(aggregates::qualities(q.family()?)))
}

#[utoipa::path(get, path = "/api/media/genres", responses((status = 200)))]
pub async fn genre_list(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Pairs,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let vis = visibility(&st.db, &a).await?;
    let scope = Visibility {
        libs: aggregates::scope(&vis.libs, bare(&q, "libraryId").as_deref()),
        ..vis
    };
    if scope.is_empty() {
        return Ok(Json(json!([])));
    }
    Ok(Json(aggregates::genres(&st.db, &scope, &a.kinds).await?))
}

#[utoipa::path(get, path = "/api/media/facets", responses((status = 200)))]
pub async fn facet_list(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Pairs,
) -> Result<Json<facets::Facets>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let vis = visibility(&st.db, &a).await?;
    let scope = Visibility {
        libs: aggregates::scope(&vis.libs, bare(&q, "libraryId").as_deref()),
        ..vis
    };
    if scope.is_empty() {
        return Ok(Json(facets::Facets::default()));
    }
    Ok(Json(facets::facets(&st.db, &scope, &a.kinds).await?))
}

#[utoipa::path(get, path = "/api/media/collections", responses((status = 200)))]
pub async fn collection_list(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Pairs,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let vis = visibility(&st.db, &a).await?;
    let scope = Visibility {
        libs: aggregates::scope(&vis.libs, bare(&q, "libraryId").as_deref()),
        ..vis
    };
    if scope.is_empty() {
        return Ok(Json(json!([])));
    }
    Ok(Json(
        aggregates::collections(&st.db, &scope, &a.kinds).await?,
    ))
}

#[utoipa::path(get, path = "/api/media/calendar", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn calendar_entries(
    State(st): State<AppState>,
    a: ApiAuthed,
    Query(q): Pairs,
) -> Result<Json<Vec<Value>>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let p = Calendar::parse(&q)?;
    let vis = visibility(&st.db, &a).await?;
    Ok(Json(
        cal::calendar(&st.db, &p, &vis, a.kinds(), a.user_id()).await?,
    ))
}

#[utoipa::path(get, path = "/api/media/{id}/tracking", responses((status = 200)))]
pub async fn track(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Json<Value>, AppError> {
    let (id, _) = gate(&st, &a, id).await?;
    tracking::tracking(&st.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| media_not_found(id))
}

#[utoipa::path(get, path = "/api/media/{id}", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn get_media(
    State(st): State<AppState>,
    a: ApiAuthed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Json<Value>, AppError> {
    let (id, vis) = gate(&st, &a, id).await?;
    Ok(Json(full_detail(&st, &a, id, &vis).await?))
}

/// `GET /api/media/:id` as the caller reads it: the hydrated media, its kind's block, providers and sources.
pub(crate) async fn full_detail(
    st: &AppState,
    a: &impl Caller,
    id: i32,
    vis: &Visibility,
) -> Result<Value, AppError> {
    let acq = crate::acquisition::journal::status(&st.db, id).await?;
    let mut media = hydrate::detail(&st.db, id, paths_visible(a.perms()), &acq)
        .await?
        .ok_or_else(|| media_not_found(id))?;
    if media["type"] == MediaKind::Book.as_str() {
        let book = books::detail(&st.db, id, a.user_id(), vis, &acq).await?;
        media["book"] = book;
    } else if media["type"] == MediaKind::Comic.as_str() {
        media["comic"] = comics::detail(&st.db, id, a.user_id(), vis, &acq).await?;
    } else if media["type"] == MediaKind::Podcast.as_str() {
        media["podcast"] = podcasts::detail(&st.db, id, a.user_id(), vis, &acq).await?;
    } else if media["type"] == MediaKind::Album.as_str() {
        let mut album = music::detail(&st.db, id, a.user_id(), vis, &acq).await?;
        if let Some(tracks) = album["tracks"].as_array_mut() {
            crate::karaoke::tag_tracks(st, tracks).await?;
        }
        album["versions"] = crate::metadata::music::versions(st, id, vis).await?.into();
        media["album"] = album;
    }
    if media["type"] == MediaKind::Movie.as_str() || media["type"] == MediaKind::Series.as_str() {
        let mut c = st.db.acquire().await?;
        media["collection"] = crate::collections::edit::current(&mut c, id).await?.into();
    }
    media["lastSearch"] = crate::acquisition::journal::latest_of(&st.db, &[id])
        .await?
        .remove(&id)
        .unwrap_or_default();
    media["providers"] = attribution::providers(&st.db, id).await?.into();
    let book = media["type"] == MediaKind::Book.as_str();
    media["fieldSources"] = attribution::field_sources(&st.db, id, book).await?;
    Ok(media)
}

/// `Number(limit)`: finite and above 0 caps at 30, anything else is 12 (rule 53).
fn similar_limit(q: &[(String, String)]) -> usize {
    match bare(q, "limit")
        .and_then(|l| js_number(&l))
        .filter(|n| n.is_finite() && *n > 0.0)
    {
        Some(n) => n.min(30.0) as usize,
        None => 12,
    }
}

#[utoipa::path(get, path = "/api/media/{id}/similar", responses((status = 200)))]
pub async fn similar_media(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    Query(q): Pairs,
) -> Result<Json<Vec<Value>>, AppError> {
    let (id, vis) = gate(&st, &a, id).await?;
    let mut items = related::similar(&st.db, id, similar_limit(&q), &vis).await?;
    hydrate::with_card_acquisition(&st.db, &mut items).await?;
    Ok(Json(items))
}

#[utoipa::path(get, path = "/api/media/{id}/collection", responses((status = 200)))]
pub async fn media_collection(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Response, AppError> {
    let (id, vis) = gate(&st, &a, id).await?;
    Ok(match related::collection(&st.db, id, &vis).await? {
        Some(mut c) => {
            if let Some(items) = c.get_mut("items").and_then(Value::as_array_mut) {
                hydrate::with_card_acquisition(&st.db, items).await?;
            }
            Json(c).into_response()
        }
        None => StatusCode::OK.into_response(),
    })
}

#[utoipa::path(get, path = "/api/media/{id}/cast", responses((status = 200)))]
pub async fn media_cast(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Json<Vec<Value>>, AppError> {
    let (id, _) = gate(&st, &a, id).await?;
    Ok(Json(related::cast(&st.db, id).await?))
}

#[utoipa::path(get, path = "/api/media/{id}/crew", responses((status = 200)))]
pub async fn media_crew(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Json<Vec<Value>>, AppError> {
    let (id, _) = gate(&st, &a, id).await?;
    Ok(Json(related::crew(&st.db, id).await?))
}

#[utoipa::path(get, path = "/api/media/{id}/streams/{mediaFileId}", responses((status = 200)))]
pub async fn media_streams(
    State(st): State<AppState>,
    a: Authed,
    ids: Result<PathParams<(i32, i32)>, AppError>,
) -> Result<Json<Vec<Value>>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let PathParams((id, file)) = ids?;
    let vis = visibility(&st.db, &a).await?;
    assert_media_visible(&st.db, id, &vis, &a.kinds).await?;
    crate::libraries::assert_file_accessible(&st.db, file, &vis).await?;
    Ok(Json(streams::streams(&st, id, file).await?))
}

/// The media (and episode) a file belongs to, for a player opened on a bare file id.
#[utoipa::path(get, path = "/api/media-files/{mediaFileId}", responses((status = 200)))]
pub async fn media_file_owner(
    State(st): State<AppState>,
    a: Authed,
    file: Result<PathParams<i32>, AppError>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let PathParams(file) = file?;
    let vis = visibility(&st.db, &a).await?;
    crate::libraries::assert_file_accessible(&st.db, file, &vis).await?;
    let (media, episode): (i32, Option<i32>) =
        sqlx::query_as(
            r#"SELECT mf."mediaId", (SELECT fi."episodeId" FROM media_file_items fi WHERE fi."mediaFileId" = mf.id)
                 FROM media_files mf WHERE mf.id = $1"#,
        )
            .bind(file)
            .fetch_optional(&st.db)
            .await?
            .ok_or_else(|| AppError::not_found(format!("MediaFile #{file} not found")))?;
    assert_media_visible(&st.db, media, &vis, &a.kinds).await?;
    Ok(Json(json!({"mediaId": media, "episodeId": episode})))
}

#[utoipa::path(get, path = "/api/media/{id}/editions/{editionId}/chapters", responses((status = 200)))]
pub async fn edition_chapters(
    State(st): State<AppState>,
    a: Authed,
    ids: Result<PathParams<(i32, i32)>, AppError>,
    Query(q): Pairs,
) -> Result<Json<Vec<Value>>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let PathParams((id, edition)) = ids?;
    let version = q
        .iter()
        .find(|(k, _)| k == "version")
        .map(|(_, v)| {
            v.parse::<i32>()
                .map_err(|_| AppError::bad_request("version must be an integer"))
        })
        .transpose()?;
    let vis = visibility(&st.db, &a).await?;
    assert_media_visible(&st.db, id, &vis, &a.kinds).await?;
    Ok(Json(
        books::chapters(&st.db, a.user.id, id, edition, version, &vis).await?,
    ))
}

/// `counts.md`: the sidebar counters; each degrades to empty without its ability, never a 403.
#[utoipa::path(get, path = "/api/counts", responses((status = 200)))]
pub async fn sidebar_counts(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Value>, AppError> {
    let pending = crate::requests::flow::pending_count(
        &st.db,
        &a,
        a.perms.can(Action::Manage, &Subject::FliksRequest),
        None,
    );
    let by_library = async {
        if !a.perms.can(Action::Read, &Subject::Media) {
            return Ok(aggregates::ByLibrary(vec![]));
        }
        let vis = visibility(&st.db, &a).await?;
        aggregates::counts_by_library(&st.db, &vis, &a.kinds).await
    };
    let attention = async { crate::push::attention(&st.db, &a).await };
    let (pending, by_library, attention) = tokio::try_join!(pending, by_library, attention)?;
    let problems = crate::problems::flow::open_count(&st, &a).await?;
    let system = if a.perms.can(Action::Manage, &Subject::Settings) {
        crate::health::error_count(&st.db).await?
    } else {
        0
    };
    let mut badges = serde_json::Map::new();
    let sees_queue = a.perms.can(Action::Manage, &Subject::Settings)
        || a.perms.can(Action::Track, &Subject::Media);
    if let (true, Some(n)) = (sees_queue, st.plugins.counts.get("queueActive")) {
        badges.insert("queueActive".into(), n.into());
    }
    Ok(Json(
        json!({ "badgeCounts": badges, "pendingRequests": pending, "mediaByLibrary": by_library, "attention": attention, "openProblems": problems, "systemAttention": system }),
    ))
}
