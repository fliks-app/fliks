//! Catalog entity pages keyed by provider id, no database row needed (`docs/spec/persons.md` Catalog).
use super::{
    ArtistRef, Credits, MetaError, Metadata, PersonDetails, Upstream, mark_artists, mark_existing,
    music::{
        discovery::{self, Walked},
        meta_fail,
    },
    routes::{Ids, Res, keyed, lang, target},
    search::DEGRADED_HEADER,
};
use crate::{
    http::{AppError, auth::Authed, validate::PathParams},
    libraries::{Visibility, visibility},
    persons::service as persons,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue},
    routing::get,
};
use fliks_domain::{
    acl::{Action, Subject},
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
    music::discovery::{self as parse, OwnedTrack, TopTrack},
};
use serde_json::{Value, json};

pub fn routes(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/metadata/{provider}/artist/{externalId}", get(artist))
        .route(
            "/api/metadata/{provider}/artist/{externalId}/discography",
            get(artist_discography),
        )
        .route(
            "/api/metadata/{provider}/artist/{externalId}/similar",
            get(artist_similar),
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

/// The artist's discography from the first provider that answers.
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

type OwnedRow = (
    i32,
    Option<String>,
    Option<i32>,
    Option<String>,
    Option<String>,
);

/// The top tracks of the artist `mbid` from the discovery providers; none when it has no name or no provider answers.
async fn top_tracks_of(st: &AppState, lang: &Resolved, mbid: &str) -> Walked<Vec<TopTrack>> {
    match artist_ref(st, lang, mbid).await {
        Some(artist) => discovery::top_tracks(st, &artist, Priority::Interactive).await,
        None => Walked {
            provider: None,
            items: vec![],
            degraded: false,
        },
    }
}

/// The artist the discovery providers are asked about: its name and ids from its `person` snapshot.
async fn artist_ref(st: &AppState, lang: &Resolved, mbid: &str) -> Option<ArtistRef> {
    let d = artist_details(&st.metadata, lang, mbid, Priority::Interactive)
        .await
        .ok()?;
    Some(ArtistRef {
        name: d.name.filter(|n| !n.trim().is_empty())?,
        mbid: Some(mbid.to_owned()),
        ids: d.external_ids,
    })
}

/// The provider's top tracks, each with the caller's readable track it matches: by recording id, then ISRC, then
/// title and duration among the artist's own tracks.
async fn popular(
    st: &AppState,
    a: &Authed,
    vis: &Visibility,
    mbid: &str,
    found: &Walked<Vec<TopTrack>>,
    albums: &[Value],
) -> Result<Vec<Value>, AppError> {
    let recordings: Vec<String> = found
        .items
        .iter()
        .filter_map(|t| t.recording_id.clone())
        .collect();
    let isrcs: Vec<String> = found.items.iter().filter_map(|t| t.isrc.clone()).collect();
    let rows: Vec<OwnedRow> =
        sqlx::query_as(
            r#"SELECT i.id, i.title, td."durationMs", td."recordingMbid"::text, td.isrc
               FROM track_details td JOIN items i ON i.id = td."itemId" JOIN media m ON m.id = i."mediaId"
               WHERE (td."recordingMbid" = ANY($1::uuid[]) OR td.isrc = ANY($2)
                 OR i.id IN (SELECT c."itemId" FROM item_credits c JOIN person_external_ids x ON x."personId" = c."personId"
                              WHERE x.provider = 'musicbrainz' AND x.value = $5 AND c.role = 'artist'
                             UNION SELECT i2.id FROM items i2 JOIN media_credits c ON c."mediaId" = i2."mediaId"
                               JOIN person_external_ids x ON x."personId" = c."personId"
                              WHERE x.provider = 'musicbrainz' AND x.value = $5 AND c.role = 'artist'))
                 AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $6)
                 AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
               ORDER BY i.id"#,
        )
        .bind(&recordings)
        .bind(&isrcs)
        .bind(&vis.libs)
        .bind(vis.max_age)
        .bind(mbid)
        .bind(vis.unrated)
        .fetch_all(&st.db)
        .await?;
    let owned: Vec<OwnedTrack> = rows
        .into_iter()
        .map(|(id, title, duration, recording_id, isrc)| OwnedTrack {
            id: i64::from(id),
            title: title.unwrap_or_default(),
            duration_ms: duration.and_then(|d| u32::try_from(d).ok()),
            recording_id,
            isrc,
        })
        .collect();
    let matched: Vec<Option<i64>> = found
        .items
        .iter()
        .map(|t| parse::match_owned(t, &owned))
        .collect();
    let items: Vec<i32> = matched
        .iter()
        .flatten()
        .filter_map(|i| i32::try_from(*i).ok())
        .collect();
    let track_rows = crate::media::music::track_rows(&st.db, Some(a.user.id), vis, &items).await?;
    let titled = albums
        .iter()
        .filter_map(|al| Some((al["externalId"].as_str()?, al["title"].as_str()?)));
    Ok(found
        .items
        .iter()
        .zip(&matched)
        .map(|(t, m)| {
            let track = m.and_then(|m| track_rows.iter().find(|r| r["itemId"] == m).cloned());
            let album = t
                .album_title
                .as_deref()
                .and_then(|title| parse::album_by_title(title, titled.clone()));
            let resolve = t.recording_id.is_none() && t.external_id.is_some();
            let (provider, external_id) = if resolve {
                (found.provider.as_ref().map(Namespace::as_str), t.external_id.as_deref())
            } else {
                (None, None)
            };
            json!({
                "recordingId": t.recording_id, "title": t.title, "durationMs": t.duration_ms,
                "listenCount": t.listen_count, "albumExternalId": album, "albumTitle": t.album_title,
                "coverUrl": t.cover_url, "track": track,
                "provider": provider, "externalId": external_id, "resolve": resolve,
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
    let (credits, found) = tokio::join!(
        first_artist_credits(&st.metadata, &lang, &mbid),
        top_tracks_of(&st, &lang, &mbid)
    );
    let credits = credits.map_err(|e| meta_fail(e.0, e.1))?;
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
    let popular = popular(&st, &a, &vis, &mbid, &found, &albums).await?;
    Ok(keyed(&st, json!({"albums": albums, "popular": popular})).await)
}

/// `GET /api/metadata/{provider}/artist/{externalId}/similar` (`docs/spec/persons.md` Catalog).
#[utoipa::path(get, path = "/api/metadata/{provider}/artist/{externalId}/similar", responses((status = 200)))]
pub async fn artist_similar(
    State(st): State<AppState>,
    a: Authed,
    ids: Ids,
) -> Result<(HeaderMap, Json<Value>), AppError> {
    a.require(Action::Read, Subject::Media)?;
    let (_, mbid) = artist_ids(&st, ids)?;
    let lang = lang(&st, &a).await?;
    let Some(artist) = artist_ref(&st, &lang, &mbid).await else {
        return Ok((HeaderMap::new(), Json(json!([]))));
    };
    let found = discovery::similar_artists(&st, &artist, Priority::Interactive).await;
    let provider = found.provider.as_ref().map_or("", Namespace::as_str);
    let mut hits: Vec<Value> = found
        .items
        .iter()
        .map(|s| match &s.mbid {
            Some(id) => json!({
                "name": s.name, "provider": Namespace::MUSICBRAINZ.as_str(), "externalId": id,
                "imageUrl": s.image_url, "personId": null, "resolve": false,
            }),
            None => json!({
                "name": s.name, "provider": provider, "externalId": s.external_id,
                "imageUrl": s.image_url, "personId": null, "resolve": true,
            }),
        })
        .collect();
    mark_artists(&st.db, &mut hits).await?;
    let mut headers = HeaderMap::new();
    if found.degraded && found.provider.is_none() {
        headers.insert(DEGRADED_HEADER, HeaderValue::from_static("1"));
    }
    Ok((headers, keyed(&st, Value::Array(hits)).await))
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
