//! Catalog entity pages keyed by provider id, no database row needed (`docs/spec/persons.md` Catalog).
use super::{
    Credits, MetaError, Metadata, PersonDetails, Upstream, mark_artists, mark_existing,
    music::meta_fail,
    routes::{Ids, Res, keyed, lang, target},
};
use crate::{
    http::{AppError, auth::Authed, validate::PathParams},
    libraries::{Visibility, visibility},
    persons::service as persons,
    state::AppState,
};
use axum::{
    Router,
    extract::{Query, State},
    routing::get,
};
use fliks_domain::{
    acl::{Action, Subject},
    external_id::{ExternalProvider, Namespace},
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
};
use serde_json::{Value, json};

pub fn routes(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/metadata/{provider}/artist/{externalId}", get(artist))
        .route(
            "/api/metadata/{provider}/artist/{externalId}/discography",
            get(artist_discography),
        )
        .route("/api/metadata/{provider}/person/{externalId}", get(person))
}

/// A MusicBrainz artist: the provider keyed by `musicbrainz` answers the whole record, the next providers
/// of `metadata.provider_order.album` that serve its ids fill a missing image or biography.
pub(crate) async fn artist_details(
    md: &Metadata,
    lang: &Resolved,
    mbid: &str,
    prio: Priority,
) -> Result<PersonDetails, MetaError> {
    let mut providers = md
        .person_providers(MediaKind::Album, Namespace::MUSICBRAINZ)
        .into_iter();
    let first = providers
        .next()
        .ok_or_else(|| Upstream::new(None, "no provider serves MusicBrainz artists"))?;
    let ask = |pr: Namespace| md.person(pr, MediaKind::Album, mbid, lang, prio);
    let mut d = ask(first).await?;
    let missing = |s: &Option<String>| s.as_deref().is_none_or(str::is_empty);
    for pr in providers {
        if !missing(&d.avatar_url) && !missing(&d.biography) {
            break;
        }
        match ask(pr).await {
            Ok(f) => {
                if missing(&d.avatar_url) {
                    d.avatar_url = f.avatar_url;
                }
                if missing(&d.biography) {
                    d.biography = f.biography;
                }
            }
            Err(e) => tracing::warn!("person fill from {}: {e:?}", pr.as_str()),
        }
    }
    Ok(d)
}

/// The artist's discography and top recordings from the first provider that answers.
async fn first_artist_credits(
    md: &Metadata,
    lang: &Resolved,
    mbid: &str,
) -> Result<Credits, Box<(Namespace, MetaError)>> {
    let mut first_err = None;
    for pr in md.person_providers(MediaKind::Album, Namespace::MUSICBRAINZ) {
        match md
            .artist_credits(pr, mbid, lang, Priority::Interactive)
            .await
        {
            Ok(c) => return Ok(c),
            Err(e) => {
                first_err.get_or_insert((pr, e));
            }
        }
    }
    Err(Box::new(first_err.unwrap_or((
        Namespace::MUSICBRAINZ,
        Upstream::new(None, "no provider serves MusicBrainz artists").into(),
    ))))
}

/// The provider's top recordings, each with the caller's readable track of that recording.
async fn top_tracks(
    st: &AppState,
    a: &Authed,
    vis: &Visibility,
    top: &[Value],
) -> Result<Vec<Value>, AppError> {
    let ids: Vec<String> = top
        .iter()
        .filter_map(|t| t["recordingId"].as_str())
        .filter_map(|r| ExternalProvider::MusicBrainz.normalize(r))
        .collect();
    let owned: Vec<(String, i32)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (td."recordingMbid") td."recordingMbid"::text, i.id FROM track_details td
           JOIN items i ON i.id = td."itemId" JOIN media m ON m.id = i."mediaId"
           JOIN editions e ON e.id = i."editionId"
           WHERE td."recordingMbid" = ANY($1::uuid[])
             AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
             AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
           ORDER BY td."recordingMbid", i.id"#,
    )
    .bind(&ids)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(&st.db)
    .await?;
    let items: Vec<i32> = owned.iter().map(|(_, i)| *i).collect();
    let rows = crate::media::music::track_rows(&st.db, Some(a.user.id), vis, &items).await?;
    let track_of = |recording: &str| {
        let item = owned.iter().find(|(r, _)| r == recording)?.1;
        rows.iter().find(|r| r["itemId"] == item).cloned()
    };
    Ok(top
        .iter()
        .map(|t| {
            let recording = t["recordingId"].as_str().unwrap_or_default();
            json!({
                "recordingId": recording, "title": t["title"], "durationMs": t["durationMs"],
                "listenCount": t["listenCount"], "albumExternalId": t["albumExternalId"],
                "albumTitle": t["albumTitle"], "coverUrl": t["coverUrl"], "track": track_of(recording),
            })
        })
        .collect())
}

/// The MusicBrainz namespace and normalised id of an artist route.
fn artist_ids(st: &AppState, ids: Ids) -> Result<(Namespace, String), AppError> {
    let PathParams((name, id)) = ids?;
    let known = st.namespaces();
    let ns = known
        .parse(&name)
        .filter(|n| *n == Namespace::MUSICBRAINZ)
        .ok_or_else(|| super::books::routes::unknown_provider(&name))?;
    let mbid = known
        .normalize(ns, &id)
        .ok_or_else(|| AppError::bad_request("externalId is not a provider id"))?;
    Ok((ns, mbid))
}

/// `GET /api/metadata/{provider}/artist/{externalId}` (`docs/spec/persons.md` Catalog).
#[utoipa::path(get, path = "/api/metadata/{provider}/artist/{externalId}", responses((status = 200)))]
pub async fn artist(State(st): State<AppState>, a: Authed, ids: Ids) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let (ns, mbid) = artist_ids(&st, ids)?;
    let lang = lang(&st, &a).await?;
    let details = artist_details(&st.metadata, &lang, &mbid, Priority::Interactive)
        .await
        .map_err(|e| meta_fail(ns, e))?;
    let name = details
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| AppError::not_found("not_found"))?;
    let mut artist = [json!({
        "provider": ns.as_str(), "externalId": mbid, "name": name, "sortName": details.sort_name,
        "disambiguation": details.disambiguation, "artistType": details.artist_type,
        "biography": details.biography, "imageUrl": details.avatar_url,
    })];
    mark_artists(&st.db, &mut artist).await?;
    let [artist] = artist;
    Ok(keyed(&st, json!({"artist": artist})).await)
}

/// `GET /api/metadata/{provider}/artist/{externalId}/discography` (`docs/spec/persons.md` Catalog).
#[utoipa::path(get, path = "/api/metadata/{provider}/artist/{externalId}/discography", responses((status = 200)))]
pub async fn artist_discography(State(st): State<AppState>, a: Authed, ids: Ids) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let (ns, mbid) = artist_ids(&st, ids)?;
    let lang = lang(&st, &a).await?;
    let credits = first_artist_credits(&st.metadata, &lang, &mbid)
        .await
        .map_err(|e| meta_fail(e.0, e.1))?;
    let mut albums: Vec<Value> = fliks_domain::music::provider::albums(&credits.albums)
        .kept
        .into_iter()
        .map(|al| {
            json!({
                "provider": ns.as_str(), "externalId": al.external_id, "releaseGroupId": al.external_id,
                "title": al.title, "year": al.year, "primaryType": al.primary_type,
                "secondaryTypes": al.secondary_types, "posterUrl": al.poster_url,
                "releaseDate": al.first_release_date.map(|d| d.to_string()),
                "monitored": false, "monitoring": null, "trackCount": 0, "ownedTrackCount": 0,
                "missingMonitored": null,
            })
        })
        .collect();
    mark_existing(&st.db, &a, MediaKind::Album, &mut albums).await?;
    for al in &mut albums {
        al["mediaId"] = al["existingMediaId"].clone();
        al["owned"] = (al["state"] == "owned").into();
    }
    albums.sort_by_key(|v| {
        (
            std::cmp::Reverse(v["year"].as_i64()),
            v["title"].as_str().map(str::to_lowercase),
        )
    });
    let vis = if a.kinds.has(MediaKind::Album) {
        visibility(&st.db, &a).await?
    } else {
        Visibility::default()
    };
    let popular = top_tracks(&st, &a, &vis, &credits.top_recordings).await?;
    Ok(keyed(
        &st,
        json!({"albums": albums, "popular": popular}),
    )
    .await)
}

/// `GET /api/metadata/{provider}/person/{externalId}?name=` (`docs/spec/persons.md` Catalog).
#[utoipa::path(get, path = "/api/metadata/{provider}/person/{externalId}", responses((status = 200)))]
pub async fn person(
    State(st): State<AppState>,
    a: Authed,
    ids: Ids,
    Query(q): super::routes::Pairs,
) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let PathParams((name, id)) = ids?;
    let (p, id) = target(&st, &name, &id)?;
    let books = p == super::books::ANCHOR;
    if !books && !matches!(p, Namespace::TMDB | Namespace::TVDB) {
        return Err(super::books::routes::unknown_provider(&name));
    }
    let lang = lang(&st, &a).await?;
    let md = &st.metadata;
    let author = super::bare(&q, "name")
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    if books && author.is_none() {
        return Err(AppError::bad_request(vec!["name must not be empty"]));
    }
    let (details, mut cast, mut crew, works) = if books {
        let name = author.unwrap_or_default();
        let works = persons::author_hits(&st, &a, &name, &id).await?;
        let d = PersonDetails {
            name: Some(name),
            ..PersonDetails::default()
        };
        (d, vec![], vec![], works)
    } else {
        let provider = md.of(p);
        let (d, c) = tokio::join!(
            md.person(p, MediaKind::Movie, &id, &lang, Priority::Interactive),
            provider.person_credits(&id, &lang, Priority::Interactive)
        );
        let d = d.map_err(|e| meta_fail(p, e))?;
        let c = c.map_err(|e| super::fail(p, &e, true))?;
        let (cast, crew) = persons::link_credits(&st, &a, p, c).await?;
        (d, cast, crew, vec![])
    };
    if a.age_limited() {
        for list in [&mut cast, &mut crew] {
            list.retain(|c| !c["mediaId"].is_null());
        }
    }
    let name = details
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| AppError::not_found("not_found"))?;
    let mut person = [json!({
        "provider": p.as_str(), "externalId": id, "name": name,
        "avatarUrl": details.avatar_url, "biography": details.biography,
        "birthday": details.birthday, "deathday": details.deathday,
        "placeOfBirth": details.place_of_birth,
        "knownForDepartment": details.known_for_department,
    })];
    mark_artists(&st.db, &mut person).await?;
    let [person] = person;
    Ok(keyed(
        &st,
        json!({"person": person, "cast": cast, "crew": crew, "works": works}),
    )
    .await)
}
